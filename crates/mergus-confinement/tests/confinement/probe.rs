//! What runs inside the child. Outside one, it does nothing.

use std::fs;
use std::io::{self, Read};
use std::net::{TcpStream, UdpSocket};
use std::process::Command;
use std::time::Duration;

use crate::child::MARK;
use crate::process;

/// Runs the probe the environment names and prints what it saw.
#[test]
fn probe() {
    let Ok(asked) = std::env::var("MERGUS_PROBE") else {
        return;
    };
    let (name, target) = asked.split_once('|').unwrap();
    let seen = match attempt(name, target) {
        Ok(seen) => seen,
        Err(error) => format!("{:?}", error.kind()),
    };
    println!("\n{MARK}{seen}");
}

/// Tries `name` on `target`.
#[cfg(test)]
fn attempt(name: &str, target: &str) -> io::Result<String> {
    match name {
        "read" => drop(fs::read(target)?),
        "write" => fs::write(target, "written")?,
        "list" => drop(fs::read_dir(target)?.collect::<io::Result<Vec<_>>>()?),
        "remove" => fs::remove_file(target)?,
        "cut" => cut(target)?,
        "link" => {
            fs::hard_link(target, "linked")?;
            drop(fs::read("linked")?);
        }
        "read-only" => read_only(target)?,
        "connect" => drop(TcpStream::connect_timeout(
            &target.parse().map_err(io::Error::other)?,
            Duration::from_secs(3),
        )?),
        "datagram" => {
            let socket = UdpSocket::bind("127.0.0.1:0")?;
            socket.send_to(b"hello", target)?;
        }
        "start" => drop(Command::new(target).arg("--version").output()?),
        "thread" => std::thread::spawn(|| ())
            .join()
            .map_err(|_| io::Error::other("the thread panicked"))?,
        "environment" => {
            let names: Vec<String> = std::env::vars().map(|(name, _)| name + "=").collect();
            return Ok(names.join(" "));
        }
        "places" => return places(),
        "change" => return Ok(process::change(target.parse().map_err(io::Error::other)?)),
        #[cfg(target_os = "linux")]
        "reach" => {
            let process = target.parse().map_err(io::Error::other)?;
            return process::reach(process, &std::env::current_dir()?);
        }
        #[cfg(target_os = "linux")]
        "attribute" => attribute(target)?,
        #[cfg(target_os = "linux")]
        "descriptor" => {
            fs::symlink_metadata(format!("/proc/self/fd/{target}"))?;
        }
        #[cfg(target_os = "linux")]
        "descriptors" => {
            return Ok(fs::read_dir("/proc/self/fd")?.count().to_string());
        }
        "wait" => drop(io::stdin().read(&mut [0])?),
        other => return Err(io::Error::other(format!("no probe `{other}`"))),
    }
    Ok("ok".to_owned())
}

/// Lets nobody write the file at `target`.
#[cfg(test)]
fn read_only(target: &str) -> io::Result<()> {
    let mut permissions = fs::metadata(target)?.permissions();
    permissions.set_readonly(true);
    fs::set_permissions(target, permissions)
}

/// Writes a file in each place for the user's own files, and returns those places.
#[cfg(test)]
fn places() -> io::Result<String> {
    let mut places = Vec::new();
    for name in ["LOCALAPPDATA", "TEMP", "TMP"] {
        let place = std::env::var(name).map_err(io::Error::other)?;
        fs::write(std::path::Path::new(&place).join("probe.txt"), name)?;
        places.push(place);
    }
    Ok(places.join("|"))
}

/// Sets, or else removes, an attribute of the file at `target`, opened to read only: enough for
/// both calls.
#[cfg(target_os = "linux")]
#[allow(
    unsafe_code,
    reason = "MG-REQ-0170: the standard library has no call for it"
)]
fn attribute(target: &str) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    let file = fs::File::open(target)?;
    let name = c"user.mergus".as_ptr();
    // SAFETY: the descriptor is open, the name ends with a zero, and the value has 1 byte.
    let set = unsafe { libc::fsetxattr(file.as_raw_fd(), name, name.cast(), 1, 0) };
    let refused = io::Error::last_os_error();
    // SAFETY: the descriptor is open and the name ends with a zero.
    let removed = unsafe { libc::fremovexattr(file.as_raw_fd(), name) };
    let removing = io::Error::last_os_error();
    if set == 0 || refused.kind() != io::ErrorKind::PermissionDenied {
        return Err(io::Error::other(format!("set: {set}, {refused}")));
    }
    if removed == 0 { Ok(()) } else { Err(removing) }
}

/// Cuts the file at `target`, opened to read only: a way around a rule that sees no write.
#[cfg(target_os = "linux")]
fn cut(target: &str) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(0o1000)
        .open(target)
        .map(drop)
}

/// Cuts the file at `target`.
#[cfg(not(target_os = "linux"))]
fn cut(target: &str) -> io::Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(target)
        .map(drop)
}
