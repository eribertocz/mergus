//! MG-REQ-1209 and MG-REQ-1222 to MG-REQ-1225: an environment that writes to the `prod`
//! store publishes mixed manifests, and `mergus promote` moves the `prod` pointer to them.

mod confirm;
mod model;
mod promote;
mod rollback;
mod store;

use std::path::Path;
use std::sync::Mutex;

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::real::RealDatabase;
use mergus_ports::{
    Database, FileSystem, Keychain, PortError, Process, ProcessCommand, ProcessOutput,
    PythonInstaller, quote_integer, sql,
};
use mergus_runtime::Person;
use mergus_sim::{SimFileSystem, SimKeychain, SimPythonInstaller, SimRandom};
use serde_json::Value;

use super::super::publish::{FakeMenura, lake};
use super::super::{NoInput, OPS_DATABASE, Outcome, ROOT, Setup};
use super::{forget_candidates, manifest_of, with_staging, write};

/// The commit of the first `prod` run, on `main`.
pub(super) const FIRST: &str = "1111111111111111111111111111111111111111";

/// A later commit, on `main` once merged.
pub(super) const SECOND: &str = "2222222222222222222222222222222222222222";

/// What the fake `git` answers.
#[derive(Clone, Debug, Default)]
pub(super) struct Repository {
    /// `HEAD`; `None` outside a Git work tree.
    pub(super) head: Option<&'static str>,
    /// Whether `git status --porcelain` lists a change under the project directory.
    pub(super) dirty: bool,
    /// The commits reachable from `refs/heads/main`.
    pub(super) main: Vec<&'static str>,
    /// The commits reachable from `refs/remotes/origin/release`.
    pub(super) origin_release: Vec<&'static str>,
}

/// `git` answering from a [`Repository`] the test changes, and Menura as [`FakeMenura`];
/// it counts the Menura commands run.
pub(super) struct Git {
    pub(super) repository: Mutex<Repository>,
    pub(super) menura: Mutex<Vec<String>>,
    /// The `model_hash` Menura gives the Ossie model file whose name ends with the first, in
    /// place of [`FakeMenura`]'s.
    pub(super) hashes: Vec<(&'static str, &'static str)>,
}

impl Git {
    /// A work tree whose `HEAD` is [`FIRST`], clean and on `main`.
    pub(super) fn on_main() -> Self {
        Self {
            repository: Mutex::new(Repository {
                head: Some(FIRST),
                dirty: false,
                main: vec![FIRST],
                origin_release: Vec::new(),
            }),
            menura: Mutex::new(Vec::new()),
            hashes: Vec::new(),
        }
    }

    /// Changes what `git` answers.
    pub(super) fn set(&self, change: impl FnOnce(&mut Repository)) {
        change(&mut self.repository.lock().unwrap());
    }

    /// How many Menura commands ran so far.
    pub(super) fn menura_runs(&self) -> usize {
        self.menura.lock().unwrap().len()
    }

    /// The Menura commands run so far, each its arguments joined by spaces.
    pub(super) fn menura_commands(&self) -> Vec<String> {
        self.menura.lock().unwrap().clone()
    }

    /// The answer of `git <args>`.
    fn git(&self, args: &[String]) -> ProcessOutput {
        let repository = self.repository.lock().unwrap().clone();
        let answer = |code: i32, stdout: &str| ProcessOutput {
            code: Some(code),
            stdout: stdout.as_bytes().to_vec(),
            stderr: Vec::new(),
        };
        let Some(head) = repository.head else {
            return answer(128, "");
        };
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        match args.as_slice() {
            ["status", "--porcelain", "--", "."] if repository.dirty => {
                answer(0, " M code/models/x.sql\n")
            }
            ["status", "--porcelain", "--", "."] => answer(0, ""),
            ["rev-parse", "--verify", "HEAD"] => answer(0, &format!("{head}\n")),
            ["merge-base", "--is-ancestor", commit, "refs/heads/main"]
                if repository.main.contains(commit) =>
            {
                answer(0, "")
            }
            [
                "merge-base",
                "--is-ancestor",
                commit,
                "refs/remotes/origin/release",
            ] if repository.origin_release.contains(commit) => answer(0, ""),
            ["merge-base", "--is-ancestor", ..] => answer(1, ""),
            _ => answer(129, ""),
        }
    }
}

impl Process for Git {
    fn run(&self, command: &ProcessCommand) -> Result<ProcessOutput, PortError> {
        if command.program == "git" {
            return Ok(self.git(&command.args));
        }
        self.menura.lock().unwrap().push(command.args.join(" "));
        let mut output = FakeMenura.run(command)?;
        let model = command
            .args
            .iter()
            .position(|arg| arg == "--model")
            .and_then(|at| command.args.get(at + 1));
        let hash = self
            .hashes
            .iter()
            .find(|(file, _)| model.is_some_and(|model| model.ends_with(file)));
        if let (Some((_, hash)), Some("integrity-checks")) =
            (hash, command.args.first().map(String::as_str))
        {
            let mut document: Value = serde_json::from_slice(&output.stdout).unwrap();
            document["model_hash"] = Value::from(*hash);
            output.stdout = document.to_string().into_bytes();
        }
        Ok(output)
    }
}

