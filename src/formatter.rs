//! Format file contents into fenced markdown code blocks.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::binary::is_binary_file;
use crate::language::get_language_id;

/// Format a list of absolute file paths into markdown code blocks.
///
/// Writes the formatted output to `out`. Returns `(files_written, binary_skipped)`.
pub fn format_files(paths: &[PathBuf], root: &Path, out: &mut dyn Write) -> (usize, usize) {
    let mut written = 0usize;
    let mut skipped = 0usize;

    for filepath in paths {
        if is_binary_file(filepath) {
            skipped += 1;
            continue;
        }

        // Read with lossy UTF-8 replacement (matches Python errors="replace")
        let bytes = match fs::read(filepath) {
            Ok(b) => b,
            Err(_) => continue,
        };
        let contents = String::from_utf8_lossy(&bytes);

        let rel = filepath
            .strip_prefix(root)
            .unwrap_or(filepath)
            .to_string_lossy()
            .replace('\\', "/");

        let lang = get_language_id(filepath);

        let _ = write!(out, "--- {rel} ---\n```{lang}\n{contents}\n```\n\n");
        written += 1;
    }

    (written, skipped)
}
