//! MG-REQ-1108.1: the account of the process, read from the system.

use mergus_ports::real::RealEnvironment;
#[cfg(unix)]
use mergus_ports::real::RealProcess;
use mergus_ports::{Environment, passed_variables};
#[cfg(unix)]
use mergus_ports::{Process, ProcessCommand};

#[cfg(unix)]
#[test]
fn mg_req_1108_account_is_the_effective_user_of_the_system() {
    // `id -un` reads the user database for the effective user id, as the port must.
    let id = |arg: &str| {
        let command = ProcessCommand {
            program: "id".to_owned(),
            args: vec![arg.to_owned()],
            env: vec![("PATH".to_owned(), "/usr/bin:/bin".to_owned())],
            clear_env: true,
            ..ProcessCommand::default()
        };
        let output = RealProcess.run(&command).unwrap();
        (output.code == Some(0))
            .then(|| String::from_utf8(output.stdout).unwrap().trim().to_owned())
    };
    let account = RealEnvironment.account().unwrap();
    match id("-un") {
        Some(name) => assert_eq!(account, name),
        None => assert_eq!(account, format!("uid:{}", id("-u").unwrap())),
    }
}

#[cfg(windows)]
#[test]
fn mg_req_1108_account_is_the_sid_of_the_process_token() {
    let account = RealEnvironment.account().unwrap();
    assert!(account.starts_with("sid:S-1-"), "{account}");
}

/// MG-REQ-1067: a program that needs nothing of the person gets the variables of the list that
/// are set, and no other.
#[test]
fn mg_req_1067_the_variables_passed_are_those_of_the_list() {
    let passed = passed_variables(&RealEnvironment);
    let path = RealEnvironment.var("PATH").unwrap();
    assert!(passed.contains(&("PATH".to_owned(), path)));
    let known = "PATH LANG LC_ALL TZ SYSTEMROOT PROCESSOR_ARCHITECTURE PROCESSOR_ARCHITEW6432 \
                 VIRTUAL_ENV";
    for (name, value) in passed {
        assert!(known.split(' ').any(|it| it == name), "{name}");
        assert_eq!(RealEnvironment.var(&name), Some(value));
    }
}

/// On Unix a variable names the language, which the environment reads apart (MG-REQ-1319.1).
#[cfg(unix)]
#[test]
fn mg_req_1319_1_a_unix_system_names_no_display_language() {
    assert_eq!(RealEnvironment.display_language(), None);
}
