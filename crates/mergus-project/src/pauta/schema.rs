//! `T002`: a declaration satisfies `vendor/pauta/schema/model.schema.json`.

use jsonschema::error::ValidationErrorKind;
use jsonschema::paths::LocationSegment;
use jsonschema::{ValidationError, Validator};
use mergus_contracts::{Text, text};
use serde_json::Value;
use std::sync::OnceLock;

use super::yaml::{Node, Written};
use crate::{LayoutError, closest_name};

/// The path of the schema from the root of the repository.
const PATH: &str = "vendor/pauta/schema/model.schema.json";

/// The text of the schema.
pub(crate) const SCHEMA: &str = include_str!("../../../../vendor/pauta/schema/model.schema.json");

/// The schema, compiled once.
struct Compiled {
    schema: Value,
    validator: Validator,
}

fn compiled() -> Result<&'static Compiled, LayoutError> {
    static COMPILED: OnceLock<Option<Compiled>> = OnceLock::new();
    let compile = || {
        let schema = serde_json::from_str(SCHEMA).ok()?;
        let validator = jsonschema::draft202012::new(&schema).ok()?;
        Some(Compiled { schema, validator })
    };
    let compiled = COMPILED.get_or_init(compile).as_ref();
    compiled.ok_or(LayoutError::Schema(PATH))
}

/// What `document` breaks of the schema, each with its line, in the order of the lines.
pub(super) fn problems(document: &Node) -> Result<Vec<(usize, Text)>, LayoutError> {
    let compiled = compiled()?;
    let value = document.to_json();
    let mut found = Vec::new();
    for error in compiled.validator.iter_errors(&value) {
        report(document, &compiled.schema, &error, &mut found);
    }
    found.sort_by_key(|(line, _)| *line);
    found.dedup();
    Ok(found)
}

/// Adds what `error` says to `found`: of a value with several forms, what is wrong in the form
/// that was meant.
fn report(
    document: &Node,
    schema: &Value,
    error: &ValidationError<'_>,
    found: &mut Vec<(usize, Text)>,
) {
    let at: Vec<LocationSegment<'_>> = error.instance_path().iter().collect();
    let (line, node) = place(document, &at);
    let field = dotted(&at);
    match error.kind() {
        ValidationErrorKind::AdditionalProperties { unexpected } => {
            unknown(
                node,
                &field,
                (line, &allowed(schema, error)),
                unexpected,
                found,
            );
        }
        ValidationErrorKind::Required { property } => {
            let missing = property.as_str().unwrap_or_default().to_owned();
            found.push((line, without(missing, field)));
        }
        ValidationErrorKind::OneOfNotValid { context } => match meant(context, at.len()) {
            Some(errors) => told(errors).for_each(|error| report(document, schema, error, found)),
            None => found.push((
                line,
                text!("project-pauta-wrong-value", field, value = shown(node)),
            )),
        },
        // Any of the forms does: what the first one asks for is enough.
        ValidationErrorKind::AnyOf { context } => {
            let errors = context.first().into_iter().flatten();
            errors.for_each(|error| report(document, schema, error, found));
        }
        ValidationErrorKind::FalseSchema => {
            let detail = text!("project-pauta-not-together", field);
            found.push((line, detail));
        }
        _ => {
            let detail = if field.is_empty() {
                text!("project-pauta-document", error = error.to_string())
            } else {
                text!("project-pauta-value", field, error = error.to_string())
            };
            found.push((line, detail));
        }
    }
}

/// Adds to `found` each field of `unexpected`, that `node`, the value at `line` of the field
/// `field`, has and is not one of `allowed`.
fn unknown(
    node: &Node,
    field: &str,
    (line, allowed): (usize, &[String]),
    unexpected: &[String],
    found: &mut Vec<(usize, Text)>,
) {
    for key in unexpected {
        let entry = node.entries().iter().find(|entry| entry.key == *key);
        let line = entry.map_or(line, |entry| entry.line);
        let near = closest_name(key, allowed.iter().map(String::as_str));
        let of = if field.is_empty() { "" } else { "." };
        let key = [field, of, key].concat();
        let detail = text!("project-pauta-unknown-field", field = key);
        found.push((line, detail.suggesting(near)));
    }
}

/// What to say when the field `missing` is not in the field `of`, or in the declaration.
fn without(missing: String, of: String) -> Text {
    if of.is_empty() {
        text!("project-pauta-missing-field", field = missing)
    } else {
        text!("project-pauta-missing-field-of", field = missing, of)
    }
}

