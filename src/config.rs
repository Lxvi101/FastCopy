//! Global user configuration stored in `~/.config/fastcopy/`.
//!
//! The global ignore file uses the same line-based syntax as `.copyignore` so
//! users don't have to learn a new format.

use std::fs;
use std::io;
use std::path::PathBuf;

const APP_DIR: &str = "fastcopy";
const GLOBAL_IGNORE_FILE: &str = "ignore";

const GLOBAL_IGNORE_HEADER: &str = "\
# Global ignore patterns applied to every fastcopy workspace.
# Same syntax as .copyignore — one pattern per line, # for comments.
";

/// Return `~/.config/fastcopy/` (or platform equivalent), creating it if needed.
pub fn config_dir() -> Option<PathBuf> {
    let base = dirs::config_dir()?;
    let dir = base.join(APP_DIR);
    if !dir.exists() {
        fs::create_dir_all(&dir).ok()?;
    }
    Some(dir)
}

/// Full path to the global ignore file.
pub fn global_ignore_path() -> Option<PathBuf> {
    Some(config_dir()?.join(GLOBAL_IGNORE_FILE))
}

/// Load the global ignore patterns (non-comment, non-empty lines).
pub fn load_global_ignores() -> Vec<String> {
    let Some(path) = global_ignore_path() else {
        return Vec::new();
    };
    match fs::read_to_string(&path) {
        Ok(content) => content
            .lines()
            .filter(|l| {
                let t = l.trim();
                !t.is_empty() && !t.starts_with('#')
            })
            .map(String::from)
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Persist the global ignore patterns to disk.
pub fn save_global_ignores(patterns: &[String]) -> io::Result<()> {
    let path = global_ignore_path().ok_or_else(|| {
        io::Error::new(io::ErrorKind::NotFound, "cannot resolve config directory")
    })?;
    let mut content = GLOBAL_IGNORE_HEADER.to_string();
    for p in patterns {
        content.push_str(p);
        content.push('\n');
    }
    fs::write(&path, &content)
}

// ── User settings (key=value) ────────────────────────────────────────────────

const SETTINGS_FILE: &str = "settings";
const SHOW_TOKENS_KEY: &str = "show_tokens";

fn settings_path() -> Option<PathBuf> {
    Some(config_dir()?.join(SETTINGS_FILE))
}

/// Whether the TUI should compute and display approximate token counts.
///
/// Defaults to `true` when no setting has been saved.
pub fn load_show_tokens() -> bool {
    let Some(path) = settings_path() else {
        return true;
    };
    let Ok(content) = fs::read_to_string(&path) else {
        return true;
    };
    for line in content.lines() {
        if let Some(val) = line.trim().strip_prefix(SHOW_TOKENS_KEY)
            && let Some(val) = val.trim_start().strip_prefix('=')
        {
            let val = val.trim();
            return !matches!(val, "false" | "0" | "off" | "no");
        }
    }
    true
}

/// Persist the "show token counts" preference.
pub fn save_show_tokens(value: bool) {
    let Some(path) = settings_path() else {
        return;
    };
    let _ = fs::write(&path, format!("{SHOW_TOKENS_KEY}={value}\n"));
}
