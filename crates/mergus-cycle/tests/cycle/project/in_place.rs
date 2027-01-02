//! Models that read a source in place, with `raw = false` (MG-REQ-0517).

use mergus_cycle::StepRequest;

use super::{Machine, assert_story};

/// A project of a seed, a source read in place and a model that joins them.
const SHOP: [(&str, &str); 10] = [
    (
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\nlocation = \"<directory>/raw\"\n\
         [seeds.codes]\ncolumns = { id = \"BIGINT\", city = \"VARCHAR\" }\n",
    ),
    ("code/seeds/codes.csv", "id,city\n1,Lima\n2,Cusco\n"),
    (
        "code/sources/till.toml",
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"<directory>/till.duckdb\"\n\
         raw = false\n[tables.sales]\nkey = \"id\"\ndeletes = \"none\"\n\
         [tables.shops]\nkey = \"id\"\ndeletes = \"none\"\n",
    ),
    (
        "code/sources/sales.model.yaml",
        "pauta: 1\nname: raw.sales\nexternal: true\ncolumns: {id: int64, amount: int64}\n",
    ),
    (
        "code/sources/seed__codes.model.yaml",
        "pauta: 1\nname: raw.seed__codes\nexternal: true\ncolumns: {id: int64, city: string}\n",
    ),
    (
        "code/sources/shops.model.yaml",
        "pauta: 1\nname: raw.shops\nexternal: true\ncolumns: {id: int64, name: string}\n",
    ),
    (
        "code/models/cities.model.yaml",
        "pauta: 1\nname: intermediate.cities\n\
         inputs: {sales: raw.sales, seed__codes: raw.seed__codes, shops: raw.shops}\n\
         code: {duckdb: cities.sql}\ncolumns: {city: string, amount: int64, name: string}\n",
    ),
    (
        "code/models/cities.sql",
        "SELECT c.city, s.amount, p.name FROM sales s JOIN seed__codes c USING (id) \
         JOIN shops p USING (id)\n",
    ),
    (
        "code/models/sold.model.yaml",
        "pauta: 1\nname: intermediate.sold\ninputs: {sales: raw.sales}\n\
         code: {duckdb: sold.sql}\ncolumns: {id: int64, amount: int64}\n",
    ),
    ("code/models/sold.sql", "SELECT id, amount FROM sales\n"),
];

#[test]
fn mg_req_0517_1_a_source_is_read_in_place_beside_raw() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    machine.on_file(
        "till.duckdb",
        &[
            "CREATE TABLE sales (id BIGINT, amount BIGINT)",
            "INSERT INTO sales VALUES (1, 10), (2, 20)",
            "CREATE TABLE shops AS SELECT 2::BIGINT AS id, 'centre' AS name",
        ],
    );
    machine.run(&[]);
    machine.preview(&StepRequest {
        model: "intermediate.cities",
        step: None,
        offset: 0,
        limit: 10,
        at: None,
    });
    assert_story!(machine, "in_place");
}

/// A PostgreSQL source read in place is refused before any connection without its secret, and
/// with one that does not verify TLS (MG-REQ-1052.1).
#[test]
fn mg_req_1052_1_a_source_in_place_verifies_its_connection() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    machine.write(
        "code/sources/till.toml",
        "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"till\" }\n\
         raw = false\n[tables.sales]\nkey = \"id\"\ndeletes = \"none\"\n\
         [tables.shops]\nkey = \"id\"\ndeletes = \"none\"\n",
    );
    machine.run(&["intermediate.sold"]);
    let unverified = "host=db.shop.example sslmode=disable";
    machine.keychain = mergus_sim::SimKeychain::with_entries([("mergus", "till", unverified)]);
    machine.run(&["intermediate.sold"]);
    assert_story!(machine, "unverified");
}
