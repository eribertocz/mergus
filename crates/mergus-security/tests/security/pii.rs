//! MG-REQ-1032 and MG-REQ-1033: the PII detector and keyed pseudonyms.

use mergus_project::{ConfigFile, Source};
use mergus_security::{
    NormalForm, PII_KEY, PiiDecision, PiiDecisions, PiiKey, PiiKind, PiiLabel, SecretString,
    detect, detect_name, detect_sample, pii_key, run_pii_key,
};
use mergus_sim::{SimEnvironment, SimKeychain};
use serde_json::{Value, json};

const KEY: &str = "0123456789abcdef0123456789abcdef";

#[test]
fn mg_req_1032_detector_names_and_patterns() {
    // Names in English, Spanish and Portuguese, whatever the case, separators or accents.
    let names = [
        ("email", PiiKind::Email),
        ("Correo_Electronico", PiiKind::Email),
        ("contact.e-mail", PiiKind::Email),
        ("customerEmail", PiiKind::Email),
        ("dni", PiiKind::Document),
        ("SSN", PiiKind::Document),
        ("cpf", PiiKind::Document),
        ("tax_id", PiiKind::Document),
        ("phone", PiiKind::Phone),
        ("teléfono", PiiKind::Phone),
        ("telefone_celular", PiiKind::Phone),
        ("iban", PiiKind::Iban),
        ("first_name", PiiKind::Name),
        ("nombre", PiiKind::Name),
        ("sobrenome", PiiKind::Name),
        ("address", PiiKind::Address),
        ("Dirección", PiiKind::Address),
        ("endereço", PiiKind::Address),
        ("credit_card_number", PiiKind::Card),
    ];
    for (name, kind) in names {
        assert_eq!(detect_name(name), Some(kind), "{name}");
    }
    for name in ["amount", "created_at", "order_id", "status", "taxable"] {
        assert_eq!(detect_name(name), None, "{name}");
    }
}

#[test]
fn mg_req_1032_sample_patterns() {
    let emails = ["ana@example.com", " Bob.Smith@Mail.example.org ", ""];
    assert_eq!(detect_sample(&emails), Some(PiiKind::Email));
    let cards = ["4111 1111 1111 1111", "5500-0000-0000-0004"];
    assert_eq!(detect_sample(&cards), Some(PiiKind::Card));
    // Without a valid Luhn check digit, sixteen digits are not a card.
    assert_eq!(detect_sample(&["4111111111111112"]), None);
    let ibans = ["ES91 2100 0418 4502 0005 1332", "DE89370400440532013000"];
    assert_eq!(detect_sample(&ibans), Some(PiiKind::Iban));
    // A wrong IBAN check is not an IBAN.
    assert_eq!(detect_sample(&["ES92 2100 0418 4502 0005 1332"]), None);
    let phones = ["+34 612 345 678", "(11) 98765-4321", "555-123-4567"];
    assert_eq!(detect_sample(&phones), Some(PiiKind::Phone));
    for plain in [
        &["12", "3400", "17"][..],
        &["paid", "open"],
        &["2024-01-31"],
        &[],
    ] {
        assert_eq!(detect_sample(plain), None, "{plain:?}");
    }
}

#[test]
fn mg_req_1032_name_first_then_sample() {
    let emails = ["ana@example.com", "bob@example.org"];
    assert_eq!(detect("email", &["x"]), Some(PiiKind::Email));
    assert_eq!(detect("contact", &emails), Some(PiiKind::Email));
    assert_eq!(detect("notes", &["call back"]), None);
    // Local and deterministic: the same input always yields the same answer.
    assert_eq!(detect("contact", &emails), detect("contact", &emails));
}

