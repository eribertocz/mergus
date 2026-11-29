//! The arguments of a test: `(<argument>, ...)`, each `<value>` or `<name>=<value>`.

use super::lexer::Token;

/// One value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Value {
    /// A name, a pattern or `model.column`.
    Word(String),
    /// A number as written.
    Number(String),
    /// A number followed by `%`.
    Percent(String),
    /// A string.
    Text(String),
    /// `[<value>, ...]`.
    List(Vec<Value>),
}

/// One argument.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Argument {
    /// The name before `=`, for a named argument.
    pub(crate) name: Option<String>,
    /// The value.
    pub(crate) value: Value,
}

/// Parses `(<argument>, ...)`, which must end the tokens, or returns `None`.
pub(crate) fn parse(tokens: &[Token]) -> Option<Vec<Argument>> {
    let mut rest = tokens.strip_prefix(&[Token::Punct('(')])?;
    let mut arguments = Vec::new();
    if let Some(after) = rest.strip_prefix(&[Token::Punct(')')]) {
        return after.is_empty().then_some(arguments);
    }
    loop {
        let (argument, after) = argument(rest)?;
        arguments.push(argument);
        match after.split_first()? {
            (Token::Punct(','), after) => rest = after,
            (Token::Punct(')'), after) => return after.is_empty().then_some(arguments),
            _ => return None,
        }
    }
}

fn argument(tokens: &[Token]) -> Option<(Argument, &[Token])> {
    if let [Token::Word(name), Token::Punct('='), rest @ ..] = tokens {
        let (value, rest) = value(rest)?;
        let name = Some(name.clone());
        return Some((Argument { name, value }, rest));
    }
    let (value, rest) = value(tokens)?;
    Some((Argument { name: None, value }, rest))
}

fn value(tokens: &[Token]) -> Option<(Value, &[Token])> {
    match tokens.split_first()? {
        (Token::Word(word), rest) => Some((Value::Word(word.clone()), rest)),
        (Token::Text(text), rest) => Some((Value::Text(text.clone()), rest)),
        (Token::Number(number), [Token::Punct('%'), rest @ ..]) => {
            Some((Value::Percent(number.clone()), rest))
        }
        (Token::Number(number), rest) => Some((Value::Number(number.clone()), rest)),
        (Token::Punct('['), rest) => list(rest),
        _ => None,
    }
}

/// Parses the values of a list after its `[`, up to its `]`.
fn list(mut tokens: &[Token]) -> Option<(Value, &[Token])> {
    let mut values = Vec::new();
    if let Some(rest) = tokens.strip_prefix(&[Token::Punct(']')]) {
        return Some((Value::List(values), rest));
    }
    loop {
        let (item, rest) = value(tokens)?;
        values.push(item);
        match rest.split_first()? {
            (Token::Punct(','), rest) => tokens = rest,
            (Token::Punct(']'), rest) => return Some((Value::List(values), rest)),
            _ => return None,
        }
    }
}
