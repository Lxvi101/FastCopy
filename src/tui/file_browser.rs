//! File browser: a lazily-loaded tree of workspace files with include/exclude
//! toggling and approximate per-folder token counts.
//!
//! Directories are read from disk only when they are first expanded, so opening
//! the browser is instant even in huge repositories. Toggling a selection never
//! re-reads the directory tree — it rewrites `.copyignore` and then recomputes
//! the in-memory ignore flags in place, preserving the user's expand state.

use std::fs;
use std::path::{Path, PathBuf};

use crate::ignore_rules::{self, IgnoreRules};
use crate::token_count::{self, TokenMap};

// ── Tree node (source of truth) ─────────────────────────────────────────────

pub struct BrowserNode {
    pub name: String,
    pub rel_path: String,
    pub is_dir: bool,
    pub ignored: bool,
    /// This entry's exact pattern lives in the `# [copycat-browser]` section.
    pub manually_excluded: bool,
    pub expanded: bool,
    /// Have this directory's children been read from disk yet? Always `true`
    /// for files (they have none).
    pub loaded: bool,
    pub children: Vec<BrowserNode>,
}

// ── Flat row (derived for rendering) ────────────────────────────────────────

pub struct FlatEntry {
    pub name: String,
    pub rel_path: String,
    pub is_dir: bool,
    pub depth: usize,
    pub ignored: bool,
    pub manually_excluded: bool,
    pub expanded: bool,
    pub has_children: bool,
    /// Approximate token count: own size for files, subtree sum for dirs.
    pub tokens: usize,
}

// ── Browser state ───────────────────────────────────────────────────────────

pub struct FileBrowserState {
    pub root_path: PathBuf,
    pub root: BrowserNode,
    pub visible: Vec<FlatEntry>,
    pub cursor: usize,
    pub scroll: usize,
    pub user_patterns: Vec<String>,
    /// Cached ignore matcher, rebuilt only when `.copyignore` changes.
    ig: IgnoreRules,
    pub tokens: TokenMap,
    pub show_tokens: bool,
    pub status: String,
}

impl FileBrowserState {
    /// Build a new browser for `root`. Only the root directory's immediate
    /// children are read up front; everything else loads on demand.
    pub fn new(root: &Path, show_tokens: bool) -> Self {
        let root_path = root.to_path_buf();
        let ig = ignore_rules::load_ignore(root);
        let user_patterns = ignore_rules::read_browser_patterns(root);

        let name = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.to_string_lossy().into_owned());

        let mut root_node = BrowserNode {
            name,
            rel_path: String::new(),
            is_dir: true,
            ignored: false,
            manually_excluded: false,
            expanded: true,
            loaded: false,
            children: Vec::new(),
        };
        load_children(&mut root_node, &root_path, &ig, &user_patterns);

        let tokens = if show_tokens {
            let deadline = token_count::deadline_after(token_count::DEFAULT_TOKEN_DEADLINE_MS);
            token_count::compute_token_map(&root_path, &ig, Some(deadline))
        } else {
            TokenMap::empty()
        };

        let mut state = FileBrowserState {
            root_path,
            root: root_node,
            visible: Vec::new(),
            cursor: 0,
            scroll: 0,
            user_patterns,
            ig,
            tokens,
            show_tokens,
            status: String::new(),
        };
        state.rebuild_visible();
        state
    }

    /// Re-derive the flat visible list from the tree.
    pub fn rebuild_visible(&mut self) {
        self.visible.clear();
        flatten(&self.root, 0, &self.tokens, &mut self.visible);
        if self.cursor >= self.visible.len() {
            self.cursor = self.visible.len().saturating_sub(1);
        }
    }

    /// Toggle the currently selected entry's include/exclude state.
    pub fn toggle_selected(&mut self) {
        let Some(entry) = self.visible.get(self.cursor) else {
            return;
        };
        let rel = entry.rel_path.clone();
        let is_dir = entry.is_dir;
        let ignored = entry.ignored;
        let manually = entry.manually_excluded;

        if ignored && !manually {
            // Ignored by rules we don't own — can't toggle here.
            self.status = "Excluded by .copyignore (edit the file directly to change)".into();
            return;
        }

        let pattern = if is_dir { format!("{rel}/") } else { rel.clone() };
        if manually {
            // Re-include: remove the pattern we added.
            ignore_rules::remove_browser_pattern(&self.root_path, &pattern);
            self.status = format!("Included {rel}");
        } else {
            // Exclude: add the pattern.
            ignore_rules::add_browser_pattern(&self.root_path, &pattern);
            self.status = format!("Excluded {rel}");
        }

        // Recompute ignore state in place — no disk re-traversal, expand state
        // preserved — then refresh token counts and the visible list.
        self.refresh_flags();
        self.recompute_tokens();
        self.rebuild_visible();
    }

    /// Expand or collapse the selected directory (loading children on first
    /// expand).
    pub fn toggle_expand(&mut self) {
        let Some(entry) = self.visible.get(self.cursor) else {
            return;
        };
        if !entry.is_dir {
            return;
        }
        let rel = entry.rel_path.clone();
        if let Some(node) = find_node_mut(&mut self.root, &rel) {
            if !node.expanded && !node.loaded {
                load_children(node, &self.root_path, &self.ig, &self.user_patterns);
            }
            node.expanded = !node.expanded;
        }
        self.rebuild_visible();
    }

    /// Collapse the selected directory, or jump to its parent.
    pub fn collapse_or_parent(&mut self) {
        let Some(entry) = self.visible.get(self.cursor) else {
            return;
        };

        if entry.is_dir && entry.expanded {
            let rel = entry.rel_path.clone();
            if let Some(node) = find_node_mut(&mut self.root, &rel) {
                node.expanded = false;
            }
            self.rebuild_visible();
            return;
        }

        // Jump to parent directory.
        let Some(parent_rel) = entry.rel_path.rsplit_once('/').map(|(p, _)| p.to_string()) else {
            return; // already at top level
        };
        if let Some(idx) = self
            .visible
            .iter()
            .position(|e| e.rel_path == parent_rel && e.is_dir)
        {
            self.cursor = idx;
        }
    }

    pub fn move_up(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn move_down(&mut self) {
        if self.cursor + 1 < self.visible.len() {
            self.cursor += 1;
        }
    }

    /// Reload `.copyignore`, then recompute `ignored` / `manually_excluded` for
    /// every already-loaded node without touching expand or load state.
    fn refresh_flags(&mut self) {
        self.ig = ignore_rules::load_ignore(&self.root_path);
        self.user_patterns = ignore_rules::read_browser_patterns(&self.root_path);
        apply_flags(&mut self.root, &self.root_path, &self.ig, &self.user_patterns);
    }

    /// Recompute the approximate token map for the current selection.
    fn recompute_tokens(&mut self) {
        if !self.show_tokens {
            return;
        }
        let deadline = token_count::deadline_after(token_count::DEFAULT_TOKEN_DEADLINE_MS);
        self.tokens = token_count::compute_token_map(&self.root_path, &self.ig, Some(deadline));
    }
}

