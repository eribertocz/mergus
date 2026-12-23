//! The error catalog of `errors/`, compiled into the binary: the exit code, whether it is
//! retryable, the hint and the cause of every code (MG-REQ-0008, MG-REQ-1334, MG-REQ-1346).
// size: one line per code of the catalog, in one table

/// The text of every catalog file, by code.
const FILES: [(&str, &str); 214] = [
    ("MG-0101", include_str!("../errors/MG-0101.md")),
    ("MG-0103", include_str!("../errors/MG-0103.md")),
    ("MG-0104", include_str!("../errors/MG-0104.md")),
    ("MG-0105", include_str!("../errors/MG-0105.md")),
    ("MG-0106", include_str!("../errors/MG-0106.md")),
    ("MG-0107", include_str!("../errors/MG-0107.md")),
    ("MG-0108", include_str!("../errors/MG-0108.md")),
    ("MG-0109", include_str!("../errors/MG-0109.md")),
    ("MG-0201", include_str!("../errors/MG-0201.md")),
    ("MG-0202", include_str!("../errors/MG-0202.md")),
    ("MG-0203", include_str!("../errors/MG-0203.md")),
    ("MG-0204", include_str!("../errors/MG-0204.md")),
    ("MG-0205", include_str!("../errors/MG-0205.md")),
    ("MG-0206", include_str!("../errors/MG-0206.md")),
    ("MG-0207", include_str!("../errors/MG-0207.md")),
    ("MG-0208", include_str!("../errors/MG-0208.md")),
    ("MG-0209", include_str!("../errors/MG-0209.md")),
    ("MG-0210", include_str!("../errors/MG-0210.md")),
    ("MG-0211", include_str!("../errors/MG-0211.md")),
    ("MG-0212", include_str!("../errors/MG-0212.md")),
    ("MG-0213", include_str!("../errors/MG-0213.md")),
    ("MG-0214", include_str!("../errors/MG-0214.md")),
    ("MG-0301", include_str!("../errors/MG-0301.md")),
    ("MG-0302", include_str!("../errors/MG-0302.md")),
    ("MG-0303", include_str!("../errors/MG-0303.md")),
    ("MG-0304", include_str!("../errors/MG-0304.md")),
    ("MG-0305", include_str!("../errors/MG-0305.md")),
    ("MG-0306", include_str!("../errors/MG-0306.md")),
    ("MG-0307", include_str!("../errors/MG-0307.md")),
    ("MG-0308", include_str!("../errors/MG-0308.md")),
    ("MG-0309", include_str!("../errors/MG-0309.md")),
    ("MG-0310", include_str!("../errors/MG-0310.md")),
    ("MG-0311", include_str!("../errors/MG-0311.md")),
    ("MG-0312", include_str!("../errors/MG-0312.md")),
    ("MG-0313", include_str!("../errors/MG-0313.md")),
    ("MG-0314", include_str!("../errors/MG-0314.md")),
    ("MG-0315", include_str!("../errors/MG-0315.md")),
    ("MG-0316", include_str!("../errors/MG-0316.md")),
    ("MG-0401", include_str!("../errors/MG-0401.md")),
    ("MG-0402", include_str!("../errors/MG-0402.md")),
    ("MG-0403", include_str!("../errors/MG-0403.md")),
    ("MG-0404", include_str!("../errors/MG-0404.md")),
    ("MG-0405", include_str!("../errors/MG-0405.md")),
    ("MG-0406", include_str!("../errors/MG-0406.md")),
    ("MG-0407", include_str!("../errors/MG-0407.md")),
    ("MG-0408", include_str!("../errors/MG-0408.md")),
    ("MG-0409", include_str!("../errors/MG-0409.md")),
    ("MG-0410", include_str!("../errors/MG-0410.md")),
    ("MG-0411", include_str!("../errors/MG-0411.md")),
    ("MG-0412", include_str!("../errors/MG-0412.md")),
    ("MG-0413", include_str!("../errors/MG-0413.md")),
    ("MG-0414", include_str!("../errors/MG-0414.md")),
    ("MG-0416", include_str!("../errors/MG-0416.md")),
    ("MG-0417", include_str!("../errors/MG-0417.md")),
    ("MG-0418", include_str!("../errors/MG-0418.md")),
    ("MG-0419", include_str!("../errors/MG-0419.md")),
    ("MG-0420", include_str!("../errors/MG-0420.md")),
    ("MG-0501", include_str!("../errors/MG-0501.md")),
    ("MG-0502", include_str!("../errors/MG-0502.md")),
    ("MG-0503", include_str!("../errors/MG-0503.md")),
    ("MG-0504", include_str!("../errors/MG-0504.md")),
    ("MG-0505", include_str!("../errors/MG-0505.md")),
    ("MG-0506", include_str!("../errors/MG-0506.md")),
    ("MG-0507", include_str!("../errors/MG-0507.md")),
    ("MG-0508", include_str!("../errors/MG-0508.md")),
    ("MG-0509", include_str!("../errors/MG-0509.md")),
    ("MG-0601", include_str!("../errors/MG-0601.md")),
    ("MG-0603", include_str!("../errors/MG-0603.md")),
    ("MG-0604", include_str!("../errors/MG-0604.md")),
    ("MG-0605", include_str!("../errors/MG-0605.md")),
    ("MG-0606", include_str!("../errors/MG-0606.md")),
    ("MG-0607", include_str!("../errors/MG-0607.md")),
    ("MG-0608", include_str!("../errors/MG-0608.md")),
    ("MG-0609", include_str!("../errors/MG-0609.md")),
    ("MG-0610", include_str!("../errors/MG-0610.md")),
    ("MG-0611", include_str!("../errors/MG-0611.md")),
    ("MG-0612", include_str!("../errors/MG-0612.md")),
    ("MG-0613", include_str!("../errors/MG-0613.md")),
    ("MG-0614", include_str!("../errors/MG-0614.md")),
    ("MG-0615", include_str!("../errors/MG-0615.md")),
    ("MG-0616", include_str!("../errors/MG-0616.md")),
    ("MG-0617", include_str!("../errors/MG-0617.md")),
    ("MG-0618", include_str!("../errors/MG-0618.md")),
    ("MG-0619", include_str!("../errors/MG-0619.md")),
    ("MG-0620", include_str!("../errors/MG-0620.md")),
    ("MG-0621", include_str!("../errors/MG-0621.md")),
    ("MG-0622", include_str!("../errors/MG-0622.md")),
    ("MG-0623", include_str!("../errors/MG-0623.md")),
    ("MG-0624", include_str!("../errors/MG-0624.md")),
    ("MG-0625", include_str!("../errors/MG-0625.md")),
    ("MG-0626", include_str!("../errors/MG-0626.md")),
    ("MG-0627", include_str!("../errors/MG-0627.md")),
    ("MG-0628", include_str!("../errors/MG-0628.md")),
    ("MG-0629", include_str!("../errors/MG-0629.md")),
    ("MG-0630", include_str!("../errors/MG-0630.md")),
    ("MG-0631", include_str!("../errors/MG-0631.md")),
    ("MG-0632", include_str!("../errors/MG-0632.md")),
    ("MG-0633", include_str!("../errors/MG-0633.md")),
    ("MG-0634", include_str!("../errors/MG-0634.md")),
    ("MG-0635", include_str!("../errors/MG-0635.md")),
    ("MG-0636", include_str!("../errors/MG-0636.md")),
    ("MG-0637", include_str!("../errors/MG-0637.md")),
    ("MG-0638", include_str!("../errors/MG-0638.md")),
    ("MG-0639", include_str!("../errors/MG-0639.md")),
    ("MG-0640", include_str!("../errors/MG-0640.md")),
    ("MG-0641", include_str!("../errors/MG-0641.md")),
    ("MG-0642", include_str!("../errors/MG-0642.md")),
    ("MG-0643", include_str!("../errors/MG-0643.md")),
    ("MG-0644", include_str!("../errors/MG-0644.md")),
    ("MG-0645", include_str!("../errors/MG-0645.md")),
    ("MG-0646", include_str!("../errors/MG-0646.md")),
    ("MG-0649", include_str!("../errors/MG-0649.md")),
    ("MG-0650", include_str!("../errors/MG-0650.md")),
    ("MG-0651", include_str!("../errors/MG-0651.md")),
    ("MG-0652", include_str!("../errors/MG-0652.md")),
    ("MG-0653", include_str!("../errors/MG-0653.md")),
    ("MG-0654", include_str!("../errors/MG-0654.md")),
    ("MG-0655", include_str!("../errors/MG-0655.md")),
    ("MG-0656", include_str!("../errors/MG-0656.md")),
    ("MG-0657", include_str!("../errors/MG-0657.md")),
    ("MG-0701", include_str!("../errors/MG-0701.md")),
    ("MG-0702", include_str!("../errors/MG-0702.md")),
    ("MG-0703", include_str!("../errors/MG-0703.md")),
    ("MG-0704", include_str!("../errors/MG-0704.md")),
    ("MG-0705", include_str!("../errors/MG-0705.md")),
    ("MG-0706", include_str!("../errors/MG-0706.md")),
    ("MG-0707", include_str!("../errors/MG-0707.md")),
    ("MG-0708", include_str!("../errors/MG-0708.md")),
    ("MG-0709", include_str!("../errors/MG-0709.md")),
    ("MG-0710", include_str!("../errors/MG-0710.md")),
    ("MG-0711", include_str!("../errors/MG-0711.md")),
    ("MG-0712", include_str!("../errors/MG-0712.md")),
    ("MG-0713", include_str!("../errors/MG-0713.md")),
    ("MG-0714", include_str!("../errors/MG-0714.md")),
    ("MG-0715", include_str!("../errors/MG-0715.md")),
    ("MG-0716", include_str!("../errors/MG-0716.md")),
    ("MG-0717", include_str!("../errors/MG-0717.md")),
    ("MG-0718", include_str!("../errors/MG-0718.md")),
    ("MG-0719", include_str!("../errors/MG-0719.md")),
    ("MG-0720", include_str!("../errors/MG-0720.md")),
    ("MG-0801", include_str!("../errors/MG-0801.md")),
    ("MG-0802", include_str!("../errors/MG-0802.md")),
    ("MG-0803", include_str!("../errors/MG-0803.md")),
    ("MG-0804", include_str!("../errors/MG-0804.md")),
    ("MG-0805", include_str!("../errors/MG-0805.md")),
    ("MG-0806", include_str!("../errors/MG-0806.md")),
    ("MG-0807", include_str!("../errors/MG-0807.md")),
    ("MG-0808", include_str!("../errors/MG-0808.md")),
    ("MG-0901", include_str!("../errors/MG-0901.md")),
    ("MG-0902", include_str!("../errors/MG-0902.md")),
    ("MG-0903", include_str!("../errors/MG-0903.md")),
    ("MG-1001", include_str!("../errors/MG-1001.md")),
    ("MG-1002", include_str!("../errors/MG-1002.md")),
    ("MG-1003", include_str!("../errors/MG-1003.md")),
    ("MG-1004", include_str!("../errors/MG-1004.md")),
    ("MG-1005", include_str!("../errors/MG-1005.md")),
    ("MG-1006", include_str!("../errors/MG-1006.md")),
    ("MG-1007", include_str!("../errors/MG-1007.md")),
    ("MG-1008", include_str!("../errors/MG-1008.md")),
    ("MG-1009", include_str!("../errors/MG-1009.md")),
    ("MG-1010", include_str!("../errors/MG-1010.md")),
    ("MG-1011", include_str!("../errors/MG-1011.md")),
    ("MG-1012", include_str!("../errors/MG-1012.md")),
    ("MG-1013", include_str!("../errors/MG-1013.md")),
    ("MG-1014", include_str!("../errors/MG-1014.md")),
    ("MG-1015", include_str!("../errors/MG-1015.md")),
    ("MG-1016", include_str!("../errors/MG-1016.md")),
    ("MG-1017", include_str!("../errors/MG-1017.md")),
    ("MG-1018", include_str!("../errors/MG-1018.md")),
    ("MG-1101", include_str!("../errors/MG-1101.md")),
    ("MG-1102", include_str!("../errors/MG-1102.md")),
    ("MG-1103", include_str!("../errors/MG-1103.md")),
    ("MG-1104", include_str!("../errors/MG-1104.md")),
    ("MG-1105", include_str!("../errors/MG-1105.md")),
    ("MG-1106", include_str!("../errors/MG-1106.md")),
    ("MG-1107", include_str!("../errors/MG-1107.md")),
    ("MG-1108", include_str!("../errors/MG-1108.md")),
    ("MG-1201", include_str!("../errors/MG-1201.md")),
    ("MG-1202", include_str!("../errors/MG-1202.md")),
    ("MG-1203", include_str!("../errors/MG-1203.md")),
    ("MG-1204", include_str!("../errors/MG-1204.md")),
    ("MG-1205", include_str!("../errors/MG-1205.md")),
    ("MG-1206", include_str!("../errors/MG-1206.md")),
    ("MG-1207", include_str!("../errors/MG-1207.md")),
    ("MG-1208", include_str!("../errors/MG-1208.md")),
    ("MG-1209", include_str!("../errors/MG-1209.md")),
    ("MG-1210", include_str!("../errors/MG-1210.md")),
    ("MG-1211", include_str!("../errors/MG-1211.md")),
    ("MG-1212", include_str!("../errors/MG-1212.md")),
    ("MG-1213", include_str!("../errors/MG-1213.md")),
    ("MG-1301", include_str!("../errors/MG-1301.md")),
    ("MG-1302", include_str!("../errors/MG-1302.md")),
    ("MG-1303", include_str!("../errors/MG-1303.md")),
    ("MG-1304", include_str!("../errors/MG-1304.md")),
    ("MG-1305", include_str!("../errors/MG-1305.md")),
    ("MG-1306", include_str!("../errors/MG-1306.md")),
    ("MG-1307", include_str!("../errors/MG-1307.md")),
    ("MG-1308", include_str!("../errors/MG-1308.md")),
    ("MG-1309", include_str!("../errors/MG-1309.md")),
    ("MG-1310", include_str!("../errors/MG-1310.md")),
    ("MG-1311", include_str!("../errors/MG-1311.md")),
    ("MG-1312", include_str!("../errors/MG-1312.md")),
    ("MG-1313", include_str!("../errors/MG-1313.md")),
    ("MG-1314", include_str!("../errors/MG-1314.md")),
    ("MG-1315", include_str!("../errors/MG-1315.md")),
    ("MG-1316", include_str!("../errors/MG-1316.md")),
    ("MG-1317", include_str!("../errors/MG-1317.md")),
    ("MG-1318", include_str!("../errors/MG-1318.md")),
    ("MG-1319", include_str!("../errors/MG-1319.md")),
    ("MG-1320", include_str!("../errors/MG-1320.md")),
    ("MG-1501", include_str!("../errors/MG-1501.md")),
    ("MG-1502", include_str!("../errors/MG-1502.md")),
    ("MG-1503", include_str!("../errors/MG-1503.md")),
    ("MG-1504", include_str!("../errors/MG-1504.md")),
];

