//! Who reads what changes in a table (MG-REQ-0668).

use mergus_ports::real::RealSqlParser;
use mergus_project::{Breaking, ReadProject, read_query};
use mergus_sim::WrittenModel;

use crate::kept::read;

const ALL: &[&str] = &["id: int64", "price: int64", "other: int64"];

/// The project whose `gold.sold` is read by a model for each way of naming a column.
#[cfg(test)]
fn shop() -> ReadProject {
    let of = |name: &str, inputs: &[&str], sql: &str| WrittenModel::sql(name, inputs, ALL, sql);
    let python = ("model", "def model(o):\n    return o");
    let sold = &["o: gold.sold"];
    let both = &["o: gold.sold", "r: raw.orders"];
    let mut project = read(&[
        WrittenModel::external("raw.orders", ALL),
        of("gold.sold", &["r: raw.orders"], "SELECT * FROM r"),
        of("gold.z_names", sold, "SELECT id, Price, 1 AS other FROM o"),
        of("gold.all", sold, "SELECT * FROM o"),
        of(
            "gold.joins",
            both,
            "SELECT o.id, 1 AS price, r.other FROM o JOIN r USING (price)",
        ),
        of(
            "gold.inside",
            sold,
            "SELECT id, 1 AS price, other FROM o WHERE (o.price + 1) > 2",
        ),
        of("gold.not", sold, "SELECT id, 1 AS price, other FROM o"),
        of(
            "gold.joins_other",
            both,
            "SELECT o.id, 1 AS price, 2 AS other FROM o JOIN r USING (id)",
        ),
        of(
            "gold.of_raw",
            &["r: raw.orders"],
            "SELECT id, price, other FROM r",
        ),
        WrittenModel::python("gold.py", sold, ALL, python),
    ]);
    let (parser, declarations) = (RealSqlParser::new(), &project.layout.declarations);
    for model in &mut project.models {
        let inputs = model.declaration.inputs.iter();
        model.inputs = inputs.map(|input| input.table.clone()).collect();
        let query = read_query(&model.declaration, declarations, &parser).unwrap();
        model.query = query.map(|it| it.unwrap());
    }
    project
}

/// The change of `column`, or of the whole table.
#[cfg(test)]
fn change(column: Option<&str>) -> Breaking {
    Breaking {
        column: column.map(str::to_owned),
        change: mergus_contracts::Text::verbatim("it changes"),
    }
}

#[test]
fn mg_req_0668_who_reads_what_changes_is_named() {
    let project = shop();
    let price = change(Some("PRICE"));
    let of_price = [
        "gold.all",
        "gold.inside",
        "gold.joins",
        "gold.py",
        "gold.z_names",
    ];
    assert_eq!(
        project.readers_of("gold.sold", std::slice::from_ref(&price)),
        of_price
    );
    // A key is of the whole table: every model that reads it, in order.
    let every = [
        "gold.all",
        "gold.inside",
        "gold.joins",
        "gold.joins_other",
        "gold.not",
        "gold.py",
        "gold.z_names",
    ];
    assert_eq!(project.readers_of("gold.sold", &[change(None)]), every);
    let gone = change(Some("gone"));
    assert_eq!(
        project.readers_of("gold.sold", &[gone]),
        ["gold.all", "gold.py"]
    );
    assert_eq!(project.readers_of("gold.all", &[price]), [] as [&str; 0]);
    assert_eq!(project.readers_of("gold.sold", &[]), [] as [&str; 0]);
}
