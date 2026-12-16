//! Read-only readers for osu!stable and osu!lazer data.
//!
//! # Hard rule
//! This crate is the only part of O!Coach allowed to touch game paths, and it
//! only ever opens them for reading. Every open goes through [`safe_fs`],
//! which uses read-only flags and shared access so a running game is never
//! blocked. Nothing here writes, renames, deletes or locks a game file, and
//! nothing here touches the game process or its memory.

pub mod binary;
pub mod collection_db;
pub mod error;
pub mod install;
pub mod lazer;
pub mod mods;
pub mod osr;
pub mod osu_db;
pub mod safe_fs;
pub mod scores_db;
pub mod time;

pub use error::{ReadError, Result};
