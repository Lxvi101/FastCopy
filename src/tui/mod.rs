//! Interactive TUI for fastcopy — opens when no subcommand is given.

mod event;
pub mod file_browser;
mod ui;

use std::env;
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;

use crossterm::{
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::prelude::*;

use crate::clipboard;
use crate::config;
use crate::error::Error;
use crate::formatter;
use crate::ignore_rules;
use crate::token_count;
use crate::tree;
use crate::walker;

// ── Screens & input modes ───────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    FileBrowser,
    IgnorePatterns,
    FilePrompt,
    FileTree,
    Result,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Normal,
    Editing,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IgnoreFocus {
    Global,
    Local,
}

// ── Action returned by input handlers ───────────────────────────────────────

enum Action {
    Continue,
    Quit,
}

// ── Run result ──────────────────────────────────────────────────────────────

pub struct RunResult {
    pub success: bool,
    pub message: String,
    pub files_written: usize,
    pub files_skipped: usize,
    pub estimated_tokens: usize,
}

// ── Application state ───────────────────────────────────────────────────────

pub struct App {
    pub screen: Screen,
    pub input_mode: InputMode,

    // Home
    pub home_index: usize,
    pub home_items: Vec<&'static str>,

    // Ignore patterns
    pub ignore_focus: IgnoreFocus,
    pub global_patterns: Vec<String>,
    pub local_lines: Vec<String>,
    pub global_index: usize,
    pub local_index: usize,
    pub new_pattern: String,

    // Result
    pub result: Option<RunResult>,

    // File prompt
    pub file_path_input: String,

    // File tree viewer
    pub tree_lines: Vec<String>,
    pub tree_scroll: usize,

    // File browser
    pub file_browser: Option<file_browser::FileBrowserState>,

    // Approximate token estimate of the current selection (shown on Home)
    pub show_token_count: bool,
    pub home_tokens: Option<token_count::TokenMap>,

    // Context
    pub working_dir: PathBuf,
    pub status: String,
}

impl App {
    fn new() -> Self {
        let working_dir = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let global_patterns = config::load_global_ignores();
        let local_lines = ignore_rules::read_copyignore_lines(&working_dir);
        let show_token_count = config::load_show_tokens();

        let mut app = App {
            screen: Screen::Home,
            input_mode: InputMode::Normal,

            home_index: 0,
            home_items: vec![
                "Copy workspace to clipboard",
                "Save workspace to file",
                "Browse & select files",
                "View file tree",
                "Edit ignore patterns",
                "Init / reset .copyignore in this project",
                "Quit",
            ],

            ignore_focus: IgnoreFocus::Global,
            global_patterns,
            local_lines,
            global_index: 0,
            local_index: 0,
            new_pattern: String::new(),

            result: None,

            file_browser: None,

            show_token_count,
            home_tokens: None,

            file_path_input: String::from("fastcopy-output.md"),
            tree_lines: Vec::new(),
            tree_scroll: 0,

            working_dir,
            status: String::new(),
        };

        // Compute the initial selection estimate (bounded by a deadline so a
        // huge workspace can never stall startup).
        app.refresh_home_tokens();
        app
    }

    /// Recompute the approximate token estimate shown on the Home screen for
    /// the current workspace selection. No-op (and cleared) when disabled.
    fn refresh_home_tokens(&mut self) {
        if !self.show_token_count {
            self.home_tokens = None;
            return;
        }
        let Ok(root) = std::fs::canonicalize(&self.working_dir) else {
            self.home_tokens = None;
            return;
        };
        let ig = if self.global_patterns.is_empty() {
            ignore_rules::load_ignore(&root)
        } else {
            ignore_rules::load_ignore_with_global(&root, &self.global_patterns)
        };
        let deadline = token_count::deadline_after(token_count::DEFAULT_TOKEN_DEADLINE_MS);
        self.home_tokens = Some(token_count::compute_token_map(&root, &ig, Some(deadline)));
    }

    // ── Home screen actions ─────────────────────────────────────────────

    fn handle_home_action(&mut self) -> Action {
        match self.home_index {
            0 => self.run_workspace_clipboard(),
            1 => {
                self.screen = Screen::FilePrompt;
                self.input_mode = InputMode::Editing;
                Action::Continue
            }
            2 => {
                // Open the file browser.
                let root = match std::fs::canonicalize(&self.working_dir) {
                    Ok(r) => r,
                    Err(e) => {
                        self.show_error(e.to_string());
                        return Action::Continue;
                    }
                };
                ignore_rules::ensure_copyignore(&root);
                self.file_browser =
                    Some(file_browser::FileBrowserState::new(&root, self.show_token_count));
                self.screen = Screen::FileBrowser;
                Action::Continue
            }
            3 => self.show_tree(),
            4 => {
                // Make sure there's a .copyignore before entering the screen.
                ignore_rules::ensure_copyignore(&self.working_dir);
                self.local_lines = ignore_rules::read_copyignore_lines(&self.working_dir);
                self.screen = Screen::IgnorePatterns;
                Action::Continue
            }
            5 => {
                let already_exists = self.working_dir.join(".copyignore").is_file();
                if already_exists {
                    ignore_rules::reset_copyignore(&self.working_dir);
                    self.status =
                        "Reset .copyignore to latest defaults (old saved as .copyignore.bak)"
                            .into();
                } else {
                    ignore_rules::ensure_copyignore(&self.working_dir);
                    self.status = "Created .copyignore".into();
                }
                self.local_lines = ignore_rules::read_copyignore_lines(&self.working_dir);
                Action::Continue
            }
            6 => Action::Quit,
            _ => Action::Continue,
        }
    }

    // ── Workspace copy ──────────────────────────────────────────────────

    fn run_workspace_clipboard(&mut self) -> Action {
        match self.gather_workspace() {
            Ok((buf, written, skipped)) => {
                let rendered = String::from_utf8_lossy(&buf);
                let tokens = token_count::estimate_token_count(&rendered);

                let (success, message) = if clipboard::copy_to_clipboard(&rendered) {
                    (true, "Workspace copied to clipboard!".into())
                } else {
                    (false, "Clipboard copy failed.".into())
                };

                self.result = Some(RunResult {
                    success,
                    message,
                    files_written: written,
                    files_skipped: skipped,
                    estimated_tokens: tokens,
                });
                self.screen = Screen::Result;
            }
            Err(e) => {
                self.show_error(e.to_string());
            }
        }
        Action::Continue
    }

    fn run_workspace_to_file(&mut self) -> Action {
        let path = self.file_path_input.trim().to_string();
        if path.is_empty() {
            self.show_error("No file path specified.".into());
            return Action::Continue;
        }

        match self.gather_workspace() {
            Ok((buf, written, skipped)) => {
                let rendered = String::from_utf8_lossy(&buf);
                let tokens = token_count::estimate_token_count(&rendered);

                match std::fs::write(&path, &buf) {
                    Ok(()) => {
                        self.result = Some(RunResult {
                            success: true,
                            message: format!("Workspace saved to {path}"),
                            files_written: written,
                            files_skipped: skipped,
                            estimated_tokens: tokens,
                        });
                    }
                    Err(e) => {
                        self.result = Some(RunResult {
                            success: false,
                            message: format!("Failed to write {path}: {e}"),
                            files_written: written,
                            files_skipped: skipped,
                            estimated_tokens: tokens,
                        });
                    }
                }
                self.screen = Screen::Result;
            }
            Err(e) => {
                self.show_error(e.to_string());
            }
        }
        Action::Continue
    }

    fn show_tree(&mut self) -> Action {
        let root = match std::fs::canonicalize(&self.working_dir) {
            Ok(r) => r,
            Err(e) => {
                self.show_error(e.to_string());
                return Action::Continue;
            }
        };
        let ig = ignore_rules::load_ignore(&root);
        let tree_str = tree::generate_tree_string(&root, &ig);
        self.tree_lines = tree_str.lines().map(String::from).collect();
        self.tree_scroll = 0;
        self.screen = Screen::FileTree;
        Action::Continue
    }

    fn show_error(&mut self, message: String) {
        self.result = Some(RunResult {
            success: false,
            message,
            files_written: 0,
            files_skipped: 0,
            estimated_tokens: 0,
        });
        self.screen = Screen::Result;
    }

    fn gather_workspace(&self) -> Result<(Vec<u8>, usize, usize), Error> {
        let root = std::fs::canonicalize(&self.working_dir)
            .map_err(|_| Error::NotFound(self.working_dir.display().to_string()))?;

        if !root.is_dir() {
            return Err(Error::NotFound(format!(
                "not a directory: {}",
                root.display()
            )));
        }

        ignore_rules::ensure_copyignore(&root);
        let ig = if self.global_patterns.is_empty() {
            ignore_rules::load_ignore(&root)
        } else {
            ignore_rules::load_ignore_with_global(&root, &self.global_patterns)
        };
        let files = walker::walk_files(&root, &ig);

        if files.is_empty() {
            return Err(Error::NoFiles(
                "no files to copy (everything filtered by .copyignore)".into(),
            ));
        }

        let mut buf: Vec<u8> = Vec::new();
        if ignore_rules::check_include_tree_flag(&root) {
            buf.write_all(tree::generate_tree_string(&root, &ig).as_bytes())?;
        }
        let (written, skipped) = formatter::format_files(&files, &root, &mut buf);
        Ok((buf, written, skipped))
    }

    // ── Ignore pattern management ───────────────────────────────────────

    fn add_global_pattern(&mut self) {
        let pat = self.new_pattern.trim().to_string();
        if pat.is_empty() {
            return;
        }
        self.global_patterns.push(pat);
        self.new_pattern.clear();
        self.global_index = self.global_patterns.len().saturating_sub(1);
        let _ = config::save_global_ignores(&self.global_patterns);
        self.status = "Pattern added".into();
    }

    fn delete_global_pattern(&mut self) {
        if self.global_patterns.is_empty() {
            return;
        }
        if self.global_index < self.global_patterns.len() {
            self.global_patterns.remove(self.global_index);
            if self.global_index > 0 && self.global_index >= self.global_patterns.len() {
                self.global_index = self.global_patterns.len().saturating_sub(1);
            }
            let _ = config::save_global_ignores(&self.global_patterns);
            self.status = "Pattern removed".into();
        }
    }

    fn reset_local_copyignore(&mut self) {
        ignore_rules::reset_copyignore(&self.working_dir);
        self.local_lines = ignore_rules::read_copyignore_lines(&self.working_dir);
        self.status = "Local .copyignore reset (old saved as .copyignore.bak)".into();
    }

    fn reset_global_ignores(&mut self) {
        self.global_patterns.clear();
        self.global_index = 0;
        let _ = config::save_global_ignores(&self.global_patterns);
        self.status = "Global ignore patterns cleared".into();
    }
}

// ── Entry point ─────────────────────────────────────────────────────────────

pub fn run_tui() -> Result<(), Error> {
    // If not a real terminal, fall back to help text.
    if !io::stdout().is_terminal() {
        let _ = clap::Command::new("fastcopy")
            .about("Concatenate and format source files for LLM context. Run without arguments for interactive mode.")
            .print_help();
        return Ok(());
    }

    // Set up terminal.
    terminal::enable_raw_mode().map_err(|e| Error::Tui(e.to_string()))?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen).map_err(|e| Error::Tui(e.to_string()))?;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).map_err(|e| Error::Tui(e.to_string()))?;

    // Install panic hook so the terminal is always restored.
    let original_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = terminal::disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
        original_hook(info);
    }));

    let mut app = App::new();

    let exit_result = run_loop(&mut terminal, &mut app);

    // Restore terminal.
    terminal::disable_raw_mode().map_err(|e| Error::Tui(e.to_string()))?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)
        .map_err(|e| Error::Tui(e.to_string()))?;
    terminal.show_cursor().map_err(|e| Error::Tui(e.to_string()))?;

    exit_result
}

fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> Result<(), Error> {
    use crossterm::event::{KeyCode, KeyModifiers};

    loop {
        terminal
            .draw(|f| ui::draw(f, app))
            .map_err(|e| Error::Tui(e.to_string()))?;

        let Some(key) = event::poll_key(50) else {
            continue;
        };

        // Global quit: Ctrl-C always exits.
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Ok(());
        }

        let action = match app.screen {
            Screen::Home => handle_home(app, key),
            Screen::FileBrowser => handle_file_browser(app, key),
            Screen::IgnorePatterns => handle_ignore(app, key),
            Screen::FilePrompt => handle_file_prompt(app, key),
            Screen::FileTree => handle_file_tree(app, key),
            Screen::Result => handle_result(app, key),
        };

        if matches!(action, Action::Quit) {
            return Ok(());
        }
    }
}

// ── Input handlers ──────────────────────────────────────────────────────────

fn handle_home(app: &mut App, key: crossterm::event::KeyEvent) -> Action {
    use crossterm::event::KeyCode;
    match key.code {
        KeyCode::Char('q') | KeyCode::Esc => Action::Quit,
        KeyCode::Up | KeyCode::Char('k') => {
            app.home_index = app.home_index.saturating_sub(1);
            Action::Continue
        }
        KeyCode::Down | KeyCode::Char('j') => {
            if app.home_index + 1 < app.home_items.len() {
                app.home_index += 1;
            }
            Action::Continue
        }
        KeyCode::Char('t') => {
            // Toggle the token estimate on/off and persist the choice.
            app.show_token_count = !app.show_token_count;
            config::save_show_tokens(app.show_token_count);
            app.refresh_home_tokens();
            Action::Continue
        }
        KeyCode::Enter => app.handle_home_action(),
        _ => Action::Continue,
    }
}

