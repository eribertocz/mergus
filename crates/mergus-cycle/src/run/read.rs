//! Stage 1: reads the project and finds every error in one pass, grouped by file
//! (MG-REQ-0701, MG-REQ-0702): what the declarations break of Pauta, in themselves and against
//! their code, a table that depends on itself among them (MG-REQ-0375, MG-REQ-0703).

use mergus_contracts::{Text, Told, displayed, text};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mergus_plan::{lf_text, sql_code};
use mergus_ports::{Database, FileSystem, Python, SqlParser};
use mergus_project::{
    Configuration, Fault, Identifier, Identifiers, Layout, LayoutError, Model, ModelLanguage,
    ModelOptions, ProjectError, ProjectWarning, Query, ReadModel, ReadProject, Renames, Seeds,
    layer_warnings, prepare_checks, prepare_queries, read_configuration, read_layout,
    read_model_options, read_python_lib, read_python_model, read_query, read_renames, read_seeds,
    unread_gold,
};

use mergus_quality::model_tests;

use super::read_errors::{FileErrors, group};

/// The schemas of the models that need no warning: what is published, and the steps in between.
const USUAL: [&str; 2] = ["gold", "intermediate"];

/// The ports stage 1 reads through. Without `python`, `.py` models are not read; without
/// `database`, the SQL of the models is not prepared.
#[derive(Clone, Copy)]
pub struct ReadPorts<'a> {
    /// The project's files.
    pub files: &'a dyn FileSystem,
    /// DuckDB's parser, for `.sql` models.
    pub parser: &'a dyn SqlParser,
    /// The Python parser, for `.py` models and `lib/`.
    pub python: Option<&'a dyn Python>,
    /// The database that prepares the SQL of the models; it reads no table data.
    pub database: Option<&'a dyn Database>,
}

/// Why stage 1 failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    /// The project has errors: every one found, grouped by file (MG-REQ-0702).
    Invalid(Vec<FileErrors>),
    /// A port failed, or a bundled schema is broken.
    Unreadable(LayoutError),
}

impl Told for ReadError {
    fn text(&self) -> Text {
        match self {
            Self::Invalid(detail) => text!("cycle-invalid", value = detail.len()),
            Self::Unreadable(error) => error.text(),
        }
    }
}

displayed!(ReadError);

/// Collects the errors of each pass of stage 1.
struct Passes {
    errors: Vec<ProjectError>,
}

impl Passes {
    fn take<T>(&mut self, result: Result<T, LayoutError>) -> Result<Option<T>, ReadError> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(LayoutError::Invalid(errors)) => {
                self.errors.extend(errors);
                Ok(None)
            }
            Err(error) => Err(ReadError::Unreadable(error)),
        }
    }
}

/// Reads the project at `root`: its declarations and the code they name, its configuration,
/// identifiers, folder options, the checks of its models (MG-REQ-0808), the SQL and the Python
/// of its models, seeds and `lib/`. Every pass whose inputs are valid runs, so every error is
/// found at once. Reads no table data and runs no code of the project (MG-REQ-0701).
///
/// # Errors
///
/// Fails with [`ReadError::Invalid`] carrying every error, grouped by file in layout order
/// (MG-REQ-0702.1), and with [`ReadError::Unreadable`] when a port fails.
pub fn read_project(ports: &ReadPorts<'_>, root: &Path) -> Result<ReadProject, ReadError> {
    read_laid_out(ports, root, None)
}

/// Reads the project at `root` as [`read_project`] does, whose layout its caller has read when it
/// gives `layout`: the files of a large project are walked once.
///
/// # Errors
///
/// Fails as [`read_project`] does.
pub fn read_laid_out(
    ports: &ReadPorts<'_>,
    root: &Path,
    layout: Option<Layout>,
) -> Result<ReadProject, ReadError> {
    let mut passes = Passes { errors: Vec::new() };
    let Found {
        layout: Some(layout),
        configuration: Some(configuration),
        options: Some(options),
        tests: Some(tests),
        identifiers: Some(identifiers),
        mut queries,
        seeds: Some(seeds),
        warnings,
    } = find(ports, (root, layout), &mut passes)?
    else {
        return Err(invalid(passes.errors));
    };
    if !passes.errors.is_empty() {
        return Err(invalid(passes.errors));
    }
    let of_model = layout.models.iter().zip(options);
    let models = of_model.zip(identifiers).zip(tests);
    let models = models.map(|(((model, options), identifier), tests)| {
        let query = queries.remove(&model.name);
        read_model(model, (options, identifier, tests), query)
    });
    let models = models.collect();
    Ok(ReadProject {
        root: root.to_path_buf(),
        layout,
        configuration,
        models,
        seeds,
        python_read: ports.python.is_some(),
        warnings,
    })
}

