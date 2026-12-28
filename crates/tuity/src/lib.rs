//! tuity: a terminal UI library whose frame cost follows the visible rows
//! and the blocks that changed, not the length of what it shows. It is built
//! for apps that stream into a long transcript: chat clients, coding agents,
//! log viewers.
//!
//! ```no_run
//! use tuity::prelude::*;
//!
//! #[derive(Default)]
//! struct Counter {
//!     count: u32,
//! }
//!
//! impl Application for Counter {
//!     type Message = ();
//!
//!     fn handle(&mut self, input: &Input, cx: &mut EventCx<'_>) {
//!         let Input::Key(key) = input else { return };
//!         match key.code {
//!             KeyCode::Char('+') => self.count += 1,
//!             KeyCode::Char('q') => return cx.quit(),
//!             _ => return,
//!         }
//!         cx.request_redraw();
//!     }
//!
//!     fn update(&mut self, _message: (), _cx: &mut EventCx<'_>) {}
//!
//!     fn draw(&mut self, frame: &mut Frame<'_>, theme: &Theme) {
//!         let text = format!("count: {} (+ to raise, q to quit)", self.count);
//!         frame.draw_str(frame.area(), &text, theme.style(Role::Text));
//!     }
//! }
//!
//! fn main() -> Result<(), TerminalError> {
//!     run(RunOptions::default(), |_waker| Counter::default())?;
//!     Ok(())
//! }
//! ```
//!
//! The guides are in the
//! [repository](https://github.com/taquangtrung/tuity/tree/main/docs/guide).
//!
//! # Features
//!
//! - `event-stream`: `runtime::run_async`, the event loop inside an async
//!   app, and `backend::input_stream`, terminal input as a `futures` stream.
//! - `markdown`: `text::render_markdown`, Markdown rendered into styled
//!   text for a transcript block, and `widgets::MarkdownLog`.
//! - `syntax`: `markdown` with code blocks highlighted by their language,
//!   through `text::SyntaxHighlighter` and its bundled grammars.
//! - `syntax-core`: `syntax` without the grammars, about 10 MB of a
//!   release binary, for an app that adds only those it wants.
//! - `testing`: [`testing`], a headless window that sends keys by notation
//!   and advances a fake clock.
//!
//! # Layers
//!
//! The layers, lowest first, each importing only from those below it:
//!
//! - the base types: [`geometry`], [`style`] (with the theme), [`key`],
//!   [`input`], [`text`], [`cell`], and [`image`];
//! - [`model`]: the state widgets are built on, a field's text, a list's
//!   cursor, a view's scroll, fuzzy matching, eased values;
//! - [`ui`]: the widget contract, frame, and focus;
//! - [`widgets`]: the stock widgets;
//! - [`backend`]: the terminal, the only layer that names a terminal crate;
//! - [`runtime`]: the event loop;
//! - [`view`]: the declarative view tier;
//! - [`prelude`]: the types almost every app names, for one glob import;
//! - [`testing`]: a headless window, behind the `testing` feature.

#![cfg_attr(docsrs, feature(doc_cfg))]

pub mod backend;
pub mod cell;
pub mod geometry;
pub mod image;
pub mod input;
pub mod key;
pub mod model;
pub mod prelude;
pub mod runtime;
pub mod style;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod text;
pub mod ui;
pub mod view;
pub mod widgets;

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
    #[cfg(feature = "testing")]
    #[doc = include_str!("../../../docs/guide/lists-and-tables.md")]
    mod lists_and_tables {}
    #[cfg(feature = "syntax")]
    #[doc = include_str!("../../../docs/guide/markdown.md")]
    mod markdown {}
    #[cfg(feature = "testing")]
    #[doc = include_str!("../../../docs/guide/testing.md")]
    mod testing {}
    #[doc = include_str!("../../../docs/guide/transcript.md")]
    mod transcript {}
    #[cfg(feature = "testing")]
    #[doc = include_str!("../../../docs/guide/view-tier.md")]
    mod view_tier {}
    #[doc = include_str!("../../../docs/guide/widget-contract.md")]
    mod widget_contract {}
}
