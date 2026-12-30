//! MG-REQ-0694: a `.sql` model names the project's parameters, bound with their types, and a
//! macro of the project where it names a table or a function (MG-REQ-0643).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mergus_ports::{Database, DatabaseLocation, FileSystem, MacroRun, SqlValue, sql};
use mergus_project::{
    Configuration, Effective, KnownTables, Layout, LayoutError, Macro, Macros, ModelOptions,
    Origin, ParameterError, ProjectError, Publication, RunParameters, Setting, SqlStep,
    read_model_reads, read_sql_step, sql_schema,
};
use mergus_sim::{DatabaseFaults, SimDatabase, SimFileSystem};

use super::{PATH, model, parser, project, sql};
use crate::parameters::typed;

/// The macros of the fixture `table_macro`, in one file.
const MACROS: &str = "CREATE MACRO safe_div(a, b) AS a / b;\n\
                      CREATE MACRO orders_over(t) AS TABLE SELECT 1 AS order_id;\n";

/// The project of these tests, with the parameters of `TYPED`.
fn configured() -> (Layout, Configuration) {
    let (layout, configuration) = project();
    let parameters = typed();
    (
        layout,
        Configuration {
            parameters,
            ..configuration
        },
    )
}

/// What a model may name in [`configured`].
fn known() -> KnownTables {
    let (layout, configuration) = configured();
    KnownTables::new(&layout, &configuration)
}

/// The macros of [`MACROS`].
fn macros() -> Macros {
    let found = |name: &str, table: bool| {
        let one = Macro {
            name: name.to_owned(),
            path: "code/macros/orders.sql".to_owned(),
            table,
            text: MACROS.to_owned(),
            definition: String::new(),
            overloads: Vec::new(),
            hash: String::new(),
            calls: BTreeSet::new(),
        };
        (name.to_owned(), one)
    };
    let macros = BTreeMap::from([found("safe_div", false), found("orders_over", true)]);
    Macros { macros }
}

/// The fixture `name` read as a step at [`PATH`].
fn step(name: &str, known: &KnownTables) -> Result<SqlStep, LayoutError> {
    read_sql_step(PATH, sql(name).as_bytes(), known, &parser())
}

/// The only problem of the fixture `name`.
#[cfg(test)]
fn problem(name: &str, known: &KnownTables) -> ProjectError {
    let Err(LayoutError::Invalid(mut problems)) = step(name, known) else {
        panic!("`{name}` has no problem");
    };
    assert!(!problems.is_empty());
    problems.remove(0)
}

#[test]
// size: one statement: its names, its casts and its values
fn mg_req_0694_sql_parameters_named_and_bound() {
    let step = step("project_parameters", &known()).unwrap();
    let names = [
        "run_time",
        "since",
        "label",
        "threshold",
        "countries",
        "cutoff",
        "only_paid",
        "days",
        "rate",
        "marks",
    ];
    assert_eq!(step.parameters, names);
    // The statement still names each one; the instants are read as `TIMESTAMPTZ`, and no value
    // is in it.
    for name in names {
        assert!(
            step.sql.as_str().contains(&format!("${name}")),
            "{name}: {}",
            step.sql
        );
    }
    assert!(
        step.sql.as_str().contains("CAST($cutoff AS TIMESTAMPTZ)"),
        "{}",
        step.sql
    );
    assert!(
        step.sql.as_str().contains("CAST($marks AS TIMESTAMPTZ[])"),
        "{}",
        step.sql
    );
    assert!(
        !step.sql.as_str().contains("1000") && !step.sql.as_str().contains("PE"),
        "{}",
        step.sql
    );

    let run = RunParameters {
        run_time: 1_764_244_800_000_000,
        ..RunParameters::default()
    };
    let parameters = typed();
    let of = |name: &&str| parameters.get(name).map(|found| found.sql.clone());
    let mut expected = vec![SqlValue::Timestamp(1_764_244_800_000_000)];
    expected.extend(names[1..].iter().filter_map(of));
    assert_eq!(expected.len(), names.len());
    assert_eq!(step.bind(&run), expected);
}

#[test]
fn mg_req_0694_describe_has_each_type() {
    let step = step("project_parameters", &known()).unwrap();
    let database = SimDatabase::new(0, DatabaseFaults::default());
    let bound = step.bind(&RunParameters::default());
    database.record_describe(step.sql.clone(), bound.clone(), Vec::new());
    assert_eq!(
        sql_schema(&database, &step, &BTreeMap::new()),
        Ok(Vec::new())
    );
    assert_eq!(database.described(), [(step.sql.to_string(), bound)]);
}

