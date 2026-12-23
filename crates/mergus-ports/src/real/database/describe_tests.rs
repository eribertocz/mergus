//! Tests of `describe` and `create_empty_table` of the real `Database` (MG-REQ-0604). The
//! schemas are those recorded in `crates/mergus-project/tests/models/schema.rs`.

use super::RealDatabase;
use crate::types::is_type;
use crate::{
    Database, DatabaseConnection, DatabaseLocation, PortError, ResultColumn, SessionLock, SqlText,
    SqlValue, sql,
};

/// A column named `name` of DuckDB type `data_type`.
fn column(name: &str, data_type: &str) -> ResultColumn {
    ResultColumn {
        name: name.to_owned(),
        data_type: data_type.to_owned(),
    }
}

/// A connection to a new in-memory database with the empty table `raw.erp__orders`.
fn connection() -> Box<dyn DatabaseConnection> {
    let database = RealDatabase::new(&std::env::temp_dir().join("mergus-db-describe"));
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    let orders = [
        column("order_id", "BIGINT"),
        column("updated_at", "TIMESTAMP WITH TIME ZONE"),
    ];
    connection
        .create_empty_table(Some("raw"), "erp__orders", &orders)
        .unwrap();
    connection
}

/// The table of types names every type this DuckDB has, each carried, converted or refused: a
/// type of a new DuckDB fails here until it is added.
#[test]
fn mg_req_0604_the_table_names_every_type_of_duckdb() {
    let mut connection = connection();
    let listed = connection
        .query_arrow(
            &sql!("SELECT DISTINCT upper(type_name) FROM duckdb_types() WHERE internal ORDER BY 1"),
            &[],
        )
        .unwrap();
    let names: Vec<String> = listed
        .iter()
        .flat_map(|batch| {
            let names = arrow::array::cast::as_string_array(batch.column(0));
            names
                .iter()
                .flatten()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(names.len() > 60, "{names:?}");
    for name in names {
        let value = match name.as_str() {
            "NULL" => sql!("NULL"),
            "LIST" => sql!("[1]"),
            "ARRAY" => sql!("[1]::INTEGER[1]"),
            "STRUCT" | "ROW" => sql!("{'a': 1}"),
            "TUPLE" => sql!("row(1)"),
            "MAP" => sql!("MAP {1: 2}"),
            "UNION" => sql!("union_value(a := 1)"),
            "ENUM" => sql!("'a'::ENUM('a')"),
            "TYPE" => sql!("get_type(1)"),
            _ => sql!("NULL::{name}", name = SqlText::external(&name)),
        };
        let described = connection
            .describe(&sql!("SELECT {value} AS a", value), &[])
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let data_type = &described[0].data_type;
        assert!(
            is_type(data_type),
            "{name}: `{data_type}` is not in the table"
        );
    }
}

#[test]
fn mg_req_0604_schema_without_data() {
    let mut connection = connection();
    // The statement `mergus-project` makes of its fixture `parameters`.
    let parameters = sql!(
        "SELECT *, $run_date AS run_date\nFROM raw.erp__orders\n\
         WHERE updated_at >= CAST($period_start AS TIMESTAMPTZ) AND updated_at < \
         CAST($period_end AS TIMESTAMPTZ)\n"
    );
    let placeholders = [
        SqlValue::Date(0),
        SqlValue::TimestampTz(0),
        SqlValue::TimestampTz(0),
    ];
    assert_eq!(
        connection.describe(&parameters, &placeholders).unwrap(),
        [
            column("order_id", "BIGINT"),
            column("updated_at", "TIMESTAMP WITH TIME ZONE"),
            column("run_date", "DATE"),
        ]
    );
    let typed = SqlText::external(include_str!(
        "../../../../mergus-project/tests/sql/typed.sql"
    ));
    assert_eq!(
        connection.describe(&typed, &[]).unwrap(),
        [
            column("order_id", "INTEGER"),
            column("amount", "DECIMAL(18,3)"),
            column("note", "VARCHAR"),
        ]
    );
}

#[test]
fn mg_req_0604_period_parameters_are_timestamptz() {
    let mut connection = connection();
    let placeholders = [SqlValue::TimestampTz(0), SqlValue::Date(0)];
    assert_eq!(
        connection
            .describe(
                &sql!("SELECT CAST($period_start AS TIMESTAMPTZ) AS p, $run_date AS d"),
                &placeholders
            )
            .unwrap(),
        [column("p", "TIMESTAMP WITH TIME ZONE"), column("d", "DATE")]
    );
    // The statement `mergus-project` makes of its fixture `period_output`.
    let output = sql!(
        "SELECT CAST($period_start AS TIMESTAMPTZ) AS period_start, \
         CAST($period_end AS TIMESTAMPTZ) AS period_end, $run_date AS run_date\n"
    );
    let placeholders = [
        SqlValue::TimestampTz(0),
        SqlValue::TimestampTz(0),
        SqlValue::Date(0),
    ];
    assert_eq!(
        connection.describe(&output, &placeholders).unwrap(),
        [
            column("period_start", "TIMESTAMP WITH TIME ZONE"),
            column("period_end", "TIMESTAMP WITH TIME ZONE"),
            column("run_date", "DATE"),
        ]
    );
    // The bound instant is kept: DuckDB casts it in UTC, the zone of every session.
    let instant = 1_764_201_600_000_001;
    let batches = connection
        .query_arrow(
            &sql!("SELECT epoch_us(CAST($period_start AS TIMESTAMPTZ))::VARCHAR"),
            &[SqlValue::TimestampTz(instant)],
        )
        .unwrap();
    let found = arrow::array::cast::as_string_array(batches[0].column(0));
    assert_eq!(found.value(0), instant.to_string());
}

#[test]
fn mg_req_0604_refusal_is_not_a_failure() {
    let mut connection = connection();
    let refused = connection.describe(&sql!("SELECT nope FROM raw.erp__orders"), &[]);
    let Err(PortError::Refused(message)) = refused else {
        panic!("a binder error is a refusal: {refused:?}");
    };
    assert!(message.starts_with("Binder Error: "), "{message}");
    assert!(!message.contains("DESCRIBE"), "{message}");
    for (sql, kind) in [
        (sql!("SELEC 1"), "Parser Error: "),
        (sql!("SELECT * FROM missing"), "Catalog Error: "),
    ] {
        let refused = connection.describe(&sql, &[]);
        assert!(
            matches!(&refused, Err(PortError::Refused(message)) if message.starts_with(kind)),
            "{refused:?}"
        );
    }
}

#[test]
fn create_empty_table_writes_only_column_types() {
    let mut connection = connection();
    for data_type in [
        "INTEGER); DROP TABLE x; --",
        "STRUCT(a INTEGER); DROP TABLE x; --",
        "STRUCT(a INTEGER, b x)",
        "STRUCT(a INTEGER NOT NULL)",
        "INTEGER DEFAULT 1[]",
        "ENUM('a', b)",
        "ENUM('a') DEFAULT ('b')",
        "DECIMAL(18,x)",
    ] {
        assert_eq!(
            connection.create_empty_table(None, "t", &[column("a", data_type)]),
            Err(PortError::UnsupportedType(data_type.to_owned()))
        );
    }
    let types = [
        column("a", "DECIMAL(18,3)"),
        column("b \"quoted\"", "TIMESTAMP WITH TIME ZONE"),
        column(
            "c",
            "STRUCT(\"a \"\"b\"\"\" ENUM('x', 'y''s'), l INTEGER[][3])[]",
        ),
        column(
            "d",
            "MAP(VARCHAR, UNION(a TIME WITH TIME ZONE, b DECIMAL(4,1)))",
        ),
    ];
    connection.create_empty_table(None, "t", &types).unwrap();
    assert_eq!(
        connection.describe(&sql!("SELECT * FROM t"), &[]).unwrap(),
        types
    );
}

#[test]
fn mg_req_0604_describe_runs_nothing() {
    let mut connection = connection();
    connection
        .execute(&sql!("CREATE SEQUENCE seq"), &[])
        .unwrap();
    assert_eq!(
        connection
            .describe(&sql!("SELECT nextval('seq') AS n"), &[])
            .unwrap(),
        [column("n", "BIGINT")]
    );
    let batches = connection
        .query_arrow(&sql!("SELECT nextval('seq')::VARCHAR"), &[])
        .unwrap();
    let next = arrow::array::cast::as_string_array(batches[0].column(0));
    assert_eq!(next.value(0), "1", "the sequence did not advance");
    let empty = connection
        .query_arrow(&sql!("SELECT count(*)::VARCHAR FROM raw.erp__orders"), &[])
        .unwrap();
    let count = arrow::array::cast::as_string_array(empty[0].column(0));
    assert_eq!(count.value(0), "0");
}

/// A statement that reads the parameter `a`, and one that reads it as text.
const PLAIN: (&str, &str) = ("SELECT $a AS a", "SELECT CAST($a AS VARCHAR)");
/// The two of an instant, which the statement casts.
const INSTANT: (&str, &str) = (
    "SELECT CAST($a AS TIMESTAMPTZ) AS a",
    "SELECT CAST(CAST($a AS TIMESTAMPTZ) AS VARCHAR)",
);
/// The two of a list of instants.
const INSTANTS: (&str, &str) = (
    "SELECT CAST($a AS TIMESTAMPTZ[]) AS a",
    "SELECT CAST(CAST($a AS TIMESTAMPTZ[]) AS VARCHAR)",
);

#[test]
// size: one table: each type of parameter as DuckDB binds it
fn mg_req_0694_each_type_of_parameter_is_bound() {
    let text = |text: &str| SqlValue::Text(text.to_owned());
    let list = SqlValue::List;
    // The statement `mergus-project` makes of each type, and the type DuckDB gives it.
    let bound = [
        (PLAIN, text("PE"), "VARCHAR", "PE"),
        (PLAIN, SqlValue::Integer(1000), "BIGINT", "1000"),
        (PLAIN, SqlValue::Double(0.5), "DOUBLE", "0.5"),
        (PLAIN, SqlValue::Boolean(true), "BOOLEAN", "true"),
        (PLAIN, SqlValue::Date(20_544), "DATE", "2026-04-01"),
        (
            PLAIN,
            SqlValue::Timestamp(20_544 * 86_400_000_000 + 1),
            "TIMESTAMP",
            "2026-04-01 00:00:00.000001",
        ),
        (
            INSTANT,
            SqlValue::TimestampTz(20_544 * 86_400_000_000),
            "TIMESTAMP WITH TIME ZONE",
            "2026-04-01 00:00:00+00",
        ),
        (
            PLAIN,
            list(vec![text("PE"), text("BO")]),
            "VARCHAR[]",
            "[PE, BO]",
        ),
        (
            PLAIN,
            list(vec![SqlValue::Integer(1), SqlValue::Integer(2)]),
            "BIGINT[]",
            "[1, 2]",
        ),
        (
            PLAIN,
            list(vec![SqlValue::Date(20_544)]),
            "DATE[]",
            "[2026-04-01]",
        ),
        (
            INSTANTS,
            list(vec![SqlValue::TimestampTz(20_544 * 86_400_000_000)]),
            "TIMESTAMP WITH TIME ZONE[]",
            "['2026-04-01 00:00:00+00']",
        ),
    ];
    let mut connection = connection();
    for ((select, shown), value, data_type, written) in bound {
        let value = [value];
        let described = connection.describe(&SqlText::external(select), &value);
        assert_eq!(described, Ok(vec![column("a", data_type)]), "{value:?}");
        let batches = connection
            .query_arrow(&SqlText::external(shown), &value)
            .unwrap();
        let found = arrow::array::cast::as_string_array(batches[0].column(0));
        assert_eq!(found.value(0), written, "{value:?}");
    }
    // A list is one value of a function and a set of rows.
    let countries = [list(vec![text("PE"), text("BO")])];
    let query = sql!(
        "SELECT CAST(count(*) AS VARCHAR) FROM unnest($c) AS t(c) \
                 WHERE list_contains($c, c) AND c <> 'BO'"
    );
    let batches = connection.query_arrow(&query, &countries).unwrap();
    let found = arrow::array::cast::as_string_array(batches[0].column(0));
    assert_eq!(found.value(0), "1");
}

#[test]
fn mg_req_0643_macros_run_in_a_locked_session() {
    let mut connection = connection();
    connection.lock(&SessionLock::default()).unwrap();
    let macros = sql!(
        "CREATE MACRO half(a) AS a / 2;\n\
                  CREATE MACRO halves(n) AS TABLE SELECT half(i) AS h FROM range(n) AS t(i);\n"
    );
    connection.execute(&macros, &[]).unwrap();
    let ran = connection.describe(&sql!("SELECT h FROM halves($n)"), &[SqlValue::Integer(4)]);
    assert_eq!(ran, Ok(vec![column("h", "DOUBLE")]));
    // The body of a macro reads no file: the session refuses it, whatever the file holds.
    let reads = sql!("CREATE MACRO rows_of(f) AS TABLE SELECT * FROM read_csv(f);\n");
    connection.execute(&reads, &[]).unwrap();
    let refused = connection.describe(&sql!("SELECT * FROM rows_of('/etc/passwd')"), &[]);
    assert!(
        matches!(
            refused,
            Err(PortError::LockRefused { .. } | PortError::Refused(_))
        ),
        "{refused:?}"
    );
}
