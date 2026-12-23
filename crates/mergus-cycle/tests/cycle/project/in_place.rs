//! Models that read a source in place, with `raw = false` (MG-REQ-0517).

use mergus_cycle::StepRequest;

use super::{Machine, assert_story};

/// A project of a seed, a source read in place and a model that joins them.
const SHOP: [(&str, &str); 5] = [
    (
        "project.toml",
        "name = \"shop\"\n[raw]\nprofile = \"local\"\nlocation = \"<directory>/raw\"\n\
         [ops]\nprofile = \"local\"\nlocation = \"<directory>/ops\"\n\
         [seeds.codes]\ncolumns = { id = \"BIGINT\", city = \"VARCHAR\" }\n",
    ),
    ("seeds/codes.csv", "id,city\n1,Lima\n2,Cusco\n"),
    (
        "sources/till.toml",
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"<directory>/till.duckdb\"\n\
         raw = false\n[tables.sales]\nkey = \"id\"\ndeletes = \"none\"\n\
         [tables.shops]\nkey = \"id\"\ndeletes = \"none\"\n",
    ),
    (
        "models/cities.sql",
        "SELECT c.city, s.amount, p.name FROM raw.till__sales s JOIN raw.seed__codes c USING (id) \
         JOIN raw.till__shops p USING (id)\n",
    ),
    (
        "models/sold.sql",
        "SELECT id, amount FROM raw.till__sales\n",
    ),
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
        model: "cities",
        step: None,
        offset: 0,
        limit: 10,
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
        "sources/till.toml",
        "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"till\" }\n\
         raw = false\n[tables.sales]\nkey = \"id\"\ndeletes = \"none\"\n\
         [tables.shops]\nkey = \"id\"\ndeletes = \"none\"\n",
    );
    machine.run(&["sold"]);
    let unverified = "host=db.shop.example sslmode=disable";
    machine.keychain = mergus_sim::SimKeychain::with_entries([("mergus", "till", unverified)]);
    machine.run(&["sold"]);
    assert_story!(machine, "unverified");
}
