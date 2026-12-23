//! The seccomp filter: a short program the kernel runs before each system call of the child.
//! It refuses new sockets, new processes, and the changes of files Landlock does not see; every
//! other call goes on.

use std::io;

use libc::sock_filter;

/// The calls refused with "permission denied", on every architecture.
const REFUSED: [i64; 31] = [
    // The network, and local sockets with it: the keychain answers on one.
    libc::SYS_socket,
    libc::SYS_socketpair,
    // It can open sockets without the calls above.
    libc::SYS_io_uring_setup,
    // A new process that replaces no other.
    libc::SYS_execveat,
    // The memory and the descriptors of another process.
    libc::SYS_ptrace,
    libc::SYS_process_vm_readv,
    libc::SYS_process_vm_writev,
    libc::SYS_pidfd_getfd,
    // The keys the kernel keeps for the user.
    libc::SYS_add_key,
    libc::SYS_request_key,
    libc::SYS_keyctl,
    // Memory, messages and semaphores shared with other processes.
    libc::SYS_shmget,
    libc::SYS_shmat,
    libc::SYS_msgget,
    libc::SYS_semget,
    libc::SYS_mq_open,
    // Landlock 1 and 2 do not see that a file is cut.
    libc::SYS_truncate,
    // No Landlock sees a change of permissions, owner, times or attributes, which reaches any
    // file of the user by its path.
    libc::SYS_fchmod,
    libc::SYS_fchmodat,
    FCHMODAT2,
    libc::SYS_fchown,
    libc::SYS_fchownat,
    libc::SYS_utimensat,
    libc::SYS_setxattr,
    libc::SYS_lsetxattr,
    libc::SYS_fsetxattr,
    libc::SYS_removexattr,
    libc::SYS_lremovexattr,
    libc::SYS_fremovexattr,
    SETXATTRAT,
    FILE_SETATTR,
];

/// `fchmodat2`, `setxattrat`, `file_setattr` and `removexattrat`: newer than some versions of the
/// C library.
const FCHMODAT2: i64 = 452;
const SETXATTRAT: i64 = 463;
const REMOVEXATTRAT: i64 = 466;
const FILE_SETATTR: i64 = 469;

/// The calls that signal another process, refused when Landlock does not: before its version 6
/// it has no scope for signals.
const SIGNALS: [i64; 6] = [
    libc::SYS_kill,
    libc::SYS_tkill,
    libc::SYS_tgkill,
    libc::SYS_rt_sigqueueinfo,
    libc::SYS_rt_tgsigqueueinfo,
    libc::SYS_pidfd_send_signal,
];

/// The requests of `ioctl` that change the attributes of a file opened to read:
/// `FS_IOC_SETFLAGS`, its form of 32 bits, and `FS_IOC_FSSETXATTR`.
const CHANGES: [u32; 3] = [0x4008_6602, 0x4004_6602, 0x401C_5820];

/// The older forms of the calls above, which only this architecture has.
#[cfg(target_arch = "x86_64")]
const OLDER: [i64; 9] = [
    libc::SYS_fork,
    libc::SYS_vfork,
    libc::SYS_chmod,
    libc::SYS_chown,
    libc::SYS_lchown,
    libc::SYS_utime,
    libc::SYS_utimes,
    libc::SYS_futimesat,
    REMOVEXATTRAT,
];
#[cfg(not(target_arch = "x86_64"))]
const OLDER: [i64; 1] = [REMOVEXATTRAT];

/// The calls answered as if the kernel did not have them: the C library then uses the older
/// one, whose arguments the filter can read.
const ABSENT: [i64; 2] = [libc::SYS_clone3, libc::SYS_openat2];

/// The architecture the numbers above belong to, as the kernel names it.
#[cfg(target_arch = "x86_64")]
const ARCHITECTURE: u32 = 0xC000_003E;
#[cfg(target_arch = "aarch64")]
const ARCHITECTURE: u32 = 0xC000_00B7;

