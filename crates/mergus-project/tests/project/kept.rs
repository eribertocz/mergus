//! Where the rows of each model are once it ran (MG-REQ-0640), and what is said of a model whose
//! place among the layers is not the usual one (MG-REQ-0392).

use std::collections::BTreeMap;
use std::path::Path;

use mergus_contracts::Told as _;
use mergus_project::{
    Kept, ModelOptions, ProjectWarning, Query, ReadModel, ReadProject, Rule, Seeds, Trust,
    layer_warnings, read_configuration, read_layout, read_model_options, unread_gold,
};
use mergus_sim::WrittenModel;

use crate::declared::{ROOT, project};

const SHOP: &str = "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"a.duckdb\"\n\
                    [tables.orders]\nkey = \"id\"\n";
/// A connection whose tables are read in their source.
const LIVE: &str = "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"b.duckdb\"\nraw = false\n\
                    [tables.Stock]\nkey = \"id\"\n";

const ID: &[&str] = &["id: int64"];

/// The project of `models`, which loads `raw.orders` and reads `raw.stock` in its source.
pub(crate) fn read(models: &[WrittenModel]) -> ReadProject {
    let root = Path::new(ROOT);
    let more = [
        ("code/project.toml", "name = \"shop\"\n"),
        ("code/sources/live.toml", LIVE),
        ("code/sources/shop.toml", SHOP),
    ];
    let files = project(models, &more);
    let layout = read_layout(&files, root).unwrap();
    let options = read_model_options(&files, root, &layout).unwrap();
    let own = |options: ModelOptions| {
        let named = layout
            .declarations
            .iter()
            .find(|it| it.name == options.name);
        ReadModel {
            declaration: named.unwrap().clone(),
            options,
            identifier: mergus_project::Identifier::parse("mdl_aaaaaaaaaaaaaaaa").unwrap(),
            code: String::new(),
            query: None,
            definition_code: String::new(),
            tests: Vec::new(),
            inputs: Vec::new(),
        }
    };
    ReadProject {
        root: root.to_owned(),
        models: options.into_iter().map(own).collect(),
        configuration: read_configuration(&files, root).unwrap(),
        layout,
        seeds: Seeds::default(),
        python_read: true,
        warnings: Vec::new(),
    }
}

/// The SQL model `name` that reads `inputs` and is not stored.
fn computed(name: &str, inputs: &[&str]) -> WrittenModel {
    stored(name, inputs).with("stored: false")
}

/// The SQL model `name` that reads `inputs`.
fn stored(name: &str, inputs: &[&str]) -> WrittenModel {
    WrittenModel::sql(name, inputs, ID, "SELECT id FROM o")
}

/// The project of these tests: what is read, what is stored and what is not, in each layer.
fn shop() -> ReadProject {
    let python = ("model", "def model(o):\n    return o.select(\"id\")");
    read(&[
        WrittenModel::external("raw.orders", ID),
        WrittenModel::external("raw.stock", ID).at("code/sources/live"),
        stored("intermediate.kept", &["o: raw.stock"]),
        computed("intermediate.view", &["o: raw.orders"]),
        computed(
            "intermediate.over",
            &["o: intermediate.view", "k: intermediate.kept"],
        ),
        computed("intermediate.live", &["o: raw.stock"]),
        WrittenModel::python("intermediate.made", &["o: raw.orders"], ID, python)
            .with("stored: false"),
        computed("intermediate.reads_gold", &["o: gold.sold"]),
        stored("gold.sold", &["o: intermediate.over"]),
        computed("gold.shown", &["o: intermediate.over"]),
        computed(
            "gold.far",
            &["o: intermediate.over", "l: intermediate.live"],
        ),
        WrittenModel::python("gold.py", &["o: raw.orders"], ID, python).with("stored: false"),
    ])
}

#[test]
fn mg_req_0640_2_where_the_rows_of_each_model_are() {
    let project = shop();
    let kept: Vec<_> = project.kept().into_iter().collect();
    let expected = [
        ("gold.far", Kept::Run),
        ("gold.py", Kept::Run),
        ("gold.shown", Kept::View),
        ("gold.sold", Kept::Table),
        ("intermediate.kept", Kept::Table),
        ("intermediate.live", Kept::Run),
        ("intermediate.made", Kept::Run),
        ("intermediate.over", Kept::View),
        ("intermediate.reads_gold", Kept::View),
        ("intermediate.view", Kept::View),
    ];
    assert_eq!(kept, expected);
    let sources = &project.configuration.sources;
    let raw: Vec<_> = sources
        .iter()
        .map(|it| (&*it.name, it.keeps_raw()))
        .collect();
    assert_eq!(raw, [("live", false), ("shop", true)]);
}

#[test]
fn mg_req_0640_3_gold_that_no_report_could_read_is_refused() {
    let project = shop();
    let wrong = unread_gold(&project.layout.declarations, &project.configuration);
    let wrong: Vec<_> = wrong
        .iter()
        .map(|it| (it.rule, it.path.as_str(), it.line, it.detail.to_string()))
        .collect();
    let [far, python] = &wrong[..] else {
        panic!("{wrong:?}");
    };
    assert_eq!((far.0, python.0), (Rule::T214, Rule::T214));
    assert_eq!(
        (far.1, python.1),
        ("code/models/far.model.yaml", "code/models/py.model.yaml")
    );
    assert!(
        far.2.is_some_and(|line| line > 1) && python.2 > Some(1),
        "{wrong:?}"
    );
    assert!(
        python.3.contains("is in Python") && !far.3.contains("is in Python"),
        "{wrong:?}"
    );
}

