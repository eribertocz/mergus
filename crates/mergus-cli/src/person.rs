//! Who answers what a command asks: the person at the terminal, or whoever wrote standard input.

use std::io::{BufRead, IsTerminal, Read};
use std::sync::mpsc;
use std::time::Duration;

use mergus_runtime::{Answer, Asked, CancelToken, Person};

/// How often a question looks at its cancel token while it waits for a line.
const QUESTION_POLL: Duration = Duration::from_millis(50);

/// Standard input, locked for each read (MG-REQ-1007).
pub(crate) struct Stdin;

impl Person for Stdin {
    /// A person answers on a terminal. The question of a confirmation must be read too, so
    /// standard error is a terminal as well (MG-REQ-1307.1).
    fn can_answer(&self, asked: Asked) -> bool {
        let terminals = (
            std::io::stdin().is_terminal(),
            std::io::stderr().is_terminal(),
        );
        answers(asked, terminals)
    }

    fn answer(&self, asked: Asked, cancel: &CancelToken) -> Answer {
        match asked {
            Asked::Choice => line(),
            Asked::Confirmation | Asked::Address => line_unless(cancel),
            // Typed on a terminal, it is read with echo turned off.
            Asked::Secret if self.can_answer(asked) => {
                rpassword::read_password().map_or(Answer::Nothing, Answer::Text)
            }
            Asked::Secret => all(),
        }
    }
}

/// Whether the person at the terminals `input` and `errors`, standard input and standard error,
/// answers what is `asked`.
fn answers(asked: Asked, (input, errors): (bool, bool)) -> bool {
    input && (errors || asked != Asked::Confirmation)
}

/// The next line, without its line ending.
fn line() -> Answer {
    let mut line = String::new();
    match std::io::stdin().lock().read_line(&mut line) {
        Ok(0) | Err(_) => Answer::Nothing,
        Ok(_) => Answer::Text(line.trim_end_matches(['\n', '\r']).to_owned()),
    }
}

/// The next line, read on another thread so that `cancel` ends the question at once
/// (MG-REQ-1307.3); the process ends without waiting for that thread.
fn line_unless(cancel: &CancelToken) -> Answer {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(line());
    });
    loop {
        if cancel.is_cancelled() {
            return Answer::Cancelled;
        }
        match receiver.recv_timeout(QUESTION_POLL) {
            Ok(answer) => return answer,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Answer::Nothing,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

/// All of standard input.
fn all() -> Answer {
    let mut value = String::new();
    match std::io::stdin().lock().read_to_string(&mut value) {
        Ok(_) => Answer::Text(value),
        Err(_) => Answer::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::{Asked, answers};

    #[test]
    fn mg_req_1307_1_a_confirmation_needs_both_terminals() {
        for asked in [
            Asked::Choice,
            Asked::Confirmation,
            Asked::Secret,
            Asked::Address,
        ] {
            assert!(answers(asked, (true, true)), "{asked:?}");
            assert!(!answers(asked, (false, true)), "{asked:?}");
            let shown = asked != Asked::Confirmation;
            assert_eq!(answers(asked, (true, false)), shown, "{asked:?}");
        }
    }
}
