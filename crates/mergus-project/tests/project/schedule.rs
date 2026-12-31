//! MG-REQ-0733: `[schedule]` and `[[triggers]]` of `code/project.toml`, and when a `cron` fires.

use std::path::Path;
use std::time::Duration;

use jiff::tz::TimeZone;
use mergus_ports::FileSystem;
use mergus_project::{
    Configuration, Cron, LayoutError, TriggerKind, TriggerLoad, read_configuration, read_loadable,
};
use mergus_sim::SimFileSystem;

const ROOT: &str = "/project";

const SOURCES: [(&str, &str); 6] = [
    (
        "orders",
        "kind = \"database\"\nconnection = { secret = \"erp\" }\n[tables.orders]\nincremental = \"updated_at\"\n",
    ),
    ("drops", "kind = \"files\"\nlocation = \"drops\"\n"),
    (
        "plain",
        "kind = \"database\"\nconnection = { secret = \"erp\" }\n[tables.items]\n",
    ),
    (
        "linked",
        "kind = \"database\"\nmode = \"connect\"\nconnection = { secret = \"erp\" }\n[tables.items]\nincremental = \"at\"\n",
    ),
    (
        "unkept",
        "kind = \"database\"\nraw = false\nconnection = { secret = \"erp\" }\n[tables.items]\nincremental = \"at\"\n",
    ),
    ("api", "kind = \"rest\"\n"),
];

#[cfg(test)]
fn read(project: &str) -> Result<Configuration, LayoutError> {
    let files = SimFileSystem::new();
    let root = Path::new(ROOT);
    files.create_dir_all(&root.join("code/sources"))?;
    files.write(&root.join("code/project.toml"), project.as_bytes())?;
    for (name, text) in SOURCES {
        files.write(
            &root.join(format!("code/sources/{name}.toml")),
            text.as_bytes(),
        )?;
    }
    read_configuration(&files, root)
}

