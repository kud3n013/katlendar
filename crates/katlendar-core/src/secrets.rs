//! Passwords and private links, kept in the desktop's keyring and never in
//! data.json or config.json.

use crate::model::{read_text, replace_file, set_aside, Kept, SetAside, StorageError, Why};
use crate::strings::{later, tr, trf};
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const SERVICE: &str = "katlendar";
/// The name secrets were kept under before the app was renamed.
const OLD_SERVICE: &str = "kalendar";

/// The name a synced account's password is kept under.
pub fn account_key(id: u64) -> String {
    format!("account:{id}")
}

/// The name a subscribed calendar's private link is kept under.
pub fn feed_key(id: u64) -> String {
    format!("feed:{id}")
}

const NO_KEYRING: &str = later("No keyring is running, so this cannot be kept safely. Start one (KWallet or GNOME Keyring), or allow a password file under Settings › Calendars.");

const NOT_IN_FILE: &str = later("It is not in the password file, and no keyring is running. Remove this here and connect it again.");

/// Connects to the system's keyring once: the Secret Service on Linux,
/// Credential Manager on Windows, the Keychain on macOS.
fn keyring() -> Result<(), String> {
    // one that was started since is found the next time
    static READY: Mutex<bool> = Mutex::new(false);
    let mut ready = READY.lock().unwrap_or_else(|e| e.into_inner());
    if *ready {
        return Ok(());
    }
    #[cfg(windows)]
    let store = windows_native_keyring_store::Store::new().map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    let store = apple_native_keyring_store::keychain::Store::new().map_err(|e| e.to_string())?;
    #[cfg(not(any(windows, target_os = "macos")))]
    let store = zbus_secret_service_keyring_store::Store::new().map_err(|e| e.to_string())?;
    keyring_core::set_default_store(store);
    *ready = true;
    Ok(())
}

fn entry(key: &str) -> Result<keyring_core::Entry, String> {
    keyring()?;
    keyring_core::Entry::new(SERVICE, key).map_err(|e| e.to_string())
}

/// The file used when the person allows passwords outside a keyring.
pub fn file_path() -> PathBuf {
    crate::model::data_path().with_file_name("secrets.json")
}

/// Held while the password file is read and written, so of two passwords
/// saved at once neither is lost.
static FILE: Mutex<()> = Mutex::new(());

/// What is in the password file: nothing when there is none.
fn read_file(path: &Path) -> Result<BTreeMap<String, String>, Why> {
    match read_text(path)? {
        Some(text) => serde_json::from_str(&text).map_err(|_| Why::Damaged),
        None => Ok(BTreeMap::new()),
    }
}

fn shut(path: &Path) -> String {
    trf(
        "The password file could not be opened, so nothing in it was changed. Another program may be using it: {}",
        &[&path.display()],
    )
}

/// Why the password file can't be read, and where the copy of it is; None
/// when it can, or there is none. The window asks when it starts.
pub fn unreadable() -> Option<SetAside> {
    unreadable_at(&file_path())
}

fn unreadable_at(path: &Path) -> Option<SetAside> {
    let _one = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let why = read_file(path).err()?;
    Some(SetAside::of(path, Kept::Passwords, why))
}

fn file_get(path: &Path, key: &str) -> Result<Option<String>, String> {
    let _one = FILE.lock().unwrap_or_else(|e| e.into_inner());
    match read_file(path) {
        Ok(mut all) => Ok(all.remove(key)),
        Err(Why::Shut) => Err(shut(path)),
        Err(_) => Err(trf(
            "The password file is damaged and could not be read. Remove this here and connect it again to start a new file; the old one is kept as a copy beside it: {}",
            &[&path.display()],
        )),
    }
}

