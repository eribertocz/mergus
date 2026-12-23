//! The confirmation of an irreversible command (MG-REQ-1307): at its question point, after the
//! checks that can stop it without a change and before its first change, it shows what will
//! change and asks the user to type the environment name; without a terminal it requires
//! `--yes`.

use mergus_ops::CANCELLED;

use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::exit;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::table::YES;
use crate::{Answer, Asked};
use mergus_contracts::Diagnostic;

/// The code of a command that cannot ask and has no `--yes` (MG-REQ-1307.4).
const REQUIRED: &str = "MG-1317";

/// The code of an answer that does not match the environment name (MG-REQ-1307.3).
const MISMATCH: &str = "MG-1318";

/// The codes of a refused confirmation, whose result is not kept under an idempotency key
/// (MG-REQ-1307.5, MG-REQ-1313.3).
pub(crate) const REFUSALS: [&str; 2] = [REQUIRED, MISMATCH];

/// How a command stops at its question point: its exit code and diagnostics.
pub(crate) type Stopped = (u8, Vec<Diagnostic>);

/// Asks, at the question point of `invocation`, to confirm the change of `environment` that
/// `lines` describe (MG-REQ-1307.1, MG-REQ-1307.2). Returns `None` when the command goes on:
/// `--yes` is given, or the answer is the environment name. Otherwise returns how it stops:
/// `MG-1317` when it cannot ask, `MG-1318` when the answer does not match, exit code 7 when
/// Ctrl-C ends the question. A command with `--dry-run` does not call it.
///
/// # Errors
///
/// Fails with [`CommandError::Internal`] when standard error cannot be written.
pub(crate) fn confirm(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
    environment: &str,
    lines: &[String],
) -> Result<Option<Stopped>, CommandError> {
    if invocation.flag(YES) {
        return Ok(None);
    }
    let asks = ports
        .who_answers(Asked::Confirmation)
        .filter(|_| !output.json());
    let Some(person) = asks else {
        return Ok(Some((exit::SUCCESS, vec![required(invocation)])));
    };
    let mut question: String = lines.iter().map(|line| format!("{line}\n")).collect();
    question.push_str(&format!("Type {environment} to continue: "));
    output.ask(&question)?;
    match person.answer(Asked::Confirmation, &ports.cancel) {
        Answer::Text(text) if text == environment => Ok(None),
        Answer::Cancelled => {
            output.ask("\n")?;
            output.planned(|planned| planned.not_published = Some(CANCELLED.to_owned()));
            Ok(Some((exit::CANCELLED, Vec::new())))
        }
        Answer::Text(_) | Answer::Nothing => {
            let message = format!(
                "the answer is not `{environment}`: `{}` changed nothing",
                invocation.command.name()
            );
            Ok(Some((
                exit::SUCCESS,
                vec![Diagnostic::of_code(MISMATCH, message)],
            )))
        }
    }
}

/// The `MG-1317` of `invocation`, whose `next` is the same command line with `--yes`
/// (MG-REQ-1307.4).
fn required(invocation: &Invocation) -> Diagnostic {
    let mut next = vec![crate::commands::name::PRODUCT.to_owned()];
    next.extend_from_slice(invocation.words());
    next.push(YES.to_owned());
    let mut diagnostic = Diagnostic::of_code(
        REQUIRED,
        format!(
            "`{}` cannot be undone and cannot ask for confirmation here: standard input and \
             standard error are not both terminals, or `--json` is given; nothing was changed",
            invocation.command.name()
        ),
    );
    diagnostic.next = vec![next];
    diagnostic
}

/// The line `Current manifest: <id> (published <published_at>)`, or `Current manifest: none`
/// when the environment never published (MG-REQ-1307.2).
pub(crate) fn current_line(current: Option<(&str, &str)>) -> String {
    match current {
        Some((id, published_at)) => format!("Current manifest: {id} (published {published_at})"),
        None => "Current manifest: none".to_owned(),
    }
}
