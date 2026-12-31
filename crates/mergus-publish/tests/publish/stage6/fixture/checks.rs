//! Publication checks that write every call to the shared log.

use super::*;

/// Publication checks that log their calls and fail the step `fail`, by its log entry.
pub struct Checks {
    pub log: Log,
    pub fail: Option<&'static str>,
    /// The `catalog_schema` published before, when it says what this one would.
    pub schema_kept: Option<DocumentId>,
    /// The results step 1 gives.
    pub gate: Gate,
    /// The errors the schema gate of step 1 gives.
    pub schema: Vec<GateError>,
    /// The version step 3 was given, as [`shown`].
    pub checked: Vec<String>,
    /// The `catalog_state` the documents step gives instead of an empty one.
    pub state: Option<serde_json::Value>,
    /// The results step 3 gives.
    pub integrity: Integrity,
    /// The step, by its log entry, that sets the token, as Ctrl-C during it.
    pub cancel: Option<(&'static str, CancelToken)>,
    /// The summaries step 4 plans, or why planning fails.
    pub summaries: Result<Vec<SummaryPlan>, StepFailure>,
    /// Why the build of a summary does not complete; `None` when it does.
    pub build_omitted: Option<OmitCause>,
    /// What the check of a summary gives: its number of returned rows.
    pub summary_check: Result<i64, OmitCause>,
    /// The tables written that step 4 was given, and each summary call with its version, as
    /// [`shown`].
    pub summary_calls: Vec<String>,
}

impl Checks {
    pub fn new(log: &Log) -> Self {
        Self {
            log: log.clone(),
            fail: None,
            schema_kept: None,
            gate: Gate::default(),
            schema: Vec::new(),
            checked: Vec::new(),
            state: None,
            integrity: Integrity::default(),
            cancel: None,
            summaries: Ok(Vec::new()),
            build_omitted: None,
            summary_check: Ok(0),
            summary_calls: Vec::new(),
        }
    }

    fn call(&self, entry: &'static str) -> Result<(), StepFailure> {
        self.log.push(entry);
        if let Some((step, token)) = &self.cancel
            && *step == entry
        {
            token.cancel();
        }
        if self.fail == Some(entry) {
            return Err(StepFailure {
                rule: None,
                name: entry.to_owned(),
                // As a Menura command that fails (MG-REQ-0905.2).
                code: Some("MG-0207"),
                message: Text::verbatim(format!("`{entry}` failed")),
            });
        }
        Ok(())
    }
}

impl PublicationChecks for Checks {
    fn run_tests(&mut self) -> Result<Gate, StepFailure> {
        self.call("tests")?;
        Ok(self.gate.clone())
    }

    fn check_schema(&mut self) -> Result<Vec<GateError>, StepFailure> {
        self.call("schema")?;
        Ok(self.schema.clone())
    }

    fn describe(&mut self, version: &VersionRef) -> Result<Verified, StepFailure> {
        self.call("describe")?;
        let (id, _, _) = crate::stage6::documents::documents(version, None);
        Ok(Verified {
            integrity: Integrity::default(),
            schema_document_id: id,
            schema: None,
            model_hash: Some("sha256:00".to_owned()),
            checks: Vec::new(),
            summaries: mergus_publish::Summaries::default(),
        })
    }

    fn check_integrity(
        &mut self,
        version: &VersionRef,
        _verified: &Verified,
    ) -> Result<Integrity, StepFailure> {
        self.checked.push(shown(version).to_owned());
        self.call("integrity")?;
        Ok(self.integrity.clone())
    }

    fn plan_summaries(
        &mut self,
        version: &VersionRef,
        _verified: &Verified,
        written: &std::collections::BTreeSet<String>,
    ) -> Result<Vec<SummaryPlan>, StepFailure> {
        let written: Vec<&str> = written.iter().map(String::as_str).collect();
        let call = format!("plan {} {}", shown(version), written.join(","));
        self.summary_calls.push(call);
        self.summaries.clone()
    }

    fn build_summary(
        &mut self,
        version: &VersionRef,
        plan: &SummaryPlan,
    ) -> Result<Result<SummaryRows, OmitCause>, StepFailure> {
        self.log.push(format!("build {}", plan.name));
        let call = format!("build {} {}", plan.name, shown(version));
        self.summary_calls.push(call);
        if let Some(cause) = &self.build_omitted {
            return Ok(Err(cause.clone()));
        }
        let rows = stream(if plan.range.is_some() { 2 } else { 0 });
        let schema = rows.schema();
        let batches = rows.map(Result::unwrap).collect();
        Ok(Ok(SummaryRows { schema, batches }))
    }

    fn check_summary(
        &mut self,
        version: &VersionRef,
        plan: &SummaryPlan,
    ) -> Result<Result<i64, OmitCause>, StepFailure> {
        self.log.push(format!("check {}", plan.name));
        let call = format!("check {} {}", plan.name, shown(version));
        self.summary_calls.push(call);
        Ok(self.summary_check.clone())
    }

    fn documents(
        &mut self,
        version: &VersionRef,
        _verified: &Verified,
        _tables: &[Table],
    ) -> Result<Documents, StepFailure> {
        self.call("documents")?;
        let (id, schema, state) = crate::stage6::documents::documents(version, self.state.as_ref());
        let kept = self.schema_kept.clone();
        Ok(Documents {
            schema: kept.is_none().then_some(schema),
            schema_document_id: kept.unwrap_or_else(|| id.clone()),
            state_document_id: id,
            state,
            model_hash: Some("sha256:00".to_owned()),
        })
    }
}
