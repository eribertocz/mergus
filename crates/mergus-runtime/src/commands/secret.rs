//! `mergus secret set <name>`: the value read from standard input, stored in the keychain
//! (MG-REQ-1007).

use crate::commands::diagnostic::store_diagnostic;
use mergus_security::{SecretRef, SecretString, check, store};

use crate::Asked;
use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::scaffold::valid;
use crate::commands::table::DRY_RUN;
use mergus_contracts::Diagnostic;

/// Reads the value of the secret named by `invocation` and stores it under the service
/// `mergus` and the account its name. With `--dry-run` it checks the name and the value the
/// same way and stores nothing (MG-REQ-0192). It prints no value.
///
/// # Errors
///
/// Fails with `MG-1305` when the name is not a lowercase identifier, and when the prompt
/// cannot be written. An empty value (`MG-1001`) or a keychain that cannot be written
/// (`MG-1002`) is returned as a diagnostic.
pub(crate) fn secret_set(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CommandError> {
    let name = valid("secret", invocation.value("name").unwrap_or_default())?;
    let reference = SecretRef::from_name(name).ok_or_else(|| {
        CommandError::Internal(format!("`{name}` is valid but is not a secret name"))
    })?;
    let value = SecretString::from(read(ports, name, output)?);
    let stored = if invocation.flag(DRY_RUN) {
        check(&reference, &value)
    } else {
        store(&reference, &value, ports.keychain)
    };
    Ok(match stored {
        Ok(()) => Vec::new(),
        Err(error) => vec![store_diagnostic(&error)],
    })
}

/// The value: the text a person answers the prompt with, which `--json` does not write
/// (MG-REQ-1007.2, MG-REQ-1128.4); otherwise the text given without a question, without one
/// trailing line ending (MG-REQ-1007.1). No text gives an empty value, which is refused.
fn read(ports: &Ports<'_>, name: &str, output: &mut Output<'_>) -> Result<String, CommandError> {
    if let Some(person) = ports.who_answers(Asked::Secret) {
        output.ask(&format!("Value of secret {name}: "))?;
        return Ok(person.answer(Asked::Secret, &ports.cancel).text());
    }
    let mut value = ports
        .person
        .map(|person| person.answer(Asked::Secret, &ports.cancel).text())
        .unwrap_or_default();
    if value.ends_with('\n') {
        value.pop();
        if value.ends_with('\r') {
            value.pop();
        }
    }
    Ok(value)
}
