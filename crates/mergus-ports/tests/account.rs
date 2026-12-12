//! MG-REQ-1108.1: the account of the process, read from the system.

use mergus_ports::Environment;
use mergus_ports::real::RealEnvironment;
#[cfg(unix)]
use mergus_ports::real::RealProcess;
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
