//! The programs of a machine: a Git repository, and a Menura that finds a problem when
//! it is told to.

use mergus_ports::{Operation, Place, PortError, PortName, Process, ProcessCommand, ProcessOutput};
use serde_json::json;

/// The Menura of a machine, an absolute path on each system (MG-REQ-0221.1).
pub(super) const MENURA: (&str, &str) = if cfg!(windows) {
    ("MERGUS_MENURA", "C:\\bin\\menura.exe")
} else {
    ("MERGUS_MENURA", "/usr/bin/menura")
};

/// What the programs of a machine answer.
pub(super) struct Git {
    /// The commit of `HEAD`; `None` outside a repository.
    pub(super) head: Option<&'static str>,
    /// Whether `HEAD` is on the branch `main`.
    pub(super) merged: bool,
    /// Whether Menura refuses the schema a run would publish.
    pub(super) refuses: bool,
}

impl Git {
    /// A clean work tree on `main`.
    pub(super) fn on_main() -> Self {
        Self {
            head: Some("1111111111111111111111111111111111111111"),
            merged: true,
            refuses: false,
        }
    }

    /// The exit code and the output of `git` with `args`.
    fn git(&self, args: &[&str]) -> (i32, String) {
        match (self.head, args) {
            (None, _) => (128, String::new()),
            (_, ["status", "--porcelain", ..]) => (0, String::new()),
            (Some(head), ["rev-parse", "--verify", "HEAD"]) => (0, format!("{head}\n")),
            (_, ["merge-base", "--is-ancestor", ..]) => (i32::from(!self.merged), String::new()),
            _ => (129, String::new()),
        }
    }
}

/// What the pinned Menura prints of a model that needs no change.
fn migration_report() -> serde_json::Value {
    json!({
        "contract": "menura.migration_report",
        "contract_version": "1.0.0",
        "producer": {
            "compiler_version": mergus_contracts::names::MENURA_VERSION,
            "ossie_normative": "0.1",
            "ossie_tracked_commit": "abcdef0",
            "tzdata_version": "2026a",
        },
        "changes": [],
        "model": {},
    })
}

impl Process for Git {
    fn run(&self, command: &ProcessCommand) -> Result<ProcessOutput, PortError> {
        let args: Vec<&str> = command.args.iter().map(String::as_str).collect();
        let (code, stdout) = match (command.program.as_str(), args.first()) {
            ("git", _) => self.git(&args),
            (_, Some(&"migrate")) => (0, migration_report().to_string()),
            (_, Some(&"integrity-checks")) => {
                let document = json!({
                    "contract": "menura.integrity_checks",
                    "contract_version": "1.5.0",
                    "model_hash": "0".repeat(64),
                    "dialect": "duckdb",
                    "checks": [],
                });
                (0, document.to_string())
            }
            (_, Some(&"validate")) => {
                let error = json!({
                                   "code": "E0B-01",
                "message": "no such column",
                "location": {"document": "catalog_schema", "pointer": "/relations/0"},
                               });
                let is_published = args.iter().any(|it| it.contains("published"));
                let found = (self.refuses && !is_published).then_some(error);
                let document = json!({
                    "contract": "menura.validation_report",
                    "contract_version": "1.2.0",
                    "errors": found.as_slice(),
                    "warnings": [],
                });
                (0, document.to_string())
            }
            _ => {
                let place = Place::new(PortName::Process, Operation::Run, &command.program);
                return Err(PortError::NotFound(place));
            }
        };
        Ok(ProcessOutput {
            code: Some(code),
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
        })
    }
}
