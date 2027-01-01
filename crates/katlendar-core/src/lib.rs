//! Katlendar's core: the data, its rules, the planner and sync, with no UI.
//!
//! The window (the `katlendar` package at the repository root) draws what
//! is here; a command line or MCP server can use it the same way. Nothing in
//! this crate may depend on egui; `docs/architecture.md` says where code goes.

pub mod agent;
pub mod api;
pub mod autostart;
pub mod carry;
pub mod checklist;
pub mod edits;
pub mod focus;
pub mod http;
pub mod icons;
pub mod ics;
pub mod ipc;
pub mod model;
pub mod notes;
pub mod platform;
pub mod reminders;
pub mod search;
pub mod secrets;
pub mod store;
pub mod strings;
pub mod sync;
pub mod tz;
pub mod worker;

pub use strings::{later, tr, trf, trn};
