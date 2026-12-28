//! Wakes the app at a set time, whether or not it has a window.

use super::Waker;
use chrono::{DateTime, Utc};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// How long the clock sleeps at most before it looks at the time again. A
/// wait does not count the time a computer sleeps, nor see its clock being
/// set, so the time of day itself is looked at this often.
const LOOK_EVERY: Duration = Duration::from_secs(20);

/// A thread that waits for a time and then wakes the app, once.
pub struct Clock {
    shared: Arc<(Mutex<Wait>, Condvar)>,
}

#[derive(Default)]
struct Wait {
    at: Option<DateTime<Utc>>,
    stop: bool,
}

impl Clock {
    pub fn start(waker: Waker) -> Clock {
        let shared = Arc::new((Mutex::new(Wait::default()), Condvar::new()));
        let mine = shared.clone();
        crate::worker::spawn("clock", move || {
            let (lock, changed) = &*mine;
            let Ok(mut w) = lock.lock() else { return };
            while !w.stop {
                let left =
                    w.at.map(|at| (at - Utc::now()).to_std().unwrap_or_default());
                w = match left {
                    None => match changed.wait(w) {
                        Ok(w) => w,
                        Err(_) => return,
                    },
                    Some(left) if left.is_zero() => {
                        w.at = None;
                        drop(w);
                        waker.wake();
                        match lock.lock() {
                            Ok(w) => w,
                            Err(_) => return,
                        }
                    }
                    Some(left) => match changed.wait_timeout(w, left.min(LOOK_EVERY)) {
                        Ok((w, _)) => w,
                        Err(_) => return,
                    },
                };
            }
        });
        Clock { shared }
    }

    /// The time to wake at, in place of the one before; None for not at all.
    pub fn set(&self, at: Option<DateTime<Utc>>) {
        if let Ok(mut w) = self.shared.0.lock() {
            if w.at != at {
                w.at = at;
                self.shared.1.notify_all();
            }
        }
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        if let Ok(mut w) = self.shared.0.lock() {
            w.stop = true;
            self.shared.1.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn it_wakes_once_at_the_time_last_set() {
        let (tx, rx) = channel();
        let waker = Waker::default();
        waker.set(move || {
            let _ = tx.send(());
        });
        let clock = Clock::start(waker);
        let soon = |ms| Some(Utc::now() + chrono::Duration::milliseconds(ms));
        clock.set(soon(60_000));
        clock.set(soon(30));
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
        assert!(rx.recv_timeout(Duration::from_millis(80)).is_err());
        // a time that has passed wakes at once; none does not
        clock.set(soon(-5000));
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
        clock.set(soon(50));
        clock.set(None);
        assert!(rx.recv_timeout(Duration::from_millis(150)).is_err());
    }
}
