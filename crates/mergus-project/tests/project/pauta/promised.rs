//! What a declaration promises of its data, and the names that it has for the columns of a loaded
//! table (MG-REQ-0808, MG-REQ-0609.7).

use std::path::Path;

use arrow::array::AsArray as _;
use arrow::datatypes::Int64Type;
use mergus_ports::real::{RealDatabase, RealSqlParser};
use mergus_ports::{Database as _, DatabaseLocation, sql};
use mergus_project::{
    Declaration, describe_reading, new_model_files, prepare_checks, read_names, read_query,
};

use super::declared;

/// The declarations of a model with a check of each kind that looks at a table, whose own query is
/// `check`.
#[cfg(test)]
fn declarations(check: &str) -> Vec<Declaration> {
    let (declarations, faults) = declared(&[
        (
            "code/sources/orders.model.yaml",
            "pauta: 1\nname: raw.orders\nexternal: true\n\
             columns: {Order_Date: string, id: int64}\n",
        ),
        (
            "code/models/sales.model.yaml",
            "pauta: 1\nname: gold.sales\ninputs: {o: raw.orders}\ncode: {duckdb: sales.sql}\n\
             columns:\n  id: int64\n  parent: {type: int64, required: true}\n  note: string\n\
             key: [id]\nchecks:\n\
             \x20 - {type: reference, columns: [id], to: {table: raw.orders, columns: [id]}}\n\
             \x20 - {type: reference, columns: [parent], to: {table: gold.sales, columns: [id]}}\n\
             \x20 - {type: query, name: odd, code: {duckdb: odd.sql}}\n",
        ),
        (
            "code/models/sales.sql",
            "SELECT id, id AS parent, '' AS note FROM o",
        ),
        ("code/models/odd.sql", check),
    ]);
    assert_eq!(faults, []);
    declarations
}

/// The declaration of `name`.
#[cfg(test)]
fn named<'d>(declarations: &'d [Declaration], name: &str) -> &'d Declaration {
    let found = declarations.iter().find(|it| it.name == name);
    found.unwrap()
}

/// A DuckDB.
#[cfg(test)]
fn duckdb() -> RealDatabase {
    RealDatabase::new(Path::new(env!("CARGO_TARGET_TMPDIR")))
}

#[test]
fn mg_req_0808_2_what_a_declaration_promises() {
    let declarations = declarations("SELECT id FROM result");
    let sales = named(&declarations, "gold.sales");
    let promises: Vec<_> = sales.promises();
    let lines: Vec<usize> = promises.iter().map(|(_, line)| *line).collect();
    assert_eq!(lines, [9, 6, 7, 11, 12, 13], "{promises:?}");
    // A column of the key is never empty either.
    let texts: Vec<&str> = promises.iter().take(3).map(|(text, _)| &**text).collect();
    assert_eq!(
        texts,
        [
            "key: [id]",
            "id: {required: true}",
            "parent: {required: true}"
        ]
    );
    let others: Vec<String> = sales.referenced().into_iter().collect();
    assert_eq!(others, ["raw.orders"]);
    assert!(named(&declarations, "raw.orders").referenced().is_empty());

    // Only the check with a query has code, which reads the table that is made.
    let of_checks: Vec<_> = sales.checks.iter().map(|it| sales.of_check(it)).collect();
    let [None, None, Some(odd)] = &of_checks[..] else {
        panic!("{of_checks:?}");
    };
    assert_eq!((odd.name.as_str(), odd.checks.len()), ("gold.sales", 0));
    let inputs: Vec<_> = odd
        .inputs
        .iter()
        .map(|it| (&*it.local, &*it.table))
        .collect();
    assert_eq!(inputs, [("result", "gold.sales")]);
}

/// DuckDB prepares the query of a check on the columns that the table declares.
#[test]
fn mg_req_0808_3_the_query_of_a_check_is_prepared_without_data() {
    for (sql, wrong) in [
        ("SELECT id FROM result WHERE note = 'x'", None),
        ("SELECT other FROM result", Some("other")),
        ("SELECT id + note AS n FROM Result", Some("note")),
    ] {
        let declarations = declarations(sql);
        let sales = named(&declarations, "gold.sales");
        let odd = sales.of_check(sales.checks.last().unwrap()).unwrap();
        let query = read_query(&odd, &declarations, &RealSqlParser::new());
        let query = query.unwrap().unwrap().unwrap();
        let faults = prepare_checks(&duckdb(), [(&odd, &query)]).unwrap();
        let told: Vec<String> = faults
            .iter()
            .map(|it| format!("{} {} {}", it.rule, it.path, it.detail))
            .collect();
        match wrong {
            None => assert_eq!(told, [] as [String; 0], "{sql}"),
            Some(_) => {
                assert_eq!(told.len(), 1, "{sql}: {told:?}");
                assert!(told[0].contains("code/models/odd.sql"), "{told:?}");
            }
        }
    }
}

/// A query reads a loaded table by the names of its source and gives those declared.
#[test]
fn mg_req_0609_7_the_columns_of_a_loaded_table_have_the_names_declared() {
    let declarations = declarations("SELECT id FROM result");
    let orders = named(&declarations, "raw.orders");
    let loaded = ["ID", "_load_id", "Order Date"];
    let pairs = orders.connected(&loaded);
    assert_eq!(pairs, [("Order_Date", "Order Date"), ("id", "ID")]);
    assert!(orders.columns_of(&["id", "other"]).is_none());

    let mut session = duckdb().connect(&DatabaseLocation::InMemory).unwrap();
    let table = sql!("(SELECT '7' AS \"ID\", 'l' AS \"_load_id\", 'd' AS \"Order Date\")");
    let columns = orders.columns_of(&loaded).unwrap();
    let query = sql!("SELECT {columns} FROM {table}", columns, table);
    let batches = session.query_arrow(&query, &[]).unwrap();
    let schema = batches[0].schema();
    let names: Vec<_> = schema
        .fields()
        .iter()
        .map(|it| it.name().as_str())
        .collect();
    assert_eq!(names, ["Order_Date", "id"]);
    assert_eq!(batches[0].column(1).as_primitive::<Int64Type>().value(0), 7);

    let own = orders.own_columns();
    let query = sql!("SELECT {own} FROM (SELECT 7 AS id, 'd' AS Order_Date)", own);
    let batches = session.query_arrow(&query, &[]).unwrap();
    assert_eq!(batches[0].column(0).as_string::<i32>().value(0), "d");
}

