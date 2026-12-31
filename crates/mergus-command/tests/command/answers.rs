//! The answers of the requests given a key (MG-REQ-1313).

use std::path::{Path, PathBuf};
use std::time::Duration;

use mergus_command::answers::{Answer, Answers, Claim, Found, RecordError};
use mergus_command::args::{Invocation, parse};
use mergus_ports::{FileSystem as _, PortError, Timestamp};
use mergus_sim::{ClockFaults, SimClock, SimFileSystem, SimRandom};

const FOLDER: &str = "/work/idempotency";
const START: i128 = 1_800_000_000_000_000_000;

/// The request of `words`.
#[cfg(test)]
fn asked(words: &[&str]) -> Invocation {
    let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
    parse(&words).unwrap()
}

/// The claim of `found`, which must be one.
#[cfg(test)]
fn claimed(found: Result<Found, RecordError>) -> Claim {
    match found {
        Ok(Found::Claimed(claim)) => claim,
        found => panic!("{found:?}"),
    }
}

#[test]
fn mg_req_1313_the_same_arguments_get_the_same_answer_for_a_day() {
    let files = SimFileSystem::new();
    let clock = SimClock::new(7, Timestamp::from_unix_nanos(START), ClockFaults::default());
    let answers = Answers {
        files: &files,
        clock: &clock,
        random: &SimRandom::new(7),
        folder: Path::new(FOLDER),
    };
    let first = asked(&["run", "gold.a", "--env", "dev", "--idempotency-key", "k"]);
    let answer = Answer {
        stdout: "out".to_owned(),
        stderr: "err".to_owned(),
        exit_code: 10,
    };
    let claim = claimed(answers.find(&first));
    // Until it ends, the key is held.
    assert_eq!(answers.find(&first), Ok(Found::Held));
    answers.keep(&claim, &first, &answer).unwrap();
    assert_eq!(answers.find(&first), Ok(Found::Answer(answer.clone())));
    // What changes no result, and the order, do not count.
    let again = [
        "run",
        "--env=dev",
        "--lang",
        "es",
        "--retries-left",
        "1",
        "--project",
        "/p",
        "gold.a",
        "--idempotency-key",
        "k",
    ];
    assert_eq!(
        answers.find(&asked(&again)),
        Ok(Found::Answer(answer.clone()))
    );
    let other = asked(&["run", "gold.b", "--env", "dev", "--idempotency-key", "k"]);
    assert_eq!(answers.find(&other), Ok(Found::Conflict));

    // 24 hours after, it still answers; a second more and the key is free.
    clock.advance(Duration::from_secs(24 * 3600));
    assert_eq!(answers.find(&first), Ok(Found::Answer(answer)));
    clock.advance(Duration::from_secs(1));
    let claim = claimed(answers.find(&other));
    assert_eq!(answers.find(&first), Ok(Found::Conflict));
    // A released key runs again.
    answers.release(&claim).unwrap();
    claimed(answers.find(&first));
}

#[test]
fn mg_req_1313_2_a_key_that_cannot_be_decided_runs_nothing() {
    let files = SimFileSystem::new();
    let clock = SimClock::new(7, Timestamp::from_unix_nanos(START), ClockFaults::default());
    let folder = Path::new(FOLDER);
    let answers = Answers {
        files: &files,
        clock: &clock,
        random: &SimRandom::new(7),
        folder,
    };
    let request = asked(&["run", "--idempotency-key", "k"]);
    let claim = claimed(answers.find(&request));
    let names = files.list_dir(folder).unwrap();
    let path = |extension: &str| {
        let is = |path: &&PathBuf| path.extension().is_some_and(|it| it == extension);
        names.iter().find(is).unwrap().clone()
    };
    // Another request decides about the same key.
    let lock = files.lock(&path("lock")).unwrap().unwrap();
    assert_eq!(answers.find(&request), Ok(Found::Held));
    drop(lock);
    // A record that is not one of these is replaced.
    files.write(&path("json"), b"?").unwrap();
    claimed(answers.find(&request));
    answers.release(&claim).unwrap();
    let gone = answers.release(&claim).unwrap_err();
    let RecordError::Unwritable(at, PortError::NotFound(_)) = gone else {
        panic!("{gone:?}");
    };
    assert_eq!(at, path("json"));
    // A folder in the place of the record.
    files.create_dir_all(&path("json")).unwrap();
    let unreadable = answers.find(&request);
    assert!(
        matches!(unreadable, Err(RecordError::Unreadable(_))),
        "{unreadable:?}"
    );
}
