//! The `.py` models, computed by a real Python with Polars (MG-REQ-0617, MG-REQ-0704).

use mergus_cycle::StepRequest;
use mergus_ports::real::{RealEnvironment, RealPython};
use mergus_ports::{Environment as _, Python as _};

use super::{Machine, assert_story};

/// A project of a seed and a `.py` model of two steps, which reads it and a model.
const SHOP: [(&str, &str); 9] = [
    (
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\nlocation = \"<directory>/raw\"\n[seeds.codes]\n\
         columns = { id = \"BIGINT\", city = \"VARCHAR\" }\n",
    ),
    ("code/seeds/codes.csv", "id,city\n1,Lima\n2,Cusco\n"),
    (
        "code/models/orders.model.yaml",
        "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
         columns: {id: int64, amount: int32}\n",
    ),
    (
        "code/models/orders.sql",
        "SELECT 1::BIGINT AS id, 10 AS amount UNION ALL SELECT 2, 20\n",
    ),
    (
        "code/sources/seed__codes.model.yaml",
        "pauta: 1\nname: raw.seed__codes\nexternal: true\ncolumns: {id: int64, city: string}\n",
    ),
    (
        "code/models/rated.model.yaml",
        "pauta: 1\nname: intermediate.rated\n\
         inputs: {orders: intermediate.orders, seed__codes: raw.seed__codes}\n\
         code: {python: {file: rated.py, function: rated}}\n\
         columns: {id: int64, amount: int32, price: int32, city: string}\n",
    ),
    (
        "code/models/rated.py",
        "import polars as pl\n\n\ndef priced(orders):\n    \
         return orders.with_columns((pl.col(\"amount\") * 2).alias(\"price\"))\n\n\n\
         def rated(priced, seed__codes):\n    \
         return priced.join(seed__codes, on=\"id\").sort(\"id\")\n",
    ),
    (
        "code/models/cities.model.yaml",
        "pauta: 1\nname: intermediate.cities\ninputs: {rated: intermediate.rated}\n\
         code: {duckdb: cities.sql}\ncolumns: {city: string, price: string}\n",
    ),
    (
        "code/models/cities.sql",
        "SELECT city, price::VARCHAR AS price FROM rated\n",
    ),
];

impl Machine {
    /// Gives it a Python that imports Polars, when there is one. In CI there must be.
    pub(super) fn with_polars(mut self) -> Option<Self> {
        let root = self.root();
        let shown = root.display().to_string();
        let command = mergus_security::python_command("python3", &[], &shown, &RealEnvironment);
        let ci = RealEnvironment.var("CI").is_some();
        let python = match RealPython::locate(None, &root, command.env) {
            Err(_) if !ci => return None,
            located => located.unwrap(),
        };
        let imports = "import site\nsite.main()\nimport polars\n";
        let imported = python.run(imports, &[], &root).unwrap().code == Some(0);
        assert!(imported || !ci, "the Python of CI cannot import polars");
        mergus_sim::allow_confined(&python, &root).unwrap();
        self.python = Some(python);
        imported.then_some(self)
    }
}

#[test]
fn mg_req_0704_a_python_model_reads_models_and_seeds() {
    let Some(mut machine) = Machine::new(&SHOP).with_polars() else {
        return;
    };
    if !machine.has_ducklake() {
        return;
    }
    machine.run(&[]);
    let asked = |step| StepRequest {
        model: "intermediate.rated",
        step,
        offset: 0,
        limit: 10,
        at: None,
    };
    machine.preview(&asked(None));
    machine.preview(&asked(Some("priced")));
    machine.preview(&asked(Some("prized")));
    machine.write("code/models/cities.sql", "SELECT price FROM rated\n");
    machine.write(
        "code/models/cities.model.yaml",
        "pauta: 1\nname: intermediate.cities\ninputs: {rated: intermediate.rated}\n\
         code: {duckdb: cities.sql}\ncolumns: {price: int32}\n",
    );
    machine.run(&["intermediate.cities"]);
    assert_story!(machine, "polars");
}
