//! Linux: Landlock for files, seccomp for the network and new processes (MG-REQ-0688).

mod filter;

use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command as StdCommand;

use landlock::{
    ABI, Access, AccessFs, BitFlags, CompatLevel, Compatible, PathBeneath, PathFd, Ruleset,
    RulesetAttr, RulesetCreated, RulesetCreatedAttr, Scope,
};

use crate::child::ConfinedChild;
use crate::{Command, ConfinementError, unix};

/// The newest Landlock this crate knows; what an older kernel lacks is left out, and the
/// seccomp filter refuses the parts that matter: truncating a file (Landlock 3), and signals to
/// other processes ([`SIGNALS`]).
const NEWEST: ABI = ABI::V6;

/// The first version of Landlock that keeps signals inside the child.
const SIGNALS: libc::c_long = 6;

/// The libraries of the system, which it needs to start any program, and its data.
const SYSTEM: [&str; 13] = [
    "/lib",
    "/lib32",
    "/lib64",
    "/usr/lib",
    "/usr/lib32",
    "/usr/lib64",
    "/usr/local/lib",
    "/nix/store",
    "/gnu/store",
    "/usr/share/zoneinfo",
    "/etc/ld.so.cache",
    "/etc/localtime",
    "/etc/ssl/openssl.cnf",
];

/// What the system says of the machine. Nothing of `/proc` that belongs to a process is here:
/// the environment of Mergus is readable there.
const MACHINE: [&str; 6] = [
    "/proc/cpuinfo",
    "/proc/meminfo",
    "/proc/stat",
    "/proc/sys/vm/overcommit_memory",
    "/sys/devices/system/cpu",
    "/sys/fs/cgroup",
];

/// The devices every program may read.
const DEVICES: [&str; 4] = ["/dev/null", "/dev/zero", "/dev/random", "/dev/urandom"];

/// Checks that the kernel has Landlock and seccomp filters.
pub(crate) fn check() -> Result<(), ConfinementError> {
    version().map(drop)
}

/// The version of Landlock of a kernel that has both.
fn version() -> Result<libc::c_long, ConfinementError> {
    // SAFETY: with a null attribute, a size of 0 and the version flag (1), the call reads no
    // memory and only returns the version of Landlock.
    let version = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<libc::c_void>(),
            0_usize,
            1_u32,
        )
    };
    if version < 1 {
        return Err(missing("Landlock", &io::Error::last_os_error()));
    }
    filter::check().map_err(|error| missing("seccomp", &error))?;
    Ok(version)
}

/// The error of a kernel without `mechanism`, or whose administrator turned it off.
fn missing(mechanism: &'static str, error: &dyn std::fmt::Display) -> ConfinementError {
    ConfinementError::Missing {
        mechanism,
        detail: error.to_string(),
    }
}

/// Starts `command`. The rules are prepared here; the child applies them to itself after the
/// fork and before it runs the program, so no instruction of the program runs without them.
pub(crate) fn spawn(command: &Command) -> Result<ConfinedChild, ConfinementError> {
    let version = version()?;
    let rules = rules(command)?;
    let program = filter::program(version < SIGNALS);
    let mut child = StdCommand::new(&command.program);
    child.args(&command.args);
    // SAFETY: between the fork and the exec the closure only makes system calls with values
    // prepared before the fork, which it owns: it allocates nothing, takes no lock and does not
    // panic, as a child of a process with several threads requires.
    unsafe {
        child.pre_exec(move || {
            close_inherited()?;
            own_process(&rules)?;
            enforce(&rules)?;
            filter::install(&program)
        });
    }
    unix::start(command, &mut child)
}

/// The Landlock rules of `command`, as the descriptor of the kernel.
fn rules(command: &Command) -> Result<OwnedFd, ConfinementError> {
    let built = |error: &dyn std::fmt::Display| missing("Landlock", error);
    let read = AccessFs::from_read(NEWEST);
    let write = AccessFs::from_all(NEWEST);
    let mut rules = Ruleset::default()
        .set_compatibility(CompatLevel::BestEffort)
        .handle_access(write)
        .and_then(|rules| rules.scope(Scope::AbstractUnixSocket | Scope::Signal))
        .and_then(Ruleset::create)
        .map_err(|error| built(&error))?;
    let plain = AccessFs::ReadFile | AccessFs::ReadDir;
    for path in SYSTEM {
        rules = allow(rules, Path::new(path), read)?;
    }
    for path in MACHINE.into_iter().chain(DEVICES) {
        rules = allow(rules, Path::new(path), plain)?;
    }
    rules = allow(rules, Path::new("/dev/null"), plain | AccessFs::WriteFile)?;
    for path in &command.read {
        rules = allow(rules, &path.path, read)?;
    }
    // The child runs no program it wrote.
    rules = allow(
        rules,
        &command.dir,
        write & !BitFlags::from(AccessFs::Execute),
    )?;
    Option::<OwnedFd>::from(rules).ok_or_else(|| missing("Landlock", &"the kernel gave no rules"))
}

