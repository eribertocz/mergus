//! What is told of a rename: before it, what it changes; when it cannot be, why; and what it did.

use mergus_contracts::generated::mergus_events_v1::{ChangedLine, TableRenamed};
use mergus_contracts::{Diagnostic, Text, Told, text};
use mergus_project::{Rename, RenamedLine};

use super::{NOT_RENAMED, Renaming, RenamingError, RowsCopied};

impl RenamingError {
    /// Its diagnostic, with the code of the database when that says what to put right.
    #[must_use]
    pub fn diagnostic(&self) -> Diagnostic {
        let code = match self {
            Self::Failed(error) => error.code(),
            _ => None,
        };
        Diagnostic::of_code(code.unwrap_or(NOT_RENAMED), self.text())
    }
}

impl Renaming<'_> {
    /// The refusal of a command whose project had a rename that stopped, which is ended now: what
    /// the command read of the project changed (MG-REQ-0390.1). `None` when there was none.
    #[must_use]
    pub fn unfinished(&self) -> Option<Diagnostic> {
        match self.settle() {
            Ok(false) => None,
            Ok(true) => {
                let ended = text!("upkeep-rename-ended");
                Some(Diagnostic::of_code(NOT_RENAMED, ended))
            }
            Err(error) => Some(error.diagnostic()),
        }
    }
}

/// A rename as it is told to a person and to a program.
pub struct RenameTold<'a> {
    /// The name of the table, and the one it takes.
    pub names: (&'a str, &'a str),
    /// What changes in the files of the project.
    pub rename: &'a Rename,
}

impl RenameTold<'_> {
    /// What a person is told: the rows that are `copied`, when the table is loaded, and what
    /// changes in the files.
    #[must_use]
    pub fn lines(&self, copied: Option<RowsCopied>) -> Vec<Text> {
        let (from, to) = self.names;
        let mut lines = Vec::new();
        if let Some(RowsCopied { rows, changes }) = copied {
            lines.push(text!("upkeep-rename-copies", rows, from, changes, to));
            lines.push(text!("upkeep-rename-versions"));
        }
        if !self.rename.readers.is_empty() {
            let models = self.rename.readers.join(", ");
            lines.push(text!("upkeep-rename-readers", models));
        }
        for line in &self.rename.lines {
            lines.push(text!(
                "upkeep-rename-line",
                file = &line.path,
                line = line.line
            ));
            lines.push(Text::verbatim(format!("  - {}", line.before)));
            lines.push(Text::verbatim(format!("  + {}", line.after)));
        }
        let files = self.rename.files.iter().filter(|file| file.path != file.to);
        lines.extend(
            files.map(|file| text!("upkeep-rename-file", file = &file.path, to = &file.to)),
        );
        lines
    }

    /// The rename as data (MG-REQ-0192).
    #[must_use]
    pub fn result(&self, copied: RowsCopied, renamed: bool) -> TableRenamed {
        let line = |line: &RenamedLine| ChangedLine {
            file: line.path.clone(),
            line: i64::try_from(line.line).unwrap_or(i64::MAX),
            before: line.before.clone(),
            after: line.after.clone(),
        };
        TableRenamed {
            from: self.names.0.to_owned(),
            to: self.names.1.to_owned(),
            rows: copied.rows,
            changes: copied.changes,
            readers: self.rename.readers.clone(),
            lines: self.rename.lines.iter().map(line).collect(),
            renamed,
        }
    }
}
