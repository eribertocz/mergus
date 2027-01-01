//! The SQL of a model runs as the person wrote it, and gives what its declaration says.

use std::path::{Path, PathBuf};

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;

use super::{events, model, rules, seen, shop, told};
use crate::support::write;

/// A project whose connection loads `orders`; `None` skips the test.
#[cfg(test)]
fn orders(name: &str) -> Option<PathBuf> {
    let statements = [
        "CREATE TABLE orders (id BIGINT, day DATE, kind VARCHAR, notes VARCHAR)",
        "INSERT INTO orders VALUES (1, '2026-01-01', 'a', '[1, 2]'), \
         (2, '2026-01-01', 'b', '[3]'), (3, '2026-01-02', 'a', NULL)",
    ];
    let root = shop(name, "[tables.orders]\nkey = \"id\"\n", &statements)?;
    let raw = "pauta: 1\nname: raw.orders\nexternal: true\n\
               columns: {id: int64, day: date, kind: string, notes: string}\n";
    write(&root.join("code/sources/orders.model.yaml"), raw);
    Some(root)
}

/// The model `intermediate.<name>`, which reads `orders` and gives `columns`.
#[cfg(test)]
fn reads(root: &Path, name: &str, columns: &str, sql: &str) {
    let text = format!(
        "name: intermediate.{name}\ninputs: {{orders: raw.orders}}\ncolumns: {{{columns}}}\n"
    );
    model(root, name, &text, sql);
}

