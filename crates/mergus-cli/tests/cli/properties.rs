//! MG-REQ-0157: the documents Mergus writes for itself or takes from its children read back
//! equal: the schedule state, the journal, the tree of a Python file and Menura's report. The
//! crates that read them have no property tests of their own, so the binary's tests hold them.

#![cfg(test)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mergus_catalog::{CatalogStore, ManifestId};
use mergus_contracts::Text;
use mergus_contracts::generated::mergus_manifest_v1::{DocumentId, MergusManifest};
use mergus_load::ListedFile;
use mergus_menura::{Document, Finding, ValidationReport, read_output};
use mergus_ops::{Changed, JournalLines, LineKind};
use mergus_ports::{
    FileSystem as _, ProcessOutput, PythonCall, PythonFunction, PythonImport, PythonParameter,
    PythonParameterKind, PythonReturn, PythonReturned, PythonSegment, PythonTree, Timestamp,
};
use mergus_publish::Previous;
use mergus_schedule::{
    HeldBy, InProgress, Pending, Retry, ScheduleFiles, ScheduleState, StateStore, TableDecision,
    TriggerState,
};
use mergus_sim::SimFileSystem;
use proptest::collection::{btree_map, btree_set, vec};
use proptest::option;
use proptest::prelude::*;
use serde_json::{Map, Value, json};

/// Times at a whole millisecond between the years 0 and 9999.
pub fn times() -> impl Strategy<Value = Timestamp> {
    (-62_167_219_200_000_i64..=253_402_300_799_999)
        .prop_map(|millis| Timestamp::from_unix_nanos(i128::from(millis) * 1_000_000))
}

fn texts() -> impl Strategy<Value = String> {
    any::<String>()
}

fn lists() -> impl Strategy<Value = Vec<String>> {
    vec(texts(), 0..3)
}

fn in_progress() -> impl Strategy<Value = InProgress> {
    let counts = (any::<u32>(), any::<u32>());
    let loads = (any::<bool>(), any::<bool>());
    let run = (option::of(texts()), loads);
    (counts, times(), run, lists(), lists()).prop_map(
        |((pid, retries_left), started_at, (run_id, (loads, loads_failed)), reasons, selection)| {
            InProgress {
                pid,
                started_at,
                run_id,
                reasons,
                selection,
                retries_left,
                loads,
                loads_failed,
            }
        },
    )
}

fn triggers() -> impl Strategy<Value = BTreeMap<String, TriggerState>> {
    let file = (texts(), any::<u64>(), texts()).prop_map(|(path, size, modified)| ListedFile {
        path,
        size,
        modified,
    });
    let trigger = (option::of(times()), option::of(times()), vec(file, 0..3)).prop_map(
        |(last_fired_at, last_checked_at, files)| TriggerState {
            last_fired_at,
            last_checked_at,
            files,
        },
    );
    btree_map(texts(), trigger, 0..3)
}

fn decisions() -> impl Strategy<Value = BTreeMap<String, TableDecision>> {
    let held_by = option::of(proptest::sample::select(HeldBy::ALL.to_vec()));
    let decision = prop_oneof![
        (times(), lists(), option::of(texts())).prop_map(|(at, reasons, run_id)| {
            TableDecision::Ran {
                at,
                reasons,
                run_id,
            }
        }),
        (times(), option::of(times()), held_by).prop_map(|(at, due_at, held_by)| {
            TableDecision::Waiting {
                at,
                due_at,
                held_by,
            }
        }),
    ];
    btree_map(texts(), decision, 0..3)
}

fn schedule_states() -> impl Strategy<Value = ScheduleState> {
    let selections = option::of(btree_set(texts(), 0..3).prop_map(BTreeSet::from_iter));
    let pending = (times(), lists(), selections)
        .prop_map(|(since, reasons, selections)| Pending {
            since,
            reasons,
            selections,
        })
        .boxed();
    let retry = (times(), any::<u32>(), lists(), lists()).prop_map(
        |(at, retries_left, reasons, selection)| Retry {
            at,
            retries_left,
            reasons,
            selection,
        },
    );
    let plain = (
        (any::<bool>(), any::<bool>()),
        option::of(texts()),
        any::<u32>(),
        option::of(times()),
        option::of(texts()),
        any::<bool>(),
    );
    let runs = (
        option::of(in_progress()),
        option::of(pending.clone()),
        option::of(pending),
        option::of(retry),
    );
    (plain, runs, triggers(), decisions()).prop_map(|(plain, runs, triggers, decisions)| {
        let (
            (paused, loads_paused),
            paused_reason,
            failed_runs,
            last_tick,
            last_run_id,
            brake_unrecorded,
        ) = plain;
        let (run_in_progress, pending, pending_loads, retry) = runs;
        ScheduleState {
            paused,
            loads_paused,
            paused_reason,
            failed_runs,
            last_tick,
            run_in_progress,
            triggers,
            pending,
            pending_loads,
            retry,
            last_run_id,
            brake_unrecorded,
            decisions,
        }
    })
}

