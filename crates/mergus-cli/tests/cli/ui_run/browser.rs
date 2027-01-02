//! The browser of a test: it starts `mergus ui`, opens the address it prints and asks what a page
//! asks.

use arrow::array::AsArray;
use std::path::{Path, PathBuf};
use std::time::Duration;

use mergus_ports::real::{RealClock, RealFileSystem, RealNetwork, RealSpawner};
use mergus_ports::{
    Child, Clock as _, FileSystem as _, HttpRequest, HttpResponse, Network as _, ProcessCommand,
    Spawner as _, sql,
};
use serde_json::Value;

use crate::support::{declare, operations_of, work_of, write};
use mergus_sim::WrittenModel;

/// A project with one model and no zone: its runs publish nothing and need no extension.
pub fn project(name: &str) -> PathBuf {
    let name = format!("mergus-cli-{name}");
    let root = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), &name).join("project");
    write(&root.join("code/project.toml"), "name = \"shop\"\n");
    let orders = "SELECT 1 AS id\n";
    let orders = WrittenModel::sql("intermediate.orders", &[], &["id: int32"], orders);
    declare(&root, &[orders]);
    root
}

/// Waits until `found` gives something.
pub fn until<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
    let clock = RealClock::new();
    let start = clock.monotonic().elapsed();
    loop {
        if let Some(found) = found() {
            return found;
        }
        let waited = clock.monotonic().elapsed().saturating_sub(start);
        assert!(waited < Duration::from_secs(60), "no {what}");
        clock.sleep(Duration::from_millis(50));
    }
}

/// The JSON lines of the file at `path`; none when it is not there.
pub fn lines(path: &Path) -> Vec<Value> {
    let bytes = RealFileSystem.read(path).unwrap_or_default();
    let text = String::from_utf8(bytes).unwrap();
    text.lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// A server that runs, and the browser that opened its address.
pub struct Ui {
    child: Box<dyn Child>,
    /// What it writes, on standard output and standard error.
    pub output: PathBuf,
    /// Its address, without the token.
    pub address: String,
    pub cookie: String,
}

impl Ui {
    /// Starts `mergus ui --json --no-open` with `args` in `root` and opens its address.
    pub fn start(root: &Path, args: &[&str]) -> Self {
        let output = root.with_file_name(format!("ui-{}.jsonl", args.len()));
        let all = ["ui", "--json", "--no-open"].iter().chain(args);
        let command = ProcessCommand {
            program: env!("CARGO_BIN_EXE_mergus").to_owned(),
            args: all.map(|arg| (*arg).to_owned()).collect(),
            current_dir: Some(root.to_path_buf()),
            ..ProcessCommand::default()
        };
        let child = RealSpawner.detach(&command, Some(&output)).unwrap();
        let document = until("address", || lines(&output).into_iter().next());
        assert_eq!(document["contract"], "mergus_ui", "{document}");
        let full = document["address"].as_str().unwrap();
        let (address, token) = full.split_once('#').unwrap();
        let mut ui = Self {
            child,
            output,
            address: address.to_owned(),
            cookie: String::new(),
        };
        let body = format!("{{\"token\":\"{token}\"}}");
        let answer = ui.post("api/v1/session", &[], &body);
        assert_eq!(answer.status, 204);
        let set = header(&answer, "set-cookie").unwrap();
        ui.cookie = set.split(';').next().unwrap().to_owned();
        ui
    }

    pub fn ask(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> HttpResponse {
        let cookie = ("Cookie", self.cookie.as_str());
        let headers = headers.iter().chain([&cookie]);
        let request = HttpRequest {
            method: method.to_owned(),
            url: format!("{}{path}", self.address),
            headers: headers
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            body: body.as_bytes().to_vec(),
        };
        RealNetwork::new().http(&request).unwrap()
    }

    pub fn post(&self, path: &str, headers: &[(&str, &str)], body: &str) -> HttpResponse {
        let own = [
            ("X-Mergus-Request", "1"),
            ("Content-Type", "application/json"),
        ];
        self.ask("POST", path, &[&own, headers].concat(), body)
    }

    /// Asks for a run and gives its `run_id`.
    pub fn run(&self, headers: &[(&str, &str)]) -> String {
        let answer = self.post("api/v1/actions/run", headers, "{}");
        let text = String::from_utf8(answer.body).unwrap();
        assert_eq!(answer.status, 202, "{text}");
        let body: Value = serde_json::from_str(&text).unwrap();
        body["run_id"].as_str().unwrap().to_owned()
    }

    /// Presses Ctrl-C and checks that it ends well. On Windows a program cannot press it for
    /// another, which is ended at once.
    pub fn interrupt(mut self) {
        self.child.interrupt().unwrap();
        let code = until("end", || self.child.try_wait().unwrap());
        if cfg!(unix) {
            assert_eq!(code, Some(0));
        }
    }
}

/// The value of the header `name`.
pub fn header<'a>(answer: &'a HttpResponse, name: &str) -> Option<&'a str> {
    let mut headers = answer.headers.iter();
    let found = headers.find(|(known, _)| known.eq_ignore_ascii_case(name))?;
    Some(&found.1)
}

/// The entry of `run_id` in the audit log of the project at `root`, once the run wrote
/// everything: the lock of its journal goes last (MG-REQ-1102.6).
pub fn audited(root: &Path, run_id: &str) -> Value {
    let entry = until("audit entry", || {
        let file = root.join("mergus/operations/operations.sqlite");
        RealFileSystem.exists(&file).unwrap().then_some(())?;
        let mut operations = operations_of(root);
        let read = sql!("SELECT line FROM operations.main.audit_log");
        let batches = operations.query_arrow(&read, &[]).ok()?;
        let lines = batches.iter().flat_map(|batch| {
            let lines = batch.column(0).as_string::<i32>().iter().flatten();
            lines.map(|line| serde_json::from_str::<Value>(line).unwrap())
        });
        let mut found = lines.filter(|entry| entry["run_id"] == run_id);
        found.next()
    });
    let lock = work_of(root).join("journal").join(format!("{run_id}.lock"));
    until("end of the run", || {
        (!RealFileSystem.exists(&lock).unwrap()).then_some(())
    });
    entry
}

/// Waits until no process is in the project at `root`, which is removed when the test ends.
/// Windows neither moves nor removes the folder that a process is in.
pub fn left(root: &Path) {
    let moved = root.with_file_name("left");
    until("free folder", || {
        RealFileSystem.rename_dir(root, &moved).ok()
    });
    RealFileSystem.rename_dir(&moved, root).unwrap();
}