/// A query, the columns that it gives, and its rows; those of one that chance or the order of a
/// table decides are only counted.
#[cfg(test)]
struct Query {
    name: &'static str,
    columns: &'static str,
    sql: &'static str,
    rows: Result<&'static [&'static [&'static str]], usize>,
}

/// What `DESCRIBE` and `SHOW` give.
#[cfg(test)]
const DESCRIBED: &str = "column_name: string, column_type: string, 'null': string, \
                         key: string, default: string, extra: string";

#[cfg(test)]
const QUERIES: [Query; 18] = [
    Query {
        name: "limited",
        columns: "id: int64",
        sql: "SELECT id FROM orders LIMIT 2",
        rows: Err(2),
    },
    Query {
        name: "sampled",
        columns: "id: int64",
        sql: "SELECT id FROM orders USING SAMPLE 2 ROWS",
        rows: Err(2),
    },
    Query {
        name: "pivoted",
        columns: "day: date, a: float64, b: float64",
        sql: "PIVOT orders ON kind IN ('a', 'b') USING avg(id) GROUP BY day;",
        rows: Err(2),
    },
    Query {
        name: "pivoted_by_its_rows",
        columns: "day: date, a: int64, b: int64",
        sql: "PIVOT orders ON kind USING max(id) GROUP BY day -- the end\n;\n",
        rows: Ok(&[&["2026-01-01", "1", "2"], &["2026-01-02", "3", "NULL"]]),
    },
    Query {
        name: "unpivoted",
        columns: "id: int64, name: string, value: string",
        sql: "UNPIVOT (SELECT id, kind, notes FROM orders) ON kind, notes INTO NAME name VALUE value",
        rows: Ok(&[
            &["1", "kind", "a"],
            &["1", "notes", "[1, 2]"],
            &["2", "kind", "b"],
            &["2", "notes", "[3]"],
            &["3", "kind", "a"],
        ]),
    },
    Query {
        name: "qualified",
        columns: "id: int64",
        sql: "SELECT id FROM orders QUALIFY row_number() OVER (PARTITION BY kind ORDER BY id) = 1",
        rows: Ok(&[&["1"], &["2"]]),
    },
    Query {
        name: "joined_as_of",
        columns: "id: int64, since: date",
        sql: "SELECT id, since FROM orders ASOF JOIN (VALUES (DATE '2025-12-31'), (DATE '2026-01-02')) \
              AS prices(since) ON day >= since",
        rows: Ok(&[
            &["1", "2025-12-31"],
            &["2", "2025-12-31"],
            &["3", "2026-01-02"],
        ]),
    },
    Query {
        name: "recursive",
        columns: "n: int32",
        sql: "WITH RECURSIVE counted(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM counted WHERE n < 3)\n\
              SELECT n FROM counted",
        rows: Ok(&[&["1"], &["2"], &["3"]]),
    },
    Query {
        name: "of_json",
        columns: "id: int64, value: json",
        sql: "SELECT orders.id, each.value FROM orders, json_each(notes) AS each",
        rows: Ok(&[&["1", "1"], &["1", "2"], &["2", "3"]]),
    },
    Query {
        name: "by_chance",
        columns: "id: int64, luck: float64",
        sql: "SELECT id, random() AS luck FROM orders",
        rows: Err(3),
    },
    Query {
        name: "described",
        columns: DESCRIBED,
        sql: "DESCRIBE orders",
        rows: Err(4),
    },
    Query {
        name: "shown",
        columns: DESCRIBED,
        sql: "SHOW orders",
        rows: Err(4),
    },
    Query {
        name: "summarized",
        columns: "column_name: string, column_type: string, min: string, max: string, \
                  approx_unique: int64, avg: string, std: string, q25: string, q50: string, \
                  q75: string, count: int64, null_percentage: 'decimal(9,2)'",
        sql: "SUMMARIZE orders",
        rows: Err(4),
    },
    Query {
        name: "listed",
        columns: "col0: int32",
        sql: "VALUES (1), (2)",
        rows: Ok(&[&["1"], &["2"]]),
    },
    Query {
        name: "unnested",
        columns: "part: string",
        sql: "SELECT unnest(string_split('x y', ' ')) AS part",
        rows: Ok(&[&["x"], &["y"]]),
    },
    Query {
        name: "windowed",
        columns: "id: int64, before: int64",
        sql: "SELECT id, lag(id) OVER (ORDER BY id) AS before FROM orders",
        rows: Ok(&[&["1", "NULL"], &["2", "1"], &["3", "2"]]),
    },
    Query {
        name: "from_first",
        columns: "id: int64, day: date, kind: string, notes: string",
        sql: "FROM orders",
        rows: Err(3),
    },
    // A name that Mergus used before is one like any other, and an expression hides an input.
    Query {
        name: "named",
        columns: "id: int64",
        sql: "WITH _step1 AS (SELECT id FROM orders),\norders AS (SELECT id * 2 AS id FROM _step1)\n\
              SELECT id FROM orders",
        rows: Ok(&[&["2"], &["4"], &["6"]]),
    },
];

/// MG-REQ-0630: each query gives its rows, and its file keeps every byte.
#[test]
fn mg_req_0630_sql_model_runs_as_written() {
    let Some(root) = orders("pauta-sql") else {
        return;
    };
    for query in &QUERIES {
        reads(&root, query.name, query.columns, query.sql);
    }
    events(&root, &["validate"], 0);
    events(&root, &["run"], 0);
    let same = |query: &Query| {
        let path = root.join(format!("code/models/{}.sql", query.name));
        assert_eq!(RealFileSystem.read(&path).unwrap(), query.sql.as_bytes());
    };
    std::thread::scope(|scope| {
        for queries in QUERIES.chunks(QUERIES.len().div_ceil(4)) {
            let root = &root;
            scope.spawn(move || {
                for query in queries {
                    let rows = seen(root, &format!("intermediate.{}", query.name));
                    match query.rows {
                        Ok(expected) => assert_eq!(rows, expected, "{}", query.name),
                        Err(count) => assert_eq!(rows.len(), count, "{}", query.name),
                    }
                }
            });
        }
    });
    QUERIES.iter().for_each(same);

    // Only its rows say which columns a `PIVOT` without values gives.
    reads(
        &root,
        "pivoted_without_a_column",
        "day: date, a: int64",
        "PIVOT orders ON kind USING max(id) GROUP BY day",
    );
    events(&root, &["validate"], 0);
    let late = told(&root, &["run"], 1);
    assert_eq!(rules(&late), [("MG-0661", "T204")], "{late:?}");
    assert!(late[0][3].contains("`b`"), "{late:?}");
}

// size: one project: the columns of a query against each type that says them
/// MG-REQ-0604: the columns are known without a row, and one of another type is told with the
/// cast that gives the declared one.
#[test]
fn mg_req_0604_sql_schema_by_prepare() {
    let Some(root) = orders("pauta-types") else {
        return;
    };
    // Every model fails if one of its rows is read.
    let values = "SELECT TRUE AS yes, 1::TINYINT AS small, 1.5::DECIMAL(10,2) AS price, 'x'::BLOB AS bytes, \
                  '00000000-0000-0000-0000-0000000000ff'::UUID AS own, '{\"a\": 1}'::JSON AS any, \
                  [1, NULL] AS list, {'a': 1, 'b': ['x']} AS deep, MAP {'k': DATE '2026-01-02'} AS days, \
                  TIMESTAMPTZ '2026-01-02 03:04:05+00' AS at, TIME '01:02:03' AS hour";
    let columns = "yes: boolean, small: int8, price: 'decimal(10,2)', bytes: binary, own: uuid, \
                   any: json, list: {list: int32}, deep: {struct: {a: int32, b: {list: string}}}, \
                   days: {map: {key: string, value: date}}, at: timestamptz, hour: time";
    let columns = columns.replace("list: {list: int32}", "list: {type: {list: int32}}");
    let columns = columns.replace(
        "deep: {struct: {a: int32, b: {list: string}}}",
        "deep: {type: {struct: {a: int32, b: {list: string}}}}",
    );
    let columns = columns.replace(
        "days: {map: {key: string, value: date}}",
        "days: {type: {map: {key: string, value: date}}}",
    );
    reads(&root, "values", &columns, values);
    // One that fits is widened, without loss.
    reads(&root, "wider", "id: int64", "SELECT 1::INTEGER AS id");
    events(&root, &["validate"], 0);
    events(&root, &["run"], 0);
    let read = seen(&root, "intermediate.values");
    assert_eq!(read[0][..3], ["true", "1", "1.50"]);
    assert_eq!(read[0][4], "00000000-0000-0000-0000-0000000000ff");

    for (declared, sql, rule, says) in [
        ("id: int32", "SELECT id FROM orders", "T205", "CAST"),
        ("id: int64", "SELECT kind AS id FROM orders", "T205", "CAST"),
        (
            "id: int64",
            "SELECT sum(id) AS id FROM orders",
            "T205",
            "CAST",
        ),
        ("id: int64", "SELECT id, day FROM orders", "T204", "`day`"),
        (
            "id: int64, day: date",
            "SELECT id FROM orders",
            "T204",
            "`day`",
        ),
        (
            "id: int64",
            "SELECT missing AS id FROM orders",
            "T202",
            "missing",
        ),
    ] {
        // `error` fails on the first row: none is read to know this.
        let sql = format!("{sql} WHERE error('a row was read') IS NULL");
        reads(&root, "wider", declared, &sql);
        for command in ["validate", "plan"] {
            let told = told(&root, &[command], 1);
            assert_eq!(
                rules(&told),
                [("MG-0661", rule)],
                "{command} {sql}: {told:?}"
            );
            assert!(told[0][3].contains(says), "{told:?}");
        }
    }
}
