#![no_main]
#![allow(dead_code, reason = "a target calls one function of the binary")]

use std::path::Path;

use mergus_ports::FileSystem as _;
use mergus_sim::{SimEnvironment, SimFileSystem};

include!(concat!(env!("OUT_DIR"), "/cli/src/modules.rs"));

// The bytes are the user configuration file.
libfuzzer_sys::fuzz_target!(|bytes: &[u8]| {
    let directory = Path::new("/config");
    let environment = SimEnvironment::new([("", ""); 0], Some(directory.to_path_buf()));
    let files = SimFileSystem::new();
    let path = directory.join(name::PRODUCT).join("config.toml");
    files
        .create_dir_all(&directory.join(name::PRODUCT))
        .unwrap();
    files.write(&path, bytes).unwrap();
    settings::max_parallel(None, &environment, &files).ok();
});
