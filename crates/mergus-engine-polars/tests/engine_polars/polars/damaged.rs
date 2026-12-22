//! MG-REQ-0158: a damaged Arrow file of the Python child is an error, never a panic. The child
//! is a double that leaves the bytes it is given; `fuzz/corpus/polars_arrow/` holds the inputs
//! the fuzzer found.

use std::path::Path;
use std::sync::Arc;

use arrow::array::{ArrayRef, DictionaryArray, RecordBatch};
use arrow::datatypes::Int32Type;
use arrow::ipc::root_as_footer;
use arrow::ipc::writer::FileWriter;
use mergus_engine_polars::{PolarsError, Step};
use mergus_ports::{CancelToken, FileSystem, PortError, ProcessOutput, Python, PythonTree};
use mergus_sim::SimFileSystem;

use super::{execute_step, plan_step};

/// The place of the offset, of the length of the metadata and of the length of the body in the
/// 24 bytes of a block.
const OFFSET: std::ops::Range<usize> = 0..8;
const METADATA: std::ops::Range<usize> = 8..12;
const BODY: std::ops::Range<usize> = 16..24;

/// A child that leaves `arrow` as the schema of its plan and as its result.
struct Child<'a> {
    files: &'a SimFileSystem,
    arrow: &'a [u8],
}

impl Python for Child<'_> {
    fn parse(&self, _source: &str) -> Result<PythonTree, PortError> {
        Ok(PythonTree::default())
    }

    fn run_cancellable(
        &self,
        _script: &str,
        _args: &[String],
        current_dir: &Path,
        _cancel: &CancelToken,
    ) -> Result<ProcessOutput, PortError> {
        for name in ["schema.arrow", "output.arrow"] {
            self.files.write(&current_dir.join(name), self.arrow)?;
        }
        let status = b"{\"status\": \"ok\"}";
        self.files.write(&current_dir.join("status.json"), status)?;
        Ok(ProcessOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        })
    }
}

/// The errors of planning and of executing a step whose child leaves `arrow`.
#[cfg(test)]
fn outcomes(arrow: &[u8]) -> [Option<PolarsError>; 2] {
    let files = SimFileSystem::new();
    let child = Child {
        files: &files,
        arrow,
    };
    let step = Step {
        model: "sales".to_owned(),
        step: "sales".to_owned(),
        module: "/project/models/sales.py".into(),
        lib: "/project/lib".into(),
    };
    let work = Path::new("/work");
    [
        plan_step(&child, &files, &step, &[], work).err(),
        execute_step(&child, &files, &step, &[], work).err(),
    ]
}

/// An Arrow file with one dictionary block and one block of rows.
#[cfg(test)]
fn file() -> Vec<u8> {
    let values: DictionaryArray<Int32Type> = ["north", "south", "north"].into_iter().collect();
    let batch = RecordBatch::try_from_iter([("region", Arc::new(values) as ArrayRef)]).unwrap();
    let mut writer = FileWriter::try_new(Vec::new(), &batch.schema()).unwrap();
    writer.write(&batch).unwrap();
    writer.into_inner().unwrap()
}

/// Where the 24 bytes of the dictionary block and of the block of rows start in `file`.
#[cfg(test)]
fn blocks(file: &[u8]) -> [usize; 2] {
    let end = file.len() - 10;
    let length = u32::from_le_bytes(file[end..end + 4].try_into().unwrap());
    let start = end - usize::try_from(length).unwrap();
    let footer = root_as_footer(&file[start..end]).unwrap();
    [footer.dictionaries(), footer.recordBatches()].map(|blocks| {
        let block = blocks.unwrap().get(0).0;
        let place = file[start..end]
            .windows(24)
            .position(|bytes| bytes == block);
        start + place.unwrap()
    })
}

#[test]
fn mg_req_0158_a_sound_arrow_file_is_read() {
    assert!(outcomes(&file()).iter().all(Option::is_none));
}

#[test]
fn mg_req_0158_a_block_outside_its_file_is_an_error() {
    let sound = file();
    let long = |number: i64| number.to_le_bytes().to_vec();
    let short = |number: i32| number.to_le_bytes().to_vec();
    let damages = [
        (OFFSET, long(-1)),
        (OFFSET, long(i64::MAX)),
        (OFFSET, long(i64::try_from(sound.len()).unwrap())),
        (METADATA, short(-1)),
        (METADATA, short(0)),
        (METADATA, short(7)),
        (METADATA, short(i32::MAX)),
        (BODY, long(-1)),
        (BODY, long(1 << 40)),
        (BODY, long(i64::MAX)),
    ];
    for block in blocks(&sound) {
        for (field, value) in &damages {
            let mut damaged = sound.clone();
            damaged[block + field.start..block + field.end].copy_from_slice(value);
            for outcome in outcomes(&damaged) {
                assert!(
                    matches!(&outcome, Some(PolarsError::Boundary { reason, .. })
                        if reason.contains("outside the file")),
                    "{field:?} = {value:?}: {outcome:?}"
                );
            }
        }
    }
}

#[test]
fn mg_req_0158_a_cut_arrow_file_is_an_error() {
    let sound = file();
    for length in 0..sound.len() {
        for outcome in outcomes(&sound[..length]) {
            assert!(
                matches!(&outcome, Some(PolarsError::Boundary { .. })),
                "{length} bytes: {outcome:?}"
            );
        }
    }
}