/// The bit of the numbers of x32, a second set of numbers for the same calls on `x86_64`.
const X32: u32 = 0x4000_0000;

/// Where the kernel puts the number of the call, its architecture, and the low half of its
/// arguments.
const NUMBER: u32 = 0;
const ARCH: u32 = 4;
const fn argument(index: u32) -> u32 {
    16 + 8 * index
}

/// The operations of the filter: load a word, jump, return.
const LOAD: u16 = (libc::BPF_LD | libc::BPF_W | libc::BPF_ABS) as u16;
const EQUAL: u16 = (libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K) as u16;
const AT_LEAST: u16 = (libc::BPF_JMP | libc::BPF_JGE | libc::BPF_K) as u16;
const ANY_BIT: u16 = (libc::BPF_JMP | libc::BPF_JSET | libc::BPF_K) as u16;
const RETURN: u16 = (libc::BPF_RET | libc::BPF_K) as u16;

/// The answer of a refused call: `EACCES`, which Python raises as `PermissionError`.
const REFUSE: u32 = libc::SECCOMP_RET_ERRNO | libc::EACCES as u32;
const NO_SUCH_CALL: u32 = libc::SECCOMP_RET_ERRNO | libc::ENOSYS as u32;

/// One operation; `yes` and `no` are how many operations a jump skips.
const fn op(code: u16, k: u32, yes: u8, no: u8) -> sock_filter {
    sock_filter {
        code,
        jt: yes,
        jf: no,
        k,
    }
}

/// The filter; `signals` is whether it refuses every signal.
pub(super) fn program(signals: bool) -> Vec<sock_filter> {
    let mut program = vec![
        op(LOAD, ARCH, 0, 0),
        op(EQUAL, ARCHITECTURE, 1, 0),
        op(RETURN, libc::SECCOMP_RET_KILL_PROCESS, 0, 0),
        op(LOAD, NUMBER, 0, 0),
    ];
    if cfg!(target_arch = "x86_64") {
        program.push(op(AT_LEAST, X32, 0, 1));
        program.push(op(RETURN, REFUSE, 0, 0));
    }
    let signals = SIGNALS.into_iter().filter(|_| signals);
    for number in REFUSED.into_iter().chain(OLDER).chain(signals) {
        program.push(op(EQUAL, word(number), 0, 1));
        program.push(op(RETURN, REFUSE, 0, 0));
    }
    for number in ABSENT {
        program.push(op(EQUAL, word(number), 0, 1));
        program.push(op(RETURN, NO_SUCH_CALL, 0, 0));
    }
    // `clone` makes a thread, which is allowed, or a process.
    program.extend([
        op(EQUAL, word(libc::SYS_clone), 0, 4),
        op(LOAD, argument(0), 0, 0),
        op(ANY_BIT, libc::CLONE_THREAD.cast_unsigned(), 1, 0),
        op(RETURN, REFUSE, 0, 0),
        op(RETURN, libc::SECCOMP_RET_ALLOW, 0, 0),
    ]);
    program.extend([
        op(EQUAL, word(libc::SYS_ioctl), 0, 6),
        op(LOAD, argument(1), 0, 0),
        op(EQUAL, CHANGES[0], 2, 0),
        op(EQUAL, CHANGES[1], 1, 0),
        op(EQUAL, CHANGES[2], 0, 1),
        op(RETURN, REFUSE, 0, 0),
        op(RETURN, libc::SECCOMP_RET_ALLOW, 0, 0),
    ]);
    cutting(&mut program, libc::SYS_openat, 2);
    #[cfg(target_arch = "x86_64")]
    cutting(&mut program, libc::SYS_open, 1);
    program.push(op(RETURN, libc::SECCOMP_RET_ALLOW, 0, 0));
    program
}

