//! Heuristic token count estimation adapted from tokenx.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::ignore_rules::{self, IgnoreRules};

const DEFAULT_CHARS_PER_TOKEN: f64 = 6.0;
const SHORT_TOKEN_THRESHOLD: usize = 3;
const PUNCTUATION: &str = ".,!?;(){}[]<>:/\\|@#$%^&*+=`~_-";

// ── Fast, size-based approximation ───────────────────────────────────────────
//
// The exact `estimate_token_count` above requires reading and segmenting every
// file, which is too slow to run interactively over a whole workspace. For the
// TUI's live "approximate selection size" we instead derive a token estimate
// from raw byte length — no file contents are read, only `stat` metadata — and
// bound the whole walk with a deadline so it can never hang the UI.

/// Average bytes per token for typical source code. Calibrated to land in the
/// same ballpark as the exact estimator without reading file contents.
const APPROX_BYTES_PER_TOKEN: f64 = 4.0;

/// Default time budget for an interactive token-map walk.
pub const DEFAULT_TOKEN_DEADLINE_MS: u64 = 750;

/// Approximate token count for a file of `bytes` length (no content read).
pub fn approx_tokens_from_bytes(bytes: u64) -> usize {
    (bytes as f64 / APPROX_BYTES_PER_TOKEN).ceil() as usize
}

/// Convenience: an `Instant` `ms` milliseconds from now, for use as a deadline.
pub fn deadline_after(ms: u64) -> Instant {
    Instant::now() + Duration::from_millis(ms)
}

/// Per-path approximate token counts for a workspace selection.
///
/// `by_path` maps a `/`-separated path (relative to the walked root) to its
/// approximate token count. Files map to their own size; every ancestor
/// directory — including the empty-string root — maps to the sum of all
/// included files beneath it. `tokens_for("")` is therefore the grand total.
pub struct TokenMap {
    by_path: HashMap<String, usize>,
    pub total: usize,
    /// `true` if the walk was cut short by its deadline (counts are partial).
    pub timed_out: bool,
}

impl TokenMap {
    pub fn empty() -> Self {
        TokenMap {
            by_path: HashMap::new(),
            total: 0,
            timed_out: false,
        }
    }

    /// Approximate tokens attributed to `rel` (a file or directory path).
    pub fn tokens_for(&self, rel: &str) -> usize {
        self.by_path.get(rel).copied().unwrap_or(0)
    }
}

