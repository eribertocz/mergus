//! The `mergus` binary; translates arguments and output only.
//!
//! The product name is defined once, as [`mergus_contracts::names::BINARY`] (MG-REQ-0207).
//!
//! Every command runs behind the command API of `mergus-runtime` (MG-REQ-0116). `main` takes the
//! ports of this machine and hands them to [`run::run`] with who answers a question ([`person`]);
//! it passes on the words of the command line and shows what the command says ([`terminal`]):
//! events on standard output with `--json`, otherwise text ([`mod@text`]) and errors in the layout
//! of [`layout`], with colors only in the interactive mode ([`mode`]).

#![forbid(unsafe_code)]

mod idempotency;
mod layout;
mod mode;
mod person;
mod run;
mod terminal;
mod text;

use std::io::IsTerminal;
use std::process::ExitCode;

use mergus_contracts::text;
use mergus_runtime::{Call, CancelToken, on_this_machine};

/// The cancel tokens Ctrl-C sets. MG-REQ-0710.4: Ctrl-C sets the first; a second Ctrl-C
/// sets it again, so the run still ends through its finalizer. MG-REQ-0748.6: a second
/// Ctrl-C also sets the second, which `schedule` reads. Without a handler, Ctrl-C keeps its
/// default.
fn interrupts() -> (CancelToken, CancelToken) {
    let cancel = CancelToken::new();
    let cancel_again = CancelToken::new();
    let (token, again) = (cancel.clone(), cancel_again.clone());
    ctrlc::set_handler(move || {
        if token.is_cancelled() {
            again.cancel();
        }
        token.cancel();
    })
    .ok();
    (cancel, cancel_again)
}

fn main() -> ExitCode {
    let (cancel, cancel_again) = interrupts();
    let interface = mergus_http::Server::embedded();
    let call = Call {
        cancel,
        cancel_again,
        person: Some(&person::Stdin),
        interface: Some(&interface),
    };
    let code = on_this_machine(|ports| {
        let mut stdout = ports.guarded(text!("cli-standard-output"), std::io::stdout());
        let mut stderr = ports.guarded(text!("cli-standard-error"), std::io::stderr());
        let terminal = std::io::stdout().is_terminal();
        run::run(ports, &call, terminal, (&mut stdout, &mut stderr))
    });
    ExitCode::from(code)
}

#[cfg(test)]
mod tests;
