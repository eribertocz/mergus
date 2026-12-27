//! What Mergus and the child of a model say to each other, frame by frame: `child.py` has the
//! other side (MG-REQ-0679).

use mergus_contracts::{Text, text};
use std::collections::BTreeMap;
use std::io::{self, ErrorKind, Read, Write};

use arrow::array::RecordBatch;
use arrow::datatypes::SchemaRef;
use mergus_ports::{PortError, SqlValue, message};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::frames::{decode, encode, receive, send};
use crate::{Input, Model, Output, PolarsError, Rows, Source};

/// How many rows of an input one frame has, at most.
const ROWS: usize = 65_536;

/// The job, the first frame the child reads.
#[derive(Serialize)]
struct Job<'a> {
    mode: &'a str,
    file: String,
    lib: String,
    inputs: Vec<&'a str>,
    steps: Vec<JobStep<'a>>,
}

#[derive(Serialize)]
struct JobStep<'a> {
    name: &'a str,
    inputs: Vec<JobParameter<'a>>,
}

#[derive(Serialize)]
struct JobParameter<'a> {
    parameter: &'a str,
    #[serde(flatten)]
    source: JobSource<'a>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum JobSource<'a> {
    Step(&'a str),
    Input(&'a str),
    Value(Value),
}

/// The child asks for the next rows of a reading.
#[derive(Deserialize)]
struct Question {
    reading: u64,
    input: String,
    columns: Vec<String>,
}

/// The child ends a reading before its last row.
#[derive(Deserialize)]
struct Close {
    reading: u64,
}

/// What the child reports last.
#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum Report {
    Ok {
        #[serde(default)]
        columns: BTreeMap<String, Vec<String>>,
    },
    NoPolars(Raised),
    LoadFailed(Raised),
    Exception(Raised),
    NotLazyFrame(Raised),
}

/// The exception of a failed report. Of a result that is no LazyFrame, the message is its type.
#[derive(Deserialize)]
pub(crate) struct Raised {
    pub(crate) step: String,
    #[serde(rename = "type")]
    pub(crate) kind: String,
    pub(crate) message: String,
}

/// Why the exchange with the child stopped before its report.
pub(crate) enum Stop {
    /// The child ended, or closed its pipe.
    Ended,
    /// Mergus stops it.
    Failed(PolarsError),
}

impl From<PortError> for Stop {
    fn from(error: PortError) -> Self {
        Self::Failed(error.into())
    }
}

/// A pipe that breaks is a child that ended: how it ended says why.
impl From<io::Error> for Stop {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            ErrorKind::BrokenPipe | ErrorKind::ConnectionReset | ErrorKind::UnexpectedEof => {
                Self::Ended
            }
            _ => Self::Failed(PortError::Failed(message!("engine-polars-pipe", error)).into()),
        }
    }
}

/// The error of a child that did not do its part, for `reason`.
pub(crate) fn misspoken(model: &Model, reason: Text) -> PolarsError {
    PolarsError::Child {
        model: model.name.clone(),
        reason,
    }
}

/// The exchange with one child.
pub(crate) struct Exchange<'a> {
    model: &'a Model,
    inputs: &'a BTreeMap<String, Box<dyn Input + 'a>>,
    /// The readings the child has not ended, by its number. A batch longer than [`ROWS`] is
    /// sent in parts: what is left of the last one comes with the reading.
    readings: BTreeMap<u64, (Rows<'a>, Option<RecordBatch>)>,
    /// The schema of the result, once the child gave it.
    result: Option<SchemaRef>,
    output: &'a mut dyn Output,
}

impl<'a> Exchange<'a> {
    /// The exchange with the child of `model`, which reads `inputs` and fills `output`.
    pub(crate) fn new(
        model: &'a Model,
        inputs: &'a BTreeMap<String, Box<dyn Input + 'a>>,
        output: &'a mut dyn Output,
    ) -> Self {
        Self {
            model,
            inputs,
            readings: BTreeMap::new(),
            result: None,
            output,
        }
    }

