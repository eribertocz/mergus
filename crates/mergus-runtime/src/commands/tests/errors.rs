//! Every error of the commands has a code of the catalog.

use mergus_command::UsageError;
use mergus_contracts::Text;
use mergus_project::ProjectError;

use crate::CommandError;
use crate::commands::catalog;

#[test]
fn mg_req_0008_every_error_has_code() {
    cli_errors_have_codes();
    scaffolding_errors_have_codes();
    project_codes_are_in_the_catalog();
}

fn cli_errors_have_codes() {
    let errors = [
        CommandError::Usage(UsageError::UnknownCommand {
            given: "valdate".to_owned(),
            closest: "validate",
        }),
        CommandError::Usage(UsageError::UnknownOption {
            given: "--jsn".to_owned(),
            closest: "--json",
        }),
        CommandError::Usage(UsageError::UnexpectedArgument {
            given: "x".to_owned(),
            command: "validate",
        }),
        CommandError::Usage(UsageError::MissingCommand {
            closest: "validate",
        }),
        CommandError::ProjectNotFound {
            start: "/tmp".to_owned(),
        },
        CommandError::Unreadable(Text::verbatim("`models` was not found")),
        CommandError::Internal(Text::verbatim("broken")),
    ];
    let codes: Vec<&str> = errors.iter().map(CommandError::code).collect();
    assert_eq!(
        codes,
        [
            "MG-1301", "MG-1301", "MG-1301", "MG-1301", "MG-1302", "MG-1303", "MG-1304"
        ]
    );
    for error in &errors {
        assert!(catalog::entry(error.code()).is_some(), "{}", error.code());
        assert!(!error.to_string().is_empty());
    }
}

fn scaffolding_errors_have_codes() {
    let errors = [
        CommandError::InvalidName {
            kind: "model",
            name: "Orders".to_owned(),
            suggestion: "orders".to_owned(),
        },
        CommandError::NameTaken {
            name: "orders".to_owned(),
            path: "code/models/staging/orders.sql".to_owned(),
        },
        CommandError::FileExists {
            path: "code/project.toml".to_owned(),
        },
        CommandError::Unwritable {
            path: "models".to_owned(),
            message: Text::verbatim("read only"),
        },
    ];
    let codes: Vec<&str> = errors.iter().map(CommandError::code).collect();
    assert_eq!(codes, ["MG-1305", "MG-1306", "MG-1307", "MG-1308"]);
    for error in &errors {
        assert!(catalog::entry(error.code()).is_some(), "{}", error.code());
    }
}

fn project_codes_are_in_the_catalog() {
    let project_error = ProjectError::Undeclared {
        path: "code/models/a.sql".to_owned(),
        declaration: String::new(),
        lines: String::new(),
    };
    assert_eq!(project_error.code(), "MG-0662");
    for code in [
        "MG-0317", "MG-0318", "MG-0319", "MG-0320", "MG-0658", "MG-0659", "MG-0660", "MG-0661",
        "MG-0662", "MG-0302", "MG-0303", "MG-0304", "MG-0305", "MG-0306", "MG-0307", "MG-0308",
        "MG-0309",
    ] {
        assert!(catalog::entry(code).is_some(), "{code} has a catalog entry");
    }
}
