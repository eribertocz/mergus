//! `mergus secret set <name>`: the value read from standard input, stored in the keychain
//! (MG-REQ-1007).

use crate::commands::diagnostic::store_diagnostic;
use mergus_security::{SecretRef, SecretString, check, store};

use crate::commands::args::Invocation;
use crate::commands::error::CliError;
use crate::commands::output::Output;
use crate::commands::ports::{Ports, SecretInput};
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
pub fn secret_set(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CliError> {
    let name = valid("secret", invocation.value("name").unwrap_or_default())?;
    let reference = SecretRef::from_name(name)
        .ok_or_else(|| CliError::Internal(format!("`{name}` is valid but is not a secret name")))?;
    let value = SecretString::from(read(ports.secret_input, name, output)?);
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

/// The value: on a terminal, the line typed after the prompt, which `--json` does not write
/// (MG-REQ-1007.2, MG-REQ-1128.4); otherwise all
/// of standard input without one trailing line ending (MG-REQ-1007.1). Input that cannot be
/// read gives an empty value, which is refused.
fn read(input: &dyn SecretInput, name: &str, output: &mut Output<'_>) -> Result<String, CliError> {
    if input.is_terminal() {
        output.ask(&format!("Value of secret {name}: "))?;
        return Ok(input.hidden_line().unwrap_or_default());
    }
    let mut value = input.all().unwrap_or_default();
    if value.ends_with('\n') {
        value.pop();
        if value.ends_with('\r') {
            value.pop();
        }
    }
    Ok(value)
}
