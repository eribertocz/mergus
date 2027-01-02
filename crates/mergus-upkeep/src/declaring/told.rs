//! What `mergus declare` drafted, as it is written in the project, told to a person and given as
//! data.

use std::path::Path;

use mergus_contracts::generated::mergus_events_v1::{DeclaredFile, DeclaredLine, TablesDeclared};
use mergus_contracts::{Text, text};
use mergus_ports::{FileSystem, PortError};

use super::DeclareError;
use super::draft::AmendedLine;

/// What was drafted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Drafted {
    /// The declarations, those that do not change left out.
    pub files: Vec<DraftedFile>,
    /// What is not known, and was left out.
    pub left: Vec<Text>,
}

/// One declaration that is new or changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftedFile {
    /// The table.
    pub table: String,
    /// The path, from the root of the project.
    pub path: String,
    /// What the file said; `None` for a new one.
    pub before: Option<String>,
    /// What it says.
    pub text: String,
    /// The lines that change; none for a new one.
    pub lines: Vec<AmendedLine>,
}

impl Drafted {
    /// Adds `file`, unless nothing changes in it, and what is not known of it.
    pub(super) fn add(&mut self, (file, left): (DraftedFile, Vec<Text>)) {
        self.left.extend(left);
        if file.before.as_ref() != Some(&file.text) {
            self.files.push(file);
        }
    }

    /// Writes each file in the project at `root`.
    ///
    /// # Errors
    ///
    /// Fails with the first one that cannot be written, and when one changed since it was read.
    pub fn write(&self, files: &dyn FileSystem, root: &Path) -> Result<(), DeclareError> {
        for file in &self.files {
            let path = root.join(&file.path);
            let unwritable = |why| DeclareError::Unwritable {
                path: file.path.clone(),
                why,
            };
            let changed = || unwritable(text!("upkeep-draft-changed"));
            let bytes = file.text.as_bytes();
            let written = match &file.before {
                Some(before) => {
                    if files.read(&path).ok().as_deref() != Some(before.as_bytes()) {
                        return Err(changed());
                    }
                    files.write(&path, bytes)
                }
                // Another command that writes the same one at once leaves it whole.
                None => {
                    let folder = files.create_dir_all(path.parent().unwrap_or(root));
                    folder.and_then(|()| files.write_new(&path, bytes))
                }
            };
            written.map_err(|error| match error {
                PortError::Conflict { .. } => changed(),
                error => unwritable(error.text()),
            })?;
        }
        Ok(())
    }

    /// What a person is told.
    #[must_use]
    pub fn lines(&self) -> Vec<Text> {
        let mut lines = Vec::new();
        for file in &self.files {
            if file.before.is_none() {
                lines.push(text!("upkeep-draft-new", path = &file.path));
                let text = file.text.lines();
                lines.extend(text.map(|line| Text::verbatim(format!("  {line}"))));
            }
            for line in &file.lines {
                let place = (&file.path, line.line);
                lines.push(text!("upkeep-draft-line", path = place.0, line = place.1));
                if let Some(before) = &line.before {
                    lines.push(Text::verbatim(format!("  - {before}")));
                }
                lines.push(Text::verbatim(format!("  + {}", line.after)));
            }
        }
        lines.extend(self.left.iter().cloned());
        lines
    }

    /// The same as data (MG-REQ-0192).
    #[must_use]
    pub fn result(&self, written: bool) -> TablesDeclared {
        let line = |line: &AmendedLine| DeclaredLine {
            line: i64::try_from(line.line).unwrap_or(i64::MAX),
            before: line.before.clone(),
            after: line.after.clone(),
        };
        let file = |file: &DraftedFile| DeclaredFile {
            table: file.table.clone(),
            file: file.path.clone(),
            is_new: file.before.is_none(),
            text: file.text.clone(),
            lines: file.lines.iter().map(line).collect(),
        };
        TablesDeclared {
            files: self.files.iter().map(file).collect(),
            unknown: self.left.iter().map(ToString::to_string).collect(),
            written,
        }
    }
}

#[cfg(test)]
mod tests {
    use mergus_contracts::Text;

    use super::{AmendedLine, Drafted, DraftedFile};

    /// A new declaration is told whole, and one that exists by the lines that change; the same is
    /// given as data.
    #[test]
    fn mg_req_0609_5_what_was_drafted_is_told_by_its_lines() {
        let of = |table: &str, before: Option<&str>, lines| DraftedFile {
            table: table.to_owned(),
            path: format!("code/{table}.model.yaml"),
            before: before.map(str::to_owned),
            text: "one\ntwo\n".to_owned(),
            lines,
        };
        let line = |line, before: Option<&str>, after: &str| AmendedLine {
            line,
            before: before.map(str::to_owned),
            after: after.to_owned(),
        };
        let lines = vec![line(1, Some("old"), "one"), line(2, None, "two")];
        let drafted = Drafted {
            files: vec![
                of("new", None, Vec::new()),
                of("there", Some("old\n"), lines),
            ],
            left: vec![Text::verbatim("the key is not known")],
        };
        let told: Vec<String> = drafted.lines().iter().map(ToString::to_string).collect();
        assert_eq!(
            told,
            [
                "code/new.model.yaml, new:",
                "  one",
                "  two",
                "code/there.model.yaml, line 1:",
                "  - old",
                "  + one",
                "code/there.model.yaml, line 2:",
                "  + two",
                "the key is not known",
            ]
        );
        let result = drafted.result(true);
        let files = result.files.iter();
        let files: Vec<_> = files
            .map(|it| (&*it.table, it.is_new, it.lines.len()))
            .collect();
        assert_eq!(files, [("new", true, 0), ("there", false, 2)]);
        assert_eq!((result.unknown.len(), result.written), (1, true));
    }
}