fn handle_ignore(app: &mut App, key: crossterm::event::KeyEvent) -> Action {
    use crossterm::event::KeyCode;

    if app.input_mode == InputMode::Editing {
        match key.code {
            KeyCode::Enter => {
                app.add_global_pattern();
                app.input_mode = InputMode::Normal;
            }
            KeyCode::Esc => {
                app.new_pattern.clear();
                app.input_mode = InputMode::Normal;
            }
            KeyCode::Backspace => {
                app.new_pattern.pop();
            }
            KeyCode::Char(c) => {
                app.new_pattern.push(c);
            }
            _ => {}
        }
        return Action::Continue;
    }

    // Normal mode
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => {
            app.status.clear();
            app.screen = Screen::Home;
            Action::Continue
        }
        KeyCode::Tab => {
            app.ignore_focus = match app.ignore_focus {
                IgnoreFocus::Global => IgnoreFocus::Local,
                IgnoreFocus::Local => IgnoreFocus::Global,
            };
            Action::Continue
        }
        KeyCode::Up | KeyCode::Char('k') => {
            match app.ignore_focus {
                IgnoreFocus::Global => {
                    app.global_index = app.global_index.saturating_sub(1);
                }
                IgnoreFocus::Local => {
                    app.local_index = app.local_index.saturating_sub(1);
                }
            }
            Action::Continue
        }
        KeyCode::Down | KeyCode::Char('j') => {
            match app.ignore_focus {
                IgnoreFocus::Global => {
                    if !app.global_patterns.is_empty()
                        && app.global_index + 1 < app.global_patterns.len()
                    {
                        app.global_index += 1;
                    }
                }
                IgnoreFocus::Local => {
                    if !app.local_lines.is_empty()
                        && app.local_index + 1 < app.local_lines.len()
                    {
                        app.local_index += 1;
                    }
                }
            }
            Action::Continue
        }
        KeyCode::Char('a') if app.ignore_focus == IgnoreFocus::Global => {
            app.input_mode = InputMode::Editing;
            Action::Continue
        }
        KeyCode::Char('d') if app.ignore_focus == IgnoreFocus::Global => {
            app.delete_global_pattern();
            Action::Continue
        }
        KeyCode::Char('r') => {
            match app.ignore_focus {
                IgnoreFocus::Global => app.reset_global_ignores(),
                IgnoreFocus::Local => app.reset_local_copyignore(),
            }
            Action::Continue
        }
        _ => Action::Continue,
    }
}

