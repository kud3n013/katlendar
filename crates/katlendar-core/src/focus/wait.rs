//! Waiting for the timer to change, for a script or a status bar that
//! doesn't want to ask every second.
//!
//! Whoever changes the timer, the window or a command line without one,
//! saves data.json at once. So a waiter looks at that file's time stamp and
//! asks only when it is another one, or when a part is over. That works for
//! a program beside the window as well as within it, and leaves the window
//! asleep meanwhile.

use chrono::{DateTime, Utc};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

/// How often the file is looked at.
const STEP: Duration = Duration::from_millis(400);

/// What a look at the timer gave.
pub struct Look<T> {
    pub seen: T,
    /// it is what was waited for
    pub enough: bool,
    /// when the timer changes by itself next
    pub next: Option<DateTime<Utc>>,
}

fn stamp(file: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(file).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// Calls `look` now and at every change of `file` until it gives enough,
/// `until` is reached or `stop` says so; gives what was seen last.
pub fn wait<T>(
    file: &Path,
    until: Option<Instant>,
    stop: impl Fn() -> bool,
    mut look: impl FnMut() -> Look<T>,
) -> T {
    loop {
        // taken before the look, so a change right after it is not missed
        let known = stamp(file);
        let look = look();
        if look.enough {
            return look.seen;
        }
        let asked = Instant::now();
        loop {
            if stop() || until.is_some_and(|u| Instant::now() >= u) {
                return look.seen;
            }
            let left = until.map_or(STEP, |u| u.saturating_duration_since(Instant::now()));
            std::thread::sleep(left.min(STEP));
            // over by the clock, though the window may take a moment to say so
            let due = look.next.is_some_and(|n| Utc::now() >= n)
                && asked.elapsed() >= Duration::from_secs(1);
            if due || stamp(file) != known {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn looks_again_only_when_something_was_saved() {
        let file = std::env::temp_dir().join(format!("katlendar-wait-{}", std::process::id()));
        std::fs::write(&file, "one").unwrap();
        let looks = Cell::new(0);
        let look = |enough_at: i32| {
            looks.set(looks.get() + 1);
            Look {
                seen: looks.get(),
                enough: looks.get() == enough_at,
                next: None,
            }
        };
        // nothing happens: one look, and it ends in time
        let until = Instant::now() + Duration::from_millis(900);
        assert_eq!(wait(&file, Some(until), || false, || look(9)), 1);
        assert!(Instant::now() >= until);
        // saved meanwhile: a second look, well before the end
        looks.set(0);
        let (path, begun) = (file.clone(), Instant::now());
        let writer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            std::fs::write(path, "another").unwrap();
        });
        let until = begun + Duration::from_secs(20);
        assert_eq!(wait(&file, Some(until), || false, || look(2)), 2);
        assert!(begun.elapsed() < Duration::from_secs(10));
        writer.join().unwrap();
        // told to stop
        assert_eq!(wait(&file, None, || true, || look(9)), 3);
        let _ = std::fs::remove_file(&file);
    }
}