#[test]
fn mg_req_1033_pseudonym_keyed_and_normalized() {
    let key = PiiKey::new(SecretString::from(KEY)).unwrap();
    // MG-REQ-1033.3: lowercase hex of HMAC-SHA256 over the normalized bytes. The expected
    // value was computed independently with `openssl dgst -sha256 -hmac` over `ana@example.com`.
    let pseudonym = key
        .pseudonym(Some(NormalForm::Email), Some("  Ana@Example.COM "))
        .unwrap();
    assert_eq!(
        pseudonym,
        "0e9166fe256f8cdc412827b7c18d7aea62940e8e6e34abc49621bca671190ebe"
    );
    assert_eq!(pseudonym.len(), 64);
    // The same value from two sources yields the same pseudonym.
    assert_eq!(
        key.pseudonym(Some(NormalForm::Digits), Some("12.345.678")),
        key.pseudonym(Some(NormalForm::Digits), Some("12345678 "))
    );
    // The key decides: another key yields another pseudonym.
    let other = PiiKey::new(SecretString::from(KEY.replace('0', "1"))).unwrap();
    assert_ne!(
        other.pseudonym(Some(NormalForm::Text), Some("Ana")),
        key.pseudonym(Some(NormalForm::Text), Some("Ana"))
    );
    // The key never shows in debug output.
    assert!(!format!("{key:?}").contains(KEY));
}

#[test]
fn mg_req_1033_null_stays_null() {
    let key = PiiKey::new(SecretString::from(KEY)).unwrap();
    assert_eq!(key.pseudonym(Some(NormalForm::Text), None), None);
    assert_eq!(key.pseudonym(Some(NormalForm::Digits), None), None);
}

#[test]
fn mg_req_1033_normal_forms() {
    let key = PiiKey::new(SecretString::from(KEY)).unwrap();
    assert_eq!(NormalForm::Text.normalize("  Ana Pérez \t"), "Ana Pérez");
    assert_eq!(
        NormalForm::Email.normalize(" Ana@Example.COM "),
        "ana@example.com"
    );
    assert_eq!(NormalForm::Digits.normalize(" 12.345.678-K "), "12345678");
    assert_ne!(
        key.pseudonym(Some(NormalForm::Text), Some("Ana")),
        key.pseudonym(Some(NormalForm::Text), Some("ana"))
    );
}

#[test]
fn mg_req_1033_short_form_hashes_as_cast() {
    // MG-REQ-1033.2: the short form names no form, so the value is hashed exactly as cast.
    // Neither the detector nor the data chooses a form.
    let key = PiiKey::new(SecretString::from(KEY)).unwrap();
    let email = Some(" Ana@Example.COM ");
    assert_ne!(
        key.pseudonym(None, email),
        key.pseudonym(Some(NormalForm::Email), email)
    );
    assert_eq!(
        key.pseudonym(None, Some("ana@example.com")),
        key.pseudonym(Some(NormalForm::Email), email)
    );
    assert_eq!(key.pseudonym(None, None), None);
}

#[test]
fn mg_req_1033_key_is_secret_pii_key() {
    let key = PiiKey::new(SecretString::from(KEY)).unwrap();
    assert_eq!(PII_KEY, "pii_key");
    let keychain = SimKeychain::with_entries([("mergus", "pii_key", KEY)]);
    let none = SimEnvironment::new(std::iter::empty::<(&str, &str)>(), None);
    let resolved = pii_key("prod", &none, &keychain).unwrap();
    assert_eq!(
        resolved.pseudonym(Some(NormalForm::Text), Some("x")),
        key.pseudonym(Some(NormalForm::Text), Some("x"))
    );
    let missing = pii_key("prod", &none, &SimKeychain::new()).unwrap_err();
    let short = SimEnvironment::new([("MERGUS_SECRET_PII_KEY", "too-short")], None);
    let too_short = pii_key("prod", &short, &keychain).unwrap_err();
    for error in [missing, too_short] {
        assert_eq!(error.code(), "MG-1003");
        assert_eq!(error.fix(), "mergus secret set pii_key");
        assert!(!error.to_string().contains("too-short"));
    }
}

/// The source `erp` with the `[pii]` table `pii`.
fn source(pii: Value) -> Source {
    let value = json!({ "kind": "database", "engine": "duckdb", "pii": pii });
    Source {
        name: "erp".to_owned(),
        file: ConfigFile {
            path: "code/sources/erp.toml".to_owned(),
            canonical: value.to_string(),
            value,
        },
    }
}