/// Walk `root`, respecting `root_ig` (and any nested `.copyignore` layers, just
/// like the real workspace walk), summing approximate per-file token counts
/// into a [`TokenMap`]. Only file metadata is read, never contents.
///
/// If `deadline` is reached mid-walk the walk stops early and the returned map
/// is flagged `timed_out`, so the caller can render a partial estimate rather
/// than blocking.
pub fn compute_token_map(root: &Path, root_ig: &IgnoreRules, deadline: Option<Instant>) -> TokenMap {
    let mut map: HashMap<String, usize> = HashMap::new();
    let mut layers: Vec<IgnoreRules> = Vec::new();
    let mut counter: u32 = 0;
    let mut timed_out = false;
    walk_tokens(
        root,
        root,
        root_ig,
        &mut layers,
        &mut map,
        deadline,
        &mut counter,
        &mut timed_out,
    );
    let total = map.get("").copied().unwrap_or(0);
    TokenMap {
        by_path: map,
        total,
        timed_out,
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_tokens(
    base: &Path,
    current: &Path,
    root_ig: &IgnoreRules,
    layers: &mut Vec<IgnoreRules>,
    map: &mut HashMap<String, usize>,
    deadline: Option<Instant>,
    counter: &mut u32,
    timed_out: &mut bool,
) {
    if *timed_out {
        return;
    }

    // Discover a nested .copyignore in this subdirectory (mirrors `walker`).
    let prev_len = layers.len();
    if current != base
        && let Some(rules) = ignore_rules::load_subdir_ignore(current)
    {
        layers.push(rules);
    }

    let entries = match fs::read_dir(current) {
        Ok(rd) => rd.filter_map(|e| e.ok()),
        Err(_) => {
            layers.truncate(prev_len);
            return;
        }
    };

    for entry in entries {
        // Check the deadline periodically rather than on every entry.
        *counter += 1;
        if (*counter).is_multiple_of(256)
            && let Some(dl) = deadline
            && Instant::now() >= dl
        {
            *timed_out = true;
            break;
        }

        let ft = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        if ft.is_symlink() {
            continue;
        }

        let path = entry.path();

        if ft.is_dir() {
            if token_ignored(&path, true, root_ig, layers) {
                continue;
            }
            walk_tokens(base, &path, root_ig, layers, map, deadline, counter, timed_out);
            if *timed_out {
                break;
            }
        } else {
            if token_ignored(&path, false, root_ig, layers) {
                continue;
            }
            let bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
            let tok = approx_tokens_from_bytes(bytes);
            if tok == 0 {
                continue;
            }
            if let Ok(rel) = path.strip_prefix(base) {
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                // The file itself …
                *map.entry(rel_str.clone()).or_insert(0) += tok;
                // … each ancestor directory …
                let mut acc = rel_str.as_str();
                while let Some(idx) = acc.rfind('/') {
                    acc = &acc[..idx];
                    *map.entry(acc.to_string()).or_insert(0) += tok;
                }
                // … and the root total.
                *map.entry(String::new()).or_insert(0) += tok;
            }
        }
    }

    layers.truncate(prev_len);
}

fn token_ignored(path: &Path, is_dir: bool, root_ig: &IgnoreRules, layers: &[IgnoreRules]) -> bool {
    root_ig.ignores_path(path, is_dir) || layers.iter().any(|ig| ig.ignores_path(path, is_dir))
}

pub fn estimate_token_count(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }

    split_segments(text)
        .into_iter()
        .map(estimate_segment_tokens)
        .sum()
}

fn split_segments(text: &str) -> Vec<&str> {
    let mut segments = Vec::new();
    let mut start = 0usize;
    let mut chars = text.char_indices().peekable();

    while let Some((idx, ch)) = chars.next() {
        if ch.is_whitespace() || is_punctuation(ch) {
            if start < idx {
                segments.push(&text[start..idx]);
            }

            let kind_is_whitespace = ch.is_whitespace();
            let mut end = idx + ch.len_utf8();

            while let Some(&(next_idx, next_ch)) = chars.peek() {
                let same_kind = if kind_is_whitespace {
                    next_ch.is_whitespace()
                } else {
                    is_punctuation(next_ch)
                };

                if same_kind {
                    end = next_idx + next_ch.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }

            segments.push(&text[idx..end]);
            start = end;
        }
    }

    if start < text.len() {
        segments.push(&text[start..]);
    }

    segments
}

fn estimate_segment_tokens(segment: &str) -> usize {
    if segment.chars().all(char::is_whitespace) {
        return 0;
    }

    if segment.chars().any(is_cjk) {
        return segment.chars().count();
    }

    if is_numeric(segment) {
        return 1;
    }

    let char_count = segment.chars().count();
    if char_count <= SHORT_TOKEN_THRESHOLD {
        return 1;
    }

    if segment.chars().all(is_punctuation) {
        return char_count.div_ceil(2);
    }

    let chars_per_token =
        language_specific_chars_per_token(segment).unwrap_or(DEFAULT_CHARS_PER_TOKEN);
    ((char_count as f64) / chars_per_token).ceil() as usize
}

fn is_punctuation(ch: char) -> bool {
    PUNCTUATION.contains(ch)
}

fn is_numeric(segment: &str) -> bool {
    let Some(first) = segment.chars().next() else {
        return false;
    };

    if !first.is_ascii_digit() {
        return false;
    }

    segment
        .split(['.', ','])
        .all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()))
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF
            | 0x3400..=0x4DBF
            | 0x3000..=0x303F
            | 0xFF00..=0xFFEF
            | 0x30A0..=0x30FF
            | 0x2E80..=0x2EFF
            | 0x31C0..=0x31EF
            | 0x3200..=0x32FF
            | 0x3300..=0x33FF
            | 0xAC00..=0xD7AF
            | 0x1100..=0x11FF
            | 0x3130..=0x318F
            | 0xA960..=0xA97F
            | 0xD7B0..=0xD7FF
    )
}

