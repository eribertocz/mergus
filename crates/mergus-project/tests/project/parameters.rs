//! The parameters of a project: declared with a type, per environment, and never a name that
//! something else has (MG-REQ-0693), and the value `--param` gives (MG-REQ-0697.1).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mergus_ports::{FileSystem, SqlValue};
use mergus_project::{
    Configuration, InputSource, Layout, LayoutError, Macro, Macros, Model, ModelLanguage,
    ParameterValueError, Parameters, ProjectError, Publication, PythonModel, PythonStep, StepInput,
    parameter_name_problems, read_configuration,
};
use mergus_sim::SimFileSystem;
use serde_json::json;

const ROOT: &str = "/project";

/// Reads the configuration of a project with the source `erp`, whose `code/project.toml` is `name`
/// and then `toml`.
fn read(toml: &str) -> Result<Configuration, LayoutError> {
    let fs = SimFileSystem::new();
    let root = Path::new(ROOT);
    fs.create_dir_all(&root.join("code/sources"))?;
    let text = format!("name = \"shop\"\n{toml}");
    fs.write(&root.join("code/project.toml"), text.as_bytes())?;
    let erp = "kind = \"database\"\nengine = \"postgres\"\nconnection = { secret = \"erp\" }\n\
               [tables.orders]\nkey = \"id\"\n";
    fs.write(&root.join("code/sources/erp.toml"), erp.as_bytes())?;
    read_configuration(&fs, root)
}

/// One parameter of each type.
pub(crate) const TYPED: &str = "[parameters]\n\
    label = \"PE\"\n\
    threshold = 1_000\n\
    rate = 0.5\n\
    only_paid = true\n\
    since = 2026-04-01\n\
    local = 2026-04-01T08:30:15.25\n\
    cutoff = 2026-04-01T05:00:00-05:00\n\
    countries = [\"PE\", \"BO\"]\n\
    days = [2026-04-01, 2026-05-01]\n\
    marks = [2026-04-01T00:00:00Z]\n";

/// The parameters of [`TYPED`].
#[cfg(test)]
pub(crate) fn typed() -> Parameters {
    read(TYPED).unwrap().parameters
}

/// The code, line and key of each problem of a project whose `code/project.toml` has `toml`.
#[cfg(test)]
fn problems(toml: &str) -> Vec<(&'static str, Option<usize>, String)> {
    let Err(LayoutError::Invalid(problems)) = read(toml) else {
        panic!("the project has no problem:\n{toml}");
    };
    let of = |problem: &ProjectError| {
        let key = problem.key().unwrap_or_default().to_owned();
        (problem.code(), problem.line(), key)
    };
    problems.iter().map(of).collect()
}

/// The message of the only problem of a project whose `code/project.toml` has `toml`.
#[cfg(test)]
fn message(toml: &str) -> String {
    let Err(LayoutError::Invalid(problems)) = read(toml) else {
        panic!("the project has no problem:\n{toml}");
    };
    assert_eq!(problems.len(), 1, "{problems:?}");
    problems[0].to_string()
}

/// Days from 1970-01-01 to 2026-04-01 and to 2026-05-01.
const APRIL: i32 = 20_544;
const MAY: i32 = 20_574;
/// Midnight of 2026-04-01 UTC, in microseconds.
const MIDNIGHT: i64 = 20_544 * 86_400_000_000;

#[test]
// size: one table: each type of parameter with its three forms
fn mg_req_0693_project_parameters_typed() {
    let parameters = typed();
    let text = |text: &str| SqlValue::Text(text.to_owned());
    let hour = 3_600_000_000;
    let local = MIDNIGHT + 8 * hour + hour / 2 + 15_250_000;
    let expected = [
        ("label", "VARCHAR", "str", text("PE"), json!("PE")),
        (
            "threshold",
            "BIGINT",
            "int",
            SqlValue::Integer(1_000),
            json!(1000),
        ),
        ("rate", "DOUBLE", "float", SqlValue::Double(0.5), json!(0.5)),
        (
            "only_paid",
            "BOOLEAN",
            "bool",
            SqlValue::Boolean(true),
            json!(true),
        ),
        (
            "since",
            "DATE",
            "datetime.date",
            SqlValue::Date(APRIL),
            json!("2026-04-01"),
        ),
        (
            "local",
            "TIMESTAMP",
            "datetime.datetime",
            SqlValue::Timestamp(local),
            json!("2026-04-01T08:30:15.25"),
        ),
        (
            "cutoff",
            "TIMESTAMPTZ",
            "datetime.datetime",
            SqlValue::TimestampTz(MIDNIGHT + 10 * hour),
            json!("2026-04-01T05:00:00-05:00"),
        ),
        (
            "countries",
            "VARCHAR[]",
            "list[str]",
            SqlValue::List(vec![text("PE"), text("BO")]),
            json!(["PE", "BO"]),
        ),
        (
            "days",
            "DATE[]",
            "list[datetime.date]",
            SqlValue::List(vec![SqlValue::Date(APRIL), SqlValue::Date(MAY)]),
            json!(["2026-04-01", "2026-05-01"]),
        ),
        (
            "marks",
            "TIMESTAMPTZ[]",
            "list[datetime.datetime]",
            SqlValue::List(vec![SqlValue::TimestampTz(MIDNIGHT)]),
            json!(["2026-04-01T00:00:00Z"]),
        ),
    ];
    assert_eq!(parameters.iter().count(), expected.len());
    for (name, sql_type, python, sql, value) in expected {
        let found = parameters.get(name).unwrap();
        assert_eq!(found.data_type.to_string(), sql_type, "{name}");
        assert_eq!(found.data_type.python(), python, "{name}");
        assert_eq!(found.sql, sql, "{name}");
        assert_eq!(found.json, value, "{name}");
        assert_eq!(found.origin.to_string(), "code/project.toml");
    }
}

