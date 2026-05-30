//! Build and render an ASCII file tree, respecting ignore rules.

use std::fs;
use std::path::Path;

use crate::ignore_rules::{self, IgnoreRules};

struct TreeNode {
    name: String,
    rel_path: String,
    is_dir: bool,
    children: Vec<TreeNode>,
}

/// Return the full tree section ready for output.
pub fn generate_tree_string(root: &Path, ig: &IgnoreRules) -> String {
    let tree = build_tree(root, ig);
    let rendered = format_tree(&tree);
    format!("# File/Folder Structure\n\n```\n{rendered}```\n\n")
}

fn build_tree(root: &Path, ig: &IgnoreRules) -> TreeNode {
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.to_string_lossy().into_owned());

    let mut layers = Vec::new();
    let children = build_children(root, root, "", ig, &mut layers);

    TreeNode {
        name,
        rel_path: String::new(),
        is_dir: true,
        children,
    }
}

fn build_children(
    base: &Path,
    abs_dir: &Path,
    rel_dir: &str,
    root_ig: &IgnoreRules,
    layers: &mut Vec<IgnoreRules>,
) -> Vec<TreeNode> {
    // Discover a .copyignore in this subdirectory (skip the root).
    let prev_len = layers.len();
    if abs_dir != base
        && let Some(rules) = ignore_rules::load_subdir_ignore(abs_dir)
    {
        layers.push(rules);
    }

    let mut entries: Vec<fs::DirEntry> = match fs::read_dir(abs_dir) {
        Ok(rd) => rd.filter_map(|e| e.ok()).collect(),
        Err(_) => {
            layers.truncate(prev_len);
            return Vec::new();
        }
    };

    // Sort: directories first, then alphabetically by name
    entries.sort_by(|a, b| {
        let a_dir = a.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
        let b_dir = b.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
        b_dir
            .cmp(&a_dir)
            .then_with(|| a.file_name().cmp(&b.file_name()))
    });

    let mut nodes = Vec::new();

    for entry in entries {
        let ft = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };

        // Skip symlinks
        if ft.is_symlink() {
            continue;
        }

        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = if rel_dir.is_empty() {
            name.clone()
        } else {
            format!("{rel_dir}/{name}")
        };

        let path = entry.path();

        if ft.is_dir() {
            if is_ignored(&path, true, root_ig, layers) {
                continue;
            }
            let children = build_children(base, &path, &rel, root_ig, layers);
            nodes.push(TreeNode {
                name,
                rel_path: rel,
                is_dir: true,
                children,
            });
        } else {
            if is_ignored(&path, false, root_ig, layers) {
                continue;
            }
            nodes.push(TreeNode {
                name,
                rel_path: rel,
                is_dir: false,
                children: Vec::new(),
            });
        }
    }

    // Pop any layer we pushed so sibling directories aren't affected.
    layers.truncate(prev_len);
    nodes
}

/// A path is ignored if the root rules OR any active subdirectory layer says so.
fn is_ignored(path: &Path, is_dir: bool, root_ig: &IgnoreRules, layers: &[IgnoreRules]) -> bool {
    root_ig.ignores_path(path, is_dir)
        || layers.iter().any(|ig| ig.ignores_path(path, is_dir))
}

fn format_tree(node: &TreeNode) -> String {
    let mut out = String::new();
    render(node, "", true, &mut out);
    out
}

fn render(node: &TreeNode, prefix: &str, is_last: bool, out: &mut String) {
    if node.rel_path.is_empty() {
        // Root node
        out.push_str(&node.name);
        out.push_str("/\n");
    } else {
        let connector = if is_last { "└── " } else { "├── " };
        out.push_str(prefix);
        out.push_str(connector);
        out.push_str(&node.name);
        if node.is_dir {
            out.push('/');
        }
        out.push('\n');
    }

    if !node.children.is_empty() {
        let child_prefix = if node.rel_path.is_empty() {
            String::new()
        } else if is_last {
            format!("{prefix}    ")
        } else {
            format!("{prefix}│   ")
        };

        let last_idx = node.children.len() - 1;
        for (i, child) in node.children.iter().enumerate() {
            render(child, &child_prefix, i == last_idx, out);
        }
    }
}
