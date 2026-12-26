//! The programs that the server starts, which only write what the test says.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mergus_ports::{Child, FileSystem as _, PortError, ProcessCommand, Spawner};
use mergus_runtime::CancelToken;
use mergus_sim::SimFileSystem;

/// A program started, and the file it writes to.
type Started = (ProcessCommand, Option<PathBuf>);

/// Programs that end at once, each after it wrote what the test says.
pub struct Programs {
    files: Arc<SimFileSystem>,
    started: Mutex<Vec<Started>>,
    next: Mutex<(String, Option<i32>)>,
}

impl Programs {
    /// Programs that write in `files`.
    pub fn new(files: Arc<SimFileSystem>) -> Self {
        Self {
            files,
            started: Mutex::default(),
            next: Mutex::default(),
        }
    }

    pub fn started(&self) -> Vec<Started> {
        self.started.lock().unwrap().clone()
    }

    /// The next program writes `output` and ends with `code`.
    pub fn next(&self, output: &str, code: Option<i32>) {
        *self.next.lock().unwrap() = (output.to_owned(), code);
    }
}

impl Spawner for Programs {
    fn spawn(&self, _: &ProcessCommand) -> Result<Box<dyn Child>, PortError> {
        panic!("the program would end with the server")
    }

    fn detach(
        &self,
        command: &ProcessCommand,
        output: Option<&Path>,
    ) -> Result<Box<dyn Child>, PortError> {
        let started = (command.clone(), output.map(Path::to_path_buf));
        self.started.lock().unwrap().push(started);
        let (text, code) = self.next.lock().unwrap().clone();
        if let Some(output) = output {
            self.files.write_new(output, text.as_bytes())?;
        }
        Ok(Box::new(Ended(code)))
    }

    fn own_id(&self) -> u32 {
        1
    }

    fn current_exe(&self) -> Result<PathBuf, PortError> {
        Ok(PathBuf::from("/usr/bin/mergus"))
    }

    fn on_termination(&self, _: CancelToken) {}
}

/// A program that ended.
struct Ended(Option<i32>);

impl Child for Ended {
    fn id(&self) -> u32 {
        2
    }

    fn take_stdout(&mut self) -> Option<Box<dyn std::io::Read + Send>> {
        None
    }

    fn try_wait(&mut self) -> Result<Option<Option<i32>>, PortError> {
        Ok(Some(self.0))
    }

    fn interrupt(&mut self) -> Result<(), PortError> {
        Ok(())
    }

    fn kill(&mut self) -> Result<(), PortError> {
        Ok(())
    }
}
