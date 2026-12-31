//! What a value may be, and which arguments go together.

use super::{Invocation, closest};
use crate::error::UsageError;
use crate::table::{self, Command, TIMEOUT, WAIT};

/// Fails when `value` is not one of the values the argument `name` allows.
pub(super) fn check_value(command: Command, name: &str, value: &str) -> Result<(), UsageError> {
    let Some(spec) = command.arguments().iter().find(|spec| spec.name == name) else {
        return Ok(());
    };
    crate::values::limit(spec.name, value)?;
    if spec.name == TIMEOUT && mergus_project::parse_wall_time(value).is_none() {
        return Err(UsageError::InvalidLimit {
            option: spec.name,
            given: value.to_owned(),
        });
    }
    if command == Command::Preview && spec.name == table::AT {
        return match crate::values::version(value) {
            Some(_) => Ok(()),
            None => Err(UsageError::InvalidVersion {
                given: value.to_owned(),
            }),
        };
    }
    if spec.name == table::AT && crate::values::instant(value).is_none() {
        return Err(UsageError::InvalidLimit {
            option: spec.name,
            given: value.to_owned(),
        });
    }
    if spec.values.is_empty() || spec.values.contains(&value) {
        return Ok(());
    }
    Err(UsageError::InvalidValue {
        argument: spec.name,
        given: value.to_owned(),
        closest: closest(value, spec.values),
    })
}

/// Fails when two arguments that exclude each other are given, `schema` has neither a
/// command name nor `--all`, `lineage` has neither `--upstream` nor `--downstream`
/// (MG-REQ-1122.1), or `run status` has `--timeout` without `--wait` (MG-REQ-1316.6).
pub(super) fn exclusive(invocation: &Invocation) -> Result<(), UsageError> {
    let pairs: &[(&'static str, &'static str)] = match invocation.command {
        Command::NewModel => &[("--sql", "--py")],
        Command::Lineage => &[(crate::table::UPSTREAM, crate::table::DOWNSTREAM)],
        Command::Schema => &[("--all", "command")],
        Command::Ui => &table::PRINTED_ALONE,
        _ => &[],
    };
    for (first, second) in pairs {
        if invocation.flag(first) && invocation.flag(second) {
            return Err(UsageError::ConflictingOptions { first, second });
        }
    }
    needed(invocation)
}

/// Fails when an argument that the ones given need is missing.
fn needed(invocation: &Invocation) -> Result<(), UsageError> {
    let given = |name| invocation.flag(name);
    let missing = match invocation.command {
        Command::Lineage if !given(crate::table::UPSTREAM) && !given(crate::table::DOWNSTREAM) => {
            crate::table::UPSTREAM
        }
        // MG-REQ-1316.6: `--timeout` is a duration to wait, so it needs `--wait`.
        Command::RunStatus if given(TIMEOUT) && !given(WAIT) => WAIT,
        // MG-REQ-1440: the pieces name the address of their API, which only a host knows.
        Command::Ui if given(table::MANIFEST) && !given(table::BASE) => table::BASE,
        Command::Ui if given(table::BASE) && !given(table::MANIFEST) => table::MANIFEST,
        Command::Schema if !given("--all") && !given("command") => "command",
        _ => return Ok(()),
    };
    Err(UsageError::MissingArgument {
        argument: missing,
        command: invocation.command.name(),
    })
}
