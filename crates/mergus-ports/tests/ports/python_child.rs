//! Tests of the confined child of the real `Python` port (MG-REQ-0679, MG-REQ-0688): what it says
//! and hears, and how it ends. A missing interpreter skips them, except in CI (`CI` set), where it
//! fails.

use std::path::{Path, PathBuf};
use std::time::Duration;

use mergus_ports::real::{RealClock, RealFileSystem, RealPython};
use mergus_ports::{CancelToken, Clock, Conversation, FileSystem, Message, PortError, Python};

use crate::python::{python, scratch, search_path};

/// The program that runs the command its first argument gives.
const RUN: &str = "import subprocess, sys\nsubprocess.run(sys.argv[1], check=True)\n";

/// The interpreter for a project at `root` and the empty directory of its confined child. On
/// Windows, a child may not read the interpreter of CI: this runs each command the error gives, as
/// its user would (MG-REQ-0688.7).
#[cfg(test)]
fn confined(root: &Path) -> Option<(RealPython, PathBuf)> {
    let python = python(root)?;
    let dir = root.join("child");
    RealFileSystem.create_dir_all(&dir).unwrap();
    let cancel = CancelToken::new();
    for _ in 0..8 {
        let Err(error) = python.converse(&program("", &dir, &cancel), &mut |_, _| Ok(())) else {
            break;
        };
        assert_eq!(error.code(), Some("MG-0649"), "{error}");
        let text = crate::said(&error);
        let (_, command) = text.split_once("to allow it, run: ").unwrap();
        python.run(RUN, &[command.to_owned()], root).unwrap();
    }
    Some((python, dir))
}

/// The conversation of `script` in `current_dir`.
#[cfg(test)]
fn program<'a>(
    script: &'a str,
    current_dir: &'a Path,
    cancel: &'a CancelToken,
) -> Conversation<'a> {
    Conversation {
        script,
        current_dir,
        cancel,
    }
}

/// The error of a pipe.
#[cfg(test)]
fn pipe(error: std::io::Error) -> PortError {
    PortError::Failed(Message::said(error))
}

#[test]
fn mg_req_0679_a_child_speaks_over_its_pipes() {
    let Some((python, dir)) = confined(&scratch("converse")) else {
        return;
    };
    let cancel = CancelToken::new();
    // More than a pipe holds goes each way, in turns. Bytes: Windows changes the end of a line
    // of text.
    let script = "import os, sys\n\
        for line in sys.stdin.buffer:\n    sys.stdout.buffer.write(line.upper())\n    sys.stdout.buffer.flush()\n\
        sys.stderr.write('e' * 200000 + ' ' + os.environ['TMPDIR'])\n\
        sys.exit(3)\n";
    let sent = format!("{}\n", "a".repeat(300_000));
    let mut heard = Vec::new();
    let output = python
        .converse(&program(script, &dir, &cancel), &mut |from, to| {
            for _ in 0..3 {
                to.write_all(sent.as_bytes()).map_err(pipe)?;
                to.flush().map_err(pipe)?;
                let mut line = vec![0; sent.len()];
                from.read_exact(&mut line).map_err(pipe)?;
                heard.push(line);
            }
            Ok(())
        })
        .unwrap();
    assert!(heard == vec![sent.to_uppercase().into_bytes(); 3]);
    assert_eq!(output.code, Some(3));
    assert!(output.stdout.is_empty());
    // The end of its standard error is kept, and its temporary files are its own.
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(stderr.len(), 65_536);
    assert!(stderr.ends_with(&format!("e {}", dir.display())));
}

#[test]
fn mg_req_0688_a_child_has_the_variables_of_its_interpreter_and_its_own_temporary_files() {
    let root = scratch("variables");
    let Some((_, dir)) = confined(&root) else {
        return;
    };
    let mut env = search_path();
    env.push(("PURPOSE".to_owned(), "sales".to_owned()));
    let python = RealPython::locate(None, &root, env).unwrap();
    let script = "import os\nprint(os.environ['PURPOSE'], os.environ['TMPDIR'], flush=True)\n";
    let mut said = String::new();
    let cancel = CancelToken::new();
    let output = python.converse(&program(script, &dir, &cancel), &mut |from, _| {
        from.read_to_string(&mut said).map(|_| ()).map_err(pipe)
    });
    assert_eq!(output.unwrap().code, Some(0));
    assert_eq!(said.trim_end(), format!("sales {}", dir.display()));
}

#[test]
fn mg_req_0679_a_failed_caller_kills_the_child() {
    let Some((python, dir)) = confined(&scratch("caller")) else {
        return;
    };
    let clock = RealClock::new();
    let started = clock.monotonic();
    let cancel = CancelToken::new();
    let failed = PortError::Failed(Message::said("enough"));
    let sleeps = program("import time\ntime.sleep(60)\n", &dir, &cancel);
    let ended = python.converse(&sleeps, &mut |_, _| Err(failed.clone()));
    assert_eq!(ended, Err(failed));
    assert!(clock.monotonic().elapsed() - started.elapsed() < Duration::from_secs(30));
    let missing = dir.join("missing");
    assert!(matches!(
        python.converse(&program("", &missing, &cancel), &mut |_, _| Ok(())),
        Err(PortError::NotFound(_))
    ));
}

#[test]
fn mg_req_0708_cancel_kills_the_running_python_child() {
    let Some((python, step)) = confined(&scratch("cancel")) else {
        return;
    };
    // A child that writes its process id, then never ends by itself: the same on Unix and
    // on Windows.
    let script = "import os, time\n\
        with open('pid.tmp', 'w') as file:\n    file.write(str(os.getpid()))\n\
        os.replace('pid.tmp', 'pid')\n\
        time.sleep(60)\n";
    let cancel = CancelToken::new();
    let setter = cancel.clone();
    let pid_file = step.join("pid");
    // The watcher reads a copy of this clock: another one would count from its own start.
    let clock = RealClock::new();
    let started = clock.monotonic();
    let watcher = std::thread::spawn(move || {
        while !RealFileSystem.exists(&pid_file).unwrap()
            && clock.monotonic().elapsed() - started.elapsed() < Duration::from_secs(30)
        {
            clock.sleep(Duration::from_millis(5));
        }
        setter.cancel();
    });
    // The caller waits for a word that never comes, until the child is killed.
    let run = python.converse(&program(script, &step, &cancel), &mut |from, _| {
        from.read_to_end(&mut Vec::new()).map(|_| ()).map_err(pipe)
    });
    watcher.join().unwrap();
    assert_eq!(run, Err(PortError::Cancelled));
    assert!(clock.monotonic().elapsed() - started.elapsed() < Duration::from_secs(30));
    // The child was killed and reaped: no process, not even a zombie, has its id.
    let pid = String::from_utf8(RealFileSystem.read(&step.join("pid")).unwrap()).unwrap();
    #[cfg(target_os = "linux")]
    assert!(
        !RealFileSystem
            .exists(&Path::new("/proc").join(pid))
            .unwrap()
    );
    #[cfg(not(target_os = "linux"))]
    let _ = pid;
    // Once the token is set, no child starts.
    RealFileSystem.remove_file(&step.join("pid")).unwrap();
    let run = python.converse(&program(script, &step, &cancel), &mut |_, _| Ok(()));
    assert_eq!(run, Err(PortError::Cancelled));
    assert!(!RealFileSystem.exists(&step.join("pid")).unwrap());
}