#[test]
fn mg_req_0694_unknown_parameter_lists_the_usable_ones() {
    let unknown = problem("unknown_parameter", &known());
    assert_eq!(unknown.code(), "MG-0654");
    assert_eq!((unknown.line(), unknown.column()), (Some(3), Some(16)));
    let message = unknown.to_string();
    for part in ["`_step1`", "`$min_amount`", "`$run_time`", "`$threshold`"] {
        assert!(message.contains(part), "{part}: {message}");
    }
}

#[test]
fn mg_req_0694_period_only_in_incremental_models_with_partition_by() {
    let options = |refresh: &str, partitioned: bool| {
        let setting = |value: &str| {
            Effective::Single(Setting {
                value: value.into(),
                origin: Origin::Default,
            })
        };
        let mut options = BTreeMap::from([("refresh".to_owned(), setting(refresh))]);
        if partitioned {
            options.insert("partition_by".to_owned(), setting("updated_at"));
        }
        ModelOptions {
            name: "fact_sales".to_owned(),
            path: PATH.to_owned(),
            publication: Publication::Intermediate,
            options,
        }
    };
    let incremental = known().with_options(&[options("incremental", true)]);
    assert!(step("parameters", &incremental).is_ok());
    for (refresh, partitioned) in [("incremental", false), ("full", true)] {
        let known = known().with_options(&[options(refresh, partitioned)]);
        assert_eq!(problem("parameters", &known).code(), "MG-0654");
    }
    let known = known().with_options(&[options("full", false)]);
    let refused = problem("parameters", &known);
    let ProjectError::Parameter(refused) = refused else {
        panic!("{refused:?}");
    };
    let ParameterError::Unknown {
        of_period, usable, ..
    } = &*refused
    else {
        panic!("{refused:?}");
    };
    assert!(of_period);
    assert!(usable.contains(&"$run_date".to_owned()));
    assert!(!usable.iter().any(|name| name.starts_with("$period")));
}

#[test]
fn mg_req_0643_sql_model_calls_table_and_scalar_macros() {
    let without = problem("table_macro", &known());
    assert_eq!(without.code(), "MG-0314");
    // While the macros have errors, theirs are the only ones.
    assert!(step("table_macro", &known().with_unread_macros()).is_ok());
    let step = step("table_macro", &known().with_macros(&macros())).unwrap();
    assert_eq!(step.parameters, ["threshold"]);
    // The session that describes the step has the macros, whose files are run once each.
    let database = SimDatabase::new(0, DatabaseFaults::default());
    database.record_macro_run(MACROS, MacroRun::default());
    database.record_execute(MACROS, Vec::new(), 0);
    database.record_describe(
        step.sql.clone(),
        step.bind(&RunParameters::default()),
        Vec::new(),
    );
    assert_eq!(
        sql_schema(&database, &step, &BTreeMap::new()),
        Ok(Vec::new())
    );
    assert_eq!(database.executed(), [(MACROS.to_owned(), Vec::new())]);
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    assert!(
        connection
            .execute(&sql!("DROP MACRO safe_div"), &[])
            .is_err()
    );
}

#[test]
fn mg_req_0696_a_model_names_its_parameters_and_calls() {
    let fs = SimFileSystem::new();
    let root = Path::new("/project");
    fs.create_dir_all(&root.join("code/models/staging"))
        .unwrap();
    let mut layout = Layout { models: Vec::new() };
    for fixture in ["model", "project_parameters", "table_macro"] {
        let path = format!("code/models/staging/{fixture}.sql");
        fs.write(&root.join(&path), sql(fixture).as_bytes())
            .unwrap();
        layout.models.push(model(fixture, &path));
    }
    layout
        .models
        .push(model("stg_orders", "code/models/staging/stg_orders.sql"));
    fs.write(
        &root.join("code/models/staging/stg_orders.sql"),
        sql("source_table").as_bytes(),
    )
    .unwrap();
    let (_, configuration) = configured();
    let known = KnownTables::new(&layout, &configuration).with_macros(&macros());
    let reads = read_model_reads(&fs, root, &layout, &known, &parser(), &[]).unwrap();
    assert!(reads["model"].parameters.is_empty());
    assert_eq!(reads["table_macro"].parameters, ["threshold"]);
    assert_eq!(reads["table_macro"].tables, ["raw.erp__orders"]);
    let calls = BTreeSet::from(["safe_div".to_owned(), "orders_over".to_owned()]);
    assert!(
        calls.is_subset(&reads["table_macro"].calls),
        "{:?}",
        reads["table_macro"].calls
    );
    // Each once, sorted.
    assert_eq!(
        reads["project_parameters"].parameters,
        [
            "countries",
            "cutoff",
            "days",
            "label",
            "marks",
            "only_paid",
            "rate",
            "run_time",
            "since",
            "threshold"
        ]
    );
}
