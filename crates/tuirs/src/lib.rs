//! tuirs: a terminal UI workspace whose frame cost follows the visible rows
//! and the blocks that changed, not the length of what it shows.
//!
//! The layers, lowest first: [`core`] (re-exported `tuirs-core`: geometry,
//! styles, keys, text, cells), [`backend`] (the terminal), [`app`] (the
//! widget contract, frame, focus, and theme), [`widgets`], [`runtime`] (the
//! event loop), and [`testing`] (a headless window, behind `testing`).

pub mod app;
pub mod backend;
pub mod runtime;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod widgets;

pub use tuirs_core as core;
