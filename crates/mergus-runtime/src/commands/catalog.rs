//! The error catalog of `errors/`, compiled into the binary: the exit code, whether it is
//! retryable, the hint and the cause of every code (MG-REQ-0008, MG-REQ-1334, MG-REQ-1346).

use mergus_contracts::Language;

/// The code and the text of each catalog file named, in English and in Spanish
/// (MG-REQ-1318.4). The files stay beside the binary that ships them (MG-REQ-1335).
macro_rules! files {
    ($($code:literal)*) => {
        [$((
            $code,
            include_str!(concat!("../../../mergus-cli/errors/", $code, ".md")),
            include_str!(concat!("../../../mergus-cli/errors/es/", $code, ".md")),
        )),*]
    };
}

/// The text of every catalog file, by code.
const FILES: [(&str, &str, &str); 228] = files![
    "MG-0101" "MG-0103" "MG-0104" "MG-0105" "MG-0106"
    "MG-0107" "MG-0108" "MG-0109" "MG-0201" "MG-0202" "MG-0203"
    "MG-0204" "MG-0205" "MG-0206" "MG-0207" "MG-0208" "MG-0209"
    "MG-0210" "MG-0211" "MG-0212" "MG-0213" "MG-0214" "MG-0215" "MG-0216" "MG-0217" "MG-0301"
    "MG-0302" "MG-0303" "MG-0304" "MG-0305" "MG-0306" "MG-0307"
    "MG-0308" "MG-0309" "MG-0310" "MG-0311" "MG-0312" "MG-0313"
    "MG-0314" "MG-0315" "MG-0316" "MG-0401" "MG-0402" "MG-0403"
    "MG-0404" "MG-0405" "MG-0406" "MG-0407" "MG-0408" "MG-0409"
    "MG-0410" "MG-0411" "MG-0412" "MG-0413" "MG-0414" "MG-0416"
    "MG-0417" "MG-0418" "MG-0419" "MG-0420" "MG-0421" "MG-0422"
    "MG-0423" "MG-0424" "MG-0425" "MG-0426" "MG-0427" "MG-0428" "MG-0501" "MG-0502"
    "MG-0503" "MG-0504" "MG-0505" "MG-0506" "MG-0507" "MG-0508"
    "MG-0509" "MG-0601" "MG-0603" "MG-0604" "MG-0605" "MG-0606"
    "MG-0607" "MG-0608" "MG-0609" "MG-0610" "MG-0611" "MG-0612"
    "MG-0613" "MG-0614" "MG-0615" "MG-0616" "MG-0617" "MG-0618"
    "MG-0619" "MG-0620" "MG-0621" "MG-0622" "MG-0623" "MG-0624"
    "MG-0625" "MG-0626" "MG-0627" "MG-0628" "MG-0629" "MG-0630"
    "MG-0631" "MG-0632" "MG-0633" "MG-0634" "MG-0635" "MG-0636"
    "MG-0637" "MG-0638" "MG-0639" "MG-0640" "MG-0641" "MG-0642"
    "MG-0643" "MG-0644" "MG-0645" "MG-0646" "MG-0649" "MG-0650"
    "MG-0651" "MG-0652" "MG-0653" "MG-0654" "MG-0655" "MG-0656" "MG-0657"
    "MG-0701" "MG-0702" "MG-0703" "MG-0704" "MG-0705" "MG-0706"
    "MG-0707" "MG-0708" "MG-0709" "MG-0710" "MG-0711" "MG-0712"
    "MG-0713" "MG-0714" "MG-0715" "MG-0716" "MG-0717" "MG-0718"
    "MG-0719" "MG-0720" "MG-0721" "MG-0801" "MG-0802" "MG-0803" "MG-0804"
    "MG-0805" "MG-0806" "MG-0807" "MG-0808" "MG-0901" "MG-0902"
    "MG-0903" "MG-1001" "MG-1002" "MG-1003" "MG-1004" "MG-1005"
    "MG-1006" "MG-1007" "MG-1008" "MG-1009" "MG-1010" "MG-1011"
    "MG-1012" "MG-1013" "MG-1014" "MG-1015" "MG-1016" "MG-1017"
    "MG-1018" "MG-1101" "MG-1102" "MG-1103" "MG-1104" "MG-1105"
    "MG-1106" "MG-1107" "MG-1108" "MG-1201" "MG-1202" "MG-1203"
    "MG-1204" "MG-1205" "MG-1206" "MG-1207" "MG-1208" "MG-1209"
    "MG-1210" "MG-1211" "MG-1212" "MG-1213" "MG-1214" "MG-1301" "MG-1302"
    "MG-1303" "MG-1304" "MG-1305" "MG-1306" "MG-1307" "MG-1308"
    "MG-1309" "MG-1310" "MG-1311" "MG-1312" "MG-1313" "MG-1314"
    "MG-1315" "MG-1316" "MG-1317" "MG-1318" "MG-1319" "MG-1320"
    "MG-1401"
    "MG-1501" "MG-1502" "MG-1503" "MG-1504"
];

/// What the catalog says about one code.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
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
    in_language(code, Language::English)
}

/// The catalog entry of `code` in `language`, or `None` when it has no well-formed file.
fn in_language(code: &str, language: Language) -> Option<Entry> {
    let (known, _, _) = FILES.iter().find(|(known, ..)| *known == code)?;
    parse(known, file_in(code, language)?)
}

