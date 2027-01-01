//! The rules of the files of a project, `T001` to `T005`, one after the other: each file gives
//! the first it breaks and is not part of the project (`vendor/pauta/spec/errors.md`).

use std::path::{Component, Path, PathBuf};

use mergus_contracts::{Text, text};
use mergus_ports::{FileSystem, PortError};

use super::declaration::{Code, CodeFile, Declaration};
use super::fault::{Fault, Rule};
use super::yaml::{Node, read};
use super::{comparable, nfc, schema};
use crate::LayoutError;

/// How the name of a declaration ends.
pub(crate) const SUFFIX: &str = ".model.yaml";

/// The declarations of a project and what is wrong in its files.
#[derive(Default)]
pub(super) struct Files {
    /// Those with nothing wrong, in the order of their paths.
    pub(super) declarations: Vec<Declaration>,
    /// What is wrong, in the order of the paths.
    pub(super) faults: Vec<Fault>,
}

/// Reads every declaration under each of `folders` of `root`, the folder of a project, whose code
/// has to be in `inside`, a folder of it. A folder that is not there has none.
pub(super) fn read_files(
    files: &dyn FileSystem,
    (root, inside): (&Path, &str),
    folders: &[&str],
) -> Result<Files, LayoutError> {
    let mut paths = Vec::new();
    for folder in folders {
        let folder = root.join(folder);
        if files.exists(&folder)? {
            declarations(files, &folder, &mut paths)?;
        }
    }
    paths.sort();
    let inside = crate::plain(&root.join(inside));
    let reader = Reader {
        files,
        root,
        real: files.canonicalize(&inside).ok(),
        inside,
    };
    let mut found = Files::default();
    let mut names: Vec<(String, String)> = Vec::new();
    for path in paths {
        let shown = super::relative(root, &path);
        match reader.declaration(&path, &shown, &mut names)? {
            Ok(declaration) => found.declarations.push(declaration),
            Err(mut faults) => found.faults.append(&mut faults),
        }
    }
    Ok(found)
}

/// Adds to `paths` each declaration in `folder` and in the folders inside it.
fn declarations(
    files: &dyn FileSystem,
    folder: &Path,
    paths: &mut Vec<PathBuf>,
) -> Result<(), PortError> {
    for entry in files.list_dir(folder)? {
        if files.list_dir(&entry).is_ok() {
            declarations(files, &entry, paths)?;
        } else if name_of(&entry).ends_with(SUFFIX) {
            paths.push(entry);
        }
    }
    Ok(())
}

/// The name of the file at `path`.
fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The code of a declaration, that of each of its checks that has some, in order, and the paths of
/// every file it names.
type Named = (Vec<Code>, Vec<Vec<Code>>, Vec<String>);

/// Adds the name of `declaration`, of the file `path` shown as `shown`, to `names`; or says which
/// rule it breaks: another name than that of its file, or one that another file has.
fn named(
    path: &Path,
    shown: &str,
    declaration: &Declaration,
    names: &mut Vec<(String, String)>,
) -> Result<(), (Rule, Text)> {
    let expected = format!("{}{SUFFIX}", declaration.table());
    let name = &declaration.name;
    if nfc(&name_of(path)) != nfc(&expected) {
        return Err((Rule::T003, text!("project-pauta-file-name", name, expected)));
    }
    let compared = comparable(name);
    if let Some((_, first)) = names.iter().find(|(other, _)| *other == compared) {
        return Err((Rule::T004, text!("project-pauta-name-taken", name, first)));
    }
    names.push((compared, shown.to_owned()));
    Ok(())
}

/// The declaration that `text` is at `path`, without its code; `None` when it is not one.
#[must_use]
pub fn read_declaration(path: &str, text: &str) -> Option<Declaration> {
    Declaration::of(path, read(text.as_bytes()).ok()?)
}

/// Reads one declaration at a time.
struct Reader<'a> {
    files: &'a dyn FileSystem,
    root: &'a Path,
    /// The folder that the code of a declaration has to be in.
    inside: PathBuf,
    /// That folder once its symbolic links are followed; `None` when they lead nowhere.
    real: Option<PathBuf>,
}