/// Writes the file so that only its owner can read it.
fn write_file(path: &Path, all: &BTreeMap<String, String>) -> Result<(), String> {
    let failed = |kind: ErrorKind| {
        trf(
            "The password file could not be saved ({}): {}",
            &[&kind, &path.display()],
        )
    };
    if all.is_empty() {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(failed(e.kind())),
            _ => Ok(()),
        };
    }
    let text = serde_json::to_string_pretty(all).map_err(|e| e.to_string())?;
    replace_file(path, &text, true).map_err(|e| match e {
        StorageError::Io { kind, .. } => failed(kind),
        StorageError::Serialize { .. } => failed(ErrorKind::InvalidData),
    })
}

/// Puts a secret into the password file, or takes it out. A file that can't
/// be read may hold other passwords: one that can't be opened just now is
/// left alone, and a damaged one is copied before a new one takes its place.
fn file_set(path: &Path, key: &str, secret: Option<&str>) -> Result<(), String> {
    let _one = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = match (read_file(path), secret) {
        (Ok(all), _) => all,
        (Err(Why::Shut), _) => return Err(shut(path)),
        (Err(_), None) => {
            return Err(trf(
                "The password file is damaged and could not be read, so the password may still be in it: {}",
                &[&path.display()],
            ))
        }
        (Err(_), Some(_)) => {
            set_aside(path, true).map_err(|_| {
                trf(
                    "The password file is damaged and could not be copied to keep it, so nothing was saved: {}",
                    &[&path.display()],
                )
            })?;
            BTreeMap::new()
        }
    };
    match secret {
        Some(s) => {
            all.insert(key.to_string(), s.to_string());
        }
        // nothing to take out, so nothing to write
        None if all.remove(key).is_none() => return Ok(()),
        None => {}
    }
    write_file(path, &all)
}

/// Keeps a secret: in the keyring, or, when there is none and the person
/// allowed it, in the password file. May block while the keyring asks to
/// be unlocked, so it runs on a background thread.
pub fn set(key: &str, secret: &str, allow_file: bool) -> Result<(), String> {
    match entry(key).and_then(|e| e.set_password(secret).map_err(|e| e.to_string())) {
        Ok(()) => {
            // one place only
            let _ = file_set(&file_path(), key, None);
            Ok(())
        }
        Err(_) if allow_file => file_set(&file_path(), key, Some(secret)),
        Err(e) => Err(if keyring().is_err() {
            tr(NO_KEYRING).into()
        } else {
            trf("The keyring did not save it ({}).", &[&e])
        }),
    }
}

pub fn get(key: &str, allow_file: bool) -> Result<String, String> {
    match entry(key).and_then(|e| e.get_password().map_err(|e| e.to_string())) {
        Ok(s) => Ok(s),
        Err(e) => {
            if let Some(s) = adopt_old(key) {
                return Ok(s);
            }
            if allow_file {
                if let Some(s) = file_get(&file_path(), key)? {
                    return Ok(s);
                }
            }
            Err(if keyring().is_err() {
                // with the file allowed, a missing keyring is not the cause
                tr(if allow_file { NOT_IN_FILE } else { NO_KEYRING }).into()
            } else {
                let plain = tr("The keyring does not have the password or link. Unlock the keyring and sync again, or connect it anew.");
                format!("{plain}\n{e}")
            })
        }
    }
}

/// A secret kept while the app was still called kalendar, moved under the
/// new name so the next lookup finds it there.
fn adopt_old(key: &str) -> Option<String> {
    let old = keyring_core::Entry::new(OLD_SERVICE, key).ok()?;
    let s = old.get_password().ok()?;
    if entry(key)
        .and_then(|e| e.set_password(&s).map_err(|e| e.to_string()))
        .is_ok()
    {
        let _ = old.delete_credential();
    }
    Some(s)
}

