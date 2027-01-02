//! The command API: the same request gives the same result by every way in, and what a person
//! answers reaches the command (MG-REQ-0116).

include!("example.rs");

/// What the person of a test answers, and to what.
struct Scripted {
    asked: Asked,
    answer: Answer,
}

impl Person for Scripted {
    fn can_answer(&self, asked: Asked) -> bool {
        asked == self.asked
    }

    fn answer(&self, _: Asked, _: &CancelToken) -> Answer {
        self.answer.clone()
    }
}

/// An edge that keeps the events it hears, and shows every command as `shown`.
#[derive(Default)]
struct Keeping<'a> {
    /// The clock on which it takes two seconds to hear the first message.
    slow: Option<&'a dyn mergus_ports::Clock>,
    events: Vec<serde_json::Value>,
    replayed: Option<Transcript>,
}

impl Listener for Keeping<'_> {
    fn hear(&mut self, message: Message<'_>) -> Result<(), CommandError> {
        if let Some(clock) = self.slow.take() {
            clock.sleep(std::time::Duration::from_secs(2));
        }
        if let Message::Event(event) = message {
            self.events.push(event.value().clone());
        }
        Ok(())
    }

    fn transcript(&mut self) -> Transcript {
        Transcript {
            stdout: "shown".to_owned(),
            stderr: String::new(),
        }
    }

    fn replay(&mut self, transcript: &Transcript) -> Result<(), CommandError> {
        self.replayed = Some(transcript.clone());
        Ok(())
    }
}

/// `line`, split at its spaces.
fn words(line: &str) -> Vec<String> {
    line.split(' ').map(str::to_owned).collect()
}

/// Calls `example` as [`on_a_project`] does, with a person who gives `answer` to `asked`.
fn answering(
    asked: Asked,
    answer: Answer,
    example: impl FnOnce(&Ports<'_>, &Call<'_>, &mut Events),
) {
    on_a_project(|ports, call, listener| {
        let person = Scripted { asked, answer };
        let call = Call {
            person: Some(&person),
            ..call.clone()
        };
        example(ports, &call, listener);
    });
}

#[test]
fn mg_req_0116_a_function_and_its_words_give_the_same_events_and_result() {
    let mut heard = Vec::new();
    on_a_project(|ports, call, listener| {
        let request = NewModelRequest::new([
            Argument::Positional("customers"),
            Argument::Flag("--dry-run"),
        ])
        .unwrap();
        let done = new_model(ports, call, &request, listener).unwrap();
        heard.push((format!("{:?}", done.outcome), listener.0.clone()));
    });
    on_a_project(|ports, call, listener| {
        let done = perform(
            ports,
            call,
            &words("new model customers --dry-run"),
            listener,
        );
        heard.push((format!("{:?}", done.unwrap().outcome), listener.0.clone()));
    });
    assert_eq!(heard[0], heard[1]);
    assert_eq!(heard[0].1, ["\"run_started\"", "\"run_finished\""]);
}

#[test]
fn mg_req_1354_1_the_version_is_a_command_of_no_project() {
    on_a_project(|ports, call, listener| {
        for line in ["--version", "--json --version"] {
            let done = perform(ports, call, &words(line), listener).unwrap();
            assert!(
                matches!(done.outcome, Some(Outcome::Version { .. })),
                "{line}"
            );
        }
        let done = perform(ports, call, &words("run --help"), listener).unwrap();
        let Some(Outcome::Help(help)) = done.outcome else {
            panic!("no help");
        };
        let help = help.render(Language::English);
        assert!(help.starts_with("Usage: mergus run "), "{help}");
        assert!(perform(ports, call, &words("ls --version"), listener).is_err());
        assert!(listener.0.len() == 2, "{:?}", listener.0);
    });
}

#[test]
fn mg_req_0116_1_a_request_names_only_its_command() {
    let other = ScheduleRequest::new([Argument::Positional("pause")]).unwrap_err();
    assert_eq!(other.code(), "MG-1301");
    let request = SchedulePauseRequest::new([Argument::Option("--env", "prod")]).unwrap();
    assert_eq!(request.words(), ["schedule", "pause", "--env=prod"]);
}

#[test]
fn mg_req_0116_1_a_stopped_command_gives_its_first_error() {
    on_a_project(|ports, call, listener| {
        let stopped = perform(ports, call, &words("validat"), listener).unwrap_err();
        let error = stopped.error().unwrap().clone();
        assert_eq!((stopped.0.exit_code, error.code), (1, "MG-1301"));
        assert_eq!(stopped.to_string(), format!("MG-1301: {}", error.message));
        assert!(stopped.0.run_id.is_some());
    });
    let cancelled = Stopped(Box::default());
    assert!(cancelled.error().is_none());
    assert_eq!(cancelled.to_string(), "the command ended with exit code 0");
}

