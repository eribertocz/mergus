//! What a value may be, and which arguments go together.

use super::{Invocation, closest};
use crate::commands::error::CommandError;
use crate::commands::table::{self, Command, TIMEOUT, WAIT};

/// Fails when `value` is not one of the values the argument `name` allows.
pub(super) fn check_value(command: Command, name: &str, value: &str) -> Result<(), CommandError> {
    let Some(spec) = command.arguments().iter().find(|spec| spec.name == name) else {
        return Ok(());
    };
    crate::commands::limits::check(spec.name, value)?;
    if spec.name == TIMEOUT && mergus_project::parse_wall_time(value).is_none() {
        return Err(CommandError::InvalidLimit {
            option: spec.name,
            given: value.to_owned(),
        });
    }
    if spec.name == crate::commands::audit_at::AT
        && crate::commands::audit_at::instant(value).is_none()
    {
        return Err(CommandError::InvalidLimit {
            option: spec.name,
            given: value.to_owned(),
        });
    }
    if spec.values.is_empty() || spec.values.contains(&value) {
        return Ok(());
    }
    Err(CommandError::InvalidValue {
        argument: spec.name,
        given: value.to_owned(),
        closest: closest(value, spec.values),
    })
}

/// Fails when two arguments that exclude each other are given, `schema` has neither a
/// command name nor `--all`, `lineage` has neither `--upstream` nor `--downstream`
/// (MG-REQ-1122.1), or `run status` has `--timeout` without `--wait` (MG-REQ-1316.6).
pub(super) fn exclusive(invocation: &Invocation) -> Result<(), CommandError> {
    let pairs: &[(&'static str, &'static str)] = match invocation.command {
        Command::Ls => &table::LISTED_ALONE,
        Command::NewModel => &[("--sql", "--py")],
        Command::Lineage => &[(
            crate::commands::lineage::UPSTREAM,
            crate::commands::lineage::DOWNSTREAM,
        )],
        Command::Schema => &[("--all", "command")],
        // MG-REQ-1554.3: version control restores the project's files.
        Command::Migrate => &[(table::FILES, table::RESTORE)],
        _ => &[],
    };
    for (first, second) in pairs {
        if invocation.flag(first) && invocation.flag(second) {
            return Err(CommandError::ConflictingOptions { first, second });
        }
    }
    if invocation.command == Command::Lineage
        && !invocation.flag(crate::commands::lineage::UPSTREAM)
        && !invocation.flag(crate::commands::lineage::DOWNSTREAM)
    {
        return Err(CommandError::MissingArgument {
            argument: crate::commands::lineage::UPSTREAM,
            command: invocation.command.name(),
        });
    }
    // MG-REQ-1316.6: `--timeout` is a duration to wait, so it needs `--wait`.
    if invocation.command == Command::RunStatus
        && invocation.flag(TIMEOUT)
        && !invocation.flag(WAIT)
    {
        return Err(CommandError::MissingArgument {
            argument: WAIT,
            command: invocation.command.name(),
        });
    }
    if invocation.command == Command::Schema
        && !invocation.flag("--all")
        && !invocation.flag("command")
    {
        return Err(CommandError::MissingArgument {
            argument: "command",
            command: invocation.command.name(),
        });
    }
    Ok(())
}
