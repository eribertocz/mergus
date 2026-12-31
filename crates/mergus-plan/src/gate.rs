//! The gates of stage 4: every gate is evaluated, and stage 5 needs a clearance that a
//! blocking gate refuses (MG-REQ-0720, MG-REQ-0721, MG-REQ-0722).

use mergus_contracts::{Text, Told, displayed, text};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use mergus_project::SecretForm;

use crate::PlanError;

/// The code of a required secret that does not resolve (MG-REQ-0721).
const MISSING_SECRET: &str = "MG-0701";

/// The current phase: a gate due in it or before is always evaluated (MG-REQ-0720).
pub(crate) const CURRENT_PHASE: &str = "0.6";

/// One gate of stage 4, in the order of the gate table of `run/gates.md`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Gate {
    /// A boundary loses information. Nothing checks it: a model is one step.
    TypePassport,
    /// A step reads something undeclared, writes, attaches or uses the network. The reader of the project
    /// refuses it before (MG-REQ-0606).
    SqlSafety,
    /// A published model uses undeclared non-deterministic operations. Nothing checks it: a model
    /// runs as it is written (MG-REQ-0630).
    Determinism,
    /// The computed schema differs from the declared one. The reader of the project says it before
    /// (MG-REQ-0604).
    OutputContract,
    /// Menura `validate` reports errors or new `W0*` warnings (MG-REQ-0232).
    SchemaGate,
    /// A guarantee rule of the storage profiles is violated (MG-REQ-0523).
    StorageRules,
    /// A required secret is missing, checked without reading its value (MG-REQ-0721).
    Credentials,
    /// A column labelled `pii` has no decision (MG-REQ-0146).
    Pii,
}

impl Gate {
    /// Every gate, in the order of the table.
    pub const ALL: [Self; 8] = [
        Self::TypePassport,
        Self::SqlSafety,
        Self::Determinism,
        Self::OutputContract,
        Self::SchemaGate,
        Self::StorageRules,
        Self::Credentials,
        Self::Pii,
    ];

    /// Returns the name of the gate, as errors and reports show it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::TypePassport => "type_passport",
            Self::SqlSafety => "sql_safety",
            Self::Determinism => "determinism",
            Self::OutputContract => "output_contract",
            Self::SchemaGate => "schema_gate",
            Self::StorageRules => "storage_rules",
            Self::Credentials => "credentials",
            Self::Pii => "pii",
        }
    }
}

/// Shows the name of the gate.
impl fmt::Display for Gate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// One error of a gate: the gate, its `MG-####` code, the model, the step and the fix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GateError {
    /// The gate that blocks.
    pub gate: Gate,
    /// The `MG-####` code of the error.
    pub code: &'static str,
    /// The model the error is about, when there is one.
    pub model: Option<String>,
    /// The step the error is about, when there is one.
    pub step: Option<String>,
    /// What is wrong.
    pub message: Text,
    /// What to do about it.
    pub fix: Text,
}

/// Tells ``<code>: gate `<gate>`, model `<model>`, step `<step>`: <message>; fix: <fix>``,
/// without the model or the step when there is none.
impl Told for GateError {
    fn text(&self) -> Text {
        text!(
            "plan-gate-error",
            code = self.code,
            gate = self.gate.name(),
            about = match (&self.model, &self.step) {
                (Some(_), Some(_)) => "step",
                (Some(_), None) => "model",
                _ => "project",
            },
            model = self.model.as_deref().unwrap_or_default(),
            step = self.step.as_deref().unwrap_or_default(),
            message = &self.message,
            fix = &self.fix
        )
    }
}

/// The result of one gate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GateResult {
    /// The gate was checked and found nothing.
    Passed,
    /// The gate was checked and blocks, with every error it found.
    Blocked(Vec<GateError>),
    /// The gate's checks belong to a later phase: it does not block.
    NotApplicable {
        /// The phase whose checks the gate waits for.
        phase: String,
    },
    /// The schema gate, checked in stage 6 before any commit (MG-REQ-0720.2): no block.
    InStage6,
}

impl GateResult {
    /// Whether the gate blocks stage 5.
    #[must_use]
    pub fn blocks(&self) -> bool {
        matches!(self, Self::Blocked(_))
    }
}