#[test]
fn mg_req_0392_1_what_is_said_of_a_layer() {
    let warnings = layer_warnings(&shop().layout.declarations);
    let said: Vec<_> = warnings
        .iter()
        .map(|it| match it {
            ProjectWarning::ReadsGold { name, table, .. } => format!("{name} reads {table}"),
            ProjectWarning::GoldNotStored { name, line, .. } if *line > 1 => name.clone(),
            other => panic!("{other:?}"),
        })
        .collect();
    let mut sorted = said.clone();
    sorted.sort_unstable();
    assert_eq!(
        sorted,
        [
            "gold.far",
            "gold.py",
            "gold.shown",
            "intermediate.reads_gold reads gold.sold"
        ]
    );
    assert!(
        warnings
            .iter()
            .all(|it| it.text().to_string().contains("code/models/"))
    );
}

/// A query on a table with data of a person, also through one that is not stored, says no value.
#[test]
fn mg_req_0640_2_what_reads_data_of_a_person_says_no_value() {
    let person = &["id: {type: int64, personal_data: true}"];
    // Its own columns say that they hold none.
    let none = &["id: {type: int64, personal_data: false}"];
    let over = |name, inputs| WrittenModel::sql(name, inputs, none, "SELECT id FROM o");
    let project = read(&[
        WrittenModel::external("raw.orders", person),
        over("intermediate.direct", &["o: raw.orders"]),
        over("intermediate.view", &["o: raw.orders"]).with("stored: false"),
        computed(
            "intermediate.over",
            &["o: intermediate.view", "v: intermediate.view"],
        ),
        stored("gold.through", &["o: intermediate.over"]),
        stored("gold.apart", &["o: intermediate.direct"]),
        computed("gold.none", &["o: gold.apart"]),
        WrittenModel::sql("gold.own", &["o: gold.apart"], person, "SELECT id FROM o"),
    ]);
    let models = project.models.iter().filter(|it| project.is_personal(it));
    let mut found: Vec<_> = models.map(|it| it.options.name.as_str()).collect();
    found.sort_unstable();
    assert_eq!(
        found,
        [
            "gold.own",
            "gold.through",
            "intermediate.direct",
            "intermediate.over",
            "intermediate.view"
        ]
    );
}

// size: one project: every way in which a lineage is, or is not, known
/// MG-REQ-1129.2: each part of the way from raw that is not known is said of every model after it.
#[test]
fn mg_req_1129_2_how_far_each_lineage_is_known() {
    let python = ("model", "def model(o):\n    return o.select(\"id\")");
    let mut project = read(&[
        WrittenModel::external("raw.orders", ID),
        stored("gold.whole", &["o: intermediate.sql"]),
        stored("intermediate.sql", &["o: raw.orders"]),
        WrittenModel::python("intermediate.table", &["o: raw.orders"], ID, python),
        stored(
            "gold.after",
            &["o: intermediate.table", "s: intermediate.sql"],
        ),
        WrittenModel::sql("intermediate.alone", &[], ID, "SELECT 1::BIGINT AS id"),
        stored("intermediate.over_none", &["o: intermediate.alone"]),
        stored("gold.both", &["o: intermediate.alone", "r: raw.orders"]),
        stored("intermediate.made", &["o: raw.orders"]),
        stored("gold.over_made", &["o: intermediate.made"]),
    ]);
    for model in &mut project.models {
        let inputs = model.declaration.inputs.iter();
        model.inputs = inputs.map(|input| input.table.clone()).collect();
        if model.declaration.name == "intermediate.made" {
            model.query = Some(Query {
                names: BTreeMap::new(),
                shaped_by_data: false,
                made: Some(7),
                tree: serde_json::Value::Null,
            });
        }
    }
    let trust = project.trust();
    let said = trust.iter().map(|(name, trust)| {
        let cause = trust.cause().map(ToString::to_string).unwrap_or_default();
        let place = cause.split('`').nth(1).unwrap_or_default();
        let line = cause.split(' ').nth(2).unwrap_or_default();
        let how = match trust {
            Trust::Complete => "complete",
            Trust::Partial(_) => "partial",
            Trust::None(_) => "none",
        };
        format!("{name}: {how} {place} {line}")
            .trim_end()
            .to_owned()
    });
    assert_eq!(
        said.collect::<Vec<_>>(),
        [
            "gold.after: partial code/models/table.model.yaml 5:",
            "gold.both: partial code/models/alone.model.yaml 2:",
            "gold.over_made: partial code/models/made.sql 7:",
            "gold.whole: complete",
            "intermediate.alone: none code/models/alone.model.yaml 2:",
            "intermediate.made: partial code/models/made.sql 7:",
            "intermediate.over_none: none code/models/over_none.model.yaml 2:",
            "intermediate.sql: complete",
            "intermediate.table: partial code/models/table.model.yaml 5:"
        ]
    );
}
