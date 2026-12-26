//! MG-REQ-0157: what a request writes as words, the command line reads back equal.

#![cfg(test)]

use mergus_command::args::parse;
use mergus_command::request::checked;
use mergus_command::table::{ALL, Kind};
use mergus_command::{Argument, Command};
use proptest::prelude::*;
use proptest::sample::{Index, select};

/// The seed of one argument: whether it is asked for, which value of its kind it takes, and a
/// free text.
type Seed = (bool, Index, String);

/// Values that some argument with a form of its own takes.
const FORMED: [&str; 6] = [
    "0",
    "3",
    "90s",
    "prod",
    "2026-01-02",
    "2026-01-02T03:04:05Z",
];

/// A value for an argument whose allowed ones are `values`: one of them, or a formed one, or
/// the text.
fn value(values: &[&'static str], (_, index, text): &Seed) -> String {
    if !values.is_empty() {
        return (*index.get(values)).to_owned();
    }
    let choice = index.index(FORMED.len() * 2);
    let formed = FORMED.get(choice).map(|formed| (*formed).to_owned());
    formed.unwrap_or_else(|| text.clone())
}

/// The arguments of a valid request of `command`: those it needs, then each one of `seeds`
/// that is asked for and leaves the request valid. None when the needed ones are refused.
fn request(command: Command, seeds: &[Seed]) -> Option<Vec<(Kind, &'static str, String)>> {
    let specs = command.arguments();
    let mut given = Vec::new();
    for (spec, seed) in specs.iter().zip(seeds).filter(|(spec, _)| spec.required) {
        given.push((spec.kind, spec.name, value(spec.values, seed)));
    }
    let mut valid = checked(command, borrowed(&given)).is_ok();
    // Twice over the table: a repeatable argument has two values, and one that needs a later
    // one, such as `--timeout`, finds it.
    let seeds = specs.iter().cycle().zip(seeds);
    for (spec, seed) in seeds.filter(|(_, (asked, ..))| *asked) {
        let again = given.iter().any(|(_, name, _)| *name == spec.name);
        if again && (!spec.repeatable || spec.kind == Kind::Flag) {
            continue;
        }
        given.push((spec.kind, spec.name, value(spec.values, seed)));
        if checked(command, borrowed(&given)).is_ok() {
            valid = true;
        } else {
            given.pop();
        }
    }
    valid.then_some(given)
}

/// `given` as the arguments of a request.
fn borrowed<'a>(
    given: &'a [(Kind, &'static str, String)],
) -> impl Iterator<Item = Argument<'a>> + 'a {
    given.iter().map(|(kind, name, value)| match kind {
        Kind::Positional => Argument::Positional(value),
        Kind::Option => Argument::Option(name, value),
        Kind::Flag => Argument::Flag(name),
    })
}

proptest! {
    #[test]
    fn mg_req_0157_requests_round_trip(
        command in select(ALL.to_vec()),
        seeds in prop::collection::vec((any::<bool>(), any::<Index>(), "\\PC{0,8}"), 64),
    ) {
        let given = request(command, &seeds);
        prop_assume!(given.is_some());
        let given = given.unwrap_or_default();
        let words = checked(command, borrowed(&given)).unwrap();

        let read = parse(&words).unwrap();
        prop_assert_eq!(read.command, command);
        prop_assert_eq!(read.words(), &words);
        // The command line gives the options first, then the values by their position.
        let named = given.iter().filter(|(kind, ..)| *kind != Kind::Positional);
        let placed = given.iter().filter(|(kind, ..)| *kind == Kind::Positional);
        let expected: Vec<(&str, String)> = named
            .chain(placed)
            .map(|(kind, name, value)| match kind {
                Kind::Flag => (*name, String::new()),
                _ => (*name, value.clone()),
            })
            .collect();
        prop_assert_eq!(read.given(), &expected);
    }
}
