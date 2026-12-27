//! The live events that the pages read (MG-REQ-1432): the last ones are kept once for all, so
//! that a page that reads slowly costs nothing to the others nor to what tells the events.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::body::Bytes;
use futures_util::{Stream, stream};
use mergus_runtime::LiveEvent;
use tokio::sync::watch;
use tokio::time::timeout;

use crate::server::Shared;

/// How many events a page that comes back can get (MG-REQ-1432.3).
const KEPT: u64 = 10_000;

/// How many events a page may leave waiting before its stream is closed (MG-REQ-1432.4).
const WAITING: u64 = 1_000;

/// How many bytes of events are given at once.
const PART: usize = 64 * 1024;

/// How long a stream is silent at most: less than the 15 seconds of MG-REQ-1432.5, whatever the
/// computer is doing.
const SILENCE: Duration = Duration::from_secs(10);

/// What a silent stream says.
const COMMENT: &str = ": here\n\n";

/// The live events of one server.
pub(crate) struct Events {
    /// What the identifiers of this start begin with.
    name: String,
    last: Mutex<Last>,
    /// The number of the last event, for the streams that wait for the next.
    told: watch::Sender<u64>,
}

/// The last events, numbered from 1.
#[derive(Default)]
struct Last {
    /// The number of the last one; 0 before the first.
    number: u64,
    /// The last ones, each as the stream writes it.
    events: VecDeque<Bytes>,
}

impl Events {
    /// No event yet, of the stream `name`.
    pub(crate) fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            last: Mutex::default(),
            told: watch::Sender::new(0),
        }
    }

    /// Keeps `event` and tells it to every stream.
    pub(crate) fn tell(&self, event: &LiveEvent) {
        let number = {
            let mut last = self.last();
            last.number += 1;
            let (name, number) = (&self.name, last.number);
            let text = format!(
                "id: {name}-{number}\nevent: {}\ndata: {}\n\n",
                event.name, event.data
            );
            last.events.push_back(text.into());
            if last.events.len() as u64 > KEPT {
                last.events.pop_front();
            }
            number
        };
        self.told.send_replace(number);
    }

    /// Where a stream starts that wants what follows the event `after`, and what it says first.
    fn start(&self, after: Option<&str>) -> (Reader, Bytes) {
        let last = self.last();
        let end = last.number;
        let oldest = end - last.events.len() as u64;
        let given = after.map(|after| {
            let number = after.strip_prefix(&self.name)?.strip_prefix('-')?;
            let number: u64 = number.parse().ok()?;
            (oldest..=end).contains(&number).then_some(number)
        });
        let here = format!("id: {}-{end}\n", self.name);
        let (read, first) = match given {
            // Its place, so that it misses nothing if it comes back before the next event.
            None => (end, format!(": open\n{here}\n")),
            Some(Some(number)) => (number, ": open\n\n".to_owned()),
            Some(None) => (
                end,
                format!(": open\n\n{here}event: resync\ndata: {{}}\n\n"),
            ),
        };
        let reader = Reader { read, there: end };
        (reader, first.into())
    }

    fn last(&self) -> MutexGuard<'_, Last> {
        self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// How far a stream is.
struct Reader {
    /// The number of the last event it gave.
    read: u64,
    /// The number of the last event when it started: what it missed before is not its delay.
    there: u64,
}

/// What a stream does next.
enum Next {
    Give(Bytes),
    Wait,
    Close,
}

impl Reader {
    /// The next part of the stream of `events`.
    fn next(&mut self, events: &Events) -> Next {
        let last = events.last();
        if last.number - self.read.max(self.there) > WAITING {
            return Next::Close;
        }
        let oldest = last.number - last.events.len() as u64;
        // Behind what is kept, which is ten times what may wait.
        let Some(skip) = self.read.checked_sub(oldest) else {
            return Next::Close;
        };
        let mut part = Vec::new();
        let skip = usize::try_from(skip).unwrap_or(usize::MAX);
        for event in last.events.iter().skip(skip) {
            if !part.is_empty() && part.len() + event.len() > PART {
                break;
            }
            part.extend_from_slice(event);
            self.read += 1;
        }
        if part.is_empty() {
            Next::Wait
        } else {
            Next::Give(part.into())
        }
    }
}

/// The stream of a page that wants what follows the event `after`, or what happens from now on.
/// Each part is made when the page took the one before.
pub(crate) fn stream(
    shared: Arc<Shared>,
    after: Option<&str>,
) -> impl Stream<Item = Result<Bytes, Infallible>> + Send + 'static {
    let mut told = shared.events().told.subscribe();
    told.mark_changed();
    let (reader, first) = shared.events().start(after);
    let start = (shared, told, reader, Some(first));
    stream::unfold(start, |(shared, mut told, mut reader, first)| async move {
        if let Some(first) = first {
            return Some((Ok(first), (shared, told, reader, None)));
        }
        let mut stopping = shared.stopping();
        let part = loop {
            // Seen before the events are read, so that one told meanwhile wakes the wait.
            told.mark_unchanged();
            match reader.next(shared.events()) {
                Next::Give(part) => break part,
                Next::Close => return None,
                Next::Wait => {}
            }
            tokio::select! {
                woken = timeout(SILENCE, told.changed()) => match woken {
                    Ok(Ok(())) => {}
                    Ok(Err(_)) => return None,
                    Err(_) => break Bytes::from_static(COMMENT.as_bytes()),
                },
                _ = stopping.wait_for(|stopping| *stopping) => return None,
            }
        };
        Some((Ok(part), (shared, told, reader, None)))
    })
}

#[cfg(test)]
mod tests {
    use mergus_runtime::LiveEvent;

    use super::{Bytes, Events, Next, Reader, WAITING};

    /// Half of what is given at once.
    const HALF: usize = 32_768;

    /// `count` events, each of `size` bytes in the stream.
    fn told(count: u64, size: usize) -> Events {
        let events = Events::new("s");
        for _ in 0..count {
            let (name, data) = ("incident", String::new());
            events.tell(&LiveEvent { name, data });
            let mut last = events.last();
            *last.events.back_mut().unwrap() = Bytes::from(vec![b'x'; size]);
        }
        events
    }

    /// How many events a page has after each part of `events`, and whether it is closed.
    fn read(events: &Events) -> (Vec<u64>, bool) {
        let mut reader = Reader { read: 0, there: 0 };
        let mut counts = Vec::new();
        // Far more parts than any test has: a reader that stays where it is gives them for ever.
        for _ in 0..100 {
            match reader.next(events) {
                Next::Give(_) => counts.push(reader.read),
                Next::Wait => return (counts, false),
                Next::Close => return (counts, true),
            }
        }
        panic!("it never ends: {counts:?}");
    }

    #[test]
    fn mg_req_1432_4_events_are_given_together_up_to_a_size() {
        assert_eq!(read(&told(0, 1)), (vec![], false));
        assert_eq!(read(&told(5, HALF)), (vec![2, 4, 5], false));
        assert_eq!(read(&told(3, HALF + 1)), (vec![1, 2, 3], false));
        // One that is longer goes alone.
        assert_eq!(read(&told(2, 2 * HALF + 1)), (vec![1, 2], false));
    }

    #[test]
    fn mg_req_1432_4_a_page_may_be_a_thousand_events_behind() {
        assert_eq!(read(&told(WAITING, 1)), (vec![WAITING], false));
        assert_eq!(read(&told(WAITING + 1, 1)), (vec![], true));
    }
}