fn functions() -> impl Strategy<Value = PythonFunction> {
    let kind = proptest::sample::select(vec![
        PythonParameterKind::PositionalOnly,
        PythonParameterKind::Positional,
        PythonParameterKind::VarPositional,
        PythonParameterKind::KeywordOnly,
        PythonParameterKind::VarKeyword,
    ]);
    let parameter = (
        texts(),
        kind,
        any::<u32>(),
        any::<u32>(),
        option::of(texts()),
    )
        .prop_map(|(name, kind, line, column, annotation)| PythonParameter {
            name,
            kind,
            line,
            column,
            annotation,
        });
    let value = prop_oneof![
        texts().prop_map(|value| PythonReturned::String { value }),
        Just(PythonReturned::None),
        texts().prop_map(|node| PythonReturned::Expression { node }),
    ];
    let returned =
        (value, any::<u32>(), any::<u32>()).prop_map(|(value, line, column)| PythonReturn {
            value,
            line,
            column,
        });
    let place = (any::<bool>(), any::<u32>(), any::<u32>());
    (texts(), place, vec(parameter, 0..3), vec(returned, 0..3)).prop_map(
        |(name, (is_async, line, column), parameters, returns)| PythonFunction {
            name,
            is_async,
            parameters,
            returns,
            line,
            column,
        },
    )
}

fn trees() -> impl Strategy<Value = PythonTree> {
    let place = (any::<u32>(), any::<u32>());
    let name = || option::of(texts());
    let import = (name(), name(), name(), any::<u32>(), place).prop_map(
        |(module, name, alias, level, (line, column))| PythonImport {
            module,
            name,
            alias,
            level,
            line,
            column,
        },
    );
    let segment = prop_oneof![
        texts().prop_map(|name| PythonSegment::Name { name }),
        texts().prop_map(|name| PythonSegment::Attribute { name }),
        Just(PythonSegment::Call),
        Just(PythonSegment::Subscript),
        texts().prop_map(|node| PythonSegment::Other { node }),
    ];
    let call = (name(), vec(segment, 0..4), vec(name(), 0..3), place).prop_map(
        |(name, receiver, keywords, (line, column))| PythonCall {
            name,
            receiver,
            keywords,
            line,
            column,
        },
    );
    (vec(functions(), 0..3), vec(import, 0..3), vec(call, 0..3)).prop_map(
        |(functions, imports, calls)| PythonTree {
            functions,
            imports,
            calls,
        },
    )
}

/// The errors or the warnings of a report of Menura.
fn findings(prefix: &'static str) -> impl Strategy<Value = Vec<Finding>> {
    let document = proptest::sample::select(vec!["model", "catalog_schema", "query"]);
    let location = option::of((document, texts(), option::of(1..u32::MAX))).prop_map(|found| {
        found.map_or(Value::Null, |(document, pointer, line)| {
            let mut location = json!({ "document": document, "pointer": pointer });
            if let Some(line) = line {
                location["line"] = json!(line);
            }
            location
        })
    });
    let finding =
        ("[A-Z0-9_-]{1,6}", texts(), location).prop_map(move |(code, message, location)| Finding {
            code: format!("{prefix}{code}"),
            message,
            location,
        });
    vec(finding, 0..3)
}

fn finding_json(finding: &Finding) -> Value {
    json!({
        "code": finding.code,
        "message": finding.message,
        "location": finding.location,
    })
}

/// A manifest of no table with these members.
fn manifest(texts: &[String], optional: &[Option<String>]) -> MergusManifest {
    let text = |at: usize| texts[at].clone();
    let document = |snapshot: String| DocumentId {
        origin: text(0),
        snapshot,
    };
    MergusManifest {
        contract: "mergus_manifest".to_owned(),
        contract_version: 1,
        manifest_id: text(1),
        environment: text(2),
        previous_manifest_id: optional[0].clone(),
        base_manifest_id: optional[1].clone(),
        schema_document_id: document(text(3)),
        state_document_id: document(text(4)),
        published_at: "2026-11-29T12:00:00.000Z".to_owned(),
        readable_until: "2026-12-06T12:00:00.000Z".to_owned(),
        catalogs: Vec::new(),
        tables: Vec::new(),
        model_hash: Some(text(5)),
        run_id: text(6),
        mergus_version: "0.5.0".to_owned(),
        source_commit: optional[2].clone(),
        previous_hash: optional[3].clone(),
        hash: String::new(),
    }
}

