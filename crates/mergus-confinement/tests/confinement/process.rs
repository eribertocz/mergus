//! What the child tries on a process: each call by its name, and what the system answered.

#![allow(
    unsafe_code,
    reason = "MG-REQ-0170: the standard library has no call for these"
)]

use std::io;

/// The error of the last call when `done` says that it failed.
#[cfg(unix)]
fn answered(done: libc::c_long) -> io::Result<()> {
    if done < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// `name:ok`, or `name:` and the kind of the error, for each call of `calls`.
#[cfg(any(unix, windows))]
fn shown<const N: usize>(calls: [(&str, io::Result<()>); N]) -> String {
    calls
        .map(|(name, seen)| match seen {
            Ok(()) => format!("{name}:ok"),
            Err(error) => format!("{name}:{:?}", error.kind()),
        })
        .join(" ")
}

/// Gives the process `process`, 0 for the child, what the child itself has: its limits, its
/// priority, its processors and its scheduling, so that nothing changes when a call works.
// size: one list of calls, each with its arguments, one per line
#[cfg(target_os = "linux")]
pub(crate) fn change(process: i32) -> String {
    use libc::syscall;
    let mut limits = [0_u64; 2];
    let mut processors = [0_u64; 16];
    let mut scheduling = [0_u32; 14];
    let parameters = 0_i32;
    let core = libc::RLIMIT_CORE;
    let bytes = size_of_val(&processors);
    // SAFETY: each pointer is to a value above, of the size the call takes, which outlives it.
    let calls = unsafe {
        syscall(
            libc::SYS_prlimit64,
            0,
            core,
            std::ptr::null::<u64>(),
            &raw mut limits,
        );
        syscall(libc::SYS_sched_getaffinity, 0, bytes, &raw mut processors);
        syscall(
            libc::SYS_sched_getattr,
            0,
            &raw mut scheduling,
            size_of_val(&scheduling),
            0,
        );
        let nice = libc::getpriority(libc::PRIO_PROCESS, 0);
        [
            (
                "limits",
                syscall(
                    libc::SYS_prlimit64,
                    process,
                    core,
                    &raw const limits,
                    0_usize,
                ),
            ),
            (
                "priority",
                syscall(libc::SYS_setpriority, libc::PRIO_PROCESS, process, nice),
            ),
            ("disk", syscall(libc::SYS_ioprio_set, 1, process, 0)),
            (
                "processors",
                syscall(
                    libc::SYS_sched_setaffinity,
                    process,
                    bytes,
                    &raw const processors,
                ),
            ),
            (
                "policy",
                syscall(
                    libc::SYS_sched_setscheduler,
                    process,
                    0,
                    &raw const parameters,
                ),
            ),
            (
                "parameters",
                syscall(libc::SYS_sched_setparam, process, &raw const parameters),
            ),
            (
                "scheduling",
                syscall(libc::SYS_sched_setattr, process, &raw const scheduling, 0),
            ),
            (
                "memory",
                syscall(
                    libc::SYS_move_pages,
                    process,
                    0,
                    0_usize,
                    0_usize,
                    0_usize,
                    0,
                ),
            ),
            ("signal", syscall(libc::SYS_kill, process, 0)),
        ]
        .map(|(name, done)| (name, answered(done)))
    };
    shown(calls)
}

/// Tries what the child may do on nothing at all: change the group and the user it belongs to
/// with Mergus, take the signals of a file to `process`, remove a semaphore, and watch `dir`.
#[cfg(target_os = "linux")]
pub(crate) fn reach(process: i32, dir: &std::path::Path) -> io::Result<String> {
    use std::os::fd::AsRawFd;

    use libc::syscall;
    let opened = std::fs::File::open(dir)?;
    let path = std::ffi::CString::new(dir.as_os_str().as_encoded_bytes())?;
    // SAFETY: the calls take numbers, an open descriptor and a text that ends with a zero.
    let calls = unsafe {
        let nice = libc::getpriority(libc::PRIO_PROCESS, 0);
        [
            (
                "group",
                syscall(libc::SYS_setpriority, libc::PRIO_PGRP, 0, nice),
            ),
            (
                "user",
                syscall(libc::SYS_setpriority, libc::PRIO_USER, 0, nice),
            ),
            ("disk-of-group", syscall(libc::SYS_ioprio_set, 2, 0, 0)),
            ("owner", libc::fcntl(0, libc::F_SETOWN, process).into()),
            (
                "semaphore",
                syscall(libc::SYS_semctl, i32::MAX, 0, libc::IPC_RMID, 0),
            ),
            ("inotify", syscall(libc::SYS_inotify_init1, 0)),
            (
                "watch",
                syscall(
                    libc::SYS_inotify_add_watch,
                    0,
                    path.as_ptr(),
                    libc::IN_CREATE,
                ),
            ),
            (
                "notify",
                libc::fcntl(opened.as_raw_fd(), libc::F_NOTIFY, 4).into(),
            ),
        ]
        .map(|(name, done)| (name, answered(done)))
    };
    Ok(shown(calls))
}

/// Gives the process `process`, 0 for the child, the priority of the child, and signals it with
/// no signal.
#[cfg(target_os = "macos")]
pub(crate) fn change(process: i32) -> String {
    let who = process.cast_unsigned();
    // SAFETY: the calls take numbers only.
    let calls = unsafe {
        let nice = libc::getpriority(libc::PRIO_PROCESS, 0);
        let own = if process == 0 {
            libc::getpid()
        } else {
            process
        };
        [
            ("priority", libc::setpriority(libc::PRIO_PROCESS, who, nice)),
            ("signal", libc::kill(own, 0)),
        ]
        .map(|(name, done)| (name, answered(done.into())))
    };
    shown(calls)
}

/// Opens the process `process`, 0 for the child, with each right that changes it.
#[cfg(windows)]
pub(crate) fn change(process: i32) -> String {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SET_INFORMATION, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
    };
    let process = match process.cast_unsigned() {
        0 => std::process::id(),
        other => other,
    };
    shown(
        [
            ("priority", PROCESS_SET_INFORMATION),
            ("limits", PROCESS_SET_QUOTA),
            ("signal", PROCESS_TERMINATE),
        ]
        .map(|(name, right)| {
            // SAFETY: the call takes numbers only.
            let opened = unsafe { OpenProcess(right, 0, process) };
            if opened.is_null() {
                return (name, Err(io::Error::last_os_error()));
            }
            // SAFETY: the call above gave the handle, which nothing uses after this.
            unsafe { CloseHandle(opened) };
            (name, Ok(()))
        }),
    )
}
