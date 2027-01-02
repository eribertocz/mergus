//! MG-REQ-1309: a setting comes from the flag, the variable, the file of the person or the default.

#![cfg(test)]

use std::path::{Path, PathBuf};

use mergus_command::settings::{Origin, SettingError, max_parallel};
use mergus_ports::FileSystem as _;
use mergus_sim::{SimEnvironment, SimFileSystem};

/// The value of `max_parallel`, and where it comes from, when the file of the person says `text`.
fn resolved(
    flag: Option<(&'static str, &str)>,
    variable: Option<&str>,
    text: Option<&str>,
) -> Result<(u32, Origin), SettingError> {
    let (home, files) = (Path::new("/home"), SimFileSystem::new());
    if let Some(text) = text {
        files.create_dir_all(&home.join("mergus")).unwrap();
        let path = home.join("mergus").join("config.toml");
        files.write(&path, text.as_bytes()).unwrap();
    }
    let variables = variable.map(|value| ("MERGUS_MAX_PARALLEL", value));
    let environment = SimEnvironment::new(variables, Some(home.to_owned()));
    let found = max_parallel(flag, &environment, &files)?;
    Ok((found.value.get(), found.origin))
}

#[test]
fn mg_req_1309_the_first_that_says_a_setting_gives_it() {
    let (flag, file) = (Some(("--max-parallel", "2")), Some("max_parallel = 7\n"));
    let path = PathBuf::from("/home").join("mergus").join("config.toml");
    let variable = Origin::Variable("MERGUS_MAX_PARALLEL".to_owned());
    let of_flag = Origin::Flag("--max-parallel");
    for (flag, given, file, expected) in [
        (flag, Some("3"), file, (2, of_flag)),
        (None, Some("3"), file, (3, variable)),
        (None, None, file, (7, Origin::UserFile(path))),
        (None, None, Some(""), (4, Origin::Default)),
        (None, None, None, (4, Origin::Default)),
    ] {
        assert_eq!(resolved(flag, given, file).unwrap(), expected);
    }
}

#[test]
fn mg_req_1351_what_the_file_of_a_person_cannot_say_is_refused() {
    for text in ["max_parallel = 0\n", "max_parallel = \"7\"\n"] {
        let refused = resolved(None, None, Some(text)).unwrap_err();
        let SettingError::InvalidSetting { .. } = refused else {
            panic!("{text}: {refused:?}");
        };
    }
    // The file is read whatever level wins.
    for text in ["other = 1\n", "max_parallel"] {
        let refused = resolved(Some(("--max-parallel", "2")), None, Some(text)).unwrap_err();
        let SettingError::InvalidUserConfig { path, .. } = refused else {
            panic!("{text}: {refused:?}");
        };
        assert!(path.ends_with("config.toml"), "{path}");
    }
}