/// Neither a comment nor the form of a declaration changes what it says, and each word of it does.
#[test]
fn mg_req_0660_2_what_a_declaration_says_is_one_line() {
    let said = |text: &str| {
        let (declarations, faults) = declared(&[("code/sources/a.model.yaml", text)]);
        assert_eq!(faults, [], "{text}");
        declarations[0].written()
    };
    let one = said("pauta: 1\nname: raw.a\nexternal: true\ncolumns: {id: int64}\n");
    assert_eq!(
        one,
        "{pauta: 1, name: raw.a, external: true, columns: {id: int64}}"
    );
    let other =
        "pauta: 1 # a comment\nname: 'raw.a'\n\nexternal: true\ncolumns:\n  id: \"int64\"\n";
    assert_eq!(said(other), one);
    assert_ne!(said(&other.replace("int64", "int32")), one);
}

/// A table that no file declares is told apart: one of raw is loaded, and any other is made.
#[test]
fn mg_req_0609_4_an_input_that_nothing_declares_says_what_it_lacks() {
    let told = |table: &str| {
        let model = format!(
            "pauta: 1\nname: gold.a\ninputs: {{x: {table}}}\ncode: {{duckdb: a.sql}}\n\
             columns: {{id: int64}}\n"
        );
        let (_, faults) = declared(&[
            ("code/models/a.model.yaml", model.as_str()),
            ("code/models/a.sql", "SELECT id FROM x"),
        ]);
        let [fault] = &faults[..] else {
            panic!("{faults:?}");
        };
        fault.detail.to_string()
    };
    assert!(
        told("raw.none").contains("has no declaration"),
        "{}",
        told("raw.none")
    );
    assert!(
        !told("gold.none").contains("has no declaration"),
        "{}",
        told("gold.none")
    );
}

/// MG-REQ-0609.2: a new model in between is not stored unless somebody asks for it.
#[test]
fn mg_req_0609_2_a_new_model_says_where_its_rows_are() {
    for (name, is_stored) in [("intermediate.a", false), ("gold.a", true)] {
        let files = new_model_files("code/models", name, false);
        let files: Vec<(&str, &str)> = files.iter().map(|(at, it)| (&**at, &**it)).collect();
        let (declarations, faults) = declared(&files);
        assert_eq!(faults, [], "{name}");
        assert_eq!(declarations[0].stored, is_stored, "{name}");
    }
}

/// The query of a check has no inputs to add a table to: it is told what it can read.
#[test]
fn mg_req_0808_3_the_query_of_a_check_reads_only_its_table() {
    let declarations = declarations("SELECT id FROM orders");
    let sales = named(&declarations, "gold.sales");
    let odd = sales.of_check(sales.checks.last().unwrap()).unwrap();
    let faults = read_query(&odd, &declarations, &RealSqlParser::new());
    let faults = faults.unwrap().unwrap().unwrap_err();
    let told = faults[0].detail.to_string();
    assert!(told.contains("only the table of its model"), "{told}");
}

/// The columns of a model that declares none yet are those that DuckDB says of its code.
#[test]
fn mg_req_0609_1_the_code_says_its_columns_without_data() {
    let declarations = declarations("SELECT id FROM result");
    let (sales, orders) = (
        named(&declarations, "gold.sales"),
        named(&declarations, "raw.orders"),
    );
    let mut file = sales.code_of("duckdb").unwrap().file.clone();
    file.text = "SELECT id + 1 AS next, Order_Date FROM o".to_owned();
    let given = describe_reading(&duckdb(), &file, [("o", orders)])
        .unwrap()
        .unwrap();
    let given: Vec<_> = given.iter().map(|it| (&*it.name, &*it.data_type)).collect();
    assert_eq!(given, [("next", "BIGINT"), ("Order_Date", "VARCHAR")]);
    file.text = "SELECT other FROM o".to_owned();
    let fault = describe_reading(&duckdb(), &file, [("o", orders)])
        .unwrap()
        .unwrap_err();
    assert!(fault.detail.to_string().contains("other"), "{fault:?}");
}

/// A table is the same one in any case, and each form of its name in the code is known.
#[test]
fn mg_req_0609_1_a_name_written_in_two_cases_is_one_table() {
    let declarations = declarations("SELECT id FROM result");
    let sales = named(&declarations, "gold.sales");
    let mut file = sales.code_of("duckdb").unwrap().file.clone();
    file.text =
        "SELECT a.id FROM Orders a JOIN orders b USING (id) JOIN other USING (id)".to_owned();
    let query = read_names(&file, &declarations, &RealSqlParser::new());
    let names = query.unwrap().unwrap().names;
    let names: Vec<(&str, Vec<&str>)> = names
        .iter()
        .map(|(local, all)| (&**local, all.iter().map(|it| &**it).collect()))
        .collect();
    let orders = vec!["Orders", "orders"];
    assert_eq!(names, [("Orders", orders), ("other", vec!["other"])]);
}
