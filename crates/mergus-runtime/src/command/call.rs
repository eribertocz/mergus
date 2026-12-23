//! What a command is called with, beside its request.

use std::io::Write;

use mergus_ports::{
    Clock, Database, Environment, FileSystem, Keychain, Network, Process, PythonInstaller, Random,
    Spawner, SqlParser,
};
use mergus_security::Witness;

use crate::CancelToken;
use crate::commands::confirm::{Confirmations, Typed};
use crate::commands::ports::{self, Answers, SecretInput};

/// The machine a command works on.
#[derive(Clone, Copy)]
pub struct Ports<'a> {
    /// Its variables and directories: a command works on the project found from the current
    /// one, unless its request names another.
    pub environment: &'a dyn Environment,
    /// Its files.
    pub files: &'a dyn FileSystem,
    /// Its clock.
    pub clock: &'a dyn Clock,
    /// Its random numbers.
    pub random: &'a dyn Random,
    /// The SQL parser of DuckDB (MG-REQ-0193).
    pub sql_parser: &'a dyn SqlParser,
    /// Its keychain (MG-REQ-1004, MG-REQ-1007).
    pub keychain: &'a dyn Keychain,
    /// The DuckDB that computes and reads sources; `None` without a user cache directory for
    /// its extensions.
    pub database: Option<&'a dyn Database>,
    /// The DuckDB that opens the ops database (MG-REQ-0278); `None` keeps every journal.
    pub ops_database: Option<&'a dyn Database>,
    /// Starts the runs of the scheduler (MG-REQ-0748.4).
    pub spawner: &'a dyn Spawner,
    /// Creates and opens the Python of the Polars steps (MG-REQ-0681).
    pub python: &'a dyn PythonInstaller,
    /// The child processes of a command, such as Menura (MG-REQ-0719.4).
    pub process: &'a dyn Process,
    /// The network its alerts are sent through (MG-REQ-1124.4).
    pub network: &'a dyn Network,
    /// Remembers every secret value read and refuses to write one (MG-REQ-0145); `None`
    /// checks nothing.
    pub witness: Option<&'a Witness>,
}

impl<'a> Ports<'a> {
    /// `output`, named `name`, which refuses to write a secret value the command read
    /// (MG-REQ-0145): the write fails and nothing of it is written.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::io::Write as _;
    ///
    /// use mergus_runtime::command::on_this_machine;
    ///
    /// let mut answer = Vec::new();
    /// on_this_machine(|ports| ports.guarded("the answer", &mut answer).write_all(b"done"))
    ///     .unwrap();
    /// assert_eq!(answer, b"done");
    /// ```
    pub fn guarded<W: Write + 'a>(&self, name: &str, output: W) -> Box<dyn Write + 'a> {
        match self.witness {
            Some(witness) => Box::new(witness.writer(name, output)),
            None => Box::new(output),
        }
    }
}

/// Who calls a command. The default is a caller that never cancels and has nobody to ask.
#[derive(Clone, Default)]
pub struct Call<'a> {
    /// Cancels the command, which still ends its events and frees what it holds
    /// (MG-REQ-0710.4).
    pub cancel: CancelToken,
    /// Cancels, after `cancel`, the runs the scheduler waits for (MG-REQ-0748.6).
    pub cancel_again: CancelToken,
    /// Who answers what a command asks. With none, a command takes its defaults, and one that
    /// cannot be undone needs `--yes` (MG-REQ-1307.4).
    pub person: Option<&'a dyn Person>,
}

/// What a command asks a person for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// A choice that has a default (MG-REQ-1349.1).
    Choice,
    /// The word that confirms a change that cannot be undone (MG-REQ-1307).
    Confirmation,
    /// The value of a secret, which is never shown (MG-REQ-1007).
    Secret,
}

/// What a person answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// This text, without its line ending.
    Text(String),
    /// Nothing: the input ended or cannot be read.
    Nothing,
    /// The command was cancelled first.
    Cancelled,
}

