//! MG-REQ-1002: the secrets of a command line are not shown.

use mergus_contracts::Text;
use mergus_security::{Hidden, argument, arguments};

const HIDDEN: &str = "<hidden>";

/// What `args` show.
fn shown(args: &[&str]) -> Vec<String> {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    arguments(&args)
}

#[test]
fn mg_req_1002_an_argument_keeps_what_names_its_secret() {
    let url = "postgres://u:hunter2@h/db";
    for (name, value) in [
        ("country=", url),
        ("country=a=", url),
        ("db_password=", "hunter2"),
        ("DB_PASSWORD=", "\"hunter2\""),
        ("db_password=", "a=hunter2"),
    ] {
        let (given, hidden) = (format!("{name}{value}"), format!("{name}{HIDDEN}"));
        assert_eq!(shown(&["--param", &given]), ["--param", &hidden]);
        let inline = format!("--param={given}");
        assert_eq!(shown(&[&inline]), [format!("--param={hidden}")]);
        assert_eq!(argument(&given), hidden);
    }
    assert_eq!(
        shown(&["--db-password", "hunter2"]),
        ["--db-password", HIDDEN]
    );
    for kept in [
        ["--param", "country=\"PE\""],
        ["--param", "url=https://example.com/a?b=c@d"],
        ["--param", "note=the db_password=ten"],
        ["--param", "=db_password"],
        ["erp_token", "orders"],
        ["--db-password=hunter", "orders"],
    ] {
        assert_eq!(shown(&kept)[1], kept[1]);
    }
}

#[test]
fn mg_req_1002_a_text_loses_the_secret_and_nothing_else() {
    let hidden = |args: &[&str]| {
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        Hidden::of(&args)
    };
    assert!(hidden(&["ls", "orders"]).is_empty());
    let secrets = hidden(&["ls", "a://u:hunter2@h"]);
    assert!(!secrets.is_empty());
    let text = secrets.hide("no `a://u:hunter2@h`, hunter2.");
    assert_eq!(text, format!("no `{HIDDEN}`, {HIDDEN}."));
    // A longer word is not the secret, before it or after.
    for kept in ["ahunter2", "hunter2b", "ahunter2b", "hunter"] {
        assert_eq!(secrets.hide(kept), kept);
    }
    assert_eq!(secrets.hide("-hunter2-"), format!("-{HIDDEN}-"));
    // The names made of it are hidden too.
    let named = hidden(&["new", "model", "a://u:Hunter-2@h"]);
    assert!(!named.hide("use `hunter_2`").contains("hunter"));
    let text = secrets.text(&Text::verbatim("the hunter2"));
    assert_eq!(text, Text::verbatim(format!("the {HIDDEN}")));
}