/// Forgets a secret everywhere. The error says when it may still be in the
/// password file.
pub fn delete(key: &str) -> Result<(), String> {
    if let Ok(e) = entry(key) {
        let _ = e.delete_credential();
    }
    if let Ok(e) = keyring_core::Entry::new(OLD_SERVICE, key) {
        let _ = e.delete_credential();
    }
    file_set(&file_path(), key, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes to the real keyring, so it only runs when asked for:
    /// `cargo test keyring_round_trip -- --ignored`.
    #[test]
    #[ignore]
    fn keyring_round_trip() {
        let key = format!("test:{}", std::process::id());
        set(&key, "kept", false).expect("set");
        assert_eq!(get(&key, false).as_deref(), Ok("kept"));
        delete(&key).expect("delete");
        assert!(get(&key, false).is_err());
    }

    /// A folder of its own for one test, and the password file in it.
    fn folder(name: &str) -> (PathBuf, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("katlendar-secrets-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("secrets.json");
        (dir, path)
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut all: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        all.sort();
        all
    }

    fn kept(path: &Path, key: &str) -> Option<String> {
        file_get(path, key).unwrap()
    }

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[cfg(unix)]
    fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn password_file_is_private_and_goes_when_empty() {
        let (dir, path) = folder("private");
        file_set(&path, "account:7", Some("first")).unwrap();
        // one that others could read is made private again
        #[cfg(unix)]
        set_mode(&path, 0o644);
        file_set(&path, "feed:9", Some("second")).unwrap();
        #[cfg(unix)]
        assert_eq!(mode(&path), 0o600);
        assert_eq!(kept(&path, "account:7").as_deref(), Some("first"));
        assert_eq!(kept(&path, "feed:9").as_deref(), Some("second"));
        file_set(&path, "account:7", None).unwrap();
        assert_eq!(kept(&path, "account:7"), None);
        assert_eq!(kept(&path, "feed:9").as_deref(), Some("second"));
        assert_eq!(names(&dir), ["secrets.json"]);
        file_set(&path, "feed:9", None).unwrap();
        assert!(names(&dir).is_empty(), "an empty password file is removed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_password_file_is_an_empty_one() {
        let (dir, path) = folder("missing");
        assert_eq!(file_get(&path, "account:1"), Ok(None));
        assert_eq!(file_set(&path, "account:1", None), Ok(()));
        assert!(names(&dir).is_empty());
        file_set(&path, "account:1", Some("made-up")).unwrap();
        assert_eq!(kept(&path, "account:1").as_deref(), Some("made-up"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// It may be whole, so it is neither written over nor copied.
    #[test]
    fn a_password_file_that_cannot_be_opened_is_left_alone() {
        let (dir, path) = folder("shut");
        // a folder under its name can't be opened on any system
        std::fs::create_dir(&path).unwrap();
        let e = file_get(&path, "account:1").unwrap_err();
        assert!(e.contains("could not be opened"), "{e}");
        assert!(file_set(&path, "account:1", Some("made-up")).is_err());
        assert!(file_set(&path, "account:1", None).is_err());
        assert!(path.is_dir());
        assert_eq!(names(&dir), ["secrets.json"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn a_locked_password_file_keeps_its_passwords() {
        let (dir, path) = folder("locked");
        file_set(&path, "account:1", Some("made-up")).unwrap();
        let before = std::fs::read(&path).unwrap();
        // it may be written but not read, so writing over it would work
        set_mode(&path, 0o200);
        // rights don't stop root
        if std::fs::read(&path).is_err() {
            assert!(file_get(&path, "account:1").is_err());
            assert!(file_set(&path, "account:2", Some("other")).is_err());
            assert!(file_set(&path, "account:1", None).is_err());
            assert_eq!(names(&dir), ["secrets.json"]);
        }
        set_mode(&path, 0o600);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(windows)]
    fn a_locked_password_file_keeps_its_passwords() {
        use std::os::windows::fs::OpenOptionsExt;
        let (dir, path) = folder("locked");
        file_set(&path, "account:1", Some("made-up")).unwrap();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        assert!(file_get(&path, "account:1").is_err());
        assert!(file_set(&path, "account:2", Some("other")).is_err());
        assert!(file_set(&path, "account:1", None).is_err());
        drop(held);
        assert_eq!(kept(&path, "account:1").as_deref(), Some("made-up"));
        assert_eq!(names(&dir), ["secrets.json"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Cut off, empty, no text, or JSON of another shape.
    #[test]
    fn a_damaged_password_file_is_kept_as_a_private_copy() {
        for (i, bad) in [
            &b"{\n  \"account:1\": \"made-up\",\n  \"acc"[..],
            b"",
            b"\xff\xfe",
            b"[1, 2]",
        ]
        .into_iter()
        .enumerate()
        {
            let (dir, path) = folder(&format!("damaged-{i}"));
            let copy = dir.join("secrets.json.unreadable-2");
            // the first name is taken by something else
            std::fs::write(dir.join("secrets.json.unreadable"), "older").unwrap();
            std::fs::write(&path, bad).unwrap();
            #[cfg(unix)]
            set_mode(&path, 0o644);

            let e = file_get(&path, "account:1").unwrap_err();
            assert!(e.contains("could not be read"), "{e}");
            // there is nothing to take out of it, so it stays
            assert!(file_set(&path, "account:1", None).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), bad);
            assert!(!copy.exists());

            file_set(&path, "account:2", Some("other")).unwrap();
            assert_eq!(kept(&path, "account:2").as_deref(), Some("other"));
            assert_eq!(std::fs::read(&copy).unwrap(), bad);
            #[cfg(unix)]
            assert_eq!((mode(&path), mode(&copy)), (0o600, 0o600));
            assert_eq!(
                std::fs::read(dir.join("secrets.json.unreadable")).unwrap(),
                b"older"
            );
            assert_eq!(names(&dir).len(), 3, "{:?}", names(&dir));
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// The start says it, with one copy however often it is met, and the
    /// first password saved after it needs no other.
    #[test]
    fn an_unreadable_password_file_is_told_at_the_start() {
        let (dir, path) = folder("start");
        assert_eq!(unreadable_at(&path), None);
        file_set(&path, "account:1", Some("made-up")).unwrap();
        assert_eq!(unreadable_at(&path), None);

        std::fs::write(&path, "{\"account:1\"").unwrap();
        #[cfg(unix)]
        set_mode(&path, 0o644);
        let told = unreadable_at(&path).unwrap();
        assert_eq!((told.what, told.why), (Kept::Passwords, Why::Damaged));
        let copy = told.copy.clone().expect("a copy");
        assert_eq!(std::fs::read(&copy).unwrap(), b"{\"account:1\"");
        #[cfg(unix)]
        assert_eq!(mode(&copy), 0o600);
        assert_eq!(unreadable_at(&path), Some(told));
        file_set(&path, "account:2", Some("other")).unwrap();
        assert_eq!(names(&dir), ["secrets.json", "secrets.json.unreadable"]);
        assert_eq!(unreadable_at(&path), None);

        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        let told = unreadable_at(&path).unwrap();
        assert_eq!((told.why, told.copy), (Why::Shut, None));
        assert_eq!(names(&dir).len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn a_damaged_password_file_that_cannot_be_copied_is_left_alone() {
        let (dir, path) = folder("no-copy");
        std::fs::write(&path, "{\"account:1\"").unwrap();
        // no new file can be made here, but this one can be written
        set_mode(&dir, 0o500);
        // rights don't stop root
        if std::fs::File::create(dir.join("probe")).is_err() {
            assert!(file_set(&path, "account:2", Some("other")).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), b"{\"account:1\"");
        }
        set_mode(&dir, 0o700);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Several links are put away at once, each on a thread of its own.
    #[test]
    fn passwords_saved_at_once_are_all_kept() {
        let (dir, path) = folder("at-once");
        std::thread::scope(|s| {
            for n in 0..16 {
                let path = &path;
                s.spawn(move || file_set(path, &feed_key(n), Some("made-up")).unwrap());
            }
        });
        for n in 0..16 {
            assert_eq!(kept(&path, &feed_key(n)).as_deref(), Some("made-up"));
        }
        assert_eq!(names(&dir), ["secrets.json"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