/// The errors of the form that was meant by a value at the depth `depth`, of those of each form,
/// `forms`: one whose kind the value has, and the one that knows most of its fields. A form that
/// is one of several itself, as the type of a column written alone, comes after those that are not.
fn meant<'e, 'a>(
    forms: &'e [Vec<ValidationError<'a>>],
    depth: usize,
) -> Option<&'e [ValidationError<'a>]> {
    let possible = forms
        .iter()
        .filter(|errors| !errors.iter().any(|error| rules_out(error, depth)));
    let read = possible.filter_map(|errors| match errors.first().map(ValidationError::kind) {
        Some(ValidationErrorKind::OneOfNotValid { context }) if is_at(&errors[0], depth) => {
            meant(context, depth).map(|errors| (true, errors))
        }
        _ => Some((false, errors.as_slice())),
    });
    read.min_by_key(|(is_nested, errors)| (unknown_fields(errors, depth), *is_nested, errors.len()))
        .map(|(_, errors)| errors)
}

/// Those of `errors`, of one form, that are told: without its `type`, nobody knows what else a
/// value needs.
fn told<'e, 'a>(
    errors: &'e [ValidationError<'a>],
) -> impl Iterator<Item = &'e ValidationError<'a>> {
    let missing = |error: &ValidationError<'a>| match error.kind() {
        ValidationErrorKind::Required { property } => property.as_str().map(str::to_owned),
        _ => None,
    };
    let is_type = move |it: &ValidationError<'a>| missing(it).as_deref() == Some("type");
    let has_no_type = errors.iter().any(is_type);
    let needs = |it: &ValidationError<'a>| {
        matches!(
            it.kind(),
            ValidationErrorKind::Required { .. } | ValidationErrorKind::AnyOf { .. }
        )
    };
    errors
        .iter()
        .filter(move |it| !has_no_type || !needs(it) || is_type(it))
}

/// Whether `error` is of the value at the depth `depth`, and not of one inside it.
fn is_at(error: &ValidationError<'_>, depth: usize) -> bool {
    error.instance_path().iter().count() == depth
}

/// How many fields of the value at the depth `depth` are unknown, by `errors`.
fn unknown_fields(errors: &[ValidationError<'_>], depth: usize) -> usize {
    let own = errors.iter().filter(|error| is_at(error, depth));
    own.map(|error| match error.kind() {
        ValidationErrorKind::AdditionalProperties { unexpected } => unexpected.len(),
        _ => 0,
    })
    .sum()
}

/// Whether `error`, of one form of a value at the depth `depth`, says that the form is another
/// one: the value has another kind, or the `type` of a check is another.
fn rules_out(error: &ValidationError<'_>, depth: usize) -> bool {
    match error.kind() {
        ValidationErrorKind::Type { .. }
        | ValidationErrorKind::Enum { .. }
        | ValidationErrorKind::Pattern { .. } => is_at(error, depth),
        ValidationErrorKind::Constant { .. } => is_at(error, depth + 1),
        _ => false,
    }
}

/// The fields that the schema allows where `error` found another.
fn allowed(schema: &Value, error: &ValidationError<'_>) -> Vec<String> {
    let keyword = error.schema_path().as_str();
    let parent = keyword.strip_suffix("/additionalProperties").unwrap_or("");
    let mut node = Some(schema);
    for part in parent.split('/').skip(1) {
        let part = part.replace("~1", "/").replace("~0", "~");
        node = node
            .map(|node| follow(schema, node))
            .and_then(|node| match node {
                Value::Array(items) => items.get(part.parse::<usize>().ok()?),
                other => other.get(&part),
            });
    }
    let node = node.map(|node| follow(schema, node));
    let properties = node.and_then(|node| node.get("properties"));
    let properties = properties.and_then(Value::as_object);
    properties
        .into_iter()
        .flat_map(|all| all.keys().cloned())
        .collect()
}

/// `node`, or what its `$ref` names.
fn follow<'s>(schema: &'s Value, node: &'s Value) -> &'s Value {
    let named = node.get("$ref").and_then(Value::as_str);
    let named = named.and_then(|named| schema.pointer(named.strip_prefix('#')?));
    named.unwrap_or(node)
}

/// The line and the value at `at`, or those of the nearest one that is there.
fn place<'n>(document: &'n Node, at: &[LocationSegment<'_>]) -> (usize, &'n Node) {
    let (mut line, mut node) = (document.line, document);
    for segment in at {
        let next = match segment {
            LocationSegment::Property(key) => {
                let entry = node.entries().iter().find(|entry| entry.key == *key);
                entry.map(|entry| (entry.line, &entry.value))
            }
            LocationSegment::Index(index) => node.items().get(*index).map(|item| (item.line, item)),
        };
        let Some(next) = next else {
            break;
        };
        (line, node) = next;
    }
    (line, node)
}

/// The path `at` as `columns.id.type` or `checks[0]`.
fn dotted(at: &[LocationSegment<'_>]) -> String {
    let mut path = String::new();
    for segment in at {
        match segment {
            LocationSegment::Property(key) => {
                if !path.is_empty() {
                    path.push('.');
                }
                path.push_str(key);
            }
            LocationSegment::Index(index) => path.push_str(&format!("[{index}]")),
        }
    }
    path
}

/// `node` as a message shows it.
fn shown(node: &Node) -> String {
    match &node.written {
        Written::Text(text) | Written::Number(text) => text.clone(),
        _ => node.to_json().to_string(),
    }
}
