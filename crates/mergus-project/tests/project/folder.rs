// size: one reader: each rule of a folder `mergus.toml` on the same helpers
//! Tests of folder `mergus.toml` files through the simulated file system.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_project::{
    ConfigKind, Effective, LayoutError, ModelOptions, Origin, ProjectError, Publication,
    read_layout, read_model_options,
};
use mergus_sim::SimFileSystem;
use serde_json::{Value, json};

const ROOT: &str = "/project";

/// A simulated project holding `files`, relative to the root.
fn project(files: &[(&str, &str)]) -> Result<SimFileSystem, LayoutError> {
    let fs = SimFileSystem::new();
    for (path, contents) in files {
        let path = Path::new(ROOT).join(path);
        if let Some(parent) = path.parent() {
            fs.create_dir_all(parent)?;
        }
        fs.write(&path, contents.as_bytes())?;
    }
    Ok(fs)
}

/// Reads the model options of a simulated project holding `files`, relative to the root.
fn read(files: &[(&str, &str)]) -> Result<Vec<ModelOptions>, LayoutError> {
    let fs = project(files)?;
    let layout = read_layout(&fs, Path::new(ROOT))?;
    read_model_options(&fs, Path::new(ROOT), &layout)
}

/// Returns the problems of a project that has some.
macro_rules! problems {
    ($files:expr) => {
        match read($files) {
            Err(LayoutError::Invalid(problems)) => problems,
            other => panic!("expected problems, got {other:?}"),
        }
    };
}

/// Returns the options of the model `name`.
macro_rules! model {
    ($models:expr, $name:expr) => {
        $models.iter().find(|model| model.name == $name).unwrap()
    };
}

/// Returns the single setting of `option`.
macro_rules! single {
    ($model:expr, $option:expr) => {
        match &$model.options[$option] {
            Effective::Single(setting) => setting,
            Effective::List(_) => panic!("{} is a list", $option),
        }
    };
}

/// Returns the items of the list option `option`.
macro_rules! list {
    ($model:expr, $option:expr) => {
        match &$model.options[$option] {
            Effective::List(items) => items.as_slice(),
            Effective::Single(_) => panic!("{} is not a list", $option),
        }
    };
}

fn file(path: &str, line: usize) -> Origin {
    Origin::File {
        path: path.to_owned(),
        line,
    }
}

const SALES: &str = "code/models/gold/sales/mergus.toml";

/// A project with three levels of `[all]` and two models in `code/models/gold/sales/`.
fn nested(sales: &str) -> Result<Vec<ModelOptions>, LayoutError> {
    read(&[
        (
            "code/models/mergus.toml",
            "[all]\nlookback = 1\nfresh = \"1 day\"\nowner = \"root\"\n",
        ),
        (
            "code/models/gold/mergus.toml",
            "[all]\nlookback = 2\nfresh = \"2 hours\"\n",
        ),
        (SALES, sales),
        ("code/models/gold/sales/orders.sql", ""),
        ("code/models/gold/sales/items.sql", ""),
    ])
}

#[test]
fn mg_req_0331_section_for_missing_model_rejected() {
    let found = problems!(&[
        ("code/models/sales/fact_sales.sql", ""),
        (
            "code/models/sales/mergus.toml",
            "[all]\nlookback = 1\n\n[fact_sale]\nlookback = 2\n",
        ),
    ]);
    assert_eq!(
        found,
        [ProjectError::UnknownSection {
            path: "code/models/sales/mergus.toml".to_owned(),
            line: 4,
            section: "fact_sale".to_owned(),
            suggestion: Some("fact_sales".to_owned()),
        }]
    );
    assert_eq!(found[0].code(), "MG-0308");
    let other_folder = problems!(&[
        ("code/models/a/orders.sql", ""),
        ("code/models/b/mergus.toml", "[orders]\nlookback = 1\n"),
    ]);
    assert_eq!(other_folder[0].code(), "MG-0308");
    assert_eq!(other_folder[0].key(), Some("orders"));
}

