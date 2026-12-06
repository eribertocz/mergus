//! The PII detector of MG-REQ-1032: column names, then patterns on a sample.
//!
//! It is local and deterministic: no AI, no external service, no randomness. The sample is
//! borrowed and never stored.

/// The kind of personal data the detector names a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PiiKind {
    /// An email address.
    Email,
    /// A phone number.
    Phone,
    /// A document number: national identity, social security or tax number, passport.
    Document,
    /// An IBAN bank account.
    Iban,
    /// A payment card number.
    Card,
    /// A person's name.
    Name,
    /// A postal address.
    Address,
}

/// A pattern check on one trimmed value.
type Check = fn(&str) -> bool;

/// Keywords by kind, in English, Spanish and Portuguese, written as tokens joined by `_`,
/// without accents and in lower case. Earlier kinds win.
const KEYWORDS: [(PiiKind, &[&str]); 7] = [
    (
        PiiKind::Email,
        &["email", "e_mail", "mail", "correo", "emailaddress"],
    ),
    (
        PiiKind::Card,
        &[
            "card_number",
            "credit_card",
            "debit_card",
            "cardnumber",
            "creditcard",
            "tarjeta",
            "cartao",
        ],
    ),
    (
        PiiKind::Iban,
        &[
            "iban",
            "account_number",
            "cuenta_bancaria",
            "conta_bancaria",
        ],
    ),
    (
        PiiKind::Phone,
        &[
            "phone",
            "telephone",
            "mobile",
            "cellphone",
            "telefono",
            "telefone",
            "celular",
            "movil",
            "fax",
            "whatsapp",
        ],
    ),
    (
        PiiKind::Document,
        &[
            "dni",
            "ssn",
            "nif",
            "nie",
            "cuit",
            "cuil",
            "rut",
            "rfc",
            "curp",
            "cpf",
            "cnpj",
            "passport",
            "pasaporte",
            "passaporte",
            "tax_id",
            "taxid",
            "national_id",
            "social_security",
            "seguridad_social",
            "documento",
            "cedula",
            "nss",
        ],
    ),
    (
        PiiKind::Name,
        &[
            "name",
            "names",
            "firstname",
            "lastname",
            "fullname",
            "surname",
            "nombre",
            "nombres",
            "apellido",
            "apellidos",
            "nome",
            "sobrenome",
        ],
    ),
    (
        PiiKind::Address,
        &[
            "address",
            "street",
            "direccion",
            "domicilio",
            "calle",
            "endereco",
            "rua",
            "postal_code",
            "zip_code",
            "zipcode",
            "codigo_postal",
        ],
    ),
];

/// Names the kind of a column by its name (MG-REQ-1032), or `None`.
///
/// The name is split into lower-case tokens at every character that is not a letter or a
/// digit and at every lower-to-upper case change, with accents removed. A keyword matches
/// when its tokens appear in a row: `first_name` and `customerEmail` match, `taxable` does
/// not match `tax_id`.
#[must_use]
pub fn detect_name(column: &str) -> Option<PiiKind> {
    let tokens = tokens(column);
    KEYWORDS.iter().find_map(|(kind, keywords)| {
        keywords
            .iter()
            .any(|keyword| contains_run(&tokens, keyword))
            .then_some(*kind)
    })
}

/// Names the kind of a column by patterns on a sample of its values (MG-REQ-1032), or
/// `None`.
///
/// Values are trimmed and empty ones are skipped. A kind is named when at least half of the
/// other values match it: an email, a card number of 13 to 19 digits with a valid Luhn
/// check, an IBAN with a valid check, or a phone number. An empty sample names nothing.
#[must_use]
pub fn detect_sample(sample: &[&str]) -> Option<PiiKind> {
    let values: Vec<&str> = sample
        .iter()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .collect();
    if values.is_empty() {
        return None;
    }
    let checks: [(PiiKind, Check); 4] = [
        (PiiKind::Email, is_email),
        (PiiKind::Card, is_card),
        (PiiKind::Iban, is_iban),
        (PiiKind::Phone, is_phone),
    ];
    checks.into_iter().find_map(|(kind, check)| {
        let matching = values.iter().filter(|value| check(value)).count();
        (matching * 2 >= values.len()).then_some(kind)
    })
}

/// Names the kind of a new or first-seen column (MG-REQ-1032): by its name first, then by
/// patterns on `sample`.
#[must_use]
pub fn detect(column: &str, sample: &[&str]) -> Option<PiiKind> {
    detect_name(column).or_else(|| detect_sample(sample))
}

