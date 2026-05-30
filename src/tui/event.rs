//! Thin wrapper around crossterm event polling.

use crossterm::event::{self, Event, KeyEvent, KeyEventKind};
use std::time::Duration;

/// Poll for a key-press event (filters out key release / repeat).
pub fn poll_key(timeout_ms: u64) -> Option<KeyEvent> {
    if !event::poll(Duration::from_millis(timeout_ms)).ok()? {
        return None;
    }
    match event::read().ok()? {
        Event::Key(ke) if ke.kind == KeyEventKind::Press => Some(ke),
        _ => None,
    }
}