#[test]
fn mg_req_0693_environment_gives_its_values() {
    let toml = "[parameters]\ncountry = \"PE\"\nthreshold = 1000\n\
                [environments.dev.parameters]\ncountry = \"BO\"\n\
                [environments.qa]\n";
    let configuration = read(toml).unwrap();
    let value = |environment: &str, name: &str| {
        let selected = configuration.for_environment(environment).unwrap();
        let found = selected.parameters.get(name).unwrap().clone();
        (found.json, found.origin.to_string())
    };
    let own = (json!("BO"), "environment dev".to_owned());
    assert_eq!(value("dev", "country"), own);
    // An environment that gives no value has the one of `[parameters]`.
    for (environment, name, json) in [
        ("dev", "threshold", json!(1000)),
        ("qa", "country", json!("PE")),
        ("prod", "country", json!("PE")),
    ] {
        let expected = (json, "code/project.toml".to_owned());
        assert_eq!(value(environment, name), expected, "{environment}");
    }

    let wrong = "[parameters]\ncountry = \"PE\"\nthreshold = 1000\n\
                 [environments.dev.parameters]\ncountri = \"BO\"\nthreshold = 1.5\n";
    let key = |name: &str| format!("environments.dev.parameters.{name}");
    assert_eq!(
        problems(wrong),
        [
            ("MG-0651", Some(6), key("countri")),
            ("MG-0652", Some(7), key("threshold")),
        ]
    );
    // A declaration with an error is the only problem, not also the values given to it.
    let invalid = "[parameters]\ncountry = []\n[environments.dev.parameters]\ncountry = \"BO\"\n";
    let expected = ("MG-0650", Some(3), "parameters.country".to_owned());
    assert_eq!(problems(invalid), [expected]);
    let undeclared = "[parameters]\ncountry = \"PE\"\n\
                      [environments.dev.parameters]\ncountri = \"BO\"\n";
    let undeclared = message(undeclared);
    for part in ["`VARCHAR`", "`dev`", "`countri`", "did you mean `country`?"] {
        assert!(undeclared.contains(part), "{part}: {undeclared}");
    }
    let other = "[parameters]\nthreshold = 1000\n\
                 [environments.dev.parameters]\nthreshold = 1.5\n";
    let other = message(other);
    assert!(
        other.contains("`DOUBLE`") && other.contains("`BIGINT`"),
        "{other}"
    );
}

#[test]
fn mg_req_0693_invalid_parameter_names_its_line_and_key() {
    for (written, part) in [
        ("Country = \"PE\"", "`country`"),
        ("run_date = 2026-04-01", "run parameter"),
        ("period_end = 2026-04-01", "run parameter"),
        ("at = 08:30:00", "local time"),
        ("none = []", "empty array"),
        ("mixed = [1, \"a\"]", "`BIGINT` and a `VARCHAR`"),
        ("deep = [[1]]", "array inside an array"),
        ("table = { a = 1 }", "is a table"),
        // MG-REQ-0693.5: a secret is no parameter.
        ("reference = { secret = \"erp\" }", "never a secret"),
    ] {
        let toml = format!("[parameters]\nok = 1\n{written}\n");
        let key = written.split(' ').next().unwrap_or_default();
        let expected = ("MG-0650", Some(4), format!("parameters.{key}"));
        assert_eq!(problems(&toml), [expected], "{written}");
        let found = message(&toml);
        assert!(found.contains(part), "{written}: {found}");
    }
    // MG-REQ-1546.1: the text of a former reference refers to nothing: it is a text.
    let former = read("[parameters]\nreference = \"secret:erp\"\n").unwrap();
    let reference = former.parameters.get("reference").unwrap();
    assert_eq!(reference.json, json!("secret:erp"));
    let not_a_table = problems("parameters = 1\n");
    assert_eq!(not_a_table, [("MG-0650", Some(2), "parameters".to_owned())]);
}

