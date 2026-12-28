//! What signs an account in: read from the keyring for each sync, and the
//! renewed ones put back. Proton, GitHub and Microsoft hand out a new
//! sign-in as they go, and for the first two the one before is worth nothing
//! from then on. One that can't be saved is kept here while the app runs.

use crate::secrets;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

/// Where sign-ins are kept: the keyring, or a stand-in in tests.
pub trait Store: Send + Sync {
    fn get(&self, account: u64, allow_file: bool) -> Result<String, String>;
    fn set(&self, account: u64, secret: &str, allow_file: bool) -> Result<(), String>;
}

struct Keyring;

impl Store for Keyring {
    fn get(&self, account: u64, allow_file: bool) -> Result<String, String> {
        secrets::get(&secrets::account_key(account), allow_file)
    }
    fn set(&self, account: u64, secret: &str, allow_file: bool) -> Result<(), String> {
        secrets::set(&secrets::account_key(account), secret, allow_file)
    }
}

/// A renewed sign-in that could not be saved.
struct Unsaved {
    secret: String,
    /// the older one still in the store, which it is to replace; None when
    /// the store was never read
    over: Option<String>,
    why: String,
}

#[derive(Default)]
struct Held {
    /// what the store had when it was last read or written
    stored: HashMap<u64, String>,
    unsaved: HashMap<u64, Unsaved>,
    /// why an account's sign-in is not saved, as last reported
    told: HashMap<u64, String>,
}

/// The accounts' sign-ins, shared with the background threads. A call may
/// wait for the keyring, so none is made on the window's thread.
#[derive(Clone)]
pub struct SignIns {
    store: Arc<dyn Store>,
    held: Arc<Mutex<Held>>,
}

impl Default for SignIns {
    fn default() -> SignIns {
        SignIns::kept_in(Arc::new(Keyring))
    }
}

impl SignIns {
    pub fn kept_in(store: Arc<dyn Store>) -> SignIns {
        SignIns {
            store,
            held: Default::default(),
        }
    }

    /// Held while the store is asked too, so an older sign-in is never
    /// written over a newer one.
    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The newest sign-in of an account. One that could not be saved is
    /// tried again first.
    pub fn get(&self, account: u64, allow_file: bool) -> Result<String, String> {
        let mut held = self.held();
        let newest = self.newest(&mut held, account, allow_file);
        if let Some(u) = held.unsaved.get_mut(&account) {
            match self.store.set(account, &u.secret, allow_file) {
                Ok(()) => {
                    let saved = held.unsaved.remove(&account).map(|u| u.secret);
                    held.stored.extend(saved.map(|s| (account, s)));
                }
                Err(why) => u.why = why,
            }
        }
        newest
    }

    /// The newest sign-in, to end it with; it is not kept here any longer.
    pub fn take(&self, account: u64, allow_file: bool) -> Result<String, String> {
        let mut held = self.held();
        let newest = self.newest(&mut held, account, allow_file);
        held.unsaved.remove(&account);
        held.stored.remove(&account);
        held.told.remove(&account);
        newest
    }

    fn newest(&self, held: &mut Held, account: u64, allow_file: bool) -> Result<String, String> {
        let stored = self.store.get(account, allow_file);
        if let Ok(s) = &stored {
            held.stored.insert(account, s.clone());
        }
        let Some(u) = held.unsaved.get(&account) else {
            return stored;
        };
        match stored {
            // someone signed in again, or another copy of katlendar renewed it
            Ok(s) if u.over.as_ref().is_some_and(|o| *o != s) => {
                held.unsaved.remove(&account);
                Ok(s)
            }
            _ => Ok(u.secret.clone()),
        }
    }

    /// Puts a sign-in the person just gave into the store.
    pub fn set(&self, account: u64, secret: &str, allow_file: bool) -> Result<(), String> {
        let mut held = self.held();
        self.store.set(account, secret, allow_file)?;
        held.unsaved.remove(&account);
        held.stored.insert(account, secret.to_string());
        Ok(())
    }

    /// Keeps `newer`, which the server gave out in place of the one before.
    pub fn renewed(&self, account: u64, newer: &str, allow_file: bool) {
        let mut held = self.held();
        let secret = newer.to_string();
        match self.store.set(account, newer, allow_file) {
            Ok(()) => {
                held.unsaved.remove(&account);
                held.stored.insert(account, secret);
            }
            Err(why) => {
                let over = held.stored.get(&account).cloned();
                held.unsaved.insert(account, Unsaved { secret, over, why });
            }
        }
    }

