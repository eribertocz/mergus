//! The line of the audit log of a command.

use mergus_contracts::generated::mergus_events_v1::Actor;
use mergus_contracts::{Diagnostic, text};
use mergus_ops::{AuditEntry, OpsError, append_audit};

use super::{Ops, warning};
use crate::commands::error::CommandError;

impl Ops<'_> {
    /// Appends the audit entry of the command, which ends with exit `code` on `environment`,
    /// started by `actor` (MG-REQ-1055.1, MG-REQ-1107.2).
    /// Nothing is appended when the work folder cannot hold the journal, whose warning was
    /// given (MG-REQ-1055.2). Returns the warning `MG-1101` of an entry that could not be
    /// appended.
    ///
    /// # Errors
    ///
    /// Fails with [`CommandError::Internal`] when the entry holds a secret value (MG-REQ-0145).
    pub(crate) fn audit(
        &self,
        code: u8,
        environment: &str,
        actor: Option<&Actor>,
    ) -> Result<Option<Diagnostic>, CommandError> {
        let actor = actor.and_then(|actor| serde_json::to_value(actor).ok());
        let (Some(_), Some(database)) = (&self.journal, self.database) else {
            return Ok(None);
        };
        let entry = AuditEntry {
            time: self.clock.now(),
            action: &self.action,
            run_id: &self.run_id,
            environment,
            actor: actor.as_ref(),
            host: self.host.as_deref(),
            exit_code: code,
            accepted: &self.accepted,
            without: self
                .without
                .as_ref()
                .map(|(tables, reason)| (tables.as_slice(), reason.as_deref())),
        };
        match append_audit(
            (database, self.files, self.clock),
            &self.settings,
            &entry,
            self.witness,
        ) {
            Ok(()) => Ok(None),
            Err(OpsError::SecretLeak(leak)) => Err(CommandError::Internal(leak)),
            Err(error) => Ok(Some(warning(text!(
                "runtime-audit-not-appended",
                path = self.settings.place.name(),
                error = &error
            )))),
        }
    }
}
