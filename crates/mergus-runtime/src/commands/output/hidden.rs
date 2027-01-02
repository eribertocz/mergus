//! The secrets of the command line, hidden in everything the command prints or writes
//! (MG-REQ-1002): an argument is not refused before it is reported.

use mergus_command::table::LANG;
use mergus_contracts::Diagnostic;
use mergus_security::{Hidden, arguments};

use super::Output;

impl Output<'_> {
    /// Hides from then on the secrets of `args`, the arguments of the command.
    pub(crate) fn hide(&mut self, args: &[String]) {
        self.hidden = Hidden::of(args);
    }

    /// `diagnostic` without the secrets of the arguments.
    pub(super) fn shown(&self, diagnostic: &Diagnostic) -> Diagnostic {
        let mut shown = diagnostic.clone();
        if self.hidden.is_empty() {
            return shown;
        }
        shown.message = self.hidden.text(&shown.message);
        shown.hint = shown.hint.as_ref().map(|hint| self.hidden.text(hint));
        for words in &mut shown.next {
            *words = arguments(words)
                .iter()
                .map(|word| self.hidden.hide(word))
                .collect();
        }
        shown
    }
}

/// `args` without `--lang`, which changes no result and so is in no event (MG-REQ-1320).
pub(super) fn without_language(args: &[String]) -> Vec<String> {
    let mut kept = Vec::with_capacity(args.len());
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == LANG {
            args.next();
        } else if !arg.starts_with(&format!("{LANG}=")) {
            kept.push(arg.clone());
        }
    }
    kept
}