/// Allows `access` under `path`; a path that does not exist needs no rule.
fn allow(
    rules: RulesetCreated,
    path: &Path,
    access: BitFlags<AccessFs>,
) -> Result<RulesetCreated, ConfinementError> {
    let Ok(descriptor) = PathFd::new(path) else {
        return Ok(rules);
    };
    // The kernel refuses the rights of a directory on a file.
    let access = if path.is_dir() {
        access
    } else {
        access & AccessFs::from_file(NEWEST)
    };
    rules
        .add_rule(PathBeneath::new(descriptor, access))
        .map_err(|error| missing("Landlock", &error))
}

/// Closes, once the program starts, every descriptor this process did not mean to share: one of
/// a store would stay readable whatever the rules say.
fn close_inherited() -> io::Result<()> {
    // SAFETY: the call takes three numbers. It only marks descriptors 3 and above.
    let done = unsafe {
        libc::syscall(
            libc::SYS_close_range,
            3_u32,
            u32::MAX,
            libc::CLOSE_RANGE_CLOEXEC,
        )
    };
    result(done)
}

/// The rule the kernel takes: a set of rights and the descriptor of a directory.
#[repr(C, packed)]
struct PathRule {
    allowed_access: u64,
    parent_fd: i32,
}

/// Lets the child read `/proc/self`, where a program finds its limits. It is opened after the
/// fork: before it, it would be the directory of Mergus.
fn own_process(rules: &OwnedFd) -> io::Result<()> {
    /// `LANDLOCK_ACCESS_FS_READ_FILE` and `LANDLOCK_ACCESS_FS_READ_DIR`.
    const READ: u64 = (1 << 2) | (1 << 3);
    /// `LANDLOCK_RULE_PATH_BENEATH`.
    const PATH_BENEATH: u32 = 1;
    // SAFETY: the path is a constant that ends with a zero.
    let parent_fd = unsafe {
        libc::open(
            c"/proc/self".as_ptr(),
            libc::O_PATH | libc::O_CLOEXEC | libc::O_DIRECTORY,
        )
    };
    if parent_fd < 0 {
        // Without `/proc` there is nothing to allow.
        return Ok(());
    }
    let rule = PathRule {
        allowed_access: READ,
        parent_fd,
    };
    // SAFETY: `rule` has the layout of `landlock_path_beneath_attr` and outlives the call, and
    // both descriptors are open.
    let done = unsafe {
        libc::syscall(
            libc::SYS_landlock_add_rule,
            rules.as_raw_fd(),
            PATH_BENEATH,
            &raw const rule,
            0_u32,
        )
    };
    result(done)
}

/// Applies `rules` to this process for good.
fn enforce(rules: &OwnedFd) -> io::Result<()> {
    // SAFETY: the call takes numbers only. It gives up the rights a program could gain by
    // running another, which the kernel asks for before both mechanisms.
    let done = unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) };
    result(done.into())?;
    // SAFETY: the call takes an open descriptor and no flag.
    let done = unsafe { libc::syscall(libc::SYS_landlock_restrict_self, rules.as_raw_fd(), 0_u32) };
    result(done)
}

/// The error of a system call that returned `done`.
fn result(done: libc::c_long) -> io::Result<()> {
    if done < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;
    use std::path::PathBuf;

    use super::{SIGNALS, result, spawn, version};
    use crate::{Command, ReadPath};

    /// What a confined shell prints for `script`, with this process as its `$1`.
    fn printed(script: &str) -> String {
        let command = Command {
            program: PathBuf::from("/bin/sh"),
            args: ["-c", script, "sh", &std::process::id().to_string()]
                .map(str::to_owned)
                .to_vec(),
            env: Vec::new(),
            dir: std::env::temp_dir(),
            read: ["/bin", "/usr/bin"]
                .map(|path| ReadPath {
                    path: PathBuf::from(path),
                    owned: false,
                })
                .to_vec(),
        };
        let mut child = spawn(&command).unwrap();
        let mut pipes = child.take_pipes().unwrap();
        let mut printed = String::new();
        pipes.stdout.read_to_string(&mut printed).unwrap();
        printed
    }

    #[test]
    fn mg_req_0688_a_refused_call_and_a_kernel_without_landlock_are_known() {
        assert!(result(-1).is_err());
        assert!(result(0).is_ok() && result(1).is_ok());
        assert!(version().unwrap() >= 1);
    }

    #[test]
    fn mg_req_0688_a_child_signals_no_other_process() {
        let script = "kill -0 $1 && echo other; kill -0 $$ && echo own";
        // Landlock tells the child from other processes; the filter alone does not.
        let own = if version().unwrap() < SIGNALS {
            ""
        } else {
            "own\n"
        };
        assert_eq!(printed(script), own);
    }
}