/// Who answers what a command asks. The command says when it asks and which answer is right;
/// the edge only carries the text.
///
/// # Examples
///
/// ```
/// use mergus_runtime::command::{Answer, Asked, CancelToken, Person};
///
/// /// The word a request over HTTP carries.
/// struct Word(String);
///
/// impl Person for Word {
///     fn can_answer(&self, asked: Asked) -> bool {
///         asked == Asked::Confirmation
///     }
///
///     fn answer(&self, _: Asked, _: &CancelToken) -> Answer {
///         Answer::Text(self.0.clone())
///     }
/// }
///
/// let word = Word("prod".to_owned());
/// assert!(word.can_answer(Asked::Confirmation) && !word.can_answer(Asked::Secret));
/// ```
pub trait Person {
    /// Whether it reads the question and answers it. A secret it is not asked for is read from
    /// [`Person::answer`] all the same, whole and without a question: it was given.
    fn can_answer(&self, asked: Asked) -> bool;

    /// Its answer to the question just heard as a [`Message::Question`], unless `cancel` is
    /// cancelled first.
    ///
    /// [`Message::Question`]: super::Message::Question
    fn answer(&self, asked: Asked, cancel: &CancelToken) -> Answer;
}

/// The person of a call, as the commands ask it.
pub(super) struct Asking<'a>(pub(super) Option<&'a dyn Person>);

impl Asking<'_> {
    /// The answer to `asked`.
    fn answer(&self, asked: Asked, cancel: &CancelToken) -> Answer {
        self.0
            .map_or(Answer::Nothing, |person| person.answer(asked, cancel))
    }

    /// The text of the answer to `asked`, when there is one.
    fn text(&self, asked: Asked) -> Option<String> {
        match self.answer(asked, &CancelToken::new()) {
            Answer::Text(text) => Some(text),
            Answer::Nothing | Answer::Cancelled => None,
        }
    }

    /// Whether the person can answer `asked`.
    fn can_answer(&self, asked: Asked) -> bool {
        self.0.is_some_and(|person| person.can_answer(asked))
    }

    /// The ports of the commands for `machine`, cancelled by `call`.
    pub(super) fn ports<'p>(&'p self, machine: &Ports<'p>, call: &Call<'_>) -> ports::Ports<'p> {
        let confirms = self.can_answer(Asked::Confirmation);
        ports::Ports {
            environment: machine.environment,
            files: machine.files,
            clock: machine.clock,
            random: machine.random,
            sql_parser: machine.sql_parser,
            terminal: false,
            input: self
                .can_answer(Asked::Choice)
                .then_some(self as &dyn Answers),
            confirmations: confirms.then_some(self as &dyn Confirmations),
            stderr_terminal: confirms,
            secret_input: self,
            keychain: machine.keychain,
            database: machine.database,
            cancel: call.cancel.clone(),
            cancel_again: call.cancel_again.clone(),
            spawner: machine.spawner,
            python: machine.python,
            process: machine.process,
            witness: machine.witness,
            ops_database: machine.ops_database,
            network: machine.network,
            env: mergus_project::PROD,
        }
    }
}

impl Answers for Asking<'_> {
    fn line(&self) -> Option<String> {
        self.text(Asked::Choice)
    }
}

impl Confirmations for Asking<'_> {
    fn answer(&self, cancel: &CancelToken) -> Typed {
        match Asking::answer(self, Asked::Confirmation, cancel) {
            Answer::Text(line) => Typed::Line(line),
            Answer::Nothing => Typed::End,
            Answer::Cancelled => Typed::Cancelled,
        }
    }
}

impl SecretInput for Asking<'_> {
    fn is_terminal(&self) -> bool {
        self.can_answer(Asked::Secret)
    }

    fn hidden_line(&self) -> Option<String> {
        self.text(Asked::Secret)
    }

    fn all(&self) -> Option<String> {
        self.text(Asked::Secret)
    }
}