/// `model`, its SQL `query` when it has some, and what the project says of it.
fn read_model(
    model: &Model,
    (options, identifier, tests): (ModelOptions, Identifier, Vec<String>),
    query: Option<Query>,
) -> ReadModel {
    let code = text_of(model);
    ReadModel {
        options,
        declaration: model.declaration.clone(),
        identifier,
        definition_code: match &query {
            Some(query) => sql_code(&query.tree),
            None => lf_text(&code),
        },
        code,
        query,
        tests,
        inputs: tables_of(model),
    }
}

/// The text of the code of `model`.
fn text_of(model: &Model) -> String {
    let mut codes = model.declaration.code.iter();
    let code = codes.find(|code| code.file.path == model.path);
    code.map(|code| code.file.text.clone()).unwrap_or_default()
}

/// The tables that `model` reads, each once, in order.
fn tables_of(model: &Model) -> Vec<String> {
    let inputs = model.declaration.inputs.iter();
    let tables: BTreeSet<String> = inputs.map(|input| input.table.clone()).collect();
    tables.into_iter().collect()
}

/// What the passes of stage 1 found; `None` for a pass that failed or could not run.
#[derive(Default)]
struct Found {
    layout: Option<Layout>,
    configuration: Option<Configuration>,
    options: Option<Vec<ModelOptions>>,
    tests: Option<Vec<Vec<String>>>,
    identifiers: Option<Vec<Identifier>>,
    queries: BTreeMap<String, Query>,
    seeds: Option<Seeds>,
    warnings: Vec<ProjectWarning>,
}

/// Runs every pass of stage 1 whose inputs are valid, collecting their errors in `passes`. The
/// layout is read when it is not given.
fn find(
    ports: &ReadPorts<'_>,
    (root, layout): (&Path, Option<Layout>),
    passes: &mut Passes,
) -> Result<Found, ReadError> {
    let files = ports.files;
    let mut found = Found {
        layout: match layout {
            Some(layout) => Some(layout),
            None => passes.take(read_layout(files, root))?,
        },
        configuration: passes.take(read_configuration(files, root))?,
        ..Found::default()
    };
    let renames = passes.take(read_renames(files, root))?;
    if let Some(layout) = &found.layout {
        found.options = passes.take(read_model_options(files, root, layout))?;
        found.queries = queries(ports, layout, passes)?;
        found.warnings.extend(unpublished(layout));
        found.warnings.extend(layer_warnings(&layout.declarations));
        found
            .warnings
            .extend(read_python(ports, root, layout, passes)?);
    }
    if let Some(options) = &found.options {
        let declarations = found.layout.iter().flat_map(|layout| &layout.models);
        let declarations = declarations.map(|model| &model.declaration);
        let tests = model_tests(declarations.zip(options)).map_err(LayoutError::Invalid);
        found.tests = passes.take(tests)?;
    }
    if let (Some(renames), Some(options)) = (&renames, &found.options) {
        found.identifiers = Some(identifiers(renames, options, passes));
    }
    if let Some(configuration) = &found.configuration {
        found.seeds = of_sources(files, root, (configuration, found.layout.as_ref()), passes)?;
    }
    Ok(found)
}

/// Checks what `configuration` says of the sources against the declarations of `layout`, and reads
/// the seeds.
fn of_sources(
    files: &dyn FileSystem,
    root: &Path,
    (configuration, layout): (&Configuration, Option<&Layout>),
    passes: &mut Passes,
) -> Result<Option<Seeds>, ReadError> {
    let text = |path: &str| {
        let bytes = files.read(&root.join(path)).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    };
    passes.errors.extend(configuration.repeated_tables(&text));
    if let Some(layout) = layout {
        let unloaded = configuration.unloaded(&layout.declarations);
        passes.errors.extend(unloaded);
        let unread = unread_gold(&layout.declarations, configuration);
        let unread = unread.into_iter().map(ProjectError::Pauta);
        passes.errors.extend(unread);
    }
    let seeds = passes.take(read_seeds(files, root, configuration))?;
    if let Some(seeds) = &seeds {
        passes.errors.extend(seeds.problems.iter().cloned());
    }
    Ok(seeds)
}

