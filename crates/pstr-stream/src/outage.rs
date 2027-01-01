//! Playback that outlasts a lost connection.
//!
//! mpv takes a read that fails for the end of the file (`stream_read_unbuffered`
//! sets `eof` for any result that is not a byte count). A connection lost for a
//! minute therefore ended the episode, marked it as watched and started the
//! next one. So a player's read does not fail while the failure may pass: it
//! waits and asks again, mpv shows that it is buffering, and the picture goes on
//! from the same frame once the connection is back.

use std::time::{Duration, Instant};

use parking_lot::Mutex;
use proton_sdk::error::ProtonError;

use crate::Error;

/// How long to keep asking while nothing answers at all.
const NO_CONNECTION: Duration = Duration::from_secs(10 * 60);
/// How long to keep asking when an answer came, and was a refusal.
const REFUSED: Duration = Duration::from_secs(60);
/// The pause before each new attempt; the last one is for all after it. Short,
/// because somebody is looking at a picture that stands still. Every attempt
/// has the SDK's own retries in it.
const PAUSES: [Duration; 3] = [
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(3),
];

/// The reads of one stream that have failed since the last that did not.
#[derive(Debug, Default)]
pub struct Outage(Mutex<Option<Failing>>);

#[derive(Debug, Clone, Copy)]
struct Failing {
    since: Instant,
    attempts: usize,
}

impl Outage {
    /// A read succeeded.
    pub fn end(&self) {
        *self.0.lock() = None;
    }

    /// A read failed with `error`: how long to wait before the next attempt, or
    /// `None` to give up.
    pub fn pause(&self, error: &Error) -> Option<Duration> {
        self.pause_at(error, Instant::now())
    }

    fn pause_at(&self, error: &Error, now: Instant) -> Option<Duration> {
        let mut failing = self.0.lock();
        let so_far = failing.get_or_insert(Failing {
            since: now,
            attempts: 0,
        });
        if patience(error).is_none_or(|limit| now.duration_since(so_far.since) >= limit) {
            *failing = None;
            return None;
        }
        let pause = PAUSES[so_far.attempts.min(PAUSES.len() - 1)];
        so_far.attempts += 1;
        Some(pause)
    }

    /// Whether the last read failed and another attempt is to come.
    pub fn lasts(&self) -> bool {
        self.0.lock().is_some()
    }
}

/// How long a failure may last before it is taken for good. `None` for one that
/// no later attempt gets past.
fn patience(error: &Error) -> Option<Duration> {
    match error {
        Error::Source(source) => match source.downcast_ref::<ProtonError>() {
            Some(ProtonError::Transport(_)) => Some(NO_CONNECTION),
            Some(error) => error.is_retriable().then_some(REFUSED),
            None => Some(REFUSED),
        },
        // Another reader's failure, without its kind. The next attempt is this
        // reader's own and says what it is.
        Error::Shared(_) => Some(NO_CONNECTION),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lost() -> Error {
        Error::Shared("connection reset".into())
    }

    #[test]
    fn a_lost_connection_is_waited_for_and_then_given_up() {
        let outage = Outage::default();
        let start = Instant::now();
        assert!(!outage.lasts());
        assert_eq!(outage.pause_at(&lost(), start), Some(PAUSES[0]));
        assert!(outage.lasts());
        assert_eq!(outage.pause_at(&lost(), start), Some(PAUSES[1]));
        for _ in 0..3 {
            assert_eq!(outage.pause_at(&lost(), start), Some(PAUSES[2]));
        }
        assert_eq!(outage.pause_at(&lost(), start + NO_CONNECTION), None);
        assert!(!outage.lasts(), "nothing is waited for any more");
    }

    #[test]
    fn a_read_that_succeeds_starts_the_count_again() {
        let outage = Outage::default();
        let start = Instant::now();
        outage.pause_at(&lost(), start);
        outage.end();
        assert!(!outage.lasts());
        let later = start + NO_CONNECTION;
        assert_eq!(outage.pause_at(&lost(), later), Some(PAUSES[0]));
    }

    #[test]
    fn what_cannot_pass_fails_at_once() {
        let outage = Outage::default();
        for error in [
            Error::NotFound("block 9".into()),
            Error::Source(Box::new(ProtonError::Integrity("block 2".into()))),
        ] {
            assert_eq!(outage.pause(&error), None);
            assert!(!outage.lasts());
        }
    }

    #[test]
    fn an_unknown_failure_is_given_a_minute() {
        let outage = Outage::default();
        let start = Instant::now();
        let error = Error::Source("no route".into());
        assert!(outage.pause_at(&error, start).is_some());
        assert_eq!(outage.pause_at(&error, start + REFUSED), None);
    }
}