#[test]
fn mg_req_0332_option_precedence() {
    let models = nested("[all]\nlookback = 3\n\n[orders]\nlookback = 4\n").unwrap();
    let orders = model!(&models, "orders");
    let items = model!(&models, "items");
    assert_eq!(single!(orders, "lookback").value, 4);
    assert_eq!(single!(items, "lookback").value, 3);
    assert_eq!(single!(items, "fresh").value, "2 hours");
    assert_eq!(single!(items, "owner").value, "root");
    assert_eq!(single!(items, "refresh").value, "full");
    assert_eq!(single!(items, "publish").value, "gold.sales.items");
}

#[test]
fn mg_req_0333_list_options_accumulate() {
    let models = read(&[
        (
            "code/models/mergus.toml",
            "[all]\nchecks.expect = [\"c\"]\ntags = [\"t\"]\n",
        ),
        (
            "code/models/sales/mergus.toml",
            "[all]\nchecks.expect = [\"b\", \"a\"]\nnondeterministic = [\"x\"]\n\
             [orders]\nchecks.expect = [\"a\"]\nnondeterministic = [\"y\"]\n",
        ),
        ("code/models/sales/orders.sql", ""),
    ])
    .unwrap();
    let orders = model!(&models, "orders");
    let checks: Vec<&Value> = list!(orders, "checks")
        .iter()
        .map(|item| &item.value)
        .collect();
    let expect = |sql: &str| json!({ "expect": sql });
    assert_eq!(checks, [&expect("a"), &expect("b"), &expect("c")]);
    let tags: Vec<&Value> = list!(orders, "tags")
        .iter()
        .map(|item| &item.value)
        .collect();
    assert_eq!(tags, [&json!("t")]);
    assert_eq!(single!(orders, "nondeterministic").value, json!(["y"]));
}

#[test]
fn mg_req_0334_inherit_false_skips_parents() {
    let models = nested("[all]\nchecks.expect = [\"own\"]\n\n[orders]\ninherit = false\n").unwrap();
    let orders = model!(&models, "orders");
    assert_eq!(single!(orders, "lookback").value, 0);
    assert_eq!(single!(orders, "fresh").value, Value::Null);
    assert_eq!(list!(orders, "checks")[0].value["expect"], "own");
    assert_eq!(single!(orders, "inherit").value, false);
    let items = model!(&models, "items");
    assert_eq!(single!(items, "lookback").value, 2);
    assert_eq!(single!(items, "inherit").value, true);
}

#[test]
fn mg_req_0335_origin_recorded_for_each_value() {
    let models = nested("[orders]\nrefresh = \"incremental\"\n").unwrap();
    let orders = model!(&models, "orders");
    let keys: Vec<&String> = orders.options.keys().collect();
    assert_eq!(
        keys,
        [
            "by",
            "checks",
            "deletes",
            "fresh",
            "inherit",
            "key",
            "lookback",
            "materialize",
            "nondeterministic",
            "output",
            "owner",
            "partition_by",
            "pii",
            "publish",
            "refresh",
            "tags",
            "wall_time",
        ]
    );
    assert_eq!(single!(orders, "refresh").origin, file(SALES, 2));
    assert_eq!(
        single!(orders, "lookback").origin,
        file("code/models/gold/mergus.toml", 2)
    );
    assert_eq!(
        single!(orders, "owner").origin,
        file("code/models/mergus.toml", 4)
    );
    assert_eq!(single!(orders, "materialize").origin, Origin::Default);
}

