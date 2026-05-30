use std::fmt;
use std::io;

/// Unified error type for all fastcopy operations.
#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    NotFound(String),
    NoFiles(String),
    #[allow(dead_code)]
    ClipboardFailed,
    Tui(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::NotFound(p) => write!(f, "not found: {p}"),
            Error::NoFiles(msg) => write!(f, "{msg}"),
            Error::ClipboardFailed => write!(
                f,
                "clipboard copy failed — install xclip, xsel, or wl-copy \
                 (Linux) or ensure pbcopy is available (macOS)"
            ),
            Error::Tui(msg) => write!(f, "TUI error: {msg}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}
