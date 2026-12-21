//! The error a terminal operation fails with.

use std::io;

use thiserror::Error;

// ========================================================================
// Data Structures
// ========================================================================

/// Why setting up, reading, or writing the terminal failed.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum TerminalError {
    /// Reading or writing the terminal failed.
    #[error("terminal I/O failed")]
    Io(#[from] io::Error),
    /// Standard output is not a terminal, so it cannot be put in raw mode.
    #[error("not a terminal")]
    NotATerminal,
}
