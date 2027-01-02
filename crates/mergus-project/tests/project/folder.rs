//! Tests of the folder `mergus.toml` files, which say when and how models run (MG-REQ-0391), and
//! of the options of a model with the origin of each.

use std::path::Path;

use mergus_project::{
    ConfigKind, Effective, LayoutError, ModelOptions, Origin, ProjectError, is_when_or_how,
    read_layout, read_model_options,
};
use mergus_sim::WrittenModel;
use serde_json::{Value, json};

use crate::declared::{ROOT, model, problems, project};

/// The options of the models of the project of `models` and `more`.
#[cfg(test)]
fn read(models: &[WrittenModel], more: &[(&str, &str)]) -> Result<Vec<ModelOptions>, LayoutError> {
    let (files, root) = (project(models, more), Path::new(ROOT));
    read_model_options(&files, root, &read_layout(&files, root)?)
}

/// The problems of the model `gold.orders` whose folder file is `text`.
#[cfg(test)]
fn wrong(text: &str) -> Vec<ProjectError> {
    problems(read(
        &[model("gold.orders")],
        &[("code/models/mergus.toml", text)],
    ))
}

/// The options of the model `name`.
#[cfg(test)]
fn of<'a>(models: &'a [ModelOptions], name: &str) -> &'a ModelOptions {
    let mut models = models.iter();
    models.find(|model| model.name == name).unwrap()
}

/// The value and the origin of `option`.
#[cfg(test)]
fn single<'a>(model: &'a ModelOptions, option: &str) -> (&'a Value, &'a Origin) {
    match &model.options[option] {
        Effective::Single(setting) => (&setting.value, &setting.origin),
        Effective::List(_) => panic!("{option} is a list"),
    }
}

/// The items of the list `option`, each with its origin.
#[cfg(test)]
fn list<'a>(model: &'a ModelOptions, option: &str) -> Vec<(&'a Value, &'a Origin)> {
    match &model.options[option] {
        Effective::List(items) => items.iter().map(|it| (&it.value, &it.origin)).collect(),
        Effective::Single(_) => panic!("{option} is no list"),
    }
}

#[cfg(test)]
fn file(path: &str, line: usize) -> Origin {
    Origin::File {
        path: path.to_owned(),
        line,
    }
}

const SALES: &str = "code/models/gold/sales/mergus.toml";

/// A project with three levels of `[all]` and two models in `code/models/gold/sales/`.
#[cfg(test)]
fn nested(sales: &str) -> Vec<ModelOptions> {
    let folder = "code/models/gold/sales";
    read(
        &[
            model("gold.Orders").at(folder),
            model("gold.items").at(folder),
        ],
        &[
            (
                "code/models/mergus.toml",
                "[all]\nwall_time = \"1 hour\"\nfresh = \"1 day\"\nrun_alone = true\n",
            ),
            (
                "code/models/gold/mergus.toml",
                "[all]\nwall_time = \"2 hours\"\nfresh = \"2 hours\"\n",
            ),
            (SALES, sales),
        ],
    )
    .unwrap()
}

#[test]
fn mg_req_0331_section_for_missing_model_rejected() {
    let found = wrong("[all]\nfresh = \"1 day\"\n\n[order]\nfresh = \"1 day\"\n");
    assert_eq!(
        found,
        [ProjectError::UnknownSection {
            path: "code/models/mergus.toml".to_owned(),
            line: 4,
            section: "order".to_owned(),
            suggestion: Some("orders".to_owned()),
        }]
    );
    assert_eq!(found[0].code(), "MG-0308");
    // A model of another folder has no section here.
    let other = problems(read(
        &[model("gold.orders").at("code/models/a")],
        &[("code/models/b/mergus.toml", "[orders]\nfresh = \"1 day\"\n")],
    ));
    assert_eq!(
        (other[0].code(), other[0].key()),
        ("MG-0308", Some("orders"))
    );
}

#[test]
fn mg_req_0332_option_precedence() {
    // A section is the table of a model whatever its capitals.
    let models = nested("[all]\nwall_time = \"3 hours\"\n\n[orders]\nwall_time = \"4 hours\"\n");
    let (orders, items) = (of(&models, "gold.Orders"), of(&models, "gold.items"));
    assert_eq!(single(orders, "wall_time").0, "4 hours");
    assert_eq!(single(items, "wall_time").0, "3 hours");
    assert_eq!(single(items, "fresh").0, "2 hours");
    assert_eq!(single(items, "run_alone").0, &json!(true));
    assert_eq!(single(items, "every").0, &Value::Null);
}

