//! The confirmation of an irreversible command (MG-REQ-1307): at its question point, after the
//! checks that can stop it without a change and before its first change, it shows what will
//! change and asks the user to type the environment name; without a terminal it requires
//! `--yes`.

use crate::CancelToken;
use mergus_ops::CANCELLED;

use crate::commands::args::Invocation;
use crate::commands::diagnostic::Diagnostic;
use crate::commands::error::CliError;
use crate::commands::exit;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::table::YES;

/// The code of a command that cannot ask and has no `--yes` (MG-REQ-1307.4).
const REQUIRED: &str = "MG-1317";

/// The code of an answer that does not match the environment name (MG-REQ-1307.3).
const MISMATCH: &str = "MG-1318";

/// The codes of a refused confirmation, whose result is not kept under an idempotency key
/// (MG-REQ-1307.5, MG-REQ-1313.3).
pub const REFUSALS: [&str; 2] = [REQUIRED, MISMATCH];

/// What the user typed at the question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    /// One line, without its line ending.
    Line(String),
    /// The end of the input, or input that cannot be read.
    End,
    /// Ctrl-C ended the question.
    Cancelled,
}

/// The answer to the question of a command, read from a terminal.
pub trait Confirmations {
    /// The next line typed, unless Ctrl-C sets `cancel` first, which ends the question at
    /// once (MG-REQ-1307.3).
    fn answer(&self, cancel: &CancelToken) -> Typed;
}

/// How a command stops at its question point: its exit code and diagnostics.
pub type Stopped = (u8, Vec<Diagnostic>);

/// Asks, at the question point of `invocation`, to confirm the change of `environment` that
/// `lines` describe (MG-REQ-1307.1, MG-REQ-1307.2). Returns `None` when the command goes on:
/// `--yes` is given, or the answer is the environment name. Otherwise returns how it stops:
/// `MG-1317` when it cannot ask, `MG-1318` when the answer does not match, exit code 7 when
/// Ctrl-C ends the question. A command with `--dry-run` does not call it.
///
/// # Errors
///
/// Fails with [`CliError::Internal`] when standard error cannot be written.
pub fn confirm(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
    environment: &str,
    lines: &[String],
) -> Result<Option<Stopped>, CliError> {
    if invocation.flag(YES) {
        return Ok(None);
    }
    // `confirmations` is standard input when it is a terminal.
    let asks = ports
        .confirmations
        .filter(|_| ports.stderr_terminal && !output.json());
    let Some(confirmations) = asks else {
        return Ok(Some((exit::SUCCESS, vec![required(ports, invocation)])));
    };
    let mut question: String = lines.iter().map(|line| format!("{line}\n")).collect();
    question.push_str(&format!("Type {environment} to continue: "));
    output.ask(&question)?;
    match confirmations.answer(&ports.cancel) {
        Typed::Line(line) if line == environment => Ok(None),
        Typed::Cancelled => {
            output.ask("\n")?;
            output.planned(|planned| planned.not_published = Some(CANCELLED.to_owned()));
            Ok(Some((exit::CANCELLED, Vec::new())))
        }
        Typed::Line(_) | Typed::End => {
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
fn required(ports: &Ports<'_>, invocation: &Invocation) -> Diagnostic {
    let mut next = vec![crate::commands::name::PRODUCT.to_owned()];
    next.extend(ports.environment.args());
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
pub fn current_line(current: Option<(&str, &str)>) -> String {
    match current {
        Some((id, published_at)) => format!("Current manifest: {id} (published {published_at})"),
        None => "Current manifest: none".to_owned(),
    }
}
