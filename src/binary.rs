//! Detect whether a file is binary (non-human-readable).
//!
//! Heuristics (matching the original VS Code extension):
//!   1. Presence of NULL bytes (0x00) → almost certainly binary.
//!   2. High ratio of non-text control characters → binary.

use std::fs::File;
use std::io::Read;
use std::path::Path;

const SAMPLE_BYTES: usize = 8192;
const CONTROL_THRESHOLD: f64 = 0.10;

/// Return `true` if `path` appears to be a binary file.
pub fn is_binary_file(path: &Path) -> bool {
    let mut file = match File::open(path) {
        Ok(f) => f,
        Err(_) => return false,
    };

    let mut buf = [0u8; SAMPLE_BYTES];
    let n = match file.read(&mut buf) {
        Ok(n) => n,
        Err(_) => return false,
    };

    if n == 0 {
        return false; // empty file is not binary
    }

    let mut control_count: usize = 0;
    for &byte in &buf[..n] {
        // NULL byte → almost-certain binary indicator
        if byte == 0x00 {
            return true;
        }
        // Control chars that are NOT normal text whitespace (\t \n \r)
        // 0x01-0x08, 0x0E-0x1F, 0x7F
        if byte <= 0x08 || (0x0E..=0x1F).contains(&byte) || byte == 0x7F {
            control_count += 1;
        }
    }

    (control_count as f64 / n as f64) > CONTROL_THRESHOLD
}
