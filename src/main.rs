//! fastcopy — concatenate and format source files for LLM context.

mod binary;
mod clipboard;
mod config;
mod error;
mod formatter;
mod ignore_rules;
mod language;
mod token_count;
mod tree;
mod tui;
mod walker;

use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process;

use clap::{Parser, Subcommand};

use error::Error;

// ── CLI definition ───────────────────────────────────────────────────────────

#[derive(Parser)]
#[command(
    name = "fastcopy",
    version,
    about = "Concatenate and format source files for LLM context."
)]
struct Cli {
    /// Copy output to the system clipboard
    #[arg(short = 'c', long, global = true)]
    clipboard: bool,

    /// Write output to FILE instead of stdout
    #[arg(short = 'o', long, global = true, value_name = "FILE")]
    output: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Format specific files or directories
    Files {
        /// Files or directories to include
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    /// Format entire project (respects .copyignore)
    #[command(alias = "ws")]
    Workspace {
        /// Project root (default: current directory)
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
    /// Print file/folder tree
    Tree {
        /// Project root (default: current directory)
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
    /// Generate a default .copyignore file
    Init {
        /// Project root (default: current directory)
        #[arg(default_value = ".")]
        dir: PathBuf,

        /// Overwrite existing .copyignore with latest defaults (old file backed up as .copyignore.bak)
        #[arg(short, long)]
        force: bool,
    },
}

// ── Subcommand handlers ──────────────────────────────────────────────────────

fn cmd_files(cli: &Cli, paths: Vec<PathBuf>) -> Result<(), Error> {
    let root = env::current_dir()?;
    let mut all_files: Vec<PathBuf> = Vec::new();

    for p in &paths {
        let abs = if p.is_absolute() {
            p.clone()
        } else {
            root.join(p)
        };
        if !abs.exists() {
            msg_err(&format!("path not found: {}", p.display()));
            continue;
        }
        all_files.extend(walker::get_files_recursive(&abs));
    }

    if all_files.is_empty() {
        return Err(Error::NoFiles("no files to process".into()));
    }

    let mut buf: Vec<u8> = Vec::new();
    let (written, skipped) = formatter::format_files(&all_files, &root, &mut buf);
    finish(buf, cli, written, skipped, "File contents")
}

fn cmd_workspace(cli: &Cli, dir: PathBuf) -> Result<(), Error> {
    let root = fs::canonicalize(&dir).map_err(|_| Error::NotFound(dir.display().to_string()))?;

    if !root.is_dir() {
        return Err(Error::NotFound(format!(
            "not a directory: {}",
            root.display()
        )));
    }

    ignore_rules::ensure_copyignore(&root);
    let ig = ignore_rules::load_ignore(&root);
    let files = walker::walk_files(&root, &ig);

    if files.is_empty() {
        return Err(Error::NoFiles(
            "no files to copy (everything filtered by .copyignore)".into(),
        ));
    }

    let mut buf: Vec<u8> = Vec::new();

    // Optional file tree header
    if ignore_rules::check_include_tree_flag(&root) {
        buf.write_all(tree::generate_tree_string(&root, &ig).as_bytes())?;
    }

    let (written, skipped) = formatter::format_files(&files, &root, &mut buf);
    finish(buf, cli, written, skipped, "Workspace contents")
}

fn cmd_tree(cli: &Cli, dir: PathBuf) -> Result<(), Error> {
    let root = fs::canonicalize(&dir).map_err(|_| Error::NotFound(dir.display().to_string()))?;

    if !root.is_dir() {
        return Err(Error::NotFound(format!(
            "not a directory: {}",
            root.display()
        )));
    }

    let ig = ignore_rules::load_ignore(&root);
    let mut buf: Vec<u8> = Vec::new();
    buf.write_all(tree::generate_tree_string(&root, &ig).as_bytes())?;
    finish(buf, cli, 0, 0, "File tree")
}

fn cmd_init(dir: PathBuf, force: bool) -> Result<(), Error> {
    let root = fs::canonicalize(&dir).map_err(|_| Error::NotFound(dir.display().to_string()))?;

    if !root.is_dir() {
        return Err(Error::NotFound(format!(
            "not a directory: {}",
            root.display()
        )));
    }

    let copyignore = root.join(".copyignore");

    if force {
        let path = ignore_rules::reset_copyignore(&root);
        if copyignore.is_file() {
            msg(&format!(
                "reset {} (old file backed up as .copyignore.bak)",
                path.display()
            ));
        } else {
            msg(&format!("created {}", path.display()));
        }
    } else if copyignore.is_file() {
        msg(&format!(
            "{} already exists (use --force to reset to latest defaults)",
            copyignore.display()
        ));
    } else {
        let path = ignore_rules::ensure_copyignore(&root);
        msg(&format!("created {}", path.display()));
    }
    Ok(())
}

// ── Output helpers ───────────────────────────────────────────────────────────

fn finish(
    buf: Vec<u8>,
    cli: &Cli,
    _written: usize,
    skipped: usize,
    label: &str,
) -> Result<(), Error> {
    let rendered = String::from_utf8_lossy(&buf);
    let estimated_tokens = token_count::estimate_token_count(&rendered);

    if let Some(ref path) = cli.output {
        fs::write(path, &buf)?;
        msg(&format!("{label} written to {}", path.display()));
    } else if cli.clipboard {
        if clipboard::copy_to_clipboard(&rendered) {
            msg(&format!("{label} copied to clipboard!"));
        } else {
            msg_err(
                "clipboard copy failed — install xclip, xsel, or wl-copy \
                 (Linux) or ensure pbcopy is available (macOS)",
            );
            // Fall back to stdout so output isn't lost
            io::stdout().write_all(&buf)?;
        }
    } else {
        io::stdout().write_all(&buf)?;
    }

    if skipped > 0 {
        let s = if skipped == 1 { "" } else { "s" };
        msg(&format!("({skipped} binary file{s} skipped)"));
    }

    let readable_tokens = format_count(estimated_tokens);
    let s = if estimated_tokens == 1 { "" } else { "s" };
    msg(&format!("estimated {readable_tokens} token{s}"));

    Ok(())
}

fn format_count(value: usize) -> String {
    let digits = value.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);

    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }

    out
}

fn msg(text: &str) {
    eprintln!("fastcopy: {text}");
}

fn msg_err(text: &str) {
    eprintln!("fastcopy: error: {text}");
}

// ── Entry point ──────────────────────────────────────────────────────────────

fn main() {
    let cli = Cli::parse();

    let result = match &cli.command {
        Some(Command::Files { paths }) => cmd_files(&cli, paths.clone()),
        Some(Command::Workspace { dir }) => cmd_workspace(&cli, dir.clone()),
        Some(Command::Tree { dir }) => cmd_tree(&cli, dir.clone()),
        Some(Command::Init { dir, force }) => cmd_init(dir.clone(), *force),
        None => {
            // No subcommand — launch interactive TUI
            tui::run_tui()
        }
    };

    if let Err(e) = result {
        msg_err(&e.to_string());
        process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::format_count;

    #[test]
    fn formats_counts_with_separators() {
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(12), "12");
        assert_eq!(format_count(1_234), "1,234");
        assert_eq!(format_count(12_345_678), "12,345,678");
    }
}
