//! `mergus schema`: the `mergus_cli` document of one command or of every command
//! (MG-REQ-0263, MG-REQ-1348).

use mergus_contracts::generated::mergus_cli_v1::{
    Argument, ArgumentKind, ArgumentType, Command as Described, MergusCli,
};
use mergus_contracts::{Contract, Told, ValidDocument, validate};

use crate::commands::args::Invocation;
use crate::commands::error::CommandError;
use crate::commands::name::VERSION;
use crate::commands::table::{ALL, Command, Kind, Type};

/// The document `mergus schema` prints: the command it names, or every command with
/// `--all`, sorted by name.
///
/// # Errors
///
/// Fails with [`CommandError::Internal`] when the document does not match its contract.
pub(crate) fn document(invocation: &Invocation) -> Result<ValidDocument, CommandError> {
    let chosen: Vec<Command> = match invocation.value("command").and_then(Command::named) {
        Some(command) => vec![command],
        None => ALL.to_vec(),
    };
    let document = MergusCli {
        contract: MergusCli::NAME.to_owned(),
        contract_version: i64::from(MergusCli::VERSION),
        mergus_version: VERSION.to_owned(),
        commands: chosen.into_iter().map(describe).collect(),
    };
    validate(&document).map_err(|error| CommandError::Internal(error.text()))
}

fn describe(command: Command) -> Described {
    Described {
        name: command.name().to_owned(),
        summary: command.summary().to_string(),
        arguments: command
            .arguments()
            .iter()
            .map(|argument| Argument {
                name: argument.name.to_owned(),
                kind: match argument.kind {
                    Kind::Positional => ArgumentKind::Positional,
                    Kind::Option => ArgumentKind::Option,
                    Kind::Flag => ArgumentKind::Flag,
                },
                r#type: match argument.r#type {
                    Type::String => ArgumentType::String,
                    Type::Integer => ArgumentType::Integer,
                    Type::Selection => ArgumentType::Selection,
                    Type::Boolean => ArgumentType::Boolean,
                },
                required: argument.required,
                repeatable: argument.repeatable,
                default: argument.default.map(str::to_owned),
                values: (!argument.values.is_empty()).then(|| {
                    argument
                        .values
                        .iter()
                        .map(|value| (*value).to_owned())
                        .collect()
                }),
            })
            .collect(),
        exit_codes: command
            .exit_codes()
            .iter()
            .copied()
            .map(i64::from)
            .collect(),
        json: command.json(),
        dry_run: command.dry_run(),
    }
}
