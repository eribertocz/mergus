//! What the filter answers to a call, computed as the kernel does.

use super::{ANY_BIT, AT_LEAST, EQUAL, LOAD, argument};
use super::{ARCH, ARCHITECTURE, NUMBER, REFUSE, RETURN, SIGNALS, own, program, word};

const ALLOW: u32 = libc::SECCOMP_RET_ALLOW;

/// What the filter of this process answers to the call `number` with `arguments`.
fn answer(signals: bool, number: i64, arguments: [u32; 2]) -> u32 {
    let mut program = program(signals);
    own(&mut program);
    let (mut place, mut loaded) = (0, 0);
    // Every jump goes forward, so no filter takes more steps than it has.
    for _ in 0..program.len() {
        let step = program[place];
        let jump = |holds: bool| usize::from(if holds { step.jt } else { step.jf });
        place += 1;
        match step.code {
            LOAD if step.k == ARCH => loaded = ARCHITECTURE,
            LOAD if step.k == NUMBER => loaded = word(number),
            LOAD if step.k == argument(0) => loaded = arguments[0],
            LOAD if step.k == argument(1) => loaded = arguments[1],
            LOAD => loaded = 0,
            EQUAL => place += jump(loaded == step.k),
            AT_LEAST => place += jump(loaded >= step.k),
            ANY_BIT => place += jump(loaded & step.k != 0),
            RETURN => return step.k,
            other => panic!("operation {other}"),
        }
    }
    panic!("no answer")
}

#[test]
fn mg_req_0688_signals_are_refused_where_landlock_lets_them() {
    for number in SIGNALS {
        assert_eq!(answer(true, number, [0; 2]), REFUSE, "{number}");
        assert_eq!(answer(false, number, [0; 2]), ALLOW);
    }
    assert_eq!(answer(true, libc::SYS_read, [0; 2]), ALLOW);
}

#[test]
fn mg_req_0688_only_the_requests_that_change_a_file_are_refused() {
    for request in super::CHANGES {
        assert_eq!(answer(false, libc::SYS_ioctl, [0, request]), REFUSE);
    }
    // `FIONREAD`, which reading a pipe uses.
    assert_eq!(answer(false, libc::SYS_ioctl, [0, 0x541B]), ALLOW);
}

#[test]
fn mg_req_0688_9_a_file_signals_no_process_and_watches_no_directory() {
    for request in super::FILE_SIGNALS {
        assert_eq!(answer(false, libc::SYS_fcntl, [0, request]), REFUSE);
    }
    for request in [libc::F_GETFL, libc::F_SETFL, libc::F_DUPFD_CLOEXEC] {
        let request = request.cast_unsigned();
        assert_eq!(answer(false, libc::SYS_fcntl, [0, request]), ALLOW);
    }
}

#[test]
fn mg_req_0688_9_a_process_is_changed_only_by_itself() {
    let own = std::process::id();
    let others = [1, own + 1, own - 1, u32::MAX, super::OWN];
    for number in super::ON_A_PROCESS {
        for process in [0, own] {
            assert_eq!(answer(false, number, [process, 1]), ALLOW, "{number}");
        }
        for process in others {
            assert_eq!(answer(false, number, [process, 0]), REFUSE, "{number}");
        }
    }
    for (number, one_process) in super::PRIORITIES {
        for process in [0, own] {
            assert_eq!(answer(false, number, [one_process, process]), ALLOW);
            // A group and a user.
            for other in [one_process + 1, one_process + 2] {
                assert_eq!(answer(false, number, [other, process]), REFUSE);
            }
        }
        for process in others {
            assert_eq!(answer(false, number, [one_process, process]), REFUSE);
        }
    }
}
