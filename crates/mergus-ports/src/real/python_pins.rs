//! What the managed Python environment is made of: every recorded version and hash, in one
//! table (MG-REQ-0681.2, MG-REQ-0681.3).

/// The version of `uv`.
pub(super) const UV_VERSION: &str = "0.13.17";

/// The version of Python. The SHA-256 of its build for each platform is recorded in that `uv`,
/// which refuses any other.
pub(super) const PYTHON_VERSION: &str = "3.13.18";

/// The version of `polars` and of its runtime.
pub(super) const POLARS_VERSION: &str = "2.2.0";

/// The SHA-256 of the `polars` wheel, the same on every platform.
pub(super) const POLARS_SHA256: &str =
    "892770de126ceb0233e7dee9084c69bd49dd3c8939f90c4a53eb7b5dc735d60f";

/// What is recorded for one platform.
pub(super) struct Pin {
    /// The operating system, as `std::env::consts::OS` names it.
    pub(super) os: &'static str,
    /// The architecture, as `std::env::consts::ARCH` names it.
    pub(super) arch: &'static str,
    /// The archive of the `uv` release.
    pub(super) uv_archive: &'static str,
    /// The SHA-256 of that archive.
    pub(super) uv_sha256: &'static str,
    /// The SHA-256 of each wheel of the `polars` runtime: on Linux, for glibc and for musl.
    pub(super) runtime_sha256: &'static [&'static str],
}

impl Pin {
    /// The requirements of the platform, each with its hash.
    pub(super) fn requirements(&self) -> String {
        let version = POLARS_VERSION;
        let mut text = format!(
            "polars=={version} --hash=sha256:{}\npolars-runtime-32=={version}",
            POLARS_SHA256
        );
        for hash in self.runtime_sha256 {
            text.push_str(" --hash=sha256:");
            text.push_str(hash);
        }
        text.push('\n');
        text
    }
}

/// The platforms Mergus is released for.
pub(super) const PINS: [Pin; 5] = [
    Pin {
        os: "linux",
        arch: "x86_64",
        uv_archive: "uv-x86_64-unknown-linux-musl.tar.gz",
        uv_sha256: "fc144c577172cbfa374cba6d7c5495007e9d176cc8eea57b028797e8cce817d5",
        runtime_sha256: &[
            "4e5aea725db862ebbaf7f54511d0b2a89b40c8e8fcf6b4ba8cd61331579c9ba9",
            "42252974155821799b161cb9e5166f1764375343cff3d5fbe2212643d0debb8a",
        ],
    },
    Pin {
        os: "linux",
        arch: "aarch64",
        uv_archive: "uv-aarch64-unknown-linux-musl.tar.gz",
        uv_sha256: "3dbbf7b37a9d0af4522ac710a56b76217ee99679f4aded4b1ceb6f72ee37d825",
        runtime_sha256: &[
            "ea23b6151a3b87e575f5ede4cddbc2068d5a08ad371fbe3025ea9445389c8d74",
            "28755e0890786cfa762141a8a927ac332bd236f599950012b414a7e1c35692b9",
        ],
    },
    Pin {
        os: "macos",
        arch: "aarch64",
        uv_archive: "uv-aarch64-apple-darwin.tar.gz",
        uv_sha256: "12d7e5283a4107716389940d8b7b9eff3e5e8152edf3cf51b26d3a7b6736b4ab",
        runtime_sha256: &["d4a718a61f58fe852c7770c7a706966d1830518dcb57aac9527eb7fa33924684"],
    },
    Pin {
        os: "macos",
        arch: "x86_64",
        uv_archive: "uv-x86_64-apple-darwin.tar.gz",
        uv_sha256: "eb37547e938896bcaa35fb0d7e52b41cb5f62cf4e41f5ea5cc676216e8ef25ff",
        runtime_sha256: &["f5ab0b343284506a11b01b77b70324772f65547e48043f272bb93aba83911559"],
    },
    Pin {
        os: "windows",
        arch: "x86_64",
        uv_archive: "uv-x86_64-pc-windows-msvc.zip",
        uv_sha256: "36f0b1614657755db8782842a627bc56f293a6275cfc5d14fa2d62b215646a55",
        runtime_sha256: &["3f2d5e0a7d9e03aef11d382b36dc94246ab481b183ec3607a5d92c587f58dacf"],
    },
];

/// What is recorded for the platform of this process, if it has any.
pub(super) fn current() -> Option<&'static Pin> {
    PINS.iter()
        .find(|pin| pin.os == std::env::consts::OS && pin.arch == std::env::consts::ARCH)
}

#[cfg(test)]
mod tests {
    use super::{PINS, current};

    #[test]
    fn mg_req_0681_the_hashes_used_are_those_of_this_platform() {
        let pin = current().unwrap();
        assert_eq!(
            (pin.os, pin.arch),
            (std::env::consts::OS, std::env::consts::ARCH)
        );
    }

    #[test]
    fn mg_req_0681_every_platform_has_whole_hashes() {
        for pin in &PINS {
            let hashes = pin.runtime_sha256.iter().chain([&pin.uv_sha256]);
            for hash in hashes {
                assert_eq!(hash.len(), 64, "{}", pin.uv_archive);
                assert!(hash.bytes().all(|b| b.is_ascii_hexdigit()), "{hash}");
            }
            let requirements = pin.requirements();
            assert_eq!(requirements.lines().count(), 2, "{requirements}");
            assert!(
                requirements
                    .lines()
                    .all(|line| line.contains("==2.2.0 --hash=sha256:"))
            );
        }
    }
}