#[cfg(test)]
/// The problems of `project`, which must be every one `MG-0712` in `code/project.toml`.
fn problems(project: &str) -> Vec<(usize, String)> {
    let Err(LayoutError::Invalid(problems)) = read(project) else {
        panic!("accepted:\n{project}");
    };
    problems
        .iter()
        .map(|problem| {
            assert_eq!(problem.code(), "MG-0712", "{problem}");
            assert_eq!(problem.path(), "code/project.toml", "{problem}");
            (
                problem.line().unwrap_or(0),
                problem.key().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

#[test]
fn mg_req_0733_triggers_validated_and_fired() {
    let valid = "name = \"sales\"\n[schedule]\ntime_zone = \"America/Lima\"\npause_after = 5\n\
                 [[triggers]]\nname = \"weekday_morning\"\ncron = \"0 6 * * 1-5\"\n\
                 [[triggers]]\nname = \"new_orders\"\nsource = \"orders\"\nevery = \"5 minutes\"\n\
                 [[triggers]]\nname = \"new_drops\"\nsource = \"drops\"\n";
    let schedule = read(valid).unwrap().schedule();
    assert_eq!(schedule.time_zone_name, "America/Lima");
    assert_eq!(schedule.pause_after, 5);
    assert_eq!(schedule.triggers.len(), 3);
    assert!(matches!(&schedule.triggers[0].kind, TriggerKind::Cron(_)));
    assert_eq!(
        schedule.triggers[1].kind,
        TriggerKind::Source {
            source: "orders".to_owned(),
            every: Duration::from_secs(300)
        }
    );
    assert_eq!(
        schedule.triggers[2].kind,
        TriggerKind::Source {
            source: "drops".to_owned(),
            every: Duration::from_secs(900)
        }
    );
    let defaults = read("name = \"sales\"\n").unwrap().schedule();
    assert_eq!(defaults.time_zone_name, "UTC");
    assert_eq!(defaults.pause_after, 3);
    assert!(defaults.triggers.is_empty());
}

// size: one row per invalid entry of MG-REQ-0733.1 to .4, each with its line and key
#[test]
fn mg_req_0733_invalid_schedule_is_mg_0712() {
    let head = "name = \"sales\"\n";
    let trigger = |body: &str| format!("{head}[[triggers]]\n{body}\n");
    for (project, line, key) in [
        (
            format!("{head}[schedule]\ntime_zone = \"Mars/Base\"\n"),
            3,
            "schedule.time_zone",
        ),
        (
            format!("{head}[schedule]\npause_after = 0\n"),
            3,
            "schedule.pause_after",
        ),
        (
            format!("{head}[schedule]\npause_after = 101\n"),
            3,
            "schedule.pause_after",
        ),
        (
            format!("{head}[schedule]\nzone = \"UTC\"\n"),
            3,
            "schedule.zone",
        ),
        (
            trigger("name = \"a\"\ncron = \"0 6 * *\""),
            4,
            "triggers[0].cron",
        ),
        (
            trigger("name = \"a\"\ncron = \"0  6 * * *\""),
            4,
            "triggers[0].cron",
        ),
        (
            trigger("name = \"a\"\ncron = \"60 * * * *\""),
            4,
            "triggers[0].cron",
        ),
        (
            trigger("name = \"a\"\ncron = \"0 6 * * MON\""),
            4,
            "triggers[0].cron",
        ),
        (
            trigger("name = \"a\"\ncron = \"@daily\""),
            4,
            "triggers[0].cron",
        ),
        (
            trigger("name = \"a\"\ncron = \"5-1 * * * *\""),
            4,
            "triggers[0].cron",
        ),
        (
            trigger("name = \"a\"\ncron = \"*/0 * * * *\""),
            4,
            "triggers[0].cron",
        ),
        (
            trigger("name = \"a\"\ncron = \"0 0 0 * *\""),
            4,
            "triggers[0].cron",
        ),
        (
            trigger("name = \"a\"\ncron = \"0 0 * 13 *\""),
            4,
            "triggers[0].cron",
        ),
        (
            trigger("name = \"a\"\ncron = \"0 0 * * 8\""),
            4,
            "triggers[0].cron",
        ),
        (
            trigger("name = \"a\"\ncron = \"0 6 * * *\"\nevery = \"5 minutes\""),
            5,
            "triggers[0].every",
        ),
        (trigger("name = \"a\""), 3, "triggers[0].name"),
        (trigger("cron = \"0 6 * * *\""), 2, "triggers[0].name"),
        (
            trigger("name = \"A b\"\ncron = \"0 6 * * *\""),
            3,
            "triggers[0].name",
        ),
        (
            trigger("name = \"a\"\ncron = \"0 6 * * *\"\nsource = \"orders\""),
            5,
            "triggers[0].source",
        ),
        (
            trigger("name = \"a\"\nsource = \"order\""),
            4,
            "triggers[0].source",
        ),
        (
            trigger("name = \"a\"\nsource = \"orders\"\nevery = \"30 seconds\""),
            5,
            "triggers[0].every",
        ),
        (
            trigger("name = \"a\"\nsource = \"orders\"\nevery = \"5m\""),
            5,
            "triggers[0].every",
        ),
        (
            trigger("name = \"a\"\nsource = \"plain\""),
            4,
            "triggers[0].source",
        ),
        (
            trigger("name = \"a\"\nsource = \"linked\""),
            4,
            "triggers[0].source",
        ),
        (
            trigger("name = \"a\"\nsource = \"unkept\""),
            4,
            "triggers[0].source",
        ),
        (
            trigger("name = \"a\"\nsource = \"api\""),
            4,
            "triggers[0].source",
        ),
        (
            trigger("name = \"a\"\ncron = \"0 6 * * *\"\nhour = 6"),
            5,
            "triggers[0].hour",
        ),
        (
            trigger("name = \"a\"\ncron = \"0 6 * * *\"\nload = [\"orders\", \"stock\"]"),
            5,
            "triggers[0].load",
        ),
        (
            trigger("name = \"a\"\ncron = \"0 6 * * *\"\nload = \"orders\""),
            5,
            "triggers[0].load",
        ),
        (
            trigger("name = \"a\"\ncron = \"0 6 * * *\"\nload = []"),
            5,
            "triggers[0].load",
        ),
    ] {
        assert_eq!(
            problems(&project),
            vec![(line, key.to_owned())],
            "{project}"
        );
    }
    let twice = format!(
        "{head}[[triggers]]\nname = \"a\"\ncron = \"0 6 * * *\"\n\
         [[triggers]]\nname = \"a\"\ncron = \"0 7 * * *\"\n"
    );
    assert_eq!(problems(&twice), vec![(6, "triggers[1].name".to_owned())]);
    let Err(LayoutError::Invalid(found)) = read(&trigger("name = \"a\"\nsource = \"order\""))
    else {
        panic!("accepted");
    };
    let message = found[0].to_string();
    assert!(message.contains("code/project.toml"), "{message}");
    assert!(message.contains("line 4"), "{message}");
    assert!(message.contains("did you mean `orders`?"), "{message}");
}

#[cfg(test)]
/// The minute that starts at `text`, an RFC 3339 instant, in minutes since the epoch.
fn minute(text: &str) -> i64 {
    text.parse::<jiff::Timestamp>().unwrap().as_second() / 60
}

#[test]
fn mg_req_0733_cron_fires_in_its_time_zone() {
    let utc = TimeZone::UTC;
    let weekdays = Cron::parse("0 6 * * 1-5").unwrap();
    // 2026-12-18 is a Friday, 2026-12-19 a Saturday.
    assert!(weekdays.fires_at(minute("2026-12-18T06:00:00Z"), &utc));
    assert!(!weekdays.fires_at(minute("2026-12-18T06:01:00Z"), &utc));
    assert!(!weekdays.fires_at(minute("2026-12-19T06:00:00Z"), &utc));
    let lima = TimeZone::get("America/Lima").unwrap();
    assert!(weekdays.fires_at(minute("2026-12-18T11:00:00Z"), &lima));
    assert!(!weekdays.fires_at(minute("2026-12-18T06:00:00Z"), &lima));
    // Sunday is 0 and 7.
    let sunday = Cron::parse("0 0 * * 7").unwrap();
    assert!(sunday.fires_at(minute("2026-12-20T00:00:00Z"), &utc));
    assert_eq!(sunday, Cron::parse("0 0 * * 0").unwrap());
    // Both day fields restricted: either matches (the 1st, or a Friday).
    let either = Cron::parse("0 0 1 * 5").unwrap();
    assert!(either.fires_at(minute("2026-12-18T00:00:00Z"), &utc));
    assert!(either.fires_at(minute("2027-01-01T00:00:00Z"), &utc));
    assert!(!either.fires_at(minute("2026-12-17T00:00:00Z"), &utc));
    // One restricted: both must match.
    let both = Cron::parse("0 0 1-7 * *").unwrap();
    assert!(!both.fires_at(minute("2026-12-18T00:00:00Z"), &utc));
    let stepped = Cron::parse("*/20 1-5/2 * * *").unwrap();
    assert!(stepped.fires_at(minute("2026-12-18T03:40:00Z"), &utc));
    assert!(!stepped.fires_at(minute("2026-12-18T02:40:00Z"), &utc));
    let listed = Cron::parse("5,10-12 * * * *").unwrap();
    assert!(listed.fires_at(minute("2026-12-18T03:11:00Z"), &utc));
    assert!(!listed.fires_at(minute("2026-12-18T03:13:00Z"), &utc));
}

#[test]
fn mg_req_0733_daylight_saving_minutes() {
    let new_york = TimeZone::get("America/New_York").unwrap();
    // 2026-03-08: 02:00 to 02:59 local are skipped and never fire.
    let skipped = Cron::parse("30 2 * * *").unwrap();
    let fired: Vec<i64> = (minute("2026-03-08T00:00:00Z")..minute("2026-03-09T00:00:00Z"))
        .filter(|at| skipped.fires_at(*at, &new_york))
        .collect();
    assert!(fired.is_empty());
    // 2026-11-01: 01:00 to 01:59 local happen twice; the first fires, at 05:30 UTC.
    let repeated = Cron::parse("30 1 * * *").unwrap();
    let fired: Vec<i64> = (minute("2026-11-01T00:00:00Z")..minute("2026-11-02T00:00:00Z"))
        .filter(|at| repeated.fires_at(*at, &new_york))
        .collect();
    assert_eq!(fired, vec![minute("2026-11-01T05:30:00Z")]);
}

#[test]
fn mg_req_0733_schedule_keys_document_themselves() {
    let schema: serde_json::Value =
        serde_json::from_str(mergus_project::ConfigKind::Project.schema()).unwrap();
    let schedule = &schema["properties"]["schedule"];
    let trigger = &schema["properties"]["triggers"]["items"];
    let mut nodes = vec![
        ("schedule", schedule),
        ("triggers", &schema["properties"]["triggers"]),
    ];
    for (name, node) in schedule["properties"].as_object().unwrap() {
        nodes.push((name, node));
    }
    for (name, node) in trigger["properties"].as_object().unwrap() {
        nodes.push((name, node));
    }
    for (name, node) in nodes {
        assert!(node["description"].is_string(), "{name}");
        assert!(!node["examples"].as_array().unwrap().is_empty(), "{name}");
        let has_default = !matches!(name, "name" | "cron" | "source" | "load");
        assert_eq!(node.get("default").is_some(), has_default, "{name}");
    }
    assert_eq!(schedule["properties"]["time_zone"]["default"], "UTC");
    assert_eq!(schedule["properties"]["pause_after"]["default"], 3);
    assert_eq!(trigger["properties"]["every"]["default"], "15 minutes");
    // MG-REQ-0385.1: a table's first example is a whole valid table.
    let example = schedule["examples"][0].as_object().unwrap();
    assert!(example.contains_key("time_zone") && example.contains_key("pause_after"));
}

#[test]
fn mg_req_0733_8_a_trigger_says_what_it_loads() {
    let of = |load: &str| {
        let project =
            format!("name = \"sales\"\n[[triggers]]\nname = \"a\"\ncron = \"0 6 * * *\"\n{load}\n");
        let triggers = read(&project).unwrap().schedule().triggers;
        triggers[0].load.clone()
    };
    assert_eq!(of(""), None);
    assert_eq!(of("load = \"all\""), Some(TriggerLoad::All));
    // A connection, or a loaded table with its schema or without, whatever its letters.
    let named = ["plain", "raw.items", "Orders"];
    let named = named.map(str::to_owned).to_vec();
    assert_eq!(
        of("load = [\"plain\", \"raw.items\", \"Orders\"]"),
        Some(TriggerLoad::Named(named))
    );
}

/// An error of a connection sets that one apart; one of the project stops all.
#[test]
fn mg_req_0756_3_a_connection_with_an_error_is_set_apart() {
    let files = SimFileSystem::new();
    let root = Path::new(ROOT);
    files.create_dir_all(&root.join("code/sources")).unwrap();
    let write = |path: &str, text: &str| files.write(&root.join(path), text.as_bytes()).unwrap();
    // A trigger that names a table of the connection with the error is not another error.
    write(
        "code/project.toml",
        "name = \"sales\"\n[[triggers]]\nname = \"a\"\ncron = \"0 6 * * *\"\nload = [\"bank\"]\n",
    );
    let of = |table: &str| {
        format!("kind = \"database\"\nconnection = {{ secret = \"erp\" }}\n[tables.{table}]\n")
    };
    write("code/sources/till.toml", &of("sales"));
    write("code/sources/bank.toml", "kind = \"bank\"\n");
    let found = read_loadable(&files, root).unwrap();
    let names = |found: &mergus_project::Loadable| -> Vec<String> {
        let sources = found.configuration.sources.iter();
        sources.map(|source| source.name.clone()).collect()
    };
    assert_eq!(names(&found), ["till"]);
    assert_eq!(found.broken.keys().collect::<Vec<_>>(), ["bank"]);
    assert_eq!(found.broken["bank"][0].path(), "code/sources/bank.toml");

    // Two connections that give one name to a table: the one that repeats it is set apart.
    write("code/sources/bank.toml", &of("rates"));
    write("code/sources/web.toml", &of("sales"));
    let found = read_loadable(&files, root).unwrap();
    assert_eq!(names(&found), ["bank", "till"]);
    assert_eq!(found.broken.keys().collect::<Vec<_>>(), ["web"]);

    write("code/project.toml", "name = 3\n");
    let Err(LayoutError::Invalid(problems)) = read_loadable(&files, root) else {
        panic!("accepted");
    };
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].path(), "code/project.toml");
}

#[test]
fn mg_req_0552_3_a_day_is_that_of_the_project() {
    let at = "2026-12-19T03:00:00Z".parse::<jiff::Timestamp>().unwrap();
    let day = |zone: &str| {
        let project = format!("name = \"sales\"\n[schedule]\ntime_zone = \"{zone}\"\n");
        read(&project)
            .unwrap()
            .schedule()
            .day_of(at.as_nanosecond())
    };
    assert_eq!(day("UTC").as_deref(), Some("2026-12-19"));
    assert_eq!(day("America/Lima").as_deref(), Some("2026-12-18"));
    assert_eq!(day("Asia/Tokyo").as_deref(), Some("2026-12-19"));
    let schedule = read("name = \"sales\"\n").unwrap().schedule();
    assert_eq!(schedule.day_of(i128::MAX), None);
}
