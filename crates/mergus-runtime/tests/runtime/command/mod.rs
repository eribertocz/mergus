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
        let request = NewModelRequest::new(["customers", "--dry-run"]).unwrap();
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
fn mg_req_0116_1_a_request_names_only_its_command() {
    let other = ScheduleRequest::new(["pause"]).unwrap_err();
    assert_eq!(other.code(), "MG-1301");
    let request = SchedulePauseRequest::new(["--env", "prod"]).unwrap();
    assert_eq!(request.words(), ["schedule", "pause", "--env", "prod"]);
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
    let cancelled = Stopped(Done::default());
    assert!(cancelled.error().is_none());
    assert_eq!(cancelled.to_string(), "the command ended with exit code 0");
}

#[test]
fn mg_req_0116_2_a_person_gives_the_choices_of_init() {
    let place = |ports: &Ports<'_>| {
        let old = Path::new("/work/shop/project.toml");
        ports.files.remove_file(old).unwrap();
        old
    };
    let name = Answer::Text("bakery".to_owned());
    answering(Asked::Choice, name, |ports, call, listener| {
        let written = place(ports);
        let request = InitRequest::new(["--profile", "local", "--location", "gold"]).unwrap();
        init(ports, call, &request, listener).unwrap();
        let text = String::from_utf8(ports.files.read(written).unwrap()).unwrap();
        assert!(text.contains("name = \"bakery\""), "{text}");
    });
    // One that answers only secrets is not asked: the defaults are taken.
    let name = Answer::Text("bakery".to_owned());
    answering(Asked::Secret, name, |ports, call, listener| {
        let written = place(ports);
        let request = InitRequest::new([""; 0]).unwrap();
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
            let request = SecretSetRequest::new(["shop_password"]).unwrap();
            secret_set(ports, call, &request, listener).unwrap();
            let stored = ports.keychain.get("mergus", "shop_password").unwrap();
            assert!(stored.is_some());
        });
    }
    answering(Asked::Secret, Answer::Nothing, |ports, call, listener| {
        let request = SecretSetRequest::new(["shop_password"]).unwrap();
        let stopped = secret_set(ports, call, &request, listener).unwrap_err();
        assert_eq!(stopped.error().unwrap().code, "MG-1001");
    });
}
