//! Recursive directory walking with optional ignore filtering.

use std::fs;
use std::path::{Path, PathBuf};

use crate::ignore_rules::{self, IgnoreRules};

/// Return all non-ignored file paths under `root`, sorted.
///
/// Subdirectory `.copyignore` files are discovered during the walk and applied
/// relative to the directory that contains them — just like `.gitignore` in git.
pub fn walk_files(root: &Path, ig: &IgnoreRules) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut layers = Vec::new();
    walk_inner(root, root, ig, &mut layers, &mut files);
    files
}

fn walk_inner(
    base: &Path,
    current: &Path,
    root_ig: &IgnoreRules,
    layers: &mut Vec<IgnoreRules>,
    out: &mut Vec<PathBuf>,
) {
    // Discover a .copyignore in this subdirectory (skip the root — its rules
    // are already supplied via `root_ig`).
    let prev_len = layers.len();
    if current != base
        && let Some(rules) = ignore_rules::load_subdir_ignore(current)
    {
        layers.push(rules);
    }

    let mut entries: Vec<fs::DirEntry> = match fs::read_dir(current) {
        Ok(rd) => rd.filter_map(|e| e.ok()).collect(),
        Err(_) => {
            layers.truncate(prev_len);
            return;
        }
    };
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let ft = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        if ft.is_symlink() {
            continue;
        }

        let path = entry.path();

        if ft.is_dir() {
            if is_ignored(&path, true, root_ig, layers) {
                continue;
            }
            walk_inner(base, &path, root_ig, layers, out);
        } else {
            if is_ignored(&path, false, root_ig, layers) {
                continue;
            }
            out.push(path);
        }
    }

    // Pop any layer we pushed on entry so sibling directories aren't affected.
    layers.truncate(prev_len);
}

/// A path is ignored if the root rules OR any active subdirectory layer says so.
fn is_ignored(path: &Path, is_dir: bool, root_ig: &IgnoreRules, layers: &[IgnoreRules]) -> bool {
    root_ig.ignores_path(path, is_dir)
        || layers.iter().any(|ig| ig.ignores_path(path, is_dir))
}

/// Return all files under `path` with no filtering (for the `files` subcommand).
pub fn get_files_recursive(path: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    collect_all(path, &mut files);
    files
}

fn collect_all(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_file() {
        out.push(path.to_path_buf());
        return;
    }

    let mut entries: Vec<fs::DirEntry> = match fs::read_dir(path) {
        Ok(rd) => rd.filter_map(|e| e.ok()).collect(),
        Err(_) => return,
    };
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let ft = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            collect_all(&entry.path(), out);
        } else {
            out.push(entry.path());
        }
    }
}
