//! Local persistence: SQLite threads/messages and the OS keychain.

pub use sarvam_agent_kit::keyring;
pub mod repo;
pub mod sqlite;

pub use sqlite::{Db, DbError};
