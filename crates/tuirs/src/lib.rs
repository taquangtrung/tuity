//! tuirs: a terminal UI workspace whose frame cost follows the visible rows
//! and the blocks that changed, not the length of what it shows.
//!
//! The terminal-free types live in [`tuirs_core`], re-exported here as
//! [`core`]; [`backend`] talks to the terminal.

pub mod backend;

pub use tuirs_core as core;