/// Refuses the call `number` when its flags, its argument `flags`, open a file to read and cut
/// it at once: an older Landlock takes that for a read.
fn cutting(program: &mut Vec<sock_filter>, number: i64, flags: u32) {
    program.extend([
        op(EQUAL, word(number), 0, 5),
        op(LOAD, argument(flags), 0, 0),
        op(ANY_BIT, libc::O_TRUNC.cast_unsigned(), 0, 2),
        op(ANY_BIT, libc::O_ACCMODE.cast_unsigned(), 1, 0),
        op(RETURN, REFUSE, 0, 0),
        op(RETURN, libc::SECCOMP_RET_ALLOW, 0, 0),
    ]);
}

/// The number of a call as the filter compares it. Every number above is small and positive.
fn word(number: i64) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

/// Checks that the kernel takes filters that answer with an error.
pub(super) fn check() -> io::Result<()> {
    /// `SECCOMP_GET_ACTION_AVAIL`.
    const GET_ACTION_AVAIL: u32 = 2;
    let action = libc::SECCOMP_RET_KILL_PROCESS;
    // SAFETY: the call reads one word, `action`, which outlives it.
    let done = unsafe {
        libc::syscall(
            libc::SYS_seccomp,
            GET_ACTION_AVAIL,
            0_u32,
            &raw const action,
        )
    };
    super::result(done)
}

/// Puts `program` before every later system call of this process, for good.
pub(super) fn install(program: &[sock_filter]) -> io::Result<()> {
    let filter = libc::sock_fprog {
        len: u16::try_from(program.len()).unwrap_or(u16::MAX),
        filter: program.as_ptr().cast_mut(),
    };
    // SAFETY: `filter` names `program` and its length, and the kernel copies it, never writes
    // it, before the call returns.
    let done = unsafe {
        libc::prctl(
            libc::PR_SET_SECCOMP,
            libc::SECCOMP_MODE_FILTER,
            &raw const filter,
        )
    };
    super::result(done.into())
}

#[cfg(test)]
mod tests {
    use super::{ABSENT, NO_SUCH_CALL, OLDER, REFUSED};
    use super::{ANY_BIT, AT_LEAST, EQUAL, LOAD, argument};
    use super::{ARCH, ARCHITECTURE, NUMBER, REFUSE, RETURN, SIGNALS, program, word};

    /// The answer of a call that goes on.
    const ALLOW: u32 = libc::SECCOMP_RET_ALLOW;

    /// What `program(signals)` answers to the call `number` of `architecture` with `arguments`.
    fn run(signals: bool, architecture: u32, number: u32, arguments: [u32; 3]) -> u32 {
        let program = program(signals);
        let (mut place, mut loaded) = (0, 0);
        loop {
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
    }

    /// What the filter answers to the call `number` with `arguments`.
    fn called(number: i64, arguments: [u32; 3]) -> u32 {
        run(false, ARCHITECTURE, word(number), arguments)
    }

    /// What the filter answers to the call `number` with `second` as its second argument.
    fn answer(signals: bool, number: i64, second: u32) -> u32 {
        run(signals, ARCHITECTURE, word(number), [0, second, 0])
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
            run(false, !ARCHITECTURE, read, [0; 3]),
            libc::SECCOMP_RET_KILL_PROCESS
        );
        #[cfg(target_arch = "x86_64")]
        for number in [super::X32, super::X32 + read] {
            assert_eq!(run(false, ARCHITECTURE, number, [0; 3]), REFUSE);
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
            assert_eq!(answer(true, number, 0), REFUSE, "{number}");
            assert_eq!(answer(false, number, 0), libc::SECCOMP_RET_ALLOW);
        }
        assert_eq!(answer(true, libc::SYS_read, 0), libc::SECCOMP_RET_ALLOW);
    }

    #[test]
    fn mg_req_0688_only_the_requests_that_change_a_file_are_refused() {
        for request in super::CHANGES {
            assert_eq!(answer(false, libc::SYS_ioctl, request), REFUSE);
        }
        // `FIONREAD`, which reading a pipe uses.
        let allowed = answer(false, libc::SYS_ioctl, 0x541B);
        assert_eq!(allowed, libc::SECCOMP_RET_ALLOW);
    }
}
