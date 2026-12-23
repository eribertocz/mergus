//! The output of a command on a terminal.

use std::io::Write;
use std::ops::{Deref, DerefMut};

use mergus_ports::{Clock, FileSystem, Random};
pub(crate) use mergus_runtime::commands::output::*;

use crate::args::Verbosity;
use crate::mode::Mode;
use crate::terminal::Terminal;

/// The output of one command run, printed by a [`Terminal`].
pub(crate) struct Output<'a>(mergus_runtime::commands::output::Output<'a>);

impl<'a> Output<'a> {
    /// Starts the output of a run in `mode`, with colors when `color` is true.
    pub(crate) fn new(
        mode: Mode,
        color: bool,
        ports: (&'a dyn Clock, &'a dyn FileSystem),
        random: &dyn Random,
        stdout: &'a mut dyn Write,
        stderr: &'a mut dyn Write,
    ) -> Self {
        Self::verbose(
            mode,
            (color, Verbosity::Normal),
            ports,
            random,
            (stdout, stderr),
        )
    }

    /// As [`Output::new`], showing as much as its verbosity says.
    pub(crate) fn verbose(
        mode: Mode,
        (color, verbosity): (bool, Verbosity),
        ports: (&'a dyn Clock, &'a dyn FileSystem),
        random: &dyn Random,
        (stdout, stderr): (&'a mut dyn Write, &'a mut dyn Write),
    ) -> Self {
        let terminal = Terminal::new(mode, color, verbosity, stdout, stderr);
        Self(mergus_runtime::commands::output::Output::new(
            Box::new(terminal),
            mode == Mode::Events,
            ports,
            random,
        ))
    }
}

impl<'a> Deref for Output<'a> {
    type Target = mergus_runtime::commands::output::Output<'a>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for Output<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