/// The SQL of each model of `layout`, by its name, with what is wrong in it and in that of its
/// checks: what this Mergus does not know, what the text reads, then what DuckDB says when it
/// prepares it. The faults go to `passes`.
fn queries(
    ports: &ReadPorts<'_>,
    layout: &Layout,
    passes: &mut Passes,
) -> Result<BTreeMap<String, Query>, ReadError> {
    let mut faults: Vec<Fault> = Vec::new();
    let (mut queries, mut checks) = (BTreeMap::new(), Vec::new());
    let declarations = &layout.declarations;
    for declaration in declarations {
        faults.extend(declaration.unknown());
        let read = read_query(declaration, declarations, ports.parser);
        match read.map_err(ReadError::Unreadable)? {
            Some(Ok(query)) => {
                queries.insert(declaration.name.clone(), query);
            }
            Some(Err(found)) => faults.extend(found),
            None => {}
        }
        for check in &declaration.checks {
            let Some(check) = declaration.of_check(check) else {
                continue;
            };
            let read = read_query(&check, declarations, ports.parser);
            match read.map_err(ReadError::Unreadable)? {
                Some(Ok(query)) => checks.push((check, query)),
                Some(Err(found)) => faults.extend(found),
                None => {}
            }
        }
    }
    if let Some(database) = ports.database {
        let models = declarations
            .iter()
            .filter_map(|declaration| Some((declaration, queries.get(&declaration.name)?)));
        let prepared = prepare_queries(database, models, declarations);
        let port = |error| ReadError::Unreadable(LayoutError::Port(error));
        faults.extend(prepared.map_err(port)?);
        let checks = checks.iter().map(|(check, query)| (check, query));
        faults.extend(prepare_checks(database, checks).map_err(port)?);
    }
    passes
        .errors
        .extend(faults.into_iter().map(ProjectError::Pauta));
    Ok(queries)
}

/// A warning for each model of `layout` that no report sees and is no step in between
/// (MG-REQ-0389.2).
fn unpublished(layout: &Layout) -> impl Iterator<Item = ProjectWarning> {
    let models = layout.models.iter().filter(|model| {
        let schema = model.name.split('.').next().unwrap_or_default();
        !USUAL.contains(&schema.to_lowercase().as_str())
    });
    models.map(|model| ProjectWarning::Unpublished {
        path: model.declaration.path.clone(),
        line: model.declaration.line_of(&["name"]),
        name: model.name.clone(),
    })
}

/// The identifier of each model of `options`, in order; the collisions go to `passes`
/// (MG-REQ-0371).
fn identifiers(
    renames: &Renames,
    options: &[ModelOptions],
    passes: &mut Passes,
) -> Vec<Identifier> {
    let mut identifiers = Identifiers::new(renames);
    let assigned = options
        .iter()
        .map(|options| identifiers.model(&options.name, &options.path))
        .collect();
    if let Err(errors) = identifiers.finish() {
        passes.errors.extend(errors);
    }
    assigned
}

/// Reads `lib/` and every `.py` model, when the Python port is given, and returns the warnings
/// of the valid ones, each once.
fn read_python(
    ports: &ReadPorts<'_>,
    root: &Path,
    layout: &Layout,
    passes: &mut Passes,
) -> Result<Vec<ProjectWarning>, ReadError> {
    let Some(python) = ports.python else {
        return Ok(Vec::new());
    };
    let Some(lib) = passes.take(read_python_lib(ports.files, root, python))? else {
        return Ok(Vec::new());
    };
    let mut warnings = Vec::new();
    let models = layout.models.iter();
    for model in models.filter(|model| model.language == ModelLanguage::Python) {
        let Some((function, inputs)) = model.python() else {
            continue;
        };
        let place = (model.path.as_str(), function);
        let read = read_python_model(place, text_of(model).as_bytes(), &inputs, &lib, python);
        let found = passes.take(read)?.into_iter();
        for warning in found.flat_map(|model| model.warnings) {
            if !warnings.contains(&warning) {
                warnings.push(warning);
            }
        }
    }
    Ok(warnings)
}

/// The [`ReadError::Invalid`] of `errors`, grouped.
pub(super) fn invalid(errors: Vec<ProjectError>) -> ReadError {
    ReadError::Invalid(group(errors))
}