fn language_specific_chars_per_token(segment: &str) -> Option<f64> {
    if segment
        .chars()
        .any(|ch| matches!(ch, 'ä' | 'ö' | 'ü' | 'ß' | 'ẞ' | 'Ä' | 'Ö' | 'Ü'))
    {
        return Some(3.0);
    }

    if segment.chars().any(|ch| {
        matches!(
            ch,
            'é' | 'è'
                | 'ê'
                | 'ë'
                | 'à'
                | 'â'
                | 'î'
                | 'ï'
                | 'ô'
                | 'û'
                | 'ù'
                | 'ü'
                | 'ÿ'
                | 'ç'
                | 'œ'
                | 'æ'
                | 'á'
                | 'í'
                | 'ó'
                | 'ú'
                | 'ñ'
                | 'É'
                | 'È'
                | 'Ê'
                | 'Ë'
                | 'À'
                | 'Â'
                | 'Î'
                | 'Ï'
                | 'Ô'
                | 'Û'
                | 'Ù'
                | 'Ü'
                | 'Ÿ'
                | 'Ç'
                | 'Œ'
                | 'Æ'
                | 'Á'
                | 'Í'
                | 'Ó'
                | 'Ú'
                | 'Ñ'
        )
    }) {
        return Some(3.0);
    }

    if segment.chars().any(|ch| {
        matches!(
            ch,
            'ą' | 'ć'
                | 'ę'
                | 'ł'
                | 'ń'
                | 'ó'
                | 'ś'
                | 'ź'
                | 'ż'
                | 'ě'
                | 'š'
                | 'č'
                | 'ř'
                | 'ž'
                | 'ý'
                | 'ů'
                | 'ú'
                | 'ď'
                | 'ť'
                | 'ň'
                | 'Ą'
                | 'Ć'
                | 'Ę'
                | 'Ł'
                | 'Ń'
                | 'Ó'
                | 'Ś'
                | 'Ź'
                | 'Ż'
                | 'Ě'
                | 'Š'
                | 'Č'
                | 'Ř'
                | 'Ž'
                | 'Ý'
                | 'Ů'
                | 'Ú'
                | 'Ď'
                | 'Ť'
                | 'Ň'
        )
    }) {
        return Some(3.5);
    }

    None
}

#[cfg(test)]
mod tests {
    use super::{
        approx_tokens_from_bytes, compute_token_map, estimate_token_count,
    };
    use crate::ignore_rules::IgnoreRules;
    use std::fs;

    #[test]
    fn counts_empty_text() {
        assert_eq!(estimate_token_count(""), 0);
    }

    #[test]
    fn approx_from_bytes_rounds_up() {
        assert_eq!(approx_tokens_from_bytes(0), 0);
        assert_eq!(approx_tokens_from_bytes(1), 1); // ceil(0.25)
        assert_eq!(approx_tokens_from_bytes(4), 1);
        assert_eq!(approx_tokens_from_bytes(5), 2); // ceil(1.25)
        assert_eq!(approx_tokens_from_bytes(400), 100);
    }

    #[test]
    fn token_map_aggregates_into_ancestors_and_respects_ignores() {
        // Build an isolated temp workspace.
        let base = std::env::temp_dir().join(format!("fastcopy-tok-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("sub")).unwrap();
        fs::create_dir_all(base.join("skip")).unwrap();
        fs::write(base.join("a.txt"), vec![b'x'; 400]).unwrap(); // 100 tok
        fs::write(base.join("sub/b.txt"), vec![b'x'; 400]).unwrap(); // 100 tok
        fs::write(base.join("skip/c.txt"), vec![b'x'; 400]).unwrap(); // ignored

        let ig = IgnoreRules::from_patterns(&["skip/"], &base);
        let map = compute_token_map(&base, &ig, None);

        assert_eq!(map.tokens_for("a.txt"), 100);
        assert_eq!(map.tokens_for("sub/b.txt"), 100);
        assert_eq!(map.tokens_for("sub"), 100, "dir sums its descendants");
        assert_eq!(map.total, 200, "ignored files excluded from total");
        assert_eq!(map.tokens_for("skip"), 0, "ignored dir contributes nothing");
        assert!(!map.timed_out);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn counts_basic_english_text() {
        assert_eq!(estimate_token_count("Hello, world!"), 4);
    }

    #[test]
    fn counts_numeric_segments_as_single_token() {
        assert_eq!(estimate_token_count("123456"), 1);
        assert_eq!(estimate_token_count("42"), 1);
    }

    #[test]
    fn counts_cjk_per_character() {
        assert_eq!(estimate_token_count("你好世界"), 4);
    }

    #[test]
    fn counts_punctuation_runs() {
        assert_eq!(estimate_token_count("..."), 1);
        assert_eq!(estimate_token_count("......"), 3);
    }

    #[test]
    fn applies_language_specific_rules() {
        assert_eq!(estimate_token_count("über"), 2);
        assert_eq!(estimate_token_count("français"), 3);
    }
}
