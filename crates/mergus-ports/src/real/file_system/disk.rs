//! The disk that holds a path, asked of the operating system without its programs that need an
//! administrator.

use std::path::{Path, PathBuf};

use crate::Disk;

/// The disk of `path`, or of its nearest folder that exists.
pub(super) fn of(path: &Path) -> Disk {
    let real = path
        .ancestors()
        .find_map(|folder| std::fs::canonicalize(folder).ok());
    let real = real.unwrap_or_else(|| PathBuf::from(path));
    Disk {
        free: free(&real),
        ..system::of(&real)
    }
}

/// The bytes the running user can still write on the disk of `path`, which exists.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn free(path: &Path) -> Option<u64> {
    let found = nix::sys::statvfs::statvfs(path).ok()?;
    // Their types are not the same on every system.
    let blocks = u128::from(found.blocks_available());
    u64::try_from(blocks * u128::from(found.fragment_size())).ok()
}

/// The bytes that can still be written on the disk of `path`, which exists: of the disks mounted
/// above it, the nearest one. Windows gives the path as `\\?\C:\folder`, and the disk as `C:\`.
#[cfg(windows)]
fn free(path: &Path) -> Option<u64> {
    let shown = path.to_string_lossy();
    let path = Path::new(shown.strip_prefix(r"\\?\").unwrap_or(&shown));
    let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
    disks
        .iter()
        .filter(|disk| path.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().components().count())
        .map(sysinfo::Disk::available_space)
}

/// No other system says it.
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn free(_: &Path) -> Option<u64> {
    None
}

/// `kind` when it is a file system of the network.
#[cfg(unix)]
fn network(kind: &str) -> Option<String> {
    const KINDS: [&str; 18] = [
        "nfs",
        "nfs3",
        "nfs4",
        "cifs",
        "smb",
        "smb2",
        "smb3",
        "smbfs",
        "afpfs",
        "webdav",
        "davfs",
        "9p",
        "afs",
        "ceph",
        "glusterfs",
        "lustre",
        "ncpfs",
        "vboxsf",
    ];
    const PROGRAMS: [&str; 7] = [
        "sshfs",
        "rclone",
        "s3fs",
        "gcsfuse",
        "glusterfs",
        "ceph",
        "davfs2",
    ];
    let program = kind.strip_prefix("fuse.");
    let far = KINDS.contains(&kind) || program.is_some_and(|name| PROGRAMS.contains(&name));
    far.then(|| kind.to_owned())
}

#[cfg(target_os = "linux")]
mod system {
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::network;
    use crate::Disk;

    /// The disk of `path`, which exists, from the mounts of this process and what the kernel
    /// says of their devices.
    pub(super) fn of(path: &Path) -> Disk {
        fs::read_to_string("/proc/self/mountinfo")
            .ok()
            .and_then(|mounts| of_mounts(&mounts, path, Path::new("/sys/dev/block")))
            .unwrap_or_default()
    }

    /// The disk of `path` among `mounts`, the lines of `mountinfo`, whose devices are in `blocks`.
    pub(super) fn of_mounts(mounts: &str, path: &Path, blocks: &Path) -> Option<Disk> {
        // Of two mounts at one place, the last one is on top.
        let (_, device, kind) = mounts
            .lines()
            .filter_map(parts)
            .filter(|(at, _, _)| path.starts_with(at))
            .max_by_key(|(at, _, _)| at.components().count())?;
        Some(Disk {
            network: network(kind),
            encrypted: encrypted(&blocks.join(device), 0),
            free: None,
        })
    }

    /// The place, the device and the kind of a mount.
    fn parts(line: &str) -> Option<(PathBuf, &str, &str)> {
        let (mount, system) = line.split_once(" - ")?;
        let mut fields = mount.split(' ').skip(2);
        let device = fields.next()?;
        let at = fields.nth(1)?;
        // The kernel writes these characters in octal.
        let at = at
            .replace("\\040", " ")
            .replace("\\011", "\t")
            .replace("\\012", "\n")
            .replace("\\134", "\\");
        Some((PathBuf::from(at), device, system.split(' ').next()?))
    }

    /// Whether the block device described in `device` is one of dm-crypt, or is made only of such
    /// ones; `None` when the kernel does not describe it. A virtual machine sees its disk as a
    /// plain one, whatever its host does with it: that cannot be told.
    fn encrypted(device: &Path, depth: usize) -> Option<bool> {
        if depth > 8 || !device.exists() {
            return None;
        }
        let uuid = fs::read_to_string(device.join("dm/uuid")).unwrap_or_default();
        if uuid.starts_with("CRYPT-") {
            return Some(true);
        }
        let under: Vec<_> = fs::read_dir(device.join("slaves"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| encrypted(&entry.path(), depth + 1))
            .collect();
        if under.is_empty() {
            return if virtual_disk(device) {
                None
            } else {
                Some(false)
            };
        }
        under
            .into_iter()
            .try_fold(true, |all, one| Some(all && one?))
    }

    /// Whether `device` is the disk of a virtual machine or of a cloud.
    fn virtual_disk(device: &Path) -> bool {
        let real = fs::canonicalize(device).unwrap_or_default();
        real.components()
            .any(|part| part.as_os_str().to_string_lossy().starts_with("virtio"))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const MOUNTS: &str = "28 1 254:0 / / rw,relatime - ext4 /dev/vda rw\n\
            30 28 253:1 / /home rw shared:2 - ext4 /dev/mapper/home rw\n\
            31 28 0:44 / /mnt/two\\040words rw - nfs4 server:/sales rw\n\
            32 28 0:45 / /mnt/ssh rw - fuse.sshfs server: rw\n";

        /// MG-REQ-0528: a folder of the network is told by the mount that holds it, the longest.
        #[test]
        fn mg_req_0528_folder_of_the_network_is_told() {
            let blocks = crate::real::scratch::new_in(std::env::temp_dir(), "mergus-mounts");
            let kind = |path: &str| of_mounts(MOUNTS, Path::new(path), &blocks).unwrap().network;

            assert_eq!(kind("/mnt/two words/data"), Some("nfs4".to_owned()));
            assert_eq!(kind("/mnt/ssh"), Some("fuse.sshfs".to_owned()));
            assert_eq!(kind("/mnt/other"), None);
            assert_eq!(kind("/home/ana"), None);
        }

        /// MG-REQ-0543.4: an encrypted disk is told, one over it too, and what the kernel does not
        /// describe cannot be told.
        #[test]
        fn mg_req_0543_encrypted_disk_is_told() {
            let blocks = crate::real::scratch::new_in(std::env::temp_dir(), "mergus-blocks");
            let told = |path: &str| {
                of_mounts(MOUNTS, Path::new(path), &blocks)
                    .unwrap()
                    .encrypted
            };
            assert_eq!(told("/home"), None);

            let home = blocks.join("253:1");
            fs::create_dir_all(home.join("dm")).unwrap();
            fs::write(home.join("dm/uuid"), "LVM-abc\n").unwrap();
            assert_eq!(told("/home"), Some(false));

            let under = home.join("slaves/dm-0/dm");
            fs::create_dir_all(&under).unwrap();
            fs::write(under.join("uuid"), "CRYPT-LUKS2-abc\n").unwrap();
            assert_eq!(told("/home"), Some(true));

            // One of two that hold it is not.
            fs::create_dir_all(home.join("slaves/dm-1")).unwrap();
            assert_eq!(told("/home"), Some(false));
        }

        /// MG-REQ-0543.4: the disk of a virtual machine can be encrypted by its host.
        #[test]
        fn mg_req_0543_the_disk_of_a_virtual_machine_cannot_be_told() {
            let blocks = crate::real::scratch::new_in(std::env::temp_dir(), "mergus-virtual");
            let told = |blocks: &Path| of_mounts(MOUNTS, Path::new("/home"), blocks).unwrap();
            for (bus, encrypted) in [("pci0", Some(false)), ("virtio0", None)] {
                let bus = blocks.join(bus);
                fs::create_dir_all(bus.join("253:1")).unwrap();
                assert_eq!(told(&bus).encrypted, encrypted);
            }
        }

        /// MG-REQ-0543.4: a disk over eight others is still looked at, and one over more is not.
        #[test]
        fn mg_req_0543_a_disk_over_others_is_followed() {
            let blocks = crate::real::scratch::new_in(std::env::temp_dir(), "mergus-deep");
            let mut device = blocks.join("253:1");
            for depth in 1..=9 {
                device = device.join("slaves").join("over");
                fs::create_dir_all(device.join("dm")).unwrap();
                fs::write(device.join("dm/uuid"), "CRYPT-LUKS2-abc\n").unwrap();
                let expected = (depth <= 8).then_some(true);
                assert_eq!(encrypted(&blocks.join("253:1"), 0), expected, "{depth}");
                fs::remove_file(device.join("dm/uuid")).unwrap();
            }
        }

        /// MG-REQ-0528: a folder that is not there yet has the disk of the one that will hold it.
        #[test]
        fn mg_req_0528_the_disk_of_a_folder_to_make_is_told() {
            use crate::FileSystem as _;
            let mounts = fs::read_to_string("/proc/self/mountinfo").unwrap();
            let there = of_mounts(&mounts, Path::new("/"), Path::new("/sys/dev/block"));
            let files = crate::real::RealFileSystem;
            for path in ["/", "/not-there/data"] {
                let told = files.disk(Path::new(path));
                assert!(told.free.is_some_and(|free| free > 0), "{path}");
                let told = Disk { free: None, ..told };
                assert_eq!(Some(told), there, "{path}");
            }
        }

        /// MG-REQ-0469.5: the room is the one that the system says, which other programs change a
        /// little meanwhile.
        #[test]
        fn mg_req_0469_5_the_room_of_a_disk_is_what_the_system_says() {
            let said = std::process::Command::new("stat")
                .args(["--file-system", "--format=%a %S", "/"])
                .output()
                .unwrap();
            let said = String::from_utf8(said.stdout).unwrap();
            let (blocks, size) = said.trim().split_once(' ').unwrap();
            let said = blocks.parse::<u64>().unwrap() * size.parse::<u64>().unwrap();
            let told = super::super::free(Path::new("/")).unwrap();
            assert!(told.abs_diff(said) < said / 4, "{told} and {said}");
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::path::Path;
    use std::process::{Command, Stdio};

    use super::network;
    use crate::Disk;

    /// The disk of `path`, which exists: the kind of its file system, and whether FileVault is on
    /// for the disk of the system. Another disk cannot be told.
    pub(super) fn of(path: &Path) -> Disk {
        let kind = nix::sys::statfs::statfs(path)
            .map(|found| found.filesystem_type_name().to_owned())
            .unwrap_or_default();
        let network = network(&kind);
        let of_system = network.is_none() && !path.starts_with("/Volumes");
        Disk {
            network,
            encrypted: of_system.then(file_vault).flatten(),
            free: None,
        }
    }

    fn file_vault() -> Option<bool> {
        let status = Command::new("/usr/bin/fdesetup")
            .arg("isactive")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .ok()?;
        status.code().map(|code| code == 0)
    }
}

#[cfg(windows)]
mod system {
    use std::path::{Component, Path, Prefix};

    use crate::Disk;

    /// The disk of `path`, which Windows gives as `\\?\UNC\server\share` when it is of the network,
    /// a letter given to it included. Whether it is encrypted, only an administrator can ask.
    pub(super) fn of(path: &Path) -> Disk {
        let far = path.components().next().is_some_and(|first| {
            matches!(first, Component::Prefix(prefix)
                if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..)))
        });
        Disk {
            network: far.then(|| "SMB".to_owned()),
            encrypted: None,
            free: None,
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod system {
    use std::path::Path;

    use crate::Disk;

    pub(super) fn of(_: &Path) -> Disk {
        Disk::default()
    }
}