/// What the catalog says about one code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    /// The `MG-####` code.
    pub(crate) code: &'static str,
    /// The exit code of a command that ends with this error.
    pub(crate) exit_code: u8,
    /// Whether running the command again may succeed.
    pub(crate) retryable: bool,
    /// The first sentence of the `Fix` section: what to do next.
    pub(crate) hint: String,
    /// The first paragraph of the `Cause` section, on one line: why the error matters
    /// (MG-REQ-1346.3).
    pub(crate) cause: String,
}

/// Returns the catalog entry of `code`, or `None` when it has no well-formed file.
pub(crate) fn entry(code: &str) -> Option<Entry> {
    let (code, text) = FILES.iter().find(|(known, _)| *known == code)?;
    parse(code, text)
}

/// Returns the English title of `code`, the text after ` · ` on the first line of its file,
/// or `None` when the code has no file (MG-REQ-1125.1).
pub(crate) fn title(code: &str) -> Option<String> {
    let text = file(code)?;
    let (_, title) = text.lines().next()?.split_once(" · ")?;
    Some(title.trim().to_owned())
}

/// Returns the text of the catalog file of `code`, or `None` when the code has none
/// (MG-REQ-1352.3).
pub(crate) fn file(code: &str) -> Option<&'static str> {
    FILES
        .iter()
        .find(|(known, _)| *known == code)
        .map(|(_, text)| *text)
}