#[test]
fn mg_req_0362_only_due_keys_are_known() {
    let schema: Value = serde_json::from_str(ConfigKind::Folder.schema()).unwrap();
    let top: Vec<&String> = schema["properties"].as_object().unwrap().keys().collect();
    assert_eq!(top, ["all"]);
    let options = [
        "checks",
        "fresh",
        "key",
        "lookback",
        "materialize",
        "nondeterministic",
        "output",
        "owner",
        "partition_by",
        "publish",
        "refresh",
        "tags",
        "wall_time",
        "warnings",
    ];
    let all: Vec<&String> = schema["$defs"]["all"]["properties"]
        .as_object()
        .unwrap()
        .keys()
        .collect();
    assert_eq!(all, options);
    let model: Vec<&String> = schema["$defs"]["model"]["properties"]
        .as_object()
        .unwrap()
        .keys()
        .collect();
    let mut with_model_only = options.to_vec();
    with_model_only.extend(["by", "deletes", "inherit", "pii"]);
    with_model_only.sort_unstable();
    assert_eq!(model, with_model_only);
    // `pii` is set only in a model's own section, never in `[all]` (MG-REQ-1035.5).
    for later in ["[orders]\ninputs = {}", "[all]\npii = {}"] {
        let text = format!("{later}\n");
        let found = problems!(&[
            ("code/models/orders.sql", ""),
            ("code/models/mergus.toml", &text)
        ]);
        assert_eq!(found[0].code(), "MG-0304", "{later}");
    }
}

#[test]
fn mg_req_0661_by_and_deletes_are_model_options() {
    let valid = "[orders]\nrefresh = \"history\"\nkey = \"id\"\nby = [\"segment\", \"city\"]\n\
                 deletes = \"tombstone\"\n[items]\nby = \"updated_at\"\n";
    let models = read(&[
        ("code/models/orders.sql", ""),
        ("code/models/items.sql", ""),
        ("code/models/mergus.toml", valid),
    ])
    .unwrap();
    let orders = model!(&models, "orders");
    assert_eq!(single!(orders, "by").value, json!(["segment", "city"]));
    assert_eq!(single!(orders, "deletes").value, "tombstone");
    let items = model!(&models, "items");
    assert_eq!(single!(items, "by").value, "updated_at");
    assert_eq!(single!(items, "deletes").value, "ignore");
    assert_eq!(single!(items, "deletes").origin, Origin::Default);
    for option in ["by = []", "by = \"Updated\"", "deletes = \"soft\""] {
        let text = format!("[orders]\n{option}\n");
        let found = problems!(&[
            ("code/models/orders.sql", ""),
            ("code/models/mergus.toml", &text)
        ]);
        assert_eq!(found.len(), 1, "{option}");
        assert_eq!(found[0].code(), "MG-0305", "{option}");
    }
    for option in ["by = \"updated_at\"", "deletes = \"close\""] {
        let text = format!("[all]\n{option}\n");
        let found = problems!(&[
            ("code/models/orders.sql", ""),
            ("code/models/mergus.toml", &text)
        ]);
        assert_eq!(found[0].code(), "MG-0304", "{option}");
    }
}

