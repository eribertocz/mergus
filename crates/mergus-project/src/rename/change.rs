//! The new texts of the files of a project whose table takes another name.

use std::collections::BTreeMap;

use super::{
    DECLARATION, IDS, Rename, RenameError, Renamed, RenamedFile, RenamedLine, last, same,
    toml_text, yaml_text,
};
use crate::config::parent;
use crate::tables::LoadedTable;

/// A file with its text before and after.
pub(super) struct Changed {
    to: String,
    before: String,
    text: String,
}

/// The new texts of the files of a project.
pub(super) struct Change<'a> {
    pub(super) of: &'a Renamed<'a>,
    pub(super) texts: BTreeMap<String, Changed>,
}

impl Change<'_> {
    /// Its file at `path`, with what was changed in it already.
    fn file(&mut self, path: &str) -> Result<&mut Changed, RenameError> {
        if !self.texts.contains_key(path) {
            let bytes = self.of.files.read(&self.of.root.join(path))?;
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let changed = Changed {
                to: path.to_owned(),
                before: text.clone(),
                text,
            };
            self.texts.insert(path.to_owned(), changed);
        }
        self.texts.get_mut(path).ok_or_else(|| RenameError::ByHand {
            path: path.to_owned(),
            line: 1,
        })
    }

    /// Puts in the file at `path` the text that `edit` makes of its own, or fails at the line it
    /// gives.
    fn edit(
        &mut self,
        path: &str,
        edit: impl FnOnce(&str) -> Result<String, usize>,
    ) -> Result<(), RenameError> {
        let file = self.file(path)?;
        file.text = edit(&file.text).map_err(|line| RenameError::ByHand {
            path: path.to_owned(),
            line,
        })?;
        Ok(())
    }

    /// Changes the name in the declaration of `from`, in the names of its files, and in the
    /// declarations that read it or check against it.
    pub(super) fn declarations(&mut self, from: &str, to: &str) -> Result<(), RenameError> {
        let layout = self.of.layout;
        for declaration in &layout.declarations {
            let names = yaml_text::names(&declaration.document, from);
            if !names.is_empty() {
                let edit = |text: &str| yaml_text::replaced(text, &names, to);
                self.edit(&declaration.path, edit)?;
            }
        }
        let (old, new) = (last(from), last(to));
        let Some(own) = self.of.declaration(from).filter(|_| old != new) else {
            return Ok(());
        };
        let folder = parent(&own.path);
        let written = format!("{old}{DECLARATION}");
        if own.path == format!("{folder}/{written}") {
            let path = self
                .of
                .named(folder, &written, &format!("{new}{DECLARATION}"))?;
            self.file(&own.path)?.to = path;
        }
        for code in own.code.iter().filter(|code| code.file.stem() == old) {
            let (start, file) = code.file.path.rsplit_once('/').unwrap_or_default();
            let name = format!("{new}{}", file.strip_prefix(old).unwrap_or_default());
            let written = &code.file.written;
            let folder = written.rsplit_once('/').map_or("", |(folder, _)| folder);
            let slash = if folder.is_empty() { "" } else { "/" };
            let renamed = format!("{folder}{slash}{name}");
            let path = self.of.named(start, file, &name)?;
            self.file(&code.file.path)?.to = path;
            let names = yaml_text::code(&own.document, written);
            let edit = |text: &str| yaml_text::replaced(text, &names, &renamed);
            self.edit(&own.path, edit)?;
        }
        Ok(())
    }

    /// Changes the name of the section of the model `from` in the `mergus.toml` of its folder, and
    /// that of its identifier.
    pub(super) fn options(&mut self, from: &str, to: &str) -> Result<(), RenameError> {
        let (old, new) = (last(from), last(to));
        let models = self.of.layout.models.iter();
        let own = models.clone().find(|model| same(&model.name, from));
        let folder = own.map_or("", |model| parent(&model.declaration.path));
        let path = format!("{folder}/mergus.toml");
        let section = match old == new {
            true => None,
            false => self.key_in(&path, &[], old)?,
        };
        if let Some(section) = section {
            // Two models of a folder with one table share the section.
            let shares = |name: &str| same(last(name), old) && !same(name, from);
            let mut beside = models.filter(|model| parent(&model.declaration.path) == folder);
            if beside.any(|model| shares(&model.name)) {
                return Err(RenameError::ByHand { path, line: 1 });
            }
            self.edit(&path, |text| toml_text::key_renamed(text, &[&section], new))?;
        }
        if let Some(key) = self.key_in(IDS, &["model"], from)? {
            let edit = |text: &str| toml_text::key_renamed(text, &["model", &key], to);
            self.edit(IDS, edit)?;
        }
        Ok(())
    }

    /// The key that is the name `name`, as written, in the table `at` of the TOML file at `path`,
    /// when there is one.
    fn key_in(&self, path: &str, at: &[&str], name: &str) -> Result<Option<String>, RenameError> {
        let file = self.of.root.join(path);
        if !self.of.files.exists(&file)? {
            return Ok(None);
        }
        let bytes = self.of.files.read(&file)?;
        let value = toml_text::value(&String::from_utf8_lossy(&bytes));
        let table = value.and_then(|value| {
            let mut table = &value;
            for key in at {
                table = table.get(key)?;
            }
            let mut keys = table.as_object()?.keys();
            keys.find(|key| same(key, name)).cloned()
        });
        Ok(table)
    }

    /// Gives `table` the name `name` in the file of its connection.
    pub(super) fn connection(
        &mut self,
        table: &LoadedTable,
        name: &str,
    ) -> Result<(), RenameError> {
        self.edit(&table.path, |text| {
            toml_text::named(text, &["tables", &table.table], name)
        })
    }

    /// Everything that changes.
    pub(super) fn done(self) -> Result<Rename, RenameError> {
        let mut found = Rename::default();
        for (path, changed) in self.texts {
            let (before, after) = (changed.before.lines(), changed.text.lines());
            // A line may be added in the file of a connection: the rest is compared after it.
            let mut after = after.peekable();
            let mut number = 0;
            for line in before {
                number += 1;
                let new = after.next().unwrap_or_default();
                if new != line {
                    found.lines.push(RenamedLine {
                        path: path.clone(),
                        line: number,
                        before: line.to_owned(),
                        after: new.to_owned(),
                    });
                    if after.peek() == Some(&line) {
                        after.next();
                    }
                }
            }
            for new in after {
                number += 1;
                found.lines.push(RenamedLine {
                    path: path.clone(),
                    line: number,
                    before: String::new(),
                    after: new.to_owned(),
                });
            }
            found.files.push(RenamedFile {
                path,
                to: changed.to,
                before: changed.before,
                text: changed.text,
            });
        }
        Ok(found)
    }
}