impl Reader<'_> {
    /// The declaration at `path`, shown as `shown`. `names` are the tables of the files before
    /// it that passed `T003`, with their paths.
    fn declaration(
        &self,
        path: &Path,
        shown: &str,
        names: &mut Vec<(String, String)>,
    ) -> Result<Result<Declaration, Vec<Fault>>, LayoutError> {
        let one = |rule, line: usize, detail| {
            vec![Fault {
                rule,
                path: shown.to_owned(),
                line: Some(line),
                column: None,
                detail,
            }]
        };
        let document = match read(&self.files.read(path)?) {
            Ok(document) => document,
            Err(unread) => return Ok(Err(one(Rule::T001, unread.line, unread.why))),
        };
        let wrong = schema::problems(&document)?;
        if !wrong.is_empty() {
            let faults = wrong.into_iter();
            let faults = faults.flat_map(|(line, detail)| one(Rule::T002, line, detail));
            return Ok(Err(faults.collect()));
        }
        let line = |keys: &[&str]| line_in(&document, keys);
        let (name_line, columns_line) = (line(&["name"]), line(&["columns"]));
        let Some(mut declaration) = Declaration::of(shown, document) else {
            let detail = text!("project-pauta-decimal");
            return Ok(Err(one(Rule::T002, columns_line, detail)));
        };
        if let Err((rule, detail)) = named(path, shown, &declaration, names) {
            return Ok(Err(one(rule, name_line, detail)));
        }
        match self.code(path, &declaration)? {
            Ok((code, of_checks, files)) => {
                declaration.code = code;
                let mut checks = declaration.checks.iter_mut();
                let queries = checks.by_ref().filter(|check| check.kind == "query");
                queries
                    .zip(of_checks)
                    .for_each(|(check, code)| check.code = code);
                declaration.files = files;
                Ok(Ok(declaration))
            }
            Err((line, detail)) => Ok(Err(one(Rule::T005, line, detail))),
        }
    }

    /// The code of `declaration`, at `path`, that of its checks, and the paths of all it names.
    fn code(
        &self,
        path: &Path,
        declaration: &Declaration,
    ) -> Result<Result<Named, (usize, Text)>, LayoutError> {
        let folder = path.parent().unwrap_or(self.root);
        let checks = declaration.document.get("checks").map(Node::items);
        let checks = checks.unwrap_or_default().iter();
        // An external table has neither code nor checks: the schema says so.
        let own = declaration.document.get("code");
        let nodes = own
            .into_iter()
            .chain(checks.filter_map(|it| it.get("code")));
        let mut all = Vec::new();
        let mut paths = Vec::new();
        for node in nodes {
            let mut found = Vec::new();
            for entry in node.entries() {
                let file = entry.value.get("file").unwrap_or(&entry.value);
                let includes = entry.value.get("includes").map(Node::items);
                let mut read = Vec::new();
                for written in std::iter::once(file).chain(includes.unwrap_or_default()) {
                    let name = written.text().unwrap_or_default();
                    match self.file(folder, name)? {
                        Ok(file) => {
                            paths.push(file.path.clone());
                            read.push(file);
                        }
                        Err(detail) => return Ok(Err((written.line, detail))),
                    }
                }
                let mut read = read.into_iter();
                if let Some(file) = read.next() {
                    let function = entry.value.get("function").and_then(Node::text);
                    found.push(Code {
                        engine: entry.key.clone(),
                        function: function.unwrap_or("model").to_owned(),
                        file,
                        includes: read.collect(),
                    });
                }
            }
            all.push(found);
        }
        let of_checks = all.split_off(usize::from(own.is_some()).min(all.len()));
        Ok(Ok((all.pop().unwrap_or_default(), of_checks, paths)))
    }

    /// The code file that a declaration of `folder` writes as `written`.
    fn file(&self, folder: &Path, written: &str) -> Result<Result<CodeFile, Text>, PortError> {
        let missing = || Ok(Err(text!("project-pauta-no-file", file = written)));
        let relative = Path::new(written);
        let escapes = relative
            .components()
            .any(|part| matches!(part, Component::Prefix(_) | Component::RootDir));
        if escapes || written.contains(['\\', '\0']) {
            return missing();
        }
        let path = crate::plain(&folder.join(relative));
        if !path.starts_with(&self.inside)
            || !self.files.exists(&path)?
            || self.files.list_dir(&path).is_ok()
            || !self.stays_inside(&path)
        {
            return missing();
        }
        let Ok(text) = String::from_utf8(self.files.read(&path)?) else {
            return Ok(Err(text!("project-pauta-file-not-utf8", file = written)));
        };
        Ok(Ok(CodeFile {
            written: written.to_owned(),
            path: super::relative(self.root, &path),
            text,
        }))
    }

    /// Whether `path` is in the project once its symbolic links are followed.
    fn stays_inside(&self, path: &Path) -> bool {
        let path = self.files.canonicalize(path);
        path.is_ok_and(|path| {
            self.real
                .as_ref()
                .is_some_and(|real| path.starts_with(real))
        })
    }
}

/// The line of the key at `keys` of `document`.
fn line_in(document: &Node, keys: &[&str]) -> usize {
    let entries = document.entries().iter();
    let found = entries.filter(|entry| keys.contains(&entry.key.as_str()));
    found
        .map(|entry| entry.line)
        .next()
        .unwrap_or(document.line)
}
