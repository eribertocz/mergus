//! MG-REQ-1108.1: the account of the process, read from the system.

use mergus_ports::Environment;
use mergus_ports::real::RealEnvironment;

#[cfg(unix)]
#[test]
fn mg_req_1108_account_is_the_effective_user_of_the_system() {
    // `id -un` reads the user database for the effective user id, as the port must.
    let output = std::process::Command::new("id")
        .arg("-un")
        .env_clear()
        .output()
        .unwrap();
    let expected = String::from_utf8(output.stdout).unwrap().trim().to_owned();
    let account = RealEnvironment.account();
    if output.status.success() {
        assert_eq!(account, expected);
    } else {
        let uid = std::process::Command::new("id").arg("-u").output().unwrap();
        let uid = String::from_utf8(uid.stdout).unwrap().trim().to_owned();
        assert_eq!(account, format!("uid:{uid}"));
    }
}

#[cfg(windows)]
#[test]
fn mg_req_1108_account_is_the_sid_of_the_process_token() {
    let account = RealEnvironment.account();
    assert!(account.starts_with("sid:S-1-"), "{account}");
}