/// What the catalog says about `code` in `language`, or in English when its file of that language is
/// not well formed; empty when neither is.
pub(crate) fn entry_in(code: &str, language: Language) -> Entry {
    in_language(code, language)
        .or_else(|| entry(code))
        .unwrap_or_default()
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
    file_in(code, Language::English)
}

/// The text of the catalog file of `code` for a person who reads `language`, or `None` when
/// the code has none.
///
/// # Examples
///
/// ```
/// use mergus_runtime::{Language, catalog_file};
///
/// let text = catalog_file("MG-1302", Language::Spanish).unwrap();
/// assert!(text.contains("no encontr\u{f3}"));
/// assert_eq!(catalog_file("none", Language::English), None);
/// ```
#[must_use]
pub fn file_in(code: &str, language: Language) -> Option<&'static str> {
    let (_, english, spanish) = FILES.iter().find(|(known, ..)| *known == code)?;
    Some(match language {
        Language::English => english,
        Language::Spanish => spanish,
    })
}

/// Returns every code of the catalog, sorted.
pub(crate) fn codes() -> impl Iterator<Item = &'static str> {
    FILES.iter().map(|(code, ..)| *code)
}

/// Returns every entry of the catalog, `None` for a file that is not well formed.
#[cfg(test)]
pub(crate) fn entries() -> Vec<Option<Entry>> {
    [Language::English, Language::Spanish]
        .into_iter()
        .flat_map(|language| codes().map(move |code| in_language(code, language)))
        .collect()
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

    use mergus_contracts::Language;

    use super::{Entry, FILES, entries, entry, entry_in, file, parse};

    #[test]
    fn mg_req_0721_missing_secret_is_a_security_failure() {
        // MG-REQ-0262: a missing secret ends with the exit code of security failures, 6.
        let missing = entry("MG-0701").unwrap();
        assert_eq!(missing.exit_code, 6);
        assert!(!missing.retryable);
    }

    #[test]
    fn mg_req_1319_2_an_entry_is_that_of_its_code_in_each_language() {
        let english = entry_in("MG-1302", Language::English);
        assert_eq!(entry("MG-1302"), Some(english.clone()));
        let spanish = entry_in("MG-1302", Language::Spanish);
        assert_eq!((english.code, spanish.code), ("MG-1302", "MG-1302"));
        assert_ne!(english.hint, spanish.hint);
        assert_eq!(entry_in("none", Language::Spanish), Entry::default());
    }

    #[test]
    fn mg_req_0359_the_fix_of_an_error_is_the_one_of_its_message() {
        let menura = file("MG-0206").unwrap();
        let pinned = format!("Menura {}", mergus_contracts::names::MENURA_VERSION);
        assert!(menura.contains(&pinned), "{menura}");
        for code in ["MG-0206", "MG-0215", "MG-0216", "MG-0217"] {
            let text = file(code).unwrap();
            assert!(!text.contains("cargo") && !text.contains("Rust"), "{text}");
        }
        let reused = file("MG-1205").unwrap();
        assert!(reused.contains("phase 0.13"), "{reused}");
        let unpublished = entry("MG-1206").unwrap().hint;
        assert!(!unpublished.contains("staging"), "{unpublished}");
        let raised = entry("MG-0627").unwrap().hint;
        assert!(raised.contains("ColumnNotFoundError"), "{raised}");
        assert!(!raised.contains("LazyFrame"), "{raised}");
    }

    #[test]
    fn mg_req_0905_an_entry_without_a_cause_or_a_fix_is_not_one() {
        let start = "- Exit code: 2\n- Retryable: no\n";
        let (cause, fix) = ("\n## Cause\nA.\n", "\n## Fix\nB. C.\n");
        let whole = parse("MG-0001", &[start, cause, fix].concat()).unwrap();
        assert_eq!((whole.hint.as_str(), whole.cause.as_str()), ("B.", "A."));
        for part in [cause, fix] {
            assert!(parse("MG-0001", &[start, part].concat()).is_none());
        }
    }

    #[test]
    fn mg_req_1346_3_the_why_of_an_error_is_in_the_language_of_the_person() {
        let [english, spanish] =
            [Language::English, Language::Spanish].map(|language| entry_in("MG-1307", language));
        assert!(english.hint.starts_with("Choose another name or folder"));
        assert!(spanish.hint.starts_with("Elige otro nombre u otra carpeta"));
        assert_ne!(english.cause, spanish.cause);
        assert_eq!(english.exit_code, spanish.exit_code);
        assert_eq!(entry_in("MG-9999", Language::Spanish), Entry::default());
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
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../mergus-cli/errors");
        let on_disk: Vec<String> = RealFileSystem
            .list_dir(&dir)
            .unwrap()
            .iter()
            .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
            .filter(|path| {
                let text = String::from_utf8(RealFileSystem.read(path).unwrap()).unwrap();
                !text
                    .lines()
                    .any(|line| line.trim_end() == "- Status: retired")
            })
            .map(|path| path.file_stem().unwrap().to_string_lossy().into_owned())
            .collect();
        let compiled: Vec<&str> = FILES.iter().map(|(code, ..)| *code).collect();
        assert_eq!(on_disk, compiled);
        for entry in entries() {
            let entry = entry.unwrap();
            assert!(entry.hint.ends_with('.'), "{}: {}", entry.code, entry.hint);
        }
    }
}