fn handle_file_browser(app: &mut App, key: crossterm::event::KeyEvent) -> Action {
    use crossterm::event::KeyCode;
    let Some(ref mut browser) = app.file_browser else {
        app.screen = Screen::Home;
        return Action::Continue;
    };
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => {
            app.file_browser = None;
            app.screen = Screen::Home;
            // Selection may have changed — refresh the Home estimate.
            app.refresh_home_tokens();
            Action::Continue
        }
        KeyCode::Up | KeyCode::Char('k') => {
            browser.move_up();
            Action::Continue
        }
        KeyCode::Down | KeyCode::Char('j') => {
            browser.move_down();
            Action::Continue
        }
        KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
            browser.toggle_expand();
            Action::Continue
        }
        KeyCode::Left | KeyCode::Char('h') => {
            browser.collapse_or_parent();
            Action::Continue
        }
        KeyCode::Char(' ') => {
            browser.toggle_selected();
            // Also refresh the local lines in case user switches to ignore screen.
            app.local_lines = ignore_rules::read_copyignore_lines(&app.working_dir);
            Action::Continue
        }
        _ => Action::Continue,
    }
}

fn handle_file_prompt(app: &mut App, key: crossterm::event::KeyEvent) -> Action {
    use crossterm::event::KeyCode;
    match key.code {
        KeyCode::Enter => {
            app.input_mode = InputMode::Normal;
            app.run_workspace_to_file()
        }
        KeyCode::Esc => {
            app.input_mode = InputMode::Normal;
            app.screen = Screen::Home;
            Action::Continue
        }
        KeyCode::Backspace => {
            app.file_path_input.pop();
            Action::Continue
        }
        KeyCode::Char(c) => {
            app.file_path_input.push(c);
            Action::Continue
        }
        _ => Action::Continue,
    }
}

