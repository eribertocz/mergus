//! The internal logging API: metadata only, never row values (MG-REQ-1103).

use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use mergus_contracts::TraceId;
use mergus_ports::{Clock, FileSystem, Message, PortError};
use serde_json::{Map, Value, json};

use crate::error::OpsError;
use crate::settings::OpsSettings;
use crate::time::rfc3339;

/// The level of a log line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    /// `error`.
    Error,
    /// `warn`.
    Warn,
    /// `info`.
    Info,
    /// `debug`.
    Debug,
}

impl Level {
    /// The `level` of the line.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
        }
    }
}

/// A name: 1 to 200 characters of ASCII letters, digits and `_ . : / -` (MG-REQ-1103.2).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Name(String);

impl Name {
    /// The name `text`.
    ///
    /// # Errors
    ///
    /// Fails with [`OpsError::LogValue`] when `text` is not a name.
    pub fn new(text: &str) -> Result<Self, OpsError> {
        let valid = (1..=200).contains(&text.len())
            && text
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"_.:/-".contains(&byte));
        if valid {
            Ok(Self(text.to_owned()))
        } else {
            Err(OpsError::LogValue {
                what: "name",
                value: text.to_owned(),
            })
        }
    }

    /// The text of the name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An error code `MG-####` (MG-REQ-1103.2).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Code(String);

impl Code {
    /// The code `text`.
    ///
    /// # Errors
    ///
    /// Fails with [`OpsError::LogValue`] when `text` is not `MG-` and four digits.
    pub fn new(text: &str) -> Result<Self, OpsError> {
        let digits = text.strip_prefix("MG-").unwrap_or_default();
        if digits.len() == 4 && digits.bytes().all(|byte| byte.is_ascii_digit()) {
            Ok(Self(text.to_owned()))
        } else {
            Err(OpsError::LogValue {
                what: "code",
                value: text.to_owned(),
            })
        }
    }
}

/// The value of a field of a log line: there is no variant for free text (MG-REQ-1103.1).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    /// A name.
    Name(Name),
    /// A count.
    Count(u64),
    /// A duration, logged in integer milliseconds.
    Duration(Duration),
    /// An error code.
    Code(Code),
}

impl Field {
    fn value(&self) -> Value {
        match self {
            Self::Name(name) => json!(name.0),
            Self::Count(count) => json!(count),
            Self::Duration(duration) => {
                json!(u64::try_from(duration.as_millis()).unwrap_or(u64::MAX))
            }
            Self::Code(code) => json!(code.0),
        }
    }
}

/// One log line of the run `run_id` at `timestamp`, an RFC 3339 time, without its line feed:
/// the `message` is the name of the event, never free text (MG-REQ-1103.1). It carries
/// `trace`, the trace its command or its request belongs to, when it has one (MG-REQ-1458.1).
#[must_use]
pub fn log_line(
    (run_id, trace): (&str, Option<&TraceId>),
    timestamp: &str,
    level: Level,
    event: &Name,
    fields: &[(Name, Field)],
) -> String {
    let fields: Map<String, Value> = fields
        .iter()
        .map(|(name, field)| (name.0.clone(), field.value()))
        .collect();
    let mut line = json!({
        "run_id": run_id,
        "timestamp": timestamp,
        "level": level.name(),
        "event": event.0,
        "message": event.0,
        "fields": fields,
    });
    if let Some(trace) = trace {
        line["trace_id"] = json!(trace.as_str());
    }
    line.to_string()
}

/// The log of one run: `logs/<run_id>.jsonl` in the ops directory (MG-REQ-1103.1).
pub struct Log<'a> {
    files: &'a dyn FileSystem,
    clock: &'a dyn Clock,
    run_id: String,
    /// The trace the run belongs to (MG-REQ-1458.1).
    trace: Option<TraceId>,
    path: PathBuf,
    writer: Option<Box<dyn Write + Send>>,
    /// The lines written and not taken yet.
    written: Vec<String>,
}

impl<'a> Log<'a> {
    /// The log of the run `run_id` in the ops directory of `settings`, created at its first
    /// line; each line is stamped by `clock`.
    #[must_use]
    pub fn new(
        files: &'a dyn FileSystem,
        clock: &'a dyn Clock,
        settings: &OpsSettings,
        run_id: &str,
    ) -> Self {
        Self {
            files,
            clock,
            run_id: run_id.to_owned(),
            trace: None,
            path: settings.log(run_id),
            writer: None,
            written: Vec::new(),
        }
    }

    /// This log, whose every line carries `trace` (MG-REQ-1458.1).
    #[must_use]
    pub fn traced(self, trace: Option<TraceId>) -> Self {
        Self { trace, ..self }
    }

    /// The lines written to the file since the last call, without their line feeds: with
    /// `--json` each is written to standard error too (MG-REQ-1128.1).
    pub fn take_written(&mut self) -> Vec<String> {
        std::mem::take(&mut self.written)
    }

    /// Writes the line of `event` at `level` with `fields`, and flushes it.
    ///
    /// # Errors
    ///
    /// Fails with [`OpsError::File`] when the file cannot be created or written.
    pub fn write(
        &mut self,
        level: Level,
        event: &Name,
        fields: &[(Name, Field)],
    ) -> Result<(), OpsError> {
        let timestamp = rfc3339(self.clock.now());
        let line = log_line(
            (&self.run_id, self.trace.as_ref()),
            &timestamp,
            level,
            event,
            fields,
        );
        let failed = |source: PortError, path: &PathBuf| OpsError::File {
            path: path.display().to_string(),
            source,
        };
        if self.writer.is_none() {
            if let Some(dir) = self.path.parent() {
                self.files
                    .create_dir_all(dir)
                    .map_err(|source| failed(source, &self.path))?;
            }
            let writer = self
                .files
                .create(&self.path)
                .map_err(|source| failed(source, &self.path))?;
            self.writer = Some(writer);
        }
        let Some(writer) = self.writer.as_mut() else {
            return Ok(());
        };
        writer
            .write_all(format!("{line}\n").as_bytes())
            .and_then(|()| writer.flush())
            .map_err(|error| failed(PortError::Failed(Message::said(error)), &self.path))?;
        self.written.push(line);
        Ok(())
    }
}