/// Splits a column name into lower-case ASCII tokens.
fn tokens(column: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for character in column.chars() {
        if !character.is_alphanumeric() {
            push_token(&mut tokens, &mut current);
            previous_lower = false;
            continue;
        }
        if character.is_uppercase() && previous_lower {
            push_token(&mut tokens, &mut current);
        }
        previous_lower = character.is_lowercase();
        for lower in character.to_lowercase() {
            current.push(fold_accent(lower));
        }
    }
    push_token(&mut tokens, &mut current);
    tokens
}

fn push_token(tokens: &mut Vec<String>, current: &mut String) {
    if !current.is_empty() {
        tokens.push(std::mem::take(current));
    }
}

/// Removes the accent of the Spanish and Portuguese letters.
fn fold_accent(character: char) -> char {
    match character {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        other => other,
    }
}

/// Whether the tokens of `keyword` (joined by `_`) appear in a row in `tokens`.
fn contains_run(tokens: &[String], keyword: &str) -> bool {
    let words: Vec<&str> = keyword.split('_').collect();
    tokens
        .windows(words.len())
        .any(|window| window.iter().zip(&words).all(|(token, word)| token == word))
}

/// One `@`, a local part and a domain of at least two non-empty labels, no spaces.
fn is_email(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    let allowed = |c: char| c.is_alphanumeric() || "._%+-'".contains(c);
    !local.is_empty()
        && local.chars().all(allowed)
        && domain.contains('.')
        && domain.split('.').all(|label| {
            !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || c == '-')
        })
}

/// 13 to 19 digits, optionally grouped by spaces or `-`, with a valid Luhn check digit.
fn is_card(value: &str) -> bool {
    if !value
        .chars()
        .all(|c| c.is_ascii_digit() || c == ' ' || c == '-')
    {
        return false;
    }
    let digits: Vec<u32> = value.chars().filter_map(|c| c.to_digit(10)).collect();
    if !(13..=19).contains(&digits.len()) {
        return false;
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(index, digit)| match (index % 2, digit * 2) {
            (0, _) => *digit,
            (_, doubled) if doubled > 9 => doubled - 9,
            (_, doubled) => doubled,
        })
        .sum();
    sum.is_multiple_of(10)
}

/// A country code, two check digits and 11 to 30 letters or digits, optionally grouped by
/// spaces, whose ISO 13616 remainder modulo 97 is 1.
fn is_iban(value: &str) -> bool {
    let compact: Vec<char> = value
        .chars()
        .filter(|c| *c != ' ')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let shape = (15..=34).contains(&compact.len())
        && compact.iter().take(2).all(char::is_ascii_uppercase)
        && compact.iter().skip(2).take(2).all(char::is_ascii_digit)
        && compact.iter().all(char::is_ascii_alphanumeric);
    if !shape {
        return false;
    }
    let mut remainder: u32 = 0;
    for character in compact.iter().skip(4).chain(compact.iter().take(4)) {
        let Some(number) = character.to_digit(36) else {
            return false;
        };
        let factor = if number < 10 { 10 } else { 100 };
        remainder = (remainder * factor + number) % 97;
    }
    remainder == 1
}

/// 7 to 15 digits written with phone punctuation: a leading `+`, or at least one space,
/// `-`, `.` or parenthesis between the digits. A bare run of digits, a decimal number and a
/// date are not phones, so that identifiers, amounts and dates are not named.
fn is_phone(value: &str) -> bool {
    let punctuation = |c: char| " -.()".contains(c);
    let body = value.strip_prefix('+').unwrap_or(value);
    if !body.chars().all(|c| c.is_ascii_digit() || punctuation(c)) {
        return false;
    }
    let digits = body.chars().filter(char::is_ascii_digit).count();
    let marks: Vec<char> = body.chars().filter(|c| punctuation(*c)).collect();
    let decimal = marks == ['.'];
    (7..=15).contains(&digits)
        && (value.starts_with('+') || !marks.is_empty())
        && !decimal
        && !is_date(body)
}

/// `YYYY-MM-DD` or `DD-MM-YYYY`, separated by `-` or `.`.
fn is_date(value: &str) -> bool {
    let groups: Vec<usize> = value.split(['-', '.']).map(str::len).collect();
    groups == [4, 2, 2] || groups == [2, 2, 4]
}
