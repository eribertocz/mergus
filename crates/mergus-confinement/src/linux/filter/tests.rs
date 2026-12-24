//! What the filter answers to a call, computed as the kernel does.

use super::{ABSENT, NO_SUCH_CALL, OLDER, REFUSED};
use super::{ANY_BIT, AT_LEAST, EQUAL, LOAD, argument};
use super::{ARCH, ARCHITECTURE, NUMBER, REFUSE, RETURN, SIGNALS, own, program, word};

const ALLOW: u32 = libc::SECCOMP_RET_ALLOW;

/// What the filter of this process answers to the call `number` of `architecture` with
/// `arguments`.
fn run(landlock: libc::c_long, architecture: u32, number: u32, arguments: [u32; 3]) -> u32 {
    let mut program = program(landlock);
    own(&mut program);
    let (mut place, mut loaded) = (0, 0);
    // Every jump goes forward, so no filter takes more steps than it has.
    for _ in 0..program.len() {
        let step = program[place];
        let jump = |holds: bool| usize::from(if holds { step.jt } else { step.jf });
        place += 1;
        match step.code {
            LOAD if step.k == ARCH => loaded = architecture,
            LOAD if step.k == NUMBER => loaded = number,
            LOAD => {
                let place = (0..3).find(|place| step.k == argument(*place));
                loaded = arguments[usize::try_from(place.unwrap()).unwrap()];
            }
            EQUAL => place += jump(loaded == step.k),
            AT_LEAST => place += jump(loaded >= step.k),
            ANY_BIT => place += jump(loaded & step.k != 0),
            RETURN => return step.k,
            other => panic!("operation {other}"),
        }
    }
    panic!("no answer")
}

/// What the filter answers to the call `number` with `arguments`.
fn called(number: i64, arguments: [u32; 3]) -> u32 {
    run(6, ARCHITECTURE, word(number), arguments)
}

/// What the filter answers to the call `number` with its first two arguments.
fn answer(landlock: libc::c_long, number: i64, [first, second]: [u32; 2]) -> u32 {
    run(landlock, ARCHITECTURE, word(number), [first, second, 0])
}

#[test]
fn mg_req_0688_every_call_of_the_list_is_refused_whatever_its_arguments() {
    for number in REFUSED.into_iter().chain(OLDER) {
        for arguments in [[0; 3], [u32::MAX; 3]] {
            assert_eq!(called(number, arguments), REFUSE, "{number}");
        }
    }
    for number in ABSENT {
        assert_eq!(called(number, [0; 3]), NO_SUCH_CALL, "{number}");
    }
    for number in [libc::SYS_read, libc::SYS_write, libc::SYS_mmap] {
        assert_eq!(called(number, [u32::MAX; 3]), ALLOW, "{number}");
    }
}

#[test]
fn mg_req_0688_a_call_with_the_numbers_of_another_architecture_is_not_run() {
    let read = word(libc::SYS_read);
    assert_eq!(
        run(6, !ARCHITECTURE, read, [0; 3]),
        libc::SECCOMP_RET_KILL_PROCESS
    );
    #[cfg(target_arch = "x86_64")]
    for number in [super::X32, super::X32 + read] {
        assert_eq!(run(6, ARCHITECTURE, number, [0; 3]), REFUSE);
    }
}

#[test]
fn mg_req_0688_a_thread_starts_and_a_process_does_not() {
    let thread = (libc::CLONE_VM | libc::CLONE_THREAD).cast_unsigned();
    assert_eq!(called(libc::SYS_clone, [thread, 0, 0]), ALLOW);
    for flags in [0, libc::CLONE_VM.cast_unsigned()] {
        assert_eq!(called(libc::SYS_clone, [flags, thread, thread]), REFUSE);
    }
}

#[test]
fn mg_req_0688_a_file_opened_to_read_is_not_cut() {
    let cut = |access: i32| (access | libc::O_TRUNC).cast_unsigned();
    let opened = |flags: u32| {
        #[cfg(target_arch = "x86_64")]
        assert_eq!(
            called(libc::SYS_open, [0, flags, 0]),
            called(libc::SYS_openat, [0, 0, flags])
        );
        called(libc::SYS_openat, [0, 0, flags])
    };
    assert_eq!(opened(cut(libc::O_RDONLY)), REFUSE);
    // Landlock sees these itself.
    for flags in [cut(libc::O_WRONLY), cut(libc::O_RDWR), 0] {
        assert_eq!(opened(flags), ALLOW, "{flags}");
    }
}

#[test]
fn mg_req_0688_signals_are_refused_where_landlock_lets_them() {
    for number in SIGNALS {
        assert_eq!(answer(5, number, [0; 2]), REFUSE, "{number}");
        assert_eq!(answer(6, number, [0; 2]), ALLOW);
    }
    assert_eq!(answer(5, libc::SYS_read, [0; 2]), ALLOW);
}

#[test]
fn mg_req_0688_only_the_requests_that_change_a_file_are_refused() {
    for request in super::CHANGES {
        assert_eq!(answer(6, libc::SYS_ioctl, [0, request]), REFUSE);
    }
    // `FIONREAD`, which reading a pipe uses.
    assert_eq!(answer(6, libc::SYS_ioctl, [0, 0x541B]), ALLOW);
}

#[test]
fn mg_req_0688_9_a_file_signals_no_process_and_watches_no_directory() {
    for request in super::FILE_SIGNALS {
        assert_eq!(answer(6, libc::SYS_fcntl, [0, request]), REFUSE);
    }
    for request in [libc::F_GETFL, libc::F_SETFL, libc::F_DUPFD_CLOEXEC] {
        let request = request.cast_unsigned();
        assert_eq!(answer(6, libc::SYS_fcntl, [0, request]), ALLOW);
    }
}

#[test]
fn mg_req_0688_9_a_process_is_changed_only_by_itself() {
    let own = std::process::id();
    let others = [1, own + 1, own - 1, u32::MAX, super::OWN];
    for number in super::ON_A_PROCESS {
        for process in [0, own] {
            assert_eq!(answer(6, number, [process, 1]), ALLOW, "{number}");
        }
        for process in others {
            assert_eq!(answer(6, number, [process, 0]), REFUSE, "{number}");
        }
    }
    for (number, one_process) in super::PRIORITIES {
        for process in [0, own] {
            assert_eq!(answer(6, number, [one_process, process]), ALLOW);
            // A group and a user.
            for other in [one_process + 1, one_process + 2] {
                assert_eq!(answer(6, number, [other, process]), REFUSE);
            }
        }
        for process in others {
            assert_eq!(answer(6, number, [one_process, process]), REFUSE);
        }
    }
}