/// Of the levels that set `warnings`, the most specific one counts whole.
#[test]
fn mg_req_0332_warnings_are_those_of_one_level() {
    let models = nested(
        "[all.warnings]\nrow_count_change = 20\n[Orders.warnings.freshness]\nid = \"6 hours\"\n\
         day = \"1 day\"\n",
    );
    assert_eq!(
        list(of(&models, "gold.Orders"), "warnings"),
        [
            (&json!({"freshness": {"day": "1 day"}}), &file(SALES, 5)),
            (&json!({"freshness": {"id": "6 hours"}}), &file(SALES, 4)),
        ]
    );
    assert_eq!(
        list(of(&models, "gold.items"), "warnings"),
        [(&json!({"row_count_change": 20}), &file(SALES, 2))]
    );
}

#[test]
fn mg_req_0334_inherit_false_skips_parents() {
    let models = nested("[all]\nevery = \"1 day\"\n\n[Orders]\ninherit = false\n");
    let orders = of(&models, "gold.Orders");
    assert_eq!(single(orders, "wall_time").0, &Value::Null);
    assert_eq!(single(orders, "every").0, "1 day");
    assert_eq!(single(orders, "inherit").0, &json!(false));
    let items = of(&models, "gold.items");
    assert_eq!(single(items, "wall_time").0, "2 hours");
    assert_eq!(single(items, "inherit").0, &json!(true));
}

#[test]
fn mg_req_0335_origin_recorded_for_each_value() {
    let models = nested("[Orders]\norder_by = [\"id\"]\n");
    let orders = of(&models, "gold.Orders");
    let keys: Vec<&str> = orders.options.keys().map(String::as_str).collect();
    let options = [
        "checks",
        "description",
        "every",
        "fresh",
        "inherit",
        "key",
        "memory",
        "order_by",
        "owner",
        "partitioned_by",
        "pii",
        "run_alone",
        "tags",
        "wall_time",
    ];
    assert_eq!(keys, options);
    assert_eq!(single(orders, "order_by").1, &file(SALES, 2));
    let gold = file("code/models/gold/mergus.toml", 2);
    assert_eq!(single(orders, "wall_time").1, &gold);
    let first = file("code/models/mergus.toml", 4);
    assert_eq!(single(orders, "run_alone").1, &first);
    assert_eq!(single(orders, "memory").1, &Origin::Default);
}

/// What a declaration says of its table is an option at the line that says it.
#[test]
fn mg_req_0367_origin_shape() {
    let written = WrittenModel::sql(
        "gold.a",
        &[],
        &[
            "id: int32",
            "\"note[x\": {type: string, required: true}",
            "mail: {type: string, personal_data: true}",
            "city: {type: string, personal_data: false}",
        ],
        "SELECT 1 AS id",
    );
    let models = read(
        &[
            written
                .with("key: [ID]")
                .with("owner: ana")
                .with("tags: [daily]"),
            model("gold.one").with("key: []"),
        ],
        &[],
    );
    let models = models.unwrap();
    let path = "code/models/a.model.yaml";
    let a = of(&models, "gold.a");
    assert!(a.is_published());
    assert_eq!(single(a, "key"), (&json!(["id"]), &file(path, 9)));
    assert_eq!(single(a, "owner"), (&json!("ana"), &file(path, 10)));
    assert_eq!(single(a, "description"), (&Value::Null, &Origin::Default));
    assert_eq!(list(a, "tags"), [(&json!("daily"), &file(path, 11))]);
    assert_eq!(
        list(a, "checks"),
        [
            (&json!({"unique": ["id"]}), &file(path, 9)),
            (&json!({"not_null": "id"}), &file(path, 5)),
            (&json!({"not_null": "note\\[x"}), &file(path, 6)),
        ]
    );
    let decisions = json!({
        "mail": {"allow": true, "reason": "personal_data: true"},
        "city": {"none": true, "reason": "personal_data: false"},
    });
    assert_eq!(single(a, "pii"), (&decisions, &file(path, 4)));
    let one = of(&models, "gold.one");
    let tests: Vec<&Value> = list(one, "checks").into_iter().map(|it| it.0).collect();
    assert_eq!(tests, [&json!({"one_row": true})]);
}

