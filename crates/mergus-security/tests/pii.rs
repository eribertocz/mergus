//! MG-REQ-1032 and MG-REQ-1033: the PII detector and keyed pseudonyms.

use mergus_security::{
    NormalForm, PII_KEY, PiiKey, PiiKind, SecretString, detect, detect_name, detect_sample, pii_key,
};
use mergus_sim::{SimEnvironment, SimKeychain};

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
        .pseudonym(NormalForm::Email, Some("  Ana@Example.COM "))
        .unwrap();
    assert_eq!(
        pseudonym,
        "0e9166fe256f8cdc412827b7c18d7aea62940e8e6e34abc49621bca671190ebe"
    );
    assert_eq!(pseudonym.len(), 64);
    // The same value from two sources yields the same pseudonym.
    assert_eq!(
        key.pseudonym(NormalForm::Digits, Some("12.345.678")),
        key.pseudonym(NormalForm::Digits, Some("12345678 "))
    );
    // The key decides: another key yields another pseudonym.
    let other = PiiKey::new(SecretString::from(KEY.replace('0', "1"))).unwrap();
    assert_ne!(
        other.pseudonym(NormalForm::Text, Some("Ana")),
        key.pseudonym(NormalForm::Text, Some("Ana"))
    );
    // The key never shows in debug output.
    assert!(!format!("{key:?}").contains(KEY));
}

#[test]
fn mg_req_1033_null_stays_null() {
    let key = PiiKey::new(SecretString::from(KEY)).unwrap();
    assert_eq!(key.pseudonym(NormalForm::Text, None), None);
    assert_eq!(key.pseudonym(NormalForm::Digits, None), None);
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
        key.pseudonym(NormalForm::Text, Some("Ana")),
        key.pseudonym(NormalForm::Text, Some("ana"))
    );
}

#[test]
fn mg_req_1033_short_form_follows_detector() {
    let forms = [
        (Some(PiiKind::Email), NormalForm::Email),
        (Some(PiiKind::Document), NormalForm::Digits),
        (Some(PiiKind::Phone), NormalForm::Digits),
        (Some(PiiKind::Name), NormalForm::Text),
        (None, NormalForm::Text),
    ];
    for (kind, form) in forms {
        assert_eq!(NormalForm::for_kind(kind), form, "{kind:?}");
    }
}

#[test]
fn mg_req_1033_key_is_secret_pii_key() {
    let key = PiiKey::new(SecretString::from(KEY)).unwrap();
    assert_eq!(PII_KEY, "pii_key");
    let keychain = SimKeychain::with_entries([("mergus", "pii_key", KEY)]);
    let none = SimEnvironment::new(std::iter::empty::<(&str, &str)>(), None);
    let resolved = pii_key(&none, &keychain).unwrap();
    assert_eq!(
        resolved.pseudonym(NormalForm::Text, Some("x")),
        key.pseudonym(NormalForm::Text, Some("x"))
    );
    let missing = pii_key(&none, &SimKeychain::new()).unwrap_err();
    let short = SimEnvironment::new([("MERGUS_SECRET_PII_KEY", "too-short")], None);
    let too_short = pii_key(&short, &keychain).unwrap_err();
    for error in [missing, too_short] {
        assert_eq!(error.code(), "MG-1003");
        assert_eq!(error.fix(), "mergus secret set pii_key");
        assert!(!error.to_string().contains("too-short"));
    }
}
