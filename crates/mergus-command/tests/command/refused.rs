//! MG-REQ-0297: the command lines that are refused, each with what to write instead.

#![cfg(test)]

use mergus_command::args::{parse, wants_version};
use mergus_command::{Command, Presentation};
use mergus_contracts::Language;

/// The words of `line`, split at its spaces.
fn words(line: &str) -> Vec<String> {
    line.split(' ').map(str::to_owned).collect()
}

/// The error and the hint of `line`, and "" for one that is taken.
fn refused(line: &str) -> String {
    match parse(&words(line)) {
        Ok(_) => String::new(),
        Err(error) => format!("{error} {}", error.hint()),
    }
}

#[test]
fn mg_req_1347_4_arguments_that_exclude_each_other_are_refused() {
    let together = |first, second| {
        format!("`{first}` and `{second}` cannot be used together Remove `{first}` or `{second}`.")
    };
    for (line, expected) in [
        ("new model m --sql --py", together("--sql", "--py")),
        (
            "ls --parameters orders",
            together("--parameters", "selection"),
        ),
        (
            "ls --parameters --exclude=a",
            together("--parameters", "--exclude"),
        ),
        (
            "lineage a --upstream --downstream",
            together("--upstream", "--downstream"),
        ),
        ("schema --all run", together("--all", "command")),
        (
            "migrate --project --rollback",
            together("--project", "--rollback"),
        ),
        ("run --quiet --verbose", together("--quiet", "--verbose")),
        ("new model m --sql", String::new()),
        ("new model m --py", String::new()),
        ("ls --parameters", String::new()),
        ("migrate --project", String::new()),
        ("lineage a --upstream", String::new()),
        ("lineage a --downstream", String::new()),
        ("schema --all", String::new()),
        ("schema run", String::new()),
    ] {
        assert_eq!(refused(line), expected, "{line}");
    }
}

#[test]
fn mg_req_0297_an_argument_that_is_missing_is_named() {
    for (line, expected) in [
        (
            "schema",
            "`schema` needs the argument `command` Name a command, or give `--all`.",
        ),
        (
            "lineage a",
            "`lineage` needs the argument `--upstream` Give `--upstream` or `--downstream`.",
        ),
        (
            "run status 0190 --timeout=5m",
            "`run status` needs the argument `--wait` Give `--wait`.",
        ),
        ("run status 0190 --timeout=5m --wait", ""),
        (
            "promote",
            "`promote` needs the argument `environment` Give `environment`.",
        ),
    ] {
        assert_eq!(refused(line), expected, "{line}");
    }
}

#[test]
fn mg_req_0359_a_value_that_is_not_allowed_names_the_closest() {
    assert_eq!(
        refused("init --profile=locla"),
        "`locla` is not a value of `--profile` Use `local`."
    );
    assert_eq!(refused("init --profile=local"), "");
}

#[test]
fn mg_req_0718_1_a_limit_has_its_format() {
    let taken = |option: &str, value: &str| {
        let command = if option == "--limit" || option == "--offset" {
            "preview m"
        } else {
            "run"
        };
        refused(&format!("{command} {option}={value}")).is_empty()
    };
    for (option, value, expected) in [
        ("--max-wall-time", "30m", true),
        ("--max-wall-time", "30", false),
        ("--max-rows-written", "1000", true),
        ("--max-rows-written", "0", false),
        ("--max-bytes-scanned", "1000", true),
        ("--max-bytes-scanned", "1k", false),
        ("--retries-left", "0", true),
        ("--retries-left", "-1", false),
        ("--retries-left", "", false),
        ("--limit", "0", true),
        ("--limit", "+3", false),
        ("--offset", "12", true),
        ("--offset", "x", false),
    ] {
        assert_eq!(taken(option, value), expected, "{option} {value}");
    }
    assert!(refused("run status 0190 --wait --timeout=soon").contains("`soon`"));
}

#[test]
fn mg_req_0680_1_a_count_is_its_digits() {
    use mergus_command::values::count;
    assert_eq!(count("0"), Some(0));
    assert_eq!(count("250"), Some(250));
    assert_eq!(count("+3"), None);
    assert_eq!(count(""), None);
    assert_eq!(count("99999999999999999999"), None);
}

#[test]
fn mg_req_0233_1_a_forced_run_gives_its_reason() {
    let forced = |reason: &str| {
        let line = ["run", "--force-schema", &format!("--reason={reason}")].map(str::to_owned);
        parse(&line).map_err(|error| error.to_string())
    };
    assert!(forced("a new column").is_ok());
    assert!(forced(&"é".repeat(500)).is_ok());
    let wrong = "the reason of `--reason` must hold text of at most 500 characters";
    assert_eq!(forced(&"é".repeat(501)).unwrap_err(), wrong);
    assert_eq!(forced(" ").unwrap_err(), wrong);
    assert_eq!(forced("").unwrap_err(), wrong);
    assert!(refused("run --force-schema").contains("needs the argument `--reason`"));
    assert!(refused("run --reason=x").contains("needs the argument `--force-schema`"));
}

