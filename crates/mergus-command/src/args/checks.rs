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
    if spec.name == crate::table::AT && crate::values::instant(value).is_none() {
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
        Command::Ls => &table::LISTED_ALONE,
        Command::NewModel => &[("--sql", "--py")],
        Command::Lineage => &[(crate::table::UPSTREAM, crate::table::DOWNSTREAM)],
        Command::Schema => &[("--all", "command")],
        // MG-REQ-1554.3: version control restores the project's files.
        Command::Migrate => &[(table::FILES, table::RESTORE)],
        _ => &[],
    };
    for (first, second) in pairs {
        if invocation.flag(first) && invocation.flag(second) {
            return Err(UsageError::ConflictingOptions { first, second });
        }
    }
    if invocation.command == Command::Lineage
        && !invocation.flag(crate::table::UPSTREAM)
        && !invocation.flag(crate::table::DOWNSTREAM)
    {
        return Err(UsageError::MissingArgument {
            argument: crate::table::UPSTREAM,
            command: invocation.command.name(),
        });
    }
    // MG-REQ-1316.6: `--timeout` is a duration to wait, so it needs `--wait`.
    if invocation.command == Command::RunStatus
        && invocation.flag(TIMEOUT)
        && !invocation.flag(WAIT)
    {
        return Err(UsageError::MissingArgument {
            argument: WAIT,
            command: invocation.command.name(),
        });
    }
    if invocation.command == Command::Schema
        && !invocation.flag("--all")
        && !invocation.flag("command")
    {
        return Err(UsageError::MissingArgument {
            argument: "command",
            command: invocation.command.name(),
        });
    }
    Ok(())
}