#[test]
fn mg_req_0116_2_a_person_gives_the_choices_of_init() {
    let place = |ports: &Ports<'_>| {
        let old = Path::new("/work/shop/code/project.toml");
        ports.files.remove_file(old).unwrap();
        old
    };
    let name = Answer::Text("bakery".to_owned());
    answering(Asked::Choice, name, |ports, call, listener| {
        let written = place(ports);
        let request = InitRequest::new([
            Argument::Option("--catalog-secret", "sqlite"),
            Argument::Option("--data", "warehouse/data"),
            Argument::Option("--encrypted", "false"),
        ])
        .unwrap();
        init(ports, call, &request, listener).unwrap();
        let text = String::from_utf8(ports.files.read(written).unwrap()).unwrap();
        assert!(text.contains("name = \"bakery\""), "{text}");
    });
    // One that answers only secrets is not asked: the defaults are taken.
    let name = Answer::Text("bakery".to_owned());
    answering(Asked::Secret, name, |ports, call, listener| {
        let written = place(ports);
        let request = InitRequest::new([]).unwrap();
        init(ports, call, &request, listener).unwrap();
        let text = String::from_utf8(ports.files.read(written).unwrap()).unwrap();
        assert!(text.contains("name = \"shop\""), "{text}");
    });
}

#[test]
fn mg_req_0116_2_a_secret_is_given_with_or_without_a_question() {
    for asked in [Asked::Secret, Asked::Confirmation] {
        let value = Answer::Text("hunter2".to_owned());
        answering(asked, value, |ports, call, listener| {
            let request = SecretSetRequest::new([Argument::Positional("shop_password")]).unwrap();
            secret_set(ports, call, &request, listener).unwrap();
            let stored = ports.keychain.get("mergus", "shop_password").unwrap();
            assert!(stored.is_some());
        });
    }
    answering(Asked::Secret, Answer::Nothing, |ports, call, listener| {
        let request = SecretSetRequest::new([Argument::Positional("shop_password")]).unwrap();
        let stopped = secret_set(ports, call, &request, listener).unwrap_err();
        assert_eq!(stopped.error().unwrap().code, "MG-1001");
    });
}

#[test]
fn mg_req_1313_a_key_keeps_what_the_edge_showed() {
    on_a_project(|ports, call, _| {
        let arguments = [
            Argument::Positional("customers"),
            Argument::Option("--idempotency-key", "k1"),
        ];
        let request = NewModelRequest::new(arguments).unwrap();
        let mut first = Keeping {
            slow: Some(ports.clock),
            ..Keeping::default()
        };
        let made = new_model(ports, call, &request, &mut first).unwrap();
        assert!(made.run_id.is_some());
        assert_eq!(first.events[1]["duration_ms"], 2000);

        // Its record says when it was made, from which its 24 hours count.
        let cache = Path::new("/home/ana/.cache/mergus");
        let work = mergus_project::work_folder(cache, Path::new("/work/shop"));
        let records = ports.files.list_dir(&work.join("idempotency")).unwrap();
        let record = records
            .iter()
            .find(|path| path.extension().is_some_and(|it| it == "json"));
        let record = ports.files.read(record.unwrap()).unwrap();
        let record: serde_json::Value = serde_json::from_slice(&record).unwrap();
        assert_eq!(record["created_unix_seconds"], 1_795_389_316_i64);

        // The same call again runs nothing: the edge shows what it showed.
        let mut second = Keeping::default();
        let again = new_model(ports, call, &request, &mut &mut second).unwrap();
        assert!(again.run_id.is_none() && second.events.is_empty());
        assert_eq!(second.replayed, Some(Listener::transcript(&mut &mut first)));

        // It does so for 24 hours, and then runs again: here, on the model that exists.
        let day = std::time::Duration::from_secs(24 * 3600);
        ports.clock.sleep(day);
        assert!(new_model(ports, call, &request, &mut second).is_ok());
        ports.clock.sleep(std::time::Duration::from_secs(1));
        let stopped = new_model(ports, call, &request, &mut second).unwrap_err();
        assert!(
            stopped
                .error()
                .unwrap()
                .message
                .to_string()
                .contains("customers")
        );
    });
}