#[test]
fn mg_req_0697_param_value_is_a_toml_literal_of_the_type() {
    let given = typed().with_value("label", "\"BO\"").unwrap();
    let label = given.get("label").unwrap();
    assert_eq!(label.json, json!("BO"));
    assert_eq!(label.origin.to_string(), "--param");
    let given = given.with_value("days", "[2026-06-01]").unwrap();
    assert_eq!(given.get("days").unwrap().json, json!(["2026-06-01"]));

    let refused = |name: &str, text: &str| typed().with_value(name, text).unwrap_err();
    let unknown = refused("treshold", "1");
    assert!(
        matches!(&unknown, ParameterValueError::Unknown { suggestion: Some(name), .. }
        if name == "threshold")
    );
    assert_eq!(
        refused("threshold", "1.5"),
        ParameterValueError::OtherType {
            name: "threshold".to_owned(),
            declared: "BIGINT".to_owned(),
            given: "DOUBLE".to_owned(),
        }
    );
    // A bare word is no TOML value; the message says how a string is written, not the value.
    let bare = refused("label", "BO");
    assert!(
        matches!(bare, ParameterValueError::Invalid { .. }),
        "{bare}"
    );
    assert!(bare.to_string().contains("quotes"), "{bare}");
    assert!(!bare.to_string().contains("BO"), "{bare}");
    // MG-REQ-0320: nor a secret written as it is, alone or in a list; its value is not shown.
    let secret = ["postgres://reader", ":", "hidden", "@db/sales"].concat();
    for (name, text) in [
        ("label", format!("\"{secret}\"")),
        ("countries", format!("[\"PE\", \"{secret}\"]")),
    ] {
        let secret = refused(name, &text).to_string();
        assert!(secret.contains("never a secret"), "{name}: {secret}");
        assert!(!secret.contains("hidden"), "{name}: {secret}");
    }
    // A run gives its own parameters.
    let run = refused("run_date", "2026-04-01");
    assert_eq!(run.code(), "MG-0656");
}

/// A model of the project, `code/models/<name>.py`.
fn model(name: &str) -> Model {
    Model {
        name: name.to_owned(),
        path: format!("code/models/{name}.py"),
        language: ModelLanguage::Python,
        publication: Publication::Intermediate,
    }
}

#[test]
// size: one project: every kind of object named like a parameter
fn mg_req_0693_nothing_is_named_like_a_parameter() {
    let toml = "[parameters]\nmargin = 1\nhelper = 1\nerp__orders = 1\nseed__countries = 1\n\
                net = 1\n[seeds.countries]\ncolumns = { id = \"BIGINT\" }\n";
    let configuration = read(toml).unwrap();
    let names = ["margin", "run_time", "sales"];
    let layout = Layout {
        models: names.iter().map(|name| model(name)).collect(),
    };
    let step = |name: &str, line: usize| PythonStep {
        name: name.to_owned(),
        line,
        inputs: vec![StepInput {
            parameter: "net".to_owned(),
            line,
            source: InputSource::Parameter("net".to_owned()),
        }],
    };
    let python = [PythonModel {
        name: "sales".to_owned(),
        path: "code/models/sales.py".to_owned(),
        warnings: Vec::new(),
        steps: vec![step("helper", 7), step("sales", 11)],
        lib_inputs: BTreeMap::new(),
    }];
    let net = Macro {
        name: "net".to_owned(),
        path: "code/macros/net.sql".to_owned(),
        text: String::new(),
        table: false,
        definition: String::new(),
        overloads: Vec::new(),
        hash: String::new(),
        calls: BTreeSet::new(),
    };
    let macros = Macros {
        macros: BTreeMap::from([("net".to_owned(), net)]),
    };
    let found = parameter_name_problems(&layout, &configuration, &python, &macros);
    let of = |problem: &ProjectError| (problem.code(), problem.path().to_owned(), problem.line());
    let expected = [
        ("code/models/margin.py", None),
        ("code/models/run_time.py", None),
        ("code/sources/erp.toml", None),
        ("code/seeds/countries.csv", None),
        ("code/models/sales.py", Some(7)),
        ("code/macros/net.sql", None),
    ];
    let expected = expected.map(|(path, line)| ("MG-0653", path.to_owned(), line));
    assert_eq!(found.iter().map(of).collect::<Vec<_>>(), expected);
    let message = found[1].to_string();
    assert!(message.contains("run parameter `run_time`"), "{message}");
    let message = found[4].to_string();
    assert!(message.contains("step `helper`"), "{message}");
}

#[test]
fn mg_req_0603_each_run_parameter_says_what_its_value_is() {
    let said = mergus_project::RUN_PARAMETERS
        .map(|parameter| format!("{}: {}", parameter.name, parameter.description()));
    assert_eq!(
        said,
        [
            "run_date: The date of the run's start time in UTC",
            "run_time: The run's start time in UTC",
            "period_start: Start of the period recomputed, incremental models only",
            "period_end: End of that period, excluded",
        ]
    );
}
