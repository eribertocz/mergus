//! Who hears a command, until it stops listening.

use crate::{CommandError, Listener, Message};

/// The listener of a command. The first message it cannot pass on stops the work of the
/// command; what follows is how the command ends, which goes on whether it is heard or not.
pub(crate) struct Audience<'a> {
    listener: Box<dyn Listener + 'a>,
    /// Whether a message was lost.
    lost: bool,
    /// Whether the finalizer runs, which nothing stops.
    ending: bool,
    /// Why the first message lost to the finalizer was not passed on.
    unheard: Option<CommandError>,
}

impl<'a> Audience<'a> {
    /// The audience of `listener`.
    pub(crate) fn new(listener: Box<dyn Listener + 'a>) -> Self {
        Self {
            listener,
            lost: false,
            ending: false,
            unheard: None,
        }
    }

    /// Gives `message` to the listener.
    ///
    /// # Errors
    ///
    /// Fails for the first message the listener cannot pass on, unless the finalizer runs.
    pub(super) fn hear(&mut self, message: Message<'_>) -> Result<(), CommandError> {
        match self.listener.hear(message) {
            Err(error) if !std::mem::replace(&mut self.lost, true) => {
                if self.ending {
                    self.unheard = Some(error);
                    return Ok(());
                }
                Err(error)
            }
            _ => Ok(()),
        }
    }

    /// The finalizer starts: from now on no message lost stops the command.
    pub(super) fn end(&mut self) {
        self.ending = true;
    }

    /// Whether a message was lost before the finalizer ran.
    pub(super) fn left_early(&self) -> bool {
        self.lost && !self.ending
    }

    /// Why the listener did not hear all of the finalizer, if so.
    pub(super) fn unheard(&mut self) -> Result<(), CommandError> {
        self.unheard.take().map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::Audience;
    use crate::{CommandError, Listener, Message, Transcript};
    use mergus_contracts::Text;

    /// Hears nothing: its socket is closed.
    struct Closed;

    impl Listener for Closed {
        fn hear(&mut self, _: Message<'_>) -> Result<(), CommandError> {
            Err(CommandError::Internal(Text::verbatim("the socket closed")))
        }

        fn transcript(&mut self) -> Transcript {
            Transcript::default()
        }

        fn replay(&mut self, _: &Transcript) -> Result<(), CommandError> {
            Ok(())
        }
    }

    #[test]
    fn mg_req_0116_a_message_lost_to_the_finalizer_is_told_at_the_end() {
        let mut audience = Audience::new(Box::new(Closed));
        audience.end();
        assert_eq!(
            audience.hear(Message::Note(&Text::verbatim("cleaned"))),
            Ok(())
        );
        assert!(!audience.left_early());
        let closed = CommandError::Internal(Text::verbatim("the socket closed"));
        assert_eq!(audience.unheard(), Err(closed));
        assert_eq!(audience.unheard(), Ok(()));
    }

    #[test]
    fn mg_req_0116_the_first_message_lost_before_the_finalizer_stops_the_command() {
        let mut audience = Audience::new(Box::new(Closed));
        assert!(
            audience
                .hear(Message::Note(&Text::verbatim("started")))
                .is_err()
        );
        assert!(audience.left_early());
        assert_eq!(
            audience.hear(Message::Note(&Text::verbatim("stopped"))),
            Ok(())
        );
        assert_eq!(audience.unheard(), Ok(()));
    }
}
