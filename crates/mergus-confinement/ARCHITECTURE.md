# mergus-confinement architecture

## Main types

| Type | Role |
|---|---|
| `Command` | The program, its arguments, its whole environment, its working directory and what it may read |
| `ReadPath` | A path the child may read, and whether Mergus created it |
| `ConfinedChild` | The running child: its `Pipes`, `try_wait` and `kill`; dropping it stops it |
| `ConfinementError` | `Missing` (the mechanism), `Unreadable` (the directory and the command that opens it) or `Start` |

## Data flow

1. `spawn` calls `check` first. Each system has one module with `check` and `spawn`.
2. Linux (`linux.rs`, `linux/filter.rs`): the Landlock rules and the seccomp filter are built
   before the fork. Between the fork and the exec the child marks the inherited descriptors to be
   closed, allows itself its own `/proc/self`, and applies both, with system calls only. The
   filter refuses sockets, new processes, `io_uring`, the memory of other processes, the keys of
   the kernel, and the changes of files Landlock does not see: permissions, owner, times,
   attributes and, before Landlock 3, truncation. Landlock lets the child execute only what it may
   read, so it can become another program of its environment, still confined, and never add one.
3. macOS (`macos.rs`, `macos.sb`): `sandbox-exec` applies a profile that denies by default. It
   imports Apple's `system.sb`, then denies the network, new processes and the keychain.
4. Windows (`windows.rs`, `windows/`): `CreateProcessW` starts the child in an AppContainer with
   no capability, with the policy that forbids child processes and only its three pipes
   inherited. `icacls` gives the container the working directory, and every AppContainer the paths
   Mergus created.

## Dependencies

- `thiserror`: derives `ConfinementError`.
- `landlock` (Linux only): builds the rules on files.
- `libc` (Linux only): the calls between fork and exec, and the numbers of the system calls.
- `windows-sys` (Windows only): the AppContainer, its process, its pipes and the permissions.
- The standard library's processes and files, allowed in `lib.rs` with a written reason, as in
  `mergus-ports` (MG-REQ-0130).
