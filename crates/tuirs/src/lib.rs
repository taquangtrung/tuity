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

/// The guides' code samples, compiled as doctests.
#[cfg(doctest)]
mod guides {
    #[doc = include_str!("../../../README.md")]
    mod readme {}
    #[doc = include_str!("../../../docs/guide/focus-and-popups.md")]
    mod focus_and_popups {}
    #[doc = include_str!("../../../docs/guide/fullscreen-vs-inline.md")]
    mod fullscreen_vs_inline {}
    #[doc = include_str!("../../../docs/guide/getting-started.md")]
    mod getting_started {}
    #[doc = include_str!("../../../docs/guide/migrating-from-ratatui.md")]
    mod migrating_from_ratatui {}
    #[cfg(feature = "testing")]
    #[doc = include_str!("../../../docs/guide/testing.md")]
    mod testing {}
    #[doc = include_str!("../../../docs/guide/transcript.md")]
    mod transcript {}
    #[doc = include_str!("../../../docs/guide/widget-contract.md")]
    mod widget_contract {}
}