// size: one table: each option with a wrong value, and its problem
#[test]
fn mg_req_0366_option_values_validated() {
    let valid = "[all]\npublish = false\nrefresh = \"history\"\nkey = [\"id\", \"day\"]\n\
                 partition_by = \"date_trunc('quarter', day)\"\nlookback = 0\nfresh = \"30 minutes\"\n\
                 checks = { not_null = [\"*_id\"] }\nnondeterministic = [\"random()\"]\n\
                 tags = [\"daily\"]\nowner = \"team\"\nmaterialize = true\noutput = \"locked\"\n\
                 wall_time = \"90 seconds\"\n[orders]\npublish = \"gold.a.b\"\nkey = \"id\"\ninherit = false\n";
    assert!(
        read(&[
            ("code/models/orders.sql", ""),
            ("code/models/mergus.toml", valid)
        ])
        .is_ok()
    );
    let invalid = [
        "publish = \"silver.a.b\"",
        "publish = true",
        "refresh = \"partial\"",
        "key = []",
        "key = \"Id\"",
        "lookback = -1",
        "fresh = \"0 hours\"",
        // MG-REQ-1546.1: the forms of a former version.
        "fresh = \"6h\"",
        "checks = [\"not_null(id)\"]",
        "fresh = \"6 seconds\"",
        "checks = { not_null = [\"\"] }",
        "tags = [\"Daily\"]",
        "owner = \"\"",
        "materialize = \"yes\"",
        "output = \"open\"",
        // MG-REQ-0366.5 (phase 0.8): `wall_time` in the form of MG-REQ-0718.1.
        "wall_time = \"0 minutes\"",
        "wall_time = \"30m\"",
        "wall_time = \"1000000000000000 hours\"",
        "wall_time = 30",
    ];
    for option in invalid {
        let text = format!("[orders]\n{option}\n");
        let found = problems!(&[
            ("code/models/orders.sql", ""),
            ("code/models/mergus.toml", &text)
        ]);
        assert_eq!(found.len(), 1, "{option}");
        assert_eq!(found[0].code(), "MG-0305", "{option}");
        assert_eq!(found[0].line(), Some(2), "{option}");
    }
    let all = "[all]\ninherit = false\n";
    let inherit_in_all = problems!(&[
        ("code/models/orders.sql", ""),
        ("code/models/mergus.toml", all)
    ]);
    assert_eq!(inherit_in_all[0].code(), "MG-0304");
    assert_eq!(inherit_in_all[0].key(), Some("all.inherit"));
    for wall_time in ["30 minutes", "2 hours", "045 seconds", "6 days"] {
        let text = format!("[orders]\nwall_time = \"{wall_time}\"\n");
        let files = [
            ("code/models/orders.sql", ""),
            ("code/models/mergus.toml", &text),
        ];
        assert!(read(&files).is_ok(), "{wall_time}");
    }
}

#[test]
fn mg_req_0367_origin_shape() {
    let models =
        nested("[all]\nchecks.expect = [\"x\"]\n[orders]\npublish = false\nchecks.expect = [\"x\", \"y\"]\n")
            .unwrap();
    let orders = model!(&models, "orders");
    assert_eq!(single!(orders, "publish").value, false);
    assert_eq!(single!(orders, "publish").origin, file(SALES, 4));
    assert_eq!(orders.publication, Publication::Intermediate);
    let origins: Vec<&Origin> = list!(orders, "checks")
        .iter()
        .map(|item| &item.origin)
        .collect();
    assert_eq!(origins, [&file(SALES, 5), &file(SALES, 5)]);
    let items = model!(&models, "items");
    assert_eq!(single!(items, "publish").origin, Origin::Convention);
    assert_eq!(list!(items, "checks")[0].origin, file(SALES, 2));
    assert!(list!(items, "tags").is_empty());
    assert_eq!(single!(items, "refresh").origin, Origin::Default);

    let moved = read(&[
        ("code/models/staging/orders.sql", ""),
        (
            "code/models/staging/mergus.toml",
            "[orders]\npublish = \"gold.sales.orders\"\n",
        ),
        ("code/models/staging/lines.sql", ""),
    ])
    .unwrap();
    let orders = model!(&moved, "orders");
    assert_eq!(
        orders.publication,
        Publication::Gold {
            schema: "sales".to_owned(),
            table: "orders".to_owned(),
        }
    );
    assert_eq!(
        single!(orders, "publish").origin,
        file("code/models/staging/mergus.toml", 2)
    );
    let lines = model!(&moved, "lines");
    assert_eq!(single!(lines, "publish").value, false);
    assert_eq!(single!(lines, "publish").origin, Origin::Convention);
}

/// A value of no form an option takes is one problem of that option, whatever its forms are.
#[test]
fn mg_req_0316_a_value_of_no_form_is_one_problem() {
    let found = problems!(&[
        ("code/models/a.sql", "SELECT 1 AS id"),
        ("code/models/mergus.toml", "[a]\nkey = 3\npublish = 4\n"),
    ]);
    let keys: Vec<_> = found.iter().map(ProjectError::key).collect();
    assert_eq!(keys, [Some("a.key"), Some("a.publish")]);
    assert!(found[0].to_string().contains("is not valid under any"));
}