    /// Gives the child its job and answers it until its report.
    pub(crate) fn run(
        &mut self,
        mode: &str,
        schemas: &BTreeMap<String, SchemaRef>,
        from: &mut dyn Read,
        to: &mut dyn Write,
    ) -> Result<Report, Stop> {
        let job = serde_json::to_vec(&job(self.model, mode, schemas))
            .map_err(|error| self.wrong(Text::verbatim(error.to_string())))?;
        send(to, b'J', &job)?;
        for schema in schemas.values() {
            let body = encode(schema, None)
                .map_err(|error| self.wrong(Text::verbatim(error.to_string())))?;
            send(to, b'I', &body)?;
        }
        to.flush()?;
        loop {
            let (kind, body) = receive(from)?.ok_or(Stop::Ended)?;
            match kind {
                b'N' => {
                    let question = self.json(&body)?;
                    match self.next(question)? {
                        Some(batch) => {
                            let body = encode(batch.schema_ref(), Some(&batch))
                                .map_err(|error| self.wrong(Text::verbatim(error.to_string())))?;
                            send(to, b'B', &body)?;
                        }
                        None => send(to, b'E', &[])?,
                    }
                    to.flush()?;
                }
                b'C' => {
                    let close: Close = self.json(&body)?;
                    self.readings.remove(&close.reading);
                }
                b'R' => self.take(body)?,
                b'S' => return self.json(&body),
                _ => return Err(self.wrong(text!("engine-polars-unknown-frame"))),
            }
        }
    }

    /// The next rows of the reading of `question`; `None` at its end.
    fn next(&mut self, question: Question) -> Result<Option<RecordBatch>, Stop> {
        let Question {
            reading,
            input,
            columns,
        } = question;
        let (mut rows, mut rest) = match self.readings.remove(&reading) {
            Some(found) => found,
            None => (self.open(&input, &columns)?, None),
        };
        let batch = loop {
            match rest
                .take()
                .map_or_else(|| rows.next().transpose(), |batch| Ok(Some(batch)))?
            {
                Some(batch) if batch.num_rows() == 0 => {}
                Some(batch) => break batch,
                None => return Ok(None),
            }
        };
        let batch = if batch.num_rows() > ROWS {
            rest = Some(batch.slice(ROWS, batch.num_rows() - ROWS));
            batch.slice(0, ROWS)
        } else {
            batch
        };
        self.readings.insert(reading, (rows, rest));
        Ok(Some(batch))
    }

    /// Starts a reading of the columns `names` of the input `name`.
    fn open(&self, name: &str, names: &[String]) -> Result<Rows<'a>, Stop> {
        let inputs = self.inputs;
        let input = inputs
            .get(name)
            .ok_or_else(|| self.wrong(text!("engine-polars-no-input", name)))?;
        let schema = input.schema();
        let columns = names
            .iter()
            .map(|column| schema.index_of(column))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| self.wrong(Text::verbatim(error.to_string())))?;
        Ok(input.read(&columns)?)
    }

    /// Takes a part of the result: its schema first, then its rows.
    fn take(&mut self, body: Vec<u8>) -> Result<(), Stop> {
        let (schema, batches) =
            decode(body).map_err(|error| self.wrong(Text::verbatim(error.to_string())))?;
        match &self.result {
            None => {
                self.output.start(&schema)?;
                self.result = Some(schema);
            }
            Some(first) if *first == schema => {}
            Some(_) => return Err(self.wrong(text!("engine-polars-schema-changed"))),
        }
        for batch in &batches {
            self.output.write(batch)?;
        }
        Ok(())
    }

    /// The document `body` of a frame.
    fn json<T: for<'de> Deserialize<'de>>(&self, body: &[u8]) -> Result<T, Stop> {
        serde_json::from_slice(body).map_err(|error| self.wrong(Text::verbatim(error.to_string())))
    }

    /// The end of an exchange with a child that said something wrong.
    fn wrong(&self, reason: Text) -> Stop {
        Stop::Failed(misspoken(
            self.model,
            text!("engine-polars-exchange-failed", reason),
        ))
    }
}