#[test]
fn mg_req_1316_6_words_that_need_others_say_which() {
    on_a_project(|ports, call, listener| {
        for (line, needs) in [
            ("run status r --timeout 1s", "--wait"),
            ("lineage orders", "--upstream"),
            ("schema", "command"),
        ] {
            let stopped = perform(ports, call, &words(line), listener).unwrap_err();
            let error = stopped.error().unwrap();
            assert!(
                error.message.to_string().contains(needs),
                "{line}: {}",
                error.message
            );
        }
        for (line, says) in [
            ("explain", "`explain` needs the argument `argument`"),
            ("ls --quiet --verbose", "`--quiet`"),
        ] {
            let stopped = perform(ports, call, &words(line), listener).unwrap_err();
            let error = stopped.error().unwrap();
            assert!(
                error.message.to_string().contains(says),
                "{line}: {}",
                error.message
            );
        }
        // A run status without `--timeout`, or with both, and another command are whole.
        for line in ["run status r", "run status r --wait --timeout 1s", "ls"] {
            let ended = perform(ports, call, &words(line), listener);
            let code = ended.err().and_then(|it| Some(it.error()?.code.to_owned()));
            assert_ne!(code.as_deref(), Some("MG-1301"), "{line}");
        }
    });
}

/// What an argument cannot be, and what cannot go together.
#[test]
fn mg_req_0297_words_that_cannot_be_are_refused() {
    on_a_project(|ports, call, listener| {
        for (line, says) in [
            ("run --max-wall-time 1x", "`--max-wall-time`"),
            ("audit orders --at yesterday", "`--at`"),
            ("run status r --wait --timeout 1x", "`--timeout`"),
            ("ls orders --parameters", "`--parameters`"),
            ("new model days --sql --py", "`--py`"),
            ("lineage orders --upstream --downstream", "`--downstream`"),
            ("schema run --all", "`--all`"),
        ] {
            let stopped = perform(ports, call, &words(line), listener).unwrap_err();
            let error = stopped.error().unwrap();
            assert_eq!(error.code, "MG-1301", "{line}: {}", error.message);
            assert!(
                error.message.to_string().contains(says),
                "{line}: {}",
                error.message
            );
        }
    });
}

#[test]
fn mg_req_1354_2_a_command_works_on_the_project_of_its_file() {
    on_a_project(|ports, call, listener| {
        let elsewhere = Path::new("/work/shop/bakery");
        let toml = elsewhere.join("code/project.toml");
        ports.files.create_dir_all(toml.parent().unwrap()).unwrap();
        ports.files.write(&toml, b"name = \"bakery\"\n").unwrap();
        for (line, code) in [
            ("new model days --project bakery", None),
            ("new model weeks --project /elsewhere", Some("MG-1320")),
        ] {
            let ended = perform(ports, call, &words(line), listener);
            let found = ended.err().map(|it| it.error().unwrap().code);
            assert_eq!(found, code, "{line}");
        }
        let written = |path: &str| ports.files.exists(Path::new(path)).unwrap();
        assert!(written("/work/shop/bakery/code/models/days.sql"));
        assert!(!written("/work/shop/code/models/days.sql"));
    });
}

/// A forced schema gate has a reason of 1 to 500 characters.
#[test]
fn mg_req_0233_1_a_forced_gate_has_a_reason() {
    on_a_project(|ports, call, listener| {
        let longest = "n".repeat(500);
        let too_long = "n".repeat(501);
        for (reason, forced, is_refused) in [
            (Some("agreed"), false, true),
            (None, true, true),
            (Some(""), true, true),
            (Some(" "), true, true),
            (Some(too_long.as_str()), true, true),
            (Some(longest.as_str()), true, false),
        ] {
            let mut line = words("run nothing");
            line.extend(reason.map(|reason| format!("--reason={reason}")));
            line.extend(forced.then(|| "--force-schema".to_owned()));
            let stopped = perform(ports, call, &line, listener).unwrap_err();
            let code = stopped.error().unwrap().code;
            assert_eq!(code == "MG-1301", is_refused, "{line:?}: {code}");
        }
    });
}

/// The machine the process runs on has a DuckDB when its user has a cache directory.
#[test]
fn mg_req_0116_this_machine_has_its_database() {
    use mergus_ports::Environment;
    use mergus_ports::real::RealEnvironment;

    let has_database = on_this_machine(|ports| ports.database.is_some());
    assert_eq!(has_database, RealEnvironment.cache_dir().is_some());
}