#[test]
fn mg_req_1123_1_the_time_of_an_audit_has_an_offset() {
    use mergus_command::values::instant;
    let second = 1_000_000_000;
    assert_eq!(instant("1970-01-01T00:00:01Z"), Some(second));
    assert_eq!(instant("1970-01-01t00:00:01z"), Some(second));
    assert_eq!(instant("1970-01-01T02:03:01+02:03"), Some(second));
    assert_eq!(instant("1969-12-31T18:29:01-05:31"), Some(second));
    assert_eq!(instant("1970-01-01T23:59:00+23:59"), Some(0));
    for wrong in [
        "1970-01-01T00:00:01",
        "1970-01-01T00:00:01+24:00",
        "1970-01-01T00:00:01+01:60",
        "1970-01-01T00:00:01+1:000",
        "1970-01-01T00:00:01+0a:00",
        "1970-01-01T00:00:01*01:00",
        "Z",
        "",
    ] {
        assert_eq!(instant(wrong), None, "{wrong}");
    }
    assert!(refused("audit sales --at=yesterday").contains("RFC 3339"));
    assert_eq!(refused("audit sales --at=2026-01-02T03:04:05Z"), "");
}

/// MG-REQ-1123.1: with `--at`, the word after `audit` is a table, whatever its name.
#[test]
fn mg_req_1123_1_a_table_named_verify_is_audited() {
    let command = |line: &str| parse(&words(line)).unwrap().command;
    let time = "2026-01-02T03:04:05Z";
    assert_eq!(command("audit verify"), Command::AuditVerify);
    assert_eq!(command("audit verify --json"), Command::AuditVerify);
    assert_eq!(
        command(&format!("audit verify --at={time}")),
        Command::Audit
    );
    assert_eq!(
        command(&format!("audit verify --at {time}")),
        Command::Audit
    );
    assert_eq!(command("schedule pause"), Command::SchedulePause);
}

/// MG-REQ-0116.1: each kind of argument of a request is one word of the command line.
#[test]
fn mg_req_0116_1_each_kind_of_argument_is_written() {
    use mergus_command::Argument;
    use mergus_command::request::checked;
    let given = [
        Argument::Positional("orders"),
        Argument::Option("--env", "dev"),
        Argument::Flag("--quiet"),
    ];
    let written = checked(Command::Run, given).unwrap();
    assert_eq!(written, ["run", "orders", "--env=dev", "--quiet"]);
}

#[test]
fn mg_req_1430_1_a_port_is_one_that_a_program_can_have() {
    for port in ["0", "65536", "-1", "http", ""] {
        let refused = refused(&format!("ui --port={port}"));
        assert!(
            refused.contains("Give a port from 1 to 65535"),
            "{port}: {refused}"
        );
    }
    for line in [
        "ui",
        "ui --port 4173 --no-open --lang es --env dev",
        "ui --port 65535",
    ] {
        assert_eq!(refused(line), "", "{line}");
    }
    assert!(refused("ui --lang fr").contains("--lang"));
}

#[test]
fn mg_req_1440_the_manifest_needs_the_address_of_its_host() {
    let base = "ui --manifest --base https://mergus.example.com";
    for line in [
        base.to_owned(),
        format!("{base}:8443/api"),
        format!("{base} --json"),
    ] {
        assert_eq!(refused(&line), "", "{line}");
    }
    assert!(refused("ui --manifest").contains("--base"));
    assert!(refused("ui --base https://a.example").contains("--manifest"));
    assert!(refused(&format!("{base} --port 1")).contains("cannot be used together"));
    for address in [
        "http://a.example",
        "https://",
        "https://:80",
        "https://a@b",
        "https://a?b",
        "https://a#b",
    ] {
        let refused = refused(&format!("ui --manifest --base {address}"));
        assert!(
            refused.contains("Give an `https` address"),
            "{address}: {refused}"
        );
    }
}

#[test]
fn mg_req_1354_1_the_version_is_asked_for_with_no_command() {
    for line in [
        "--version",
        "--version --json",
        "--json --version",
        "--lang=es --version",
        "--lang es --version",
    ] {
        assert!(wants_version(&words(line)), "{line}");
    }
    for line in [
        "--json",
        "--quiet",
        "ls --version",
        "--version --all",
        "--version --lang=es ls",
    ] {
        assert!(!wants_version(&words(line)), "{line}");
    }
}

#[test]
fn mg_req_1319_1_the_language_is_the_first_value_that_mergus_has() {
    for (line, expected) in [
        ("ls --lang es", Some(Language::Spanish)),
        ("--lang=es ls", Some(Language::Spanish)),
        ("ls --lang fr --lang en", Some(Language::English)),
        ("ls --lang", None),
        ("ls --lang fr", None),
        // Another option that begins as `--lang` does gives no language.
        ("ls --language es", None),
        ("ls es", None),
    ] {
        assert_eq!(Presentation::of(&words(line)).language, expected, "{line}");
    }
}

#[test]
fn mg_req_0359_a_line_without_command_names_its_unknown_option() {
    assert!(refused("--jsn").contains("`--json`"));
    let missing = refused("--json");
    assert!(
        !missing.is_empty() && !missing.contains("--json"),
        "{missing}"
    );
}