#[test]
fn mg_req_0362_only_due_keys_are_known() {
    let schema: Value = serde_json::from_str(ConfigKind::Folder.schema()).unwrap();
    let keys = |of: &str| -> Vec<String> {
        let properties = schema.pointer(of).and_then(Value::as_object).unwrap();
        properties.keys().cloned().collect()
    };
    assert_eq!(keys("/properties"), ["all"]);
    let all = [
        "every",
        "fresh",
        "memory",
        "run_alone",
        "wall_time",
        "warnings",
    ];
    assert_eq!(keys("/$defs/all/properties"), all);
    let own = keys("/$defs/model/properties");
    assert_eq!(
        own,
        [
            "every",
            "fresh",
            "inherit",
            "memory",
            "order_by",
            "partitioned_by",
            "run_alone",
            "wall_time",
            "warnings",
        ]
    );
    // None of them is in a fingerprint (MG-REQ-0391.3), and what a declaration says is.
    assert!(own.iter().all(|option| is_when_or_how(option)));
    assert!(!is_when_or_how("key"));
}

#[test]
fn mg_req_0391_1_each_option_takes_only_its_values() {
    let valid = "[all]\nfresh = \"30 minutes\"\nevery = \"1 day 12 hours\"\nmemory = \"1.5 GB\"\n\
                 run_alone = true\nwall_time = \"90 seconds\"\n[all.warnings]\nrow_count_change = 0\n\
                 [orders]\npartitioned_by = [\"País\"]\norder_by = [\"id\", \"day\"]\ninherit = false\n";
    assert!(
        read(
            &[model("gold.orders")],
            &[("code/models/mergus.toml", valid)]
        )
        .is_ok()
    );
    for option in [
        "fresh = \"0 hours\"",
        "fresh = \"6h\"",
        "every = \"6 seconds\"",
        "every = 3",
        "wall_time = \"0 minutes\"",
        "wall_time = \"1000000000000000 hours\"",
        "memory = \"4\"",
        "memory = \"0 GB\"",
        "run_alone = \"yes\"",
        "order_by = []",
        "partitioned_by = \"country\"",
        "partitioned_by = [\"a\", \"a\"]",
        "warnings.row_count_change = -1",
    ] {
        let found = wrong(&format!("[orders]\n{option}\n"));
        assert_eq!(found.len(), 1, "{option}");
        assert_eq!(
            (found[0].code(), found[0].line()),
            ("MG-0305", Some(2)),
            "{option}"
        );
    }
    // What is of one model is not of a folder.
    for option in [
        "inherit = false",
        "order_by = [\"id\"]",
        "partitioned_by = [\"id\"]",
    ] {
        let found = wrong(&format!("[all]\n{option}\n"));
        assert_eq!(found[0].code(), "MG-0304", "{option}");
    }
}

/// MG-REQ-0391.2: an option of a former version says the field of the declaration that has it.
#[test]
fn mg_req_0391_2_a_former_option_names_its_field() {
    for (option, field) in [
        ("refresh = \"incremental\"", "`parts` / `history`"),
        ("partition_by = \"date_trunc('day', d)\"", "`parts`"),
        ("by = \"d\"", "`history`"),
        ("key = \"id\"", "`key`"),
        ("checks = { not_null = [\"id\"] }", "`checks`"),
        ("materialize = false", "`stored`"),
        ("nondeterministic = [\"x\"]", "`repeatable`"),
        ("pii = {}", "`personal_data`"),
        ("publish = false", "`name`"),
        ("output = \"locked\"", "`columns`"),
        ("owner = \"ana\"", "`owner`"),
        ("lookback = 3", "remove it"),
        ("deletes = \"close\"", "remove it"),
    ] {
        let found = wrong(&format!("[orders]\n{option}\n"));
        assert_eq!(found.len(), 1, "{option}: {found:?}");
        assert_eq!(
            (found[0].code(), found[0].line()),
            ("MG-0304", Some(2)),
            "{option}"
        );
        let message = found[0].to_string();
        assert!(message.contains(field), "{message}");
        assert!(!message.contains("did you mean"), "{message}");
    }
}

/// A value of no form an option takes is one problem of that option.
#[test]
fn mg_req_0316_a_value_of_no_form_is_one_problem() {
    let found = wrong("[orders]\norder_by = 3\nwarnings = 4\n");
    let keys: Vec<_> = found.iter().map(ProjectError::key).collect();
    assert_eq!(keys, [Some("orders.order_by"), Some("orders.warnings")]);
}