// ── Lazy child loading ──────────────────────────────────────────────────────

fn load_children(
    node: &mut BrowserNode,
    root_path: &Path,
    ig: &IgnoreRules,
    user_patterns: &[String],
) {
    if node.loaded {
        return;
    }
    node.loaded = true;

    let abs_dir = abs_for(root_path, &node.rel_path);
    let mut entries: Vec<fs::DirEntry> = match fs::read_dir(&abs_dir) {
        Ok(rd) => rd.filter_map(|e| e.ok()).collect(),
        Err(_) => return,
    };

    // Directories first, then alphabetical.
    entries.sort_by(|a, b| {
        let a_dir = a.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
        let b_dir = b.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
        b_dir
            .cmp(&a_dir)
            .then_with(|| a.file_name().cmp(&b.file_name()))
    });

    for entry in entries {
        let ft = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        if ft.is_symlink() {
            continue;
        }

        let entry_name = entry.file_name().to_string_lossy().into_owned();

        // Always skip .git — it's enormous and never useful.
        if entry_name == ".git" {
            continue;
        }

        let rel = if node.rel_path.is_empty() {
            entry_name.clone()
        } else {
            format!("{}/{}", node.rel_path, entry_name)
        };

        let path = entry.path();
        let is_dir = ft.is_dir();
        let ignored = ig.ignores_path(&path, is_dir);
        let manually = if is_dir {
            user_patterns.contains(&format!("{rel}/"))
        } else {
            user_patterns.contains(&rel)
        };

        node.children.push(BrowserNode {
            name: entry_name,
            rel_path: rel,
            is_dir,
            ignored,
            manually_excluded: manually,
            expanded: false,
            loaded: !is_dir,
            children: Vec::new(),
        });
    }
}

// ── Flatten ─────────────────────────────────────────────────────────────────

fn flatten(node: &BrowserNode, depth: usize, tokens: &TokenMap, out: &mut Vec<FlatEntry>) {
    for child in &node.children {
        let has_children = if child.is_dir {
            // An unloaded directory is assumed to have children so it still
            // shows an expand arrow; a loaded one knows for sure.
            !child.loaded || !child.children.is_empty()
        } else {
            false
        };

        out.push(FlatEntry {
            name: child.name.clone(),
            rel_path: child.rel_path.clone(),
            is_dir: child.is_dir,
            depth,
            ignored: child.ignored,
            manually_excluded: child.manually_excluded,
            expanded: child.expanded,
            has_children,
            tokens: tokens.tokens_for(&child.rel_path),
        });
        if child.is_dir && child.expanded {
            flatten(child, depth + 1, tokens, out);
        }
    }
}

// ── Helpers ─────────────────────────────────────────────────────────────────

/// Absolute path for a `/`-separated rel path under `root_path`.
fn abs_for(root_path: &Path, rel: &str) -> PathBuf {
    if rel.is_empty() {
        root_path.to_path_buf()
    } else {
        let mut p = root_path.to_path_buf();
        for part in rel.split('/') {
            p.push(part);
        }
        p
    }
}

fn find_node_mut<'a>(node: &'a mut BrowserNode, target_rel: &str) -> Option<&'a mut BrowserNode> {
    if node.rel_path == target_rel {
        return Some(node);
    }
    for child in &mut node.children {
        if let Some(found) = find_node_mut(child, target_rel) {
            return Some(found);
        }
    }
    None
}

/// Recompute ignore flags for every loaded descendant in place.
fn apply_flags(
    node: &mut BrowserNode,
    root_path: &Path,
    ig: &IgnoreRules,
    user_patterns: &[String],
) {
    for child in &mut node.children {
        let abs = abs_for(root_path, &child.rel_path);
        child.ignored = ig.ignores_path(&abs, child.is_dir);
        child.manually_excluded = if child.is_dir {
            user_patterns.contains(&format!("{}/", child.rel_path))
        } else {
            user_patterns.contains(&child.rel_path)
        };
        if child.is_dir && child.loaded {
            apply_flags(child, root_path, ig, user_patterns);
        }
    }
}