#[test]
fn mg_req_1031_decisions_and_labels() {
    let decided = source(json!({
        "customers.email": "pseudonymize",
        "customers.phone": "block",
        "customers.notes": { "allow": true, "reason": "support notes" },
        "customers.tax_id": { "pseudonymize": "digits" },
        "products.name": { "none": true, "reason": "not a person" },
        "customers.Nombre Cliente": "block",
        "customers.e.mail": "block",
    }));
    let decisions = PiiDecisions::of(&decided);
    assert_eq!(
        decisions.tables().collect::<Vec<_>>(),
        ["customers", "products"]
    );
    let customers = decisions.table("customers");
    assert_eq!(customers["email"], PiiDecision::Pseudonymize(None));
    assert_eq!(customers["phone"], PiiDecision::Block);
    // MG-REQ-0305.1: the column is all that follows the first `.`, exactly.
    assert_eq!(customers["Nombre Cliente"], PiiDecision::Block);
    assert_eq!(customers["e.mail"], PiiDecision::Block);
    assert_eq!(customers["notes"], PiiDecision::Allow);
    assert_eq!(
        customers["tax_id"],
        PiiDecision::Pseudonymize(Some(NormalForm::Digits))
    );
    assert_eq!(decisions.table("products")["name"], PiiDecision::None);
    assert!(decisions.table("orders").is_empty());
    // MG-REQ-1031.3: `allow` gives `pii`, `pseudonymize` gives `pseudonymized`; `none` and
    // `block` give none.
    assert_eq!(PiiDecision::Allow.label(), Some(PiiLabel::Pii));
    assert_eq!(
        PiiDecision::Pseudonymize(None).label(),
        Some(PiiLabel::Pseudonymized)
    );
    assert_eq!(PiiDecision::None.label(), None);
    assert_eq!(PiiDecision::Block.label(), None);
    assert_eq!(PiiLabel::Pseudonymized.as_str(), "pseudonymized");
    assert!(decisions.pseudonymizes());
}

#[test]
fn mg_req_1033_key_is_resolved_when_a_decision_pseudonymizes() {
    let decided = source(json!({ "customers.email": "pseudonymize" }));
    let none = SimEnvironment::new(std::iter::empty::<(&str, &str)>(), None);
    let empty = SimKeychain::new();
    let blocked = source(json!({ "customers.phone": "block" }));
    assert!(
        run_pii_key("prod", &[blocked], &none, &empty)
            .unwrap()
            .is_none()
    );
    let error = run_pii_key("prod", std::slice::from_ref(&decided), &none, &empty).unwrap_err();
    assert_eq!(error.code(), "MG-1003");
    let keychain = SimKeychain::with_entries([("mergus", "pii_key", KEY)]);
    assert!(
        run_pii_key("prod", &[decided], &none, &keychain)
            .unwrap()
            .is_some()
    );
}

/// MG-REQ-1033.4: every `dev-*` environment takes `pii_key_dev`, needed by `allow` too, and
/// never `pii_key`; no other takes `pii_key_dev`.
#[test]
fn mg_req_1033_4_dev_has_its_own_key() {
    let none = SimEnvironment::new(std::iter::empty::<(&str, &str)>(), None);
    let project = SimKeychain::with_entries([("mergus", "pii_key", KEY)]);
    let dev = SimKeychain::with_entries([("mergus", "pii_key_dev", KEY)]);
    let allowed = [source(
        json!({ "customers.notes": { "allow": true, "reason": "r" } }),
    )];
    for name in ["dev", "dev-ana"] {
        let key = run_pii_key(name, &allowed, &none, &dev).unwrap().unwrap();
        assert!(key.masks());
        let error = run_pii_key(name, &allowed, &none, &project).unwrap_err();
        assert_eq!(error.code(), "MG-1003");
        assert_eq!(error.fix(), "mergus secret set pii_key_dev");
        assert!(
            error
                .to_string()
                .contains("`mergus secret set pii_key_dev`"),
            "{error}"
        );
    }
    for name in ["prod", "staging", "devel"] {
        assert!(run_pii_key(name, &allowed, &none, &dev).unwrap().is_none());
        assert!(pii_key(name, &none, &dev).is_err());
        assert!(!pii_key(name, &none, &project).unwrap().masks());
    }
}

/// MG-REQ-1205.3: an integer is masked by the first 8 bytes of the HMAC of its text,
/// big-endian, modulo 10^15.
#[test]
fn mg_req_1205_3_an_integer_is_masked_below_a_bound() {
    let key = PiiKey::dev(SecretString::from(KEY)).unwrap();
    assert_eq!(key.masked_integer("42"), 693_576_176_600_521);
    assert_ne!(key.masked_integer("42"), key.masked_integer("-42"));
}
