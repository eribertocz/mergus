//! The kinds of personal data, as an incident names them (MG-REQ-0406.2).

use mergus_security::PiiKind;

/// The kinds of the detector.
const KINDS: [PiiKind; 7] = [
    PiiKind::Email,
    PiiKind::Phone,
    PiiKind::Document,
    PiiKind::Iban,
    PiiKind::Card,
    PiiKind::Name,
    PiiKind::Address,
];

/// The kind whose name in the incident is `name`.
pub(crate) fn kind_of(name: &str) -> Option<PiiKind> {
    KINDS.into_iter().find(|kind| kind_name(*kind) == name)
}

/// The name of `kind` in the incident (MG-REQ-0406.2).
pub(crate) fn kind_name(kind: PiiKind) -> &'static str {
    match kind {
        PiiKind::Email => "email",
        PiiKind::Phone => "phone",
        PiiKind::Document => "document",
        PiiKind::Iban => "iban",
        PiiKind::Card => "card",
        PiiKind::Name => "name",
        PiiKind::Address => "address",
    }
}