fn handle_file_tree(app: &mut App, key: crossterm::event::KeyEvent) -> Action {
    use crossterm::event::KeyCode;
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => {
            app.status.clear();
            app.screen = Screen::Home;
            Action::Continue
        }
        KeyCode::Up | KeyCode::Char('k') => {
            app.tree_scroll = app.tree_scroll.saturating_sub(1);
            Action::Continue
        }
        KeyCode::Down | KeyCode::Char('j') => {
            if app.tree_scroll + 1 < app.tree_lines.len() {
                app.tree_scroll += 1;
            }
            Action::Continue
        }
        KeyCode::Char('c') => {
            // Copy the tree to clipboard from the viewer
            let content = app.tree_lines.join("\n");
            if clipboard::copy_to_clipboard(&content) {
                app.status = "Tree copied to clipboard!".into();
            } else {
                app.status = "Clipboard copy failed.".into();
            }
            Action::Continue
        }
        _ => Action::Continue,
    }
}

fn handle_result(app: &mut App, key: crossterm::event::KeyEvent) -> Action {
    use crossterm::event::KeyCode;
    match key.code {
        KeyCode::Char('q') => Action::Quit,
        KeyCode::Enter | KeyCode::Esc => {
            app.screen = Screen::Home;
            Action::Continue
        }
        _ => Action::Continue,
    }
}