    /// Why the newest sign-in is not saved, or None when it is; nothing when
    /// that is what was reported last.
    pub fn news(&self, account: u64) -> Option<Option<String>> {
        let mut held = self.held();
        let now = held.unsaved.get(&account).map(|u| u.why.clone());
        if now.as_ref() == held.told.get(&account) {
            return None;
        }
        match &now {
            Some(why) => held.told.insert(account, why.clone()),
            None => held.told.remove(&account),
        };
        Some(now)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A store in memory that can be told to refuse.
    #[derive(Default)]
    pub struct Shelf {
        pub kept: Mutex<HashMap<u64, String>>,
        pub no_reading: Mutex<bool>,
        pub no_saving: Mutex<bool>,
    }

    impl Store for Shelf {
        fn get(&self, account: u64, _: bool) -> Result<String, String> {
            if *self.no_reading.lock().unwrap() {
                return Err("locked".into());
            }
            let kept = self.kept.lock().unwrap().get(&account).cloned();
            kept.ok_or("nothing there".into())
        }
        fn set(&self, account: u64, secret: &str, _: bool) -> Result<(), String> {
            if *self.no_saving.lock().unwrap() {
                return Err("full".into());
            }
            self.kept.lock().unwrap().insert(account, secret.into());
            Ok(())
        }
    }

    pub fn shelf(secret: &str) -> (Arc<Shelf>, SignIns) {
        let shelf = Arc::new(Shelf::default());
        shelf.kept.lock().unwrap().insert(5, secret.into());
        (shelf.clone(), SignIns::kept_in(shelf))
    }

    fn stored(shelf: &Shelf) -> String {
        shelf.kept.lock().unwrap()[&5].clone()
    }

    #[test]
    fn a_renewed_sign_in_that_cannot_be_saved_is_used_and_saved_later() {
        let (shelf, s) = shelf("r1");
        assert_eq!(s.get(5, false).as_deref(), Ok("r1"));
        // twice in one sync, as Proton may: the first is saved
        s.renewed(5, "r2", false);
        assert_eq!((stored(&shelf).as_str(), s.news(5)), ("r2", None));

        *shelf.no_saving.lock().unwrap() = true;
        s.renewed(5, "r3", false);
        assert_eq!(s.news(5), Some(Some("full".into())));
        assert_eq!(s.news(5), None, "told once");
        // renewed again before it could be saved
        s.renewed(5, "r4", false);
        assert_eq!(s.get(5, false).as_deref(), Ok("r4"));
        *shelf.no_reading.lock().unwrap() = true;
        assert_eq!(s.get(5, false).as_deref(), Ok("r4"));
        assert_eq!((stored(&shelf).as_str(), s.news(5)), ("r2", None));

        *shelf.no_reading.lock().unwrap() = false;
        *shelf.no_saving.lock().unwrap() = false;
        assert_eq!(s.get(5, false).as_deref(), Ok("r4"));
        assert_eq!((stored(&shelf).as_str(), s.news(5)), ("r4", Some(None)));
        assert_eq!(s.news(5), None);
    }

    #[test]
    fn a_sign_in_made_since_wins_over_the_one_held() {
        let (shelf, s) = shelf("r1");
        s.get(5, false).unwrap();
        *shelf.no_saving.lock().unwrap() = true;
        s.renewed(5, "r2", false);
        *shelf.no_saving.lock().unwrap() = false;
        // by another copy of katlendar, then here
        shelf.kept.lock().unwrap().insert(5, "other".into());
        assert_eq!(s.get(5, false).as_deref(), Ok("other"));
        assert_eq!(stored(&shelf), "other");
        *shelf.no_saving.lock().unwrap() = true;
        s.renewed(5, "r3", false);
        *shelf.no_saving.lock().unwrap() = false;
        s.set(5, "again", false).unwrap();
        assert_eq!(s.get(5, false).as_deref(), Ok("again"));
        assert_eq!(stored(&shelf), "again");
    }

    #[test]
    fn signing_out_ends_the_newest_and_saves_nothing() {
        let (shelf, s) = shelf("r1");
        s.get(5, false).unwrap();
        *shelf.no_saving.lock().unwrap() = true;
        s.renewed(5, "r2", false);
        *shelf.no_saving.lock().unwrap() = false;
        assert_eq!(s.take(5, false).as_deref(), Ok("r2"));
        assert_eq!(stored(&shelf), "r1");
        assert_eq!(s.get(5, false).as_deref(), Ok("r1"), "nothing is held");
    }
}
