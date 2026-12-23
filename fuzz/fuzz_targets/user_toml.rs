#![no_main]

use mergus_ports::FileSystem as _;

// The simulated machine of the examples of the command API, with a project of one model.
include!("../../crates/mergus-runtime/tests/runtime/command/example.rs");

// The bytes are the user configuration file, which `plan` reads.
libfuzzer_sys::fuzz_target!(|bytes: &[u8]| {
    on_a_project(|ports, call, listener| {
        let directory = Path::new("/config");
        let environment =
            mergus_sim::SimEnvironment::new([("", ""); 0], Some(directory.to_path_buf()))
                .with_current_dir("/work/shop");
        let mergus = directory.join("mergus");
        ports.files.create_dir_all(&mergus).unwrap();
        ports.files.write(&mergus.join("config.toml"), bytes).unwrap();
        let ports = Ports {
            environment: &environment,
            ..*ports
        };
        let request = PlanRequest::new([""; 0]).unwrap();
        plan(&ports, call, &request, listener).ok();
    });
});
