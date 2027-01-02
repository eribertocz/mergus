//! The event of an error or a warning (MG-REQ-1335), in the language of who asked.

use mergus_contracts::generated::mergus_events_v1::{
    Location, MergusEvents, MergusEventsSeverity, MergusEventsType,
};
use mergus_contracts::{Diagnostic, Language};

use super::Output;
use crate::Message;
use crate::commands::diagnostic::Resolved;
use crate::commands::error::CommandError;
use crate::commands::exit;

impl Output<'_> {
    /// Reports `diagnostic` and returns the exit code it calls for: a warning calls for none,
    /// whatever its code is when it stops a run (MG-REQ-0754.1).
    pub(crate) fn diagnostic(&mut self, diagnostic: &Diagnostic) -> Result<u8, CommandError> {
        let diagnostic = &self.shown(diagnostic);
        let resolved = Resolved::of(diagnostic)?;
        if crate::commands::confirm::REFUSALS.contains(&diagnostic.code) {
            self.refused = true;
        }
        {
            let mut event = self.event(MergusEventsType::Diagnostic);
            event.code = Some(diagnostic.code.to_owned());
            event.severity = Some(if diagnostic.warning {
                MergusEventsSeverity::Warning
            } else {
                MergusEventsSeverity::Error
            });
            event.message = Some(diagnostic.message.to_string());
            event.location = diagnostic.location.as_ref().and_then(|at| {
                at.line.map(|line| Location {
                    file: at.file.clone(),
                    line: number(line),
                    column: at.column.map(number),
                })
            });
            event.hint = Some(resolved.hint(Language::English));
            event.rule.clone_from(&diagnostic.rule);
            event.next = (!diagnostic.next.is_empty()).then(|| diagnostic.next.clone());
            // MG-REQ-1320.1: only `--lang` changes them, and only for who asked.
            let shown = self.language.map(|language| MergusEvents {
                message: Some(diagnostic.message.render(language)),
                hint: Some(resolved.hint(language)),
                ..event.clone()
            });
            self.emit_as(&event, shown.as_ref())?;
        }
        self.listener.hear(Message::Diagnostic(&resolved))?;
        self.diagnostics.push(diagnostic.clone());
        Ok(if diagnostic.warning {
            exit::SUCCESS
        } else {
            resolved.exit_code
        })
    }
}

/// A line or a column as an event field.
fn number(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}
