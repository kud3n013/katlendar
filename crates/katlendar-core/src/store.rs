//! A second process's way in to the data: a command line or MCP server.
//!
//! One writer at a time: the window holds `katlendar.lock` while it is open,
//! and a [`Store`] takes the same lock. While the window has it, `open`
//! says so and nothing here writes the files; such a change has to go to
//! the window, which holds the undo history and unsaved state that a write
//! behind its back would lose. Reading the files is safe at any time, as
//! saves replace them whole. See `docs/architecture.md`.

use crate::api::{Answer, Command, Outcome, Query, Refusal};
use crate::edits::Shadow;
use crate::model::{config_path, data_path, lock_at, AlreadyOpen, Data, LoadError, StorageError};
use chrono::NaiveDateTime;
use std::path::PathBuf;

/// Why the data could not be opened.
#[derive(Debug, PartialEq)]
pub enum OpenError {
    /// The window, or another store, has it open.
    AlreadyOpen,
    /// The lock could not be acquired, so an agent must not write.
    LockUnavailable,
    /// There is no data yet; the window makes it the first time it runs.
    NoData,
    /// This file can't be read. It is left as it is.
    Unreadable(PathBuf),
}

/// A command failed either in the data rules or while persisting its result.
#[derive(Debug)]
pub enum StoreError {
    Refused(Refusal),
    Storage(StorageError),
}

impl From<Refusal> for StoreError {
    fn from(value: Refusal) -> Self {
        Self::Refused(value)
    }
}

/// The data, opened for changes. Each change is saved at once; the lock
/// goes when the store is dropped, so a long-running server should open
/// one per request.
pub struct Store {
    pub data: Data,
    shadow: Shadow,
    data_file: PathBuf,
    config_file: PathBuf,
    /// some settings could not be read: the file is left for the window,
    /// which sets it aside and says so
    settings_unread: bool,
    _lock: Option<std::fs::File>,
}

impl Store {
    /// Opens the data where the window keeps it.
    pub fn open() -> Result<Store, OpenError> {
        Store::open_at(data_path(), config_path())
    }

    /// Opens the data kept in these files, with the lock beside them.
    pub fn open_at(data_file: PathBuf, config_file: PathBuf) -> Result<Store, OpenError> {
        let lock = lock_at(&data_file.with_file_name("katlendar.lock"))
            .map_err(|AlreadyOpen| OpenError::AlreadyOpen)?
            .ok_or(OpenError::LockUnavailable)?;
        let (data, unread) = Data::open(&data_file, &config_file).map_err(|e| match e {
            LoadError::NoData => OpenError::NoData,
            LoadError::Unreadable(_) => OpenError::Unreadable(data_file.clone()),
        })?;
        let shadow = Shadow::of(&data);
        Ok(Store {
            data,
            shadow,
            data_file,
            config_file,
            settings_unread: unread.is_some(),
            _lock: Some(lock),
        })
    }

    /// Carries out a command and saves what it changed.
    pub fn run(&mut self, cmd: Command, now: NaiveDateTime) -> Result<Outcome, StoreError> {
        let before = self.settings_unread.then(|| self.data.clone());
        let out = self.data.run(cmd, now)?;
        // a change to the settings could not be kept, so it is refused whole
        if let Some(before) = before.filter(|b| b.prefs != self.data.prefs) {
            self.data = before;
            return Err(StoreError::Storage(StorageError::Io {
                path: self.config_file.clone(),
                operation: "read settings",
                kind: std::io::ErrorKind::InvalidData,
            }));
        }
        // the focus timer notices what became of its task and block
        self.data.focus_settle(crate::focus::instant(now), false);
        self.save().map_err(StoreError::Storage)?;
        Ok(out)
    }

    pub fn ask(&self, q: Query) -> Answer {
        self.data.ask(q)
    }

    /// Notes what changed for sync and writes the files.
    pub fn save(&mut self) -> Result<(), StorageError> {
        self.shadow.note(&mut self.data);
        if self.settings_unread {
            return self.data.save_data(&self.data_file);
        }
        self.data.save_to_result(&self.data_file, &self.config_file)
    }
}