/// The state of one environment, as operations keep it.
#[derive(Default)]
struct Kept(RefCell<Option<String>>);

impl StateStore for Kept {
    fn read(&self, _: &str) -> Result<Option<String>, Text> {
        Ok(self.0.borrow().clone())
    }

    fn update(&self, _: &str, change: &mut dyn FnMut(Option<&str>) -> Changed) -> Result<(), Text> {
        let changed = change(self.0.borrow().as_deref());
        self.0.replace(Some(changed.state));
        Ok(())
    }
}

proptest! {
    #[test]
    fn mg_req_0157_schedule_states_round_trip(state in schedule_states()) {
        let written = state.to_json().to_string();
        prop_assert_eq!(ScheduleState::parse(written.as_bytes()), Some(state.clone()));
        // What one command keeps in operations is what the next one reads.
        let kept = Kept::default();
        let files = ScheduleFiles::new(Path::new("/work"), "prod", &kept);
        files.update(|former| former.clone_from(&state)).unwrap();
        prop_assert_eq!(files.read().unwrap(), state);
    }

    #[test]
    fn mg_req_0157_python_trees_round_trip(tree in trees()) {
        let mut document = serde_json::to_value(&tree).unwrap();
        document["version"] = json!(1);
        let read = PythonTree::from_json(&document.to_string());
        prop_assert_eq!(read.ok(), Some(tree));
    }

    /// The lines of a journal read back, and one a crash tore is left out.
    #[test]
    fn mg_req_0157_journals_round_trip(
        run_id in texts(),
        rows in vec((proptest::sample::select(LineKind::ALL.to_vec()), texts(), texts()), 1..6),
        torn in any::<bool>(),
    ) {
        let lines: Vec<(LineKind, Value)> = rows
            .into_iter()
            .map(|(kind, key, value)| {
                let mut data = Map::from_iter([(key, Value::from(value))]);
                data.insert("run_id".to_owned(), Value::from(run_id.as_str()));
                (kind, Value::Object(data))
            })
            .collect();
        let mut text: String = lines
            .iter()
            .map(|(kind, data)| format!("{}\n", json!({ "kind": kind.name(), "data": data })))
            .collect();
        if torn {
            text.push_str("{\"kind\": \"ev");
        }
        let read = JournalLines::parse("run.jsonl", &text).unwrap();
        prop_assert_eq!((read.run_id, read.lines), (run_id, lines));
    }

    #[test]
    fn mg_req_0157_menura_reports_round_trip(
        errors in findings("E"),
        warnings in findings("W"),
    ) {
        let document = json!({
            "contract": Document::ValidationReport.contract(),
            "contract_version": "1.2.0",
            "errors": errors.iter().map(finding_json).collect::<Vec<_>>(),
            "warnings": warnings.iter().map(finding_json).collect::<Vec<_>>(),
        });
        let output = ProcessOutput {
            code: Some(i32::from(!errors.is_empty())),
            stdout: document.to_string().into_bytes(),
            stderr: Vec::new(),
        };
        let read = read_output(Document::ValidationReport, "validate", &output).unwrap();
        prop_assert_eq!(&read, &document);
        prop_assert_eq!(ValidationReport::read(&read), ValidationReport { errors, warnings });
    }

    /// A run reads the manifest the pointer names as the one before it wrote it.
    #[test]
    fn mg_req_0157_previous_manifests_round_trip(
        texts in vec(texts(), 7),
        optional in vec(option::of(texts()), 4),
        id in "[0-9a-f]{31}[1-9a-f]",
    ) {
        let (id, manifest) = (ManifestId::parse(&id).unwrap(), manifest(&texts, &optional));
        let files = SimFileSystem::new();
        let store = CatalogStore::local(&files, Path::new("/gold"));
        prop_assert_eq!(Previous::read(&store, "prod").unwrap(), None);
        store.write_manifest(&id, serde_json::to_string(&manifest).unwrap().as_bytes()).unwrap();
        let latest = json!({ "manifest_id": id.as_str(), "moved_at": "2026-01-02T03:04:05.000Z" });
        let environment = Path::new("/gold/catalog").join("envs").join("prod");
        files.create_dir_all(&environment).unwrap();
        files.write(&environment.join("latest"), latest.to_string().as_bytes()).unwrap();
        let read = Previous::read(&store, "prod").unwrap().unwrap();
        prop_assert_eq!((read.id(), read.manifest()), (&id, &manifest));
    }
}