/// Returns every code of the catalog, sorted.
pub(crate) fn codes() -> impl Iterator<Item = &'static str> {
    FILES.iter().map(|(code, _)| *code)
}

/// Returns every entry of the catalog, `None` for a file that is not well formed.
#[cfg(test)]
pub(crate) fn entries() -> Vec<Option<Entry>> {
    FILES.iter().map(|(code, text)| parse(code, text)).collect()
}

fn parse(code: &'static str, text: &str) -> Option<Entry> {
    let value = |prefix: &str| text.lines().find_map(|line| line.strip_prefix(prefix));
    let exit_code = value("- Exit code: ")?.trim().parse().ok()?;
    let retryable = match value("- Retryable: ")?.trim() {
        "yes" => true,
        "no" => false,
        _ => return None,
    };
    let fix = paragraph(text, "## Fix");
    let cause = paragraph(text, "## Cause");
    let hint = match fix.find(". ") {
        Some(end) => &fix[..=end],
        None => fix.as_str(),
    };
    (!hint.is_empty() && !cause.is_empty()).then(|| Entry {
        code,
        exit_code,
        retryable,
        hint: hint.to_owned(),
        cause,
    })
}

/// The first paragraph under `heading`, its lines joined by a space.
fn paragraph(text: &str, heading: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .skip_while(|line| line.trim_end() != heading)
        .skip(1)
        .take_while(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .map(str::trim)
        .collect();
    lines.join(" ")
}

#[cfg(test)]
mod tests {
    use mergus_ports::FileSystem;
    use mergus_ports::real::RealFileSystem;

    use super::{FILES, entries, entry, file};

    #[test]
    fn mg_req_0721_missing_secret_is_a_security_failure() {
        // MG-REQ-0262: a missing secret ends with the exit code of security failures, 6.
        let missing = entry("MG-0701").unwrap();
        assert_eq!(missing.exit_code, 6);
        assert!(!missing.retryable);
    }

    #[test]
    fn mg_req_0359_the_fix_of_an_error_is_the_one_of_its_message() {
        let menura = file("MG-0206").unwrap();
        let pinned = format!("--tag v{} ", mergus_contracts::names::MENURA_VERSION);
        assert!(menura.contains(&pinned), "{menura}");
        let reused = file("MG-1205").unwrap();
        assert!(reused.contains("phase 0.13"), "{reused}");
        let unpublished = entry("MG-1206").unwrap().hint;
        assert!(!unpublished.contains("staging"), "{unpublished}");
        let raised = entry("MG-0627").unwrap().hint;
        assert!(raised.contains("ColumnNotFoundError"), "{raised}");
        assert!(!raised.contains("LazyFrame"), "{raised}");
    }

    #[test]
    fn mg_req_0803_blocked_publication_exits_2() {
        // A failing blocking test ends the run with exit code 2; running again with the same
        // data fails the same way.
        let blocked = entry("MG-0804").unwrap();
        assert_eq!(blocked.exit_code, 2);
        assert!(!blocked.retryable);
    }

    #[test]
    fn mg_req_0912_missing_external_version_is_a_warning() {
        // MG-REQ-0912.1: the warning of a missing A-ext version does not change the exit code.
        let missing = entry("MG-0901").unwrap();
        assert_eq!(missing.exit_code, 0);
        assert!(!missing.retryable);
    }

    #[test]
    fn mg_req_1125_alert_codes_are_titled_as_in_the_catalog() {
        // The `cause` of the kinds whose root is not a model is the English title of their
        // code; these codes and `MG-1104` exit with 0 and are not retryable.
        use mergus_ops::alerts::{AlertKind, kind_code};
        for kind in [
            AlertKind::FreshnessBreach,
            AlertKind::VolumeAnomaly,
            AlertKind::AbnormalDuration,
            AlertKind::EmergencyBrake,
        ] {
            let (code, title) = kind_code(kind).unwrap();
            assert_eq!(super::title(code).as_deref(), Some(title));
            let coded = entry(code).unwrap();
            assert_eq!((coded.exit_code, coded.retryable), (0, false));
        }
        let warning = entry("MG-1104").unwrap();
        assert_eq!((warning.exit_code, warning.retryable), (0, false));
        assert_eq!(
            super::title("MG-1104").as_deref(),
            Some("An alert could not be sent")
        );
    }

    #[test]
    fn every_catalog_file_is_compiled_in_and_well_formed() {
        // A retired code (`- Status: retired`) is never given, so no source names it
        // (MG-REQ-1335.4) and it is not compiled in.
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("errors");
        let on_disk: Vec<String> = RealFileSystem
            .list_dir(&dir)
            .unwrap()
            .iter()
            .filter(|path| {
                let text = String::from_utf8(RealFileSystem.read(path).unwrap()).unwrap();
                !text
                    .lines()
                    .any(|line| line.trim_end() == "- Status: retired")
            })
            .map(|path| path.file_stem().unwrap().to_string_lossy().into_owned())
            .collect();
        let compiled: Vec<&str> = FILES.iter().map(|(code, _)| *code).collect();
        assert_eq!(on_disk, compiled);
        for entry in entries() {
            let entry = entry.unwrap();
            assert!(entry.hint.ends_with('.'), "{}: {}", entry.code, entry.hint);
        }
    }
}