/// A project whose `staging` writes to the `prod` store, its real DuckDB, and `git`.
pub(super) struct World {
    database: RealDatabase,
    pub(super) files: SimFileSystem,
    pub(super) git: Git,
}

/// The arguments of the promotion of `staging` to `prod`, confirmed by `--yes`
/// (MG-REQ-1307).
pub(super) const PROMOTE: [&str; 6] = ["promote", "staging", "--to", "prod", "--json", "--yes"];

impl World {
    /// The world of the test `test`, in a clean work tree at [`FIRST`] on `main`; `None`
    /// outside CI when DuckLake cannot be loaded.
    pub(super) fn new(test: &str) -> Option<Self> {
        let (gold, database) = lake(test)?;
        let files = shared(&gold);
        Some(Self {
            database,
            files,
            git: Git::on_main(),
        })
    }

    /// Runs `mergus <args>`, drawing identifiers from `seed`.
    pub(super) fn run(&self, seed: u64, args: &[&str]) -> Outcome {
        self.typed(seed, args, None, mergus_ports::CancelToken::new())
    }

    /// [`World::run`] where, when `typed` is given, standard input and the outputs are
    /// terminals and the user types `typed`; `cancel` is the run's cancel token.
    pub(super) fn typed(
        &self,
        seed: u64,
        args: &[&str],
        typed: Option<&str>,
        cancel: mergus_ports::CancelToken,
    ) -> Outcome {
        self.on(seed, args, (typed, typed.is_some()), cancel)
    }

    /// [`World::typed`] where the outputs are terminals only when `terminal` is true.
    pub(super) fn on(
        &self,
        seed: u64,
        args: &[&str],
        input: (Option<&str>, bool),
        cancel: mergus_ports::CancelToken,
    ) -> Outcome {
        self.recorded(seed, args, input, cancel, &*OPS_DATABASE)
    }

    /// [`World::on`] with the operations `ops`.
    pub(super) fn recorded(
        &self,
        seed: u64,
        args: &[&str],
        (typed, terminal): (Option<&str>, bool),
        cancel: mergus_ports::CancelToken,
        ops: &dyn Database,
    ) -> Outcome {
        let random = SimRandom::new(seed);
        let setup = Setup {
            files: &self.files,
            cwd: ROOT,
            args,
            vars: &[("PATH", "/usr/bin")],
            random: &random,
            seed,
            terminal,
            input: typed,
        };
        let person = (
            &SimKeychain::new() as &dyn Keychain,
            &NoInput as &dyn Person,
        );
        let python = SimPythonInstaller::new(&self.files);
        let children = (&self.git as &dyn Process, &python as &dyn PythonInstaller);
        setup.run_all_ports(None, person, Some(&self.database), cancel, children, ops)
    }

    /// [`World::run`], which must succeed.
    pub(super) fn ran(&self, seed: u64, args: &[&str]) -> Outcome {
        let outcome = self.run(seed, args);
        assert_eq!(outcome.exit, 0, "{outcome:?}");
        outcome
    }

    /// The current manifest of `environment`, which must exist.
    pub(super) fn manifest(&self, environment: &str) -> MergusManifest {
        manifest_of(&self.files, environment).expect("a current manifest")
    }

    /// `big_orders` reads ids above `threshold`, then `environment` runs, with `seed`.
    pub(super) fn changed(&self, environment: &str, threshold: u8, seed: u64) -> Outcome {
        forget_candidates(&self.files);
        change_big_orders(&self.files, threshold);
        self.ran(seed, &["run", "--env", environment, "--json"])
    }
}

/// The project of [`with_staging`] whose `staging` writes to the `prod` store at `gold`, with
/// the environment `dev`, whose gold is its own.
fn shared(gold: &Path) -> SimFileSystem {
    let files = with_staging(gold, gold);
    let path = Path::new(ROOT).join("code/project.toml");
    let mut toml = String::from_utf8(files.read(&path).unwrap()).unwrap();
    toml.push_str(&format!(
        "[environments.dev]\n[cache]\nlocation = \"{}\"\n",
        gold.join("cache").display().to_string().replace('\\', "/")
    ));
    files.write(&path, toml.as_bytes()).unwrap();
    files
}

/// Changes the gold model `big_orders` to read the ids above `threshold`, so that `staging`
/// computes it and reuses the others.
pub(super) fn change_big_orders(files: &SimFileSystem, threshold: u8) {
    let query = sql!(
        "SELECT id FROM orders WHERE id > {threshold}",
        threshold = quote_integer(threshold.into())
    );
    write(
        files,
        "code/models/gold/sales/big_orders.sql",
        query.as_str(),
    );
}