/// Tells `passes`, `blocks: <n> errors`, `not_applicable until phase <p>`, `checked in stage 6`.
impl Told for GateResult {
    fn text(&self) -> Text {
        match self {
            Self::Passed => text!("plan-gate-passes"),
            Self::Blocked(errors) => text!("plan-gate-blocks", count = errors.len()),
            Self::NotApplicable { phase } => text!("plan-gate-waits", phase),
            Self::InStage6 => text!("plan-gate-in-stage6"),
        }
    }
}

displayed!(GateError, GateResult, Blocked);

/// What the caller found for one gate other than [`Gate::Credentials`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GateCheck {
    /// The gate was checked: every error it found, none when it passed.
    Checked(Vec<GateError>),
    /// The gate's checks belong to the later phase `phase`.
    NotApplicable {
        /// The phase whose checks the gate waits for.
        phase: String,
    },
    /// The gate is checked in stage 6, step 1: only [`Gate::SchemaGate`] (MG-REQ-0720.2).
    InStage6,
}

/// Whether a secret reference resolves, as the caller's existence check found it. No type
/// of stage 4 can hold a secret value: the input has only references and this answer, so no
/// output can show one (MG-REQ-0721).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Existence {
    /// The reference resolves.
    Resolves,
    /// The reference does not resolve.
    Missing,
}

/// A secret reference a step needs, such as `{ secret = "<name>" }`, never a value.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RequiredSecret {
    /// The reference, as written.
    pub reference: String,
    /// The model whose step needs it.
    pub model: String,
    /// The step that needs it, when there is one.
    pub step: Option<String>,
}

/// What the caller gives to stage 4.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GateInput {
    /// What the caller found for each gate other than [`Gate::Credentials`], whose entry, if
    /// any, is not read.
    pub checks: BTreeMap<Gate, GateCheck>,
    /// Every secret reference the steps need.
    pub required: Vec<RequiredSecret>,
    /// Whether each required reference resolves, from the existence check that never reads a
    /// value (MG-REQ-0721).
    pub existence: BTreeMap<String, Existence>,
}

/// The result of every gate of stage 4, in the order of the table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GateReport {
    results: Vec<(Gate, GateResult)>,
}

impl GateReport {
    /// Returns each gate with its result, in the order of [`Gate::ALL`].
    #[must_use]
    pub fn results(&self) -> &[(Gate, GateResult)] {
        &self.results
    }

    /// Whether any gate blocks.
    #[must_use]
    pub fn blocks(&self) -> bool {
        self.results.iter().any(|(_, result)| result.blocks())
    }

    /// Returns the clearance stage 5 needs when no gate blocks (MG-REQ-0720).
    ///
    /// # Errors
    ///
    /// Fails with [`Blocked`], holding the errors of every blocking gate, when any gate blocks
    /// (MG-REQ-0722).
    pub fn clear(&self) -> Result<Cleared, Blocked> {
        let errors: Vec<GateError> = self
            .results
            .iter()
            .filter_map(|(_, result)| match result {
                GateResult::Blocked(errors) => Some(errors.iter().cloned()),
                _ => None,
            })
            .flatten()
            .collect();
        if errors.is_empty() {
            Ok(Cleared { _private: () })
        } else {
            Err(Blocked { errors })
        }
    }
}

/// Shows one line per gate: `<gate>: <result>`.
impl fmt::Display for GateReport {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (gate, result) in &self.results {
            writeln!(formatter, "{gate}: {result}")?;
        }
        Ok(())
    }
}

/// The proof that every gate of stage 4 passed: stage 5 starts only with it (MG-REQ-0720).
#[derive(Debug, PartialEq, Eq)]
pub struct Cleared {
    _private: (),
}

/// Stage 4 blocked: the errors of every blocking gate, in the order of the table
/// (MG-REQ-0722).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub struct Blocked {
    errors: Vec<GateError>,
}

impl Blocked {
    /// Returns every error, in the order of the gates, then as each gate found them.
    #[must_use]
    pub fn errors(&self) -> &[GateError] {
        &self.errors
    }
}