/// The job of `model`.
fn job<'a>(model: &'a Model, mode: &'a str, schemas: &'a BTreeMap<String, SchemaRef>) -> Job<'a> {
    let steps = model.steps.iter().map(|step| JobStep {
        name: &step.name,
        inputs: step
            .parameters
            .iter()
            .map(|parameter| JobParameter {
                parameter: &parameter.name,
                source: match &parameter.source {
                    Source::Step(name) => JobSource::Step(name),
                    Source::Input(name) => JobSource::Input(name),
                    Source::Value(value) => JobSource::Value(argument(value)),
                },
            })
            .collect(),
    });
    Job {
        mode,
        file: model.module.display().to_string(),
        lib: model.lib.display().to_string(),
        inputs: schemas.keys().map(String::as_str).collect(),
        steps: steps.collect(),
    }
}

/// The value of a parameter as the child reads it: JSON, with a date as `{"date": <days>}` and
/// a date-time as `{"timestamp": <microseconds>}` or, in UTC, `{"timestamptz": <microseconds>}`,
/// all from 1970-01-01.
fn argument(value: &SqlValue) -> Value {
    match value {
        SqlValue::Null => Value::Null,
        SqlValue::Boolean(value) => json!(value),
        SqlValue::Integer(value) => json!(value),
        SqlValue::Double(value) => json!(value),
        SqlValue::Text(value) => json!(value),
        SqlValue::Date(days) => json!({ "date": days }),
        SqlValue::Timestamp(micros) => json!({ "timestamp": micros }),
        SqlValue::TimestampTz(micros) => json!({ "timestamptz": micros }),
        SqlValue::List(values) => values.iter().map(argument).collect(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use arrow::datatypes::{DataType, Field, Schema};

    use super::*;

    /// Keeps nothing of a result.
    struct Nowhere;

    impl Output for Nowhere {
        fn start(&mut self, _: &SchemaRef) -> Result<(), PortError> {
            Ok(())
        }

        fn write(&mut self, _: &RecordBatch) -> Result<(), PortError> {
            Ok(())
        }
    }

    /// What stops the exchange with a child that gives results of the columns `names`.
    fn stopped(names: &[&str]) -> Option<String> {
        let model = Model {
            name: "orders".to_owned(),
            module: PathBuf::new(),
            lib: PathBuf::new(),
            steps: Vec::new(),
        };
        let mut said = Vec::new();
        for name in names {
            let schema = Schema::new(vec![Field::new(*name, DataType::Int64, true)]);
            send(&mut said, b'R', &encode(&schema, None).unwrap()).unwrap();
        }
        send(&mut said, b'S', br#"{"status": "ok"}"#).unwrap();
        let (inputs, mut output) = (BTreeMap::new(), Nowhere);
        let mut exchange = Exchange::new(&model, &inputs, &mut output);
        let schemas = BTreeMap::<String, Arc<Schema>>::new();
        let ended = exchange.run("run", &schemas, &mut said.as_slice(), &mut Vec::new());
        match ended {
            Ok(_) => None,
            Err(Stop::Ended) => Some("ended".to_owned()),
            Err(Stop::Failed(error)) => Some(error.to_string()),
        }
    }

    #[test]
    fn mg_req_0679_a_result_keeps_its_first_schema() {
        assert_eq!(stopped(&["id", "id"]), None);
        let changed = stopped(&["id", "total"]).unwrap();
        assert!(
            changed.contains("its result changed its schema"),
            "{changed}"
        );
    }

    #[test]
    fn mg_req_0679_a_pipe_that_breaks_is_a_child_that_ended() {
        for kind in [
            ErrorKind::BrokenPipe,
            ErrorKind::ConnectionReset,
            ErrorKind::UnexpectedEof,
        ] {
            assert!(matches!(Stop::from(io::Error::from(kind)), Stop::Ended));
        }
        let other = Stop::from(io::Error::other("no memory"));
        assert!(matches!(other, Stop::Failed(_)));
    }
}
