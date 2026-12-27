//! MG-REQ-0145, INV-06 asserted at runtime: the witness remembers every secret value the
//! process reads, from the environment or the keychain, and finds it in an output, whose
//! error never shows it.

use mergus_contracts::Text;
use mergus_ports::{Environment, Keychain};
use mergus_security::{ExposeSecret, KEYCHAIN_SERVICE, SecretRef, Witness, resolve};
use mergus_sim::{SimEnvironment, SimKeychain};

#[test]
fn mg_req_0145_witness_finds_secret_in_output() {
    let witness = Witness::new();
    let environment = SimEnvironment::new(
        [
            ("MERGUS_SECRET_TOKEN", "token-from-environment"),
            ("HOME", "not-a-secret"),
        ],
        None,
    );
    let keychain = SimKeychain::with_entries([
        (KEYCHAIN_SERVICE, "pii_key", "key-from-keychain"),
        ("other", "pii_key", "another-service"),
    ]);
    let seen_environment = witness.environment(&environment);
    let seen_keychain = witness.keychain(&keychain);
    // Nothing read yet: nothing is found.
    assert!(!witness.holds(b"token-from-environment"));
    for (name, expected) in [
        ("token", "token-from-environment"),
        ("pii_key", "key-from-keychain"),
    ] {
        let reference = SecretRef::from_name(name).unwrap();
        let value = resolve(&reference, &seen_environment, &seen_keychain).unwrap();
        assert_eq!(value.expose_secret(), expected);
    }
    assert_eq!(
        seen_environment.var("HOME").as_deref(),
        Some("not-a-secret")
    );
    assert_eq!(
        seen_keychain.get("other", "pii_key").unwrap().as_deref(),
        Some("another-service")
    );
    seen_keychain
        .set(KEYCHAIN_SERVICE, "api", "value-stored-by-set")
        .unwrap();
    found_and_hidden(&witness);
}

#[cfg(test)]
/// Checks that `witness` finds each value read, and that its error never shows it.
fn found_and_hidden(witness: &Witness) {
    for secret in [
        "token-from-environment",
        "key-from-keychain",
        "value-stored-by-set",
    ] {
        let line = format!("connecting with {secret}, failed");
        assert!(witness.holds(line.as_bytes()), "{secret}");
        let error = witness
            .check(&Text::verbatim("standard error"), line.as_bytes())
            .unwrap_err();
        let message = error.to_string();
        assert!(message.contains("INV-06"), "{message}");
        assert!(message.contains("standard error"), "{message}");
        assert!(!message.contains(secret), "{message}");
    }
    // Values that are not secrets, and a text without any secret, pass.
    for text in ["not-a-secret", "another-service", "a clean log line"] {
        assert!(
            witness
                .check(&Text::verbatim("standard output"), text.as_bytes())
                .is_ok()
        );
    }
}

#[test]
fn mg_req_0145_empty_secret_is_not_looked_for() {
    let witness = Witness::new();
    let environment = SimEnvironment::new([("MERGUS_SECRET_TOKEN", "")], None);
    let seen = witness.environment(&environment);
    assert_eq!(seen.names(), ["MERGUS_SECRET_TOKEN"]);
    assert_eq!(seen.var("MERGUS_SECRET_TOKEN").as_deref(), Some(""));
    assert!(
        witness
            .check(&Text::verbatim("standard output"), b"any text")
            .is_ok()
    );
}

#[test]
fn mg_req_0145_witnessed_output_refuses_secret() {
    use std::io::Write;

    let witness = Witness::new();
    let environment = SimEnvironment::new([("MERGUS_SECRET_TOKEN", "s3cr3t-value")], None);
    let _ = witness.environment(&environment).var("MERGUS_SECRET_TOKEN");
    let mut written = Vec::new();
    {
        let mut output = witness.writer(Text::verbatim("standard error"), &mut written);
        output.write_all(b"a clean line\n").unwrap();
        let error = output
            .write_all(b"error: cannot connect to postgres://u:s3cr3t-value@h/db\n")
            .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("INV-06"), "{error}");
        assert!(!error.to_string().contains("s3cr3t-value"), "{error}");
        output.flush().unwrap();
    }
    assert_eq!(written, b"a clean line\n");
}

#[test]
fn mg_req_1319_1_a_witness_tells_the_display_language_of_the_system() {
    let witness = Witness::new();
    let environment = SimEnvironment::new([("HOME", "/home/ana")], None);
    assert_eq!(witness.environment(&environment).display_language(), None);
    let environment = environment.with_display_language("es-PE");
    let seen = witness.environment(&environment).display_language();
    assert_eq!(seen.as_deref(), Some("es-PE"));
}