/// Tells `stage 4 blocked: <n> errors in <m> gates`, then one error per line.
impl Told for Blocked {
    fn text(&self) -> Text {
        let gates: BTreeSet<Gate> = self.errors.iter().map(|error| error.gate).collect();
        let errors: Vec<Text> = self.errors.iter().map(Told::text).collect();
        text!(
            "plan-blocked",
            count = self.errors.len(),
            gates = gates.len(),
            errors
        )
    }
}

/// Evaluates every gate of stage 4 (MG-REQ-0720). The credentials gate blocks on each
/// required reference that `input.existence` marks missing, and sees no value (MG-REQ-0721).
/// Every error of every gate is kept (MG-REQ-0722). The schema gate is in stage 6 (MG-REQ-0720.2).
///
/// # Errors
///
/// Fails with an internal [`PlanError`] when `input.checks` lacks a gate other than
/// [`Gate::Credentials`] or puts another gate than the schema gate in stage 6, or when
/// `input.existence` lacks a required reference.
pub fn evaluate(input: &GateInput) -> Result<GateReport, PlanError> {
    let mut results = Vec::with_capacity(Gate::ALL.len());
    for gate in Gate::ALL {
        let check = if gate == Gate::Credentials {
            GateCheck::Checked(missing_secrets(input)?)
        } else {
            let check = input
                .checks
                .get(&gate)
                .ok_or(PlanError::GateNotGiven(gate))?;
            checked(gate, check)?.clone()
        };
        let result = match check {
            GateCheck::NotApplicable { phase } => GateResult::NotApplicable { phase },
            GateCheck::InStage6 => GateResult::InStage6,
            GateCheck::Checked(errors) if errors.is_empty() => GateResult::Passed,
            GateCheck::Checked(errors) => GateResult::Blocked(errors),
        };
        results.push((gate, result));
    }
    Ok(GateReport { results })
}

/// Returns `check` when its errors name `gate`, its phase is later and its stage is right.
fn checked(gate: Gate, check: &GateCheck) -> Result<&GateCheck, PlanError> {
    match check {
        GateCheck::Checked(errors) => {
            if let Some(error) = errors.iter().find(|error| error.gate != gate) {
                return Err(PlanError::GateMismatch {
                    filed: gate,
                    found: error.gate,
                });
            }
        }
        GateCheck::NotApplicable { phase } => {
            let later = matches!(
                (version(phase), version(CURRENT_PHASE)),
                (Some(given), Some(current)) if given > current
            );
            if !later {
                return Err(PlanError::PhaseNotLater {
                    gate,
                    phase: phase.clone(),
                });
            }
        }
        GateCheck::InStage6 if gate != Gate::SchemaGate => {
            return Err(PlanError::NotInStage6(gate));
        }
        GateCheck::InStage6 => {}
    }
    Ok(check)
}

/// The numbers of a version `<n>.<n>[.<n>…]`, without trailing zeros so that `0.4` and
/// `0.4.0` are equal, or `None` when `text` is not one.
fn version(text: &str) -> Option<Vec<u64>> {
    let mut numbers = text
        .split('.')
        .map(|part| {
            (!part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
                .then(|| part.parse().ok())
                .flatten()
        })
        .collect::<Option<Vec<u64>>>()?;
    if numbers.len() < 2 {
        return None;
    }
    while numbers.last() == Some(&0) {
        numbers.pop();
    }
    Some(numbers)
}

/// One `MG-0701` error per required reference marked missing, in reference, model and step
/// order.
fn missing_secrets(input: &GateInput) -> Result<Vec<GateError>, PlanError> {
    let required: BTreeSet<&RequiredSecret> = input.required.iter().collect();
    let mut errors = Vec::new();
    for secret in required {
        let existence = input
            .existence
            .get(&secret.reference)
            .ok_or_else(|| PlanError::ExistenceNotGiven(secret.reference.clone()))?;
        if *existence == Existence::Missing {
            errors.push(GateError {
                gate: Gate::Credentials,
                code: MISSING_SECRET,
                model: Some(secret.model.clone()),
                step: secret.step.clone(),
                message: text!("plan-secret-does-not-resolve", secret = &secret.reference),
                fix: SecretForm::of_text(&secret.reference)
                    .map_or_else(|| text!("plan-fix-write-secret"), |form| form.fix()),
            });
        }
    }
    Ok(errors)
}
