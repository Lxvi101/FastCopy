//! All TUI rendering / frame-drawing lives here.

use ratatui::prelude::*;
use ratatui::widgets::*;

use super::{App, IgnoreFocus, InputMode, Screen};

// ── Colour palette ──────────────────────────────────────────────────────────

const ACCENT: Color = Color::Cyan;
const ACCENT_DIM: Color = Color::DarkGray;
const SELECTED_BG: Color = Color::Rgb(45, 85, 140);
const SELECTED_FG: Color = Color::White;
const SUCCESS: Color = Color::Green;
const ERROR: Color = Color::Red;
const BORDER_ACTIVE: Color = Color::Cyan;
const BORDER_INACTIVE: Color = Color::DarkGray;
const INPUT_BORDER: Color = Color::Yellow;
const HINT_FG: Color = Color::DarkGray;

// ── Top-level draw ──────────────────────────────────────────────────────────

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();

    // Full-screen outer block
    let outer = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(ACCENT_DIM))
        .title(
            Line::from(vec![
                Span::styled(" fastcopy ", Style::default().fg(ACCENT).bold()),
                Span::styled(
                    match app.screen {
                        Screen::Home => "",
                        Screen::FileBrowser => "  Browse Files ",
                        Screen::IgnorePatterns => "  Ignore Patterns ",
                        Screen::FilePrompt => "  Save to File ",
                        Screen::FileTree => "  File Tree ",
                        Screen::Result => "  Result ",
                    },
                    Style::default().fg(Color::White),
                ),
            ])
            .left_aligned(),
        );
    f.render_widget(outer, area);

    let inner = area.inner(Margin::new(1, 1));

    match app.screen {
        Screen::Home => draw_home(f, app, inner),
        Screen::FileBrowser => draw_file_browser(f, app, inner),
        Screen::IgnorePatterns => draw_ignore(f, app, inner),
        Screen::FilePrompt => draw_file_prompt(f, app, inner),
        Screen::FileTree => draw_file_tree(f, app, inner),
        Screen::Result => draw_result(f, app, inner),
    }
}

// ── Home screen ─────────────────────────────────────────────────────────────

fn draw_home(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::vertical([
        Constraint::Length(5), // header
        Constraint::Min(8),   // menu
        Constraint::Length(2), // hints
    ])
    .split(area);

    // Header
    let dir_display = app.working_dir.display().to_string();
    let header = Paragraph::new(vec![
        Line::from(vec![
            Span::styled("  fastcopy", Style::default().fg(ACCENT).bold()),
            Span::styled(
                concat!("  v", env!("CARGO_PKG_VERSION")),
                Style::default().fg(HINT_FG),
            ),
        ]),
        Line::from(Span::styled(
            "  Concatenate source files for LLM context",
            Style::default().fg(Color::Gray),
        )),
        Line::raw(""),
        Line::from(vec![
            Span::styled("  Working directory: ", Style::default().fg(Color::Gray)),
            Span::styled(&dir_display, Style::default().fg(Color::White)),
        ]),
        home_token_line(app),
    ]);
    f.render_widget(header, chunks[0]);

    // Menu
    let items: Vec<ListItem> = app
        .home_items
        .iter()
        .enumerate()
        .map(|(i, label)| {
            let style = if i == app.home_index {
                Style::default().fg(SELECTED_FG).bg(SELECTED_BG).bold()
            } else {
                Style::default().fg(Color::White)
            };
            let prefix = if i == app.home_index { " > " } else { "   " };
            ListItem::new(Line::from(Span::styled(
                format!("{prefix}{label}"),
                style,
            )))
        })
        .collect();

    let menu = List::new(items).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(ACCENT_DIM))
            .title(Span::styled(
                " Actions ",
                Style::default().fg(ACCENT).bold(),
            ))
            .padding(Padding::vertical(1)),
    );
    f.render_widget(menu, chunks[1]);

    // Hints
    let hints = Paragraph::new(Line::from(vec![
        Span::styled("  \u{2191}\u{2193}", Style::default().fg(ACCENT)),
        Span::styled(" navigate  ", Style::default().fg(HINT_FG)),
        Span::styled("Enter", Style::default().fg(ACCENT)),
        Span::styled(" select  ", Style::default().fg(HINT_FG)),
        Span::styled("t", Style::default().fg(ACCENT)),
        Span::styled(
            if app.show_token_count {
                " hide tokens  "
            } else {
                " show tokens  "
            },
            Style::default().fg(HINT_FG),
        ),
        Span::styled("q", Style::default().fg(ACCENT)),
        Span::styled(" quit", Style::default().fg(HINT_FG)),
    ]));
    f.render_widget(hints, chunks[2]);
}

/// The Home-screen line summarising the approximate selection size.
fn home_token_line(app: &App) -> Line<'static> {
    let label = Span::styled("  Selection estimate: ", Style::default().fg(Color::Gray));
    match &app.home_tokens {
        _ if !app.show_token_count => Line::from(vec![
            label,
            Span::styled("off", Style::default().fg(HINT_FG)),
            Span::styled("  (press t)", Style::default().fg(HINT_FG)),
        ]),
        Some(tokens) => {
            let suffix = if tokens.timed_out { "+" } else { "" };
            let s = if tokens.total == 1 { "" } else { "s" };
            Line::from(vec![
                label,
                Span::styled(
                    format!("~{}{suffix} token{s}", format_count(tokens.total)),
                    Style::default().fg(ACCENT).bold(),
                ),
                Span::styled(
                    if tokens.timed_out {
                        "  (partial — timed out)"
                    } else {
                        ""
                    },
                    Style::default().fg(HINT_FG),
                ),
            ])
        }
        None => Line::from(vec![
            label,
            Span::styled("\u{2026}", Style::default().fg(HINT_FG)),
        ]),
    }
}

// ── File browser screen ─────────────────────────────────────────────────────

fn draw_file_browser(f: &mut Frame, app: &mut App, area: Rect) {
    let chunks = Layout::vertical([
        Constraint::Min(1),    // tree
        Constraint::Length(2), // hints
    ])
    .split(area);

    let Some(ref mut browser) = app.file_browser else {
        return;
    };

    let visible_height = chunks[0].height.saturating_sub(2) as usize; // borders

    // Keep cursor visible — update the stored scroll offset.
    if browser.cursor < browser.scroll {
        browser.scroll = browser.cursor;
    } else if browser.cursor >= browser.scroll + visible_height {
        browser.scroll = browser.cursor.saturating_sub(visible_height) + 1;
    }
    let scroll = browser.scroll;
    let show_tokens = browser.show_tokens;

    let total = browser.visible.len();
    let rows: Vec<Line> = browser
        .visible
        .iter()
        .enumerate()
        .skip(scroll)
        .take(visible_height)
        .map(|(i, entry)| {
            let indent = "  ".repeat(entry.depth);
            let expand_marker = if entry.is_dir && entry.has_children {
                if entry.expanded { "\u{25BC} " } else { "\u{25B6} " } // ▼ / ▶
            } else {
                "  "
            };

            let name_str = if entry.is_dir {
                format!("{}/", entry.name)
            } else {
                entry.name.clone()
            };

            let status_icon = if entry.ignored {
                "\u{2717}" // ✗
            } else {
                "\u{2713}" // ✓
            };

            let is_selected = i == browser.cursor;

            let (name_style, icon_style) = if is_selected {
                (
                    Style::default().fg(SELECTED_FG).bg(SELECTED_BG).bold(),
                    Style::default()
                        .fg(if entry.ignored { ERROR } else { SUCCESS })
                        .bg(SELECTED_BG),
                )
            } else if entry.ignored {
                (
                    Style::default().fg(ACCENT_DIM),
                    Style::default().fg(ERROR),
                )
            } else if entry.is_dir {
                (
                    Style::default().fg(ACCENT),
                    Style::default().fg(SUCCESS),
                )
            } else {
                (
                    Style::default().fg(Color::White),
                    Style::default().fg(SUCCESS),
                )
            };

            let indent_style = if is_selected {
                Style::default().bg(SELECTED_BG)
            } else {
                Style::default()
            };

            let mut spans = vec![
                Span::styled(format!("  {indent}"), indent_style),
                Span::styled(format!("{expand_marker}{name_str}"), name_style),
                Span::styled(format!("  {status_icon}"), icon_style),
            ];

            // Approximate token count (own size for files, subtree sum for
            // dirs). Only shown when enabled and non-zero / not excluded.
            if show_tokens && !entry.ignored && entry.tokens > 0 {
                let tok_style = if is_selected {
                    Style::default().fg(Color::White).bg(SELECTED_BG)
                } else if entry.is_dir {
                    Style::default().fg(ACCENT_DIM)
                } else {
                    Style::default().fg(HINT_FG)
                };
                spans.push(Span::styled(
                    format!("  ~{} tok", format_count(entry.tokens)),
                    tok_style,
                ));
            }

            Line::from(spans)
        })
        .collect();

    // Scroll indicator.
    let scroll_info = if total > visible_height {
        format!(
            " {}\u{2013}{} of {} ",
            scroll + 1,
            (scroll + visible_height).min(total),
            total,
        )
    } else {
        String::new()
    };

    // Approximate total for the whole (non-excluded) selection.
    let title = if show_tokens && browser.tokens.total > 0 {
        let suffix = if browser.tokens.timed_out { "+" } else { "" };
        format!(
            " Files  (~{}{suffix} tokens) ",
            format_count(browser.tokens.total)
        )
    } else {
        " Files ".to_string()
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(ACCENT_DIM))
        .title(Span::styled(title, Style::default().fg(ACCENT).bold()))
        .title_bottom(
            Line::from(Span::styled(&scroll_info, Style::default().fg(HINT_FG)))
                .right_aligned(),
        );

    let tree_para = Paragraph::new(rows).block(block);
    f.render_widget(tree_para, chunks[0]);

    // Hints + status
    let mut hint_spans: Vec<Span> = vec![
        Span::styled("  \u{2191}\u{2193}", Style::default().fg(ACCENT)),
        Span::styled(" navigate  ", Style::default().fg(HINT_FG)),
        Span::styled("Enter", Style::default().fg(ACCENT)),
        Span::styled(" expand  ", Style::default().fg(HINT_FG)),
        Span::styled("\u{2190}", Style::default().fg(ACCENT)),
        Span::styled(" collapse  ", Style::default().fg(HINT_FG)),
        Span::styled("Space", Style::default().fg(ACCENT)),
        Span::styled(" toggle  ", Style::default().fg(HINT_FG)),
        Span::styled("Esc", Style::default().fg(ACCENT)),
        Span::styled(" back", Style::default().fg(HINT_FG)),
    ];

    if !browser.status.is_empty() {
        hint_spans.push(Span::styled("    ", Style::default()));
        hint_spans.push(Span::styled(
            &browser.status,
            Style::default().fg(SUCCESS).italic(),
        ));
    }

    f.render_widget(Paragraph::new(Line::from(hint_spans)), chunks[1]);
}

// ── Ignore patterns screen ──────────────────────────────────────────────────

fn draw_ignore(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::vertical([
        Constraint::Percentage(50), // global
        Constraint::Percentage(50), // local
        Constraint::Length(2),      // hints
    ])
    .split(area);

    // Global panel
    draw_global_panel(f, app, chunks[0]);
    // Local panel
    draw_local_panel(f, app, chunks[1]);
    // Hints
    draw_ignore_hints(f, app, chunks[2]);
}

fn draw_global_panel(f: &mut Frame, app: &App, area: Rect) {
    let is_focused = app.ignore_focus == IgnoreFocus::Global;
    let border_color = if is_focused {
        BORDER_ACTIVE
    } else {
        BORDER_INACTIVE
    };

    let config_path = dirs::config_dir()
        .map(|d| d.join("fastcopy/ignore").display().to_string())
        .unwrap_or_else(|| "~/.config/fastcopy/ignore".into());

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color))
        .title(Span::styled(
            format!(" Global ({config_path}) "),
            Style::default()
                .fg(if is_focused { ACCENT } else { Color::Gray })
                .bold(),
        ))
        .padding(Padding::horizontal(1));

    let inner_area = block.inner(area);
    f.render_widget(block, area);

    // Split inner: pattern list + input line
    let inner_chunks = Layout::vertical([
        Constraint::Min(1),    // list
        Constraint::Length(1), // input
    ])
    .split(inner_area);

    // Pattern list
    if app.global_patterns.is_empty() {
        let empty = Paragraph::new(Span::styled(
            "  No global patterns yet. Press 'a' to add one.",
            Style::default().fg(HINT_FG).italic(),
        ));
        f.render_widget(empty, inner_chunks[0]);
    } else {
        let items: Vec<ListItem> = app
            .global_patterns
            .iter()
            .enumerate()
            .map(|(i, pat)| {
                let style = if is_focused && i == app.global_index {
                    Style::default().fg(SELECTED_FG).bg(SELECTED_BG)
                } else {
                    Style::default().fg(Color::White)
                };
                ListItem::new(Span::styled(format!("  {pat}"), style))
            })
            .collect();
        let list = List::new(items);
        f.render_widget(list, inner_chunks[0]);
    }

    // Input line
    if app.input_mode == InputMode::Editing {
        let input_block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(INPUT_BORDER))
            .title(Span::styled(
                " new pattern ",
                Style::default().fg(INPUT_BORDER),
            ));
        let input = Paragraph::new(Span::styled(
            &app.new_pattern,
            Style::default().fg(Color::White),
        ))
        .block(input_block);

        // Expand the area a bit for the input border
        let input_area = Rect {
            y: inner_chunks[1].y.saturating_sub(1),
            height: 3.min(inner_area.bottom().saturating_sub(inner_chunks[1].y.saturating_sub(1))),
            ..inner_chunks[1]
        };
        f.render_widget(input, input_area);

        // Place cursor
        #[allow(clippy::cast_possible_truncation)]
        f.set_cursor_position(Position::new(
            input_area.x + 1 + app.new_pattern.len() as u16,
            input_area.y + 1,
        ));
    }
}

fn draw_local_panel(f: &mut Frame, app: &App, area: Rect) {
    let is_focused = app.ignore_focus == IgnoreFocus::Local;
    let border_color = if is_focused {
        BORDER_ACTIVE
    } else {
        BORDER_INACTIVE
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color))
        .title(Span::styled(
            " Local (.copyignore) \u{2014} read only ",
            Style::default()
                .fg(if is_focused { ACCENT } else { Color::Gray })
                .bold(),
        ))
        .padding(Padding::horizontal(1));

    let inner_area = block.inner(area);
    f.render_widget(block, area);

    if app.local_lines.is_empty() {
        let empty = Paragraph::new(Span::styled(
            "  No .copyignore found. Select 'Initialize .copyignore' from home.",
            Style::default().fg(HINT_FG).italic(),
        ));
        f.render_widget(empty, inner_area);
    } else {
        let items: Vec<ListItem> = app
            .local_lines
            .iter()
            .enumerate()
            .map(|(i, line)| {
                let is_comment = line.trim_start().starts_with('#');
                let is_flag = line.trim_start().starts_with('@');
                let style = if is_focused && i == app.local_index {
                    Style::default().fg(SELECTED_FG).bg(SELECTED_BG)
                } else if is_comment {
                    Style::default().fg(HINT_FG)
                } else if is_flag {
                    Style::default().fg(ACCENT)
                } else {
                    Style::default().fg(Color::White)
                };
                ListItem::new(Span::styled(format!("  {line}"), style))
            })
            .collect();

        // Scroll so the selected item stays visible.
        let visible = inner_area.height as usize;
        let offset = if is_focused && app.local_index >= visible {
            app.local_index - visible + 1
        } else {
            0
        };
        let display_items: Vec<ListItem> = items.into_iter().skip(offset).collect();
        let list = List::new(display_items);
        f.render_widget(list, inner_area);
    }
}

fn draw_ignore_hints(f: &mut Frame, app: &App, area: Rect) {
    let hints = if app.input_mode == InputMode::Editing {
        Line::from(vec![
            Span::styled("  Enter", Style::default().fg(ACCENT)),
            Span::styled(" confirm  ", Style::default().fg(HINT_FG)),
            Span::styled("Esc", Style::default().fg(ACCENT)),
            Span::styled(" cancel", Style::default().fg(HINT_FG)),
        ])
    } else {
        let panel_label = match app.ignore_focus {
            IgnoreFocus::Global => "clear global",
            IgnoreFocus::Local => "reset local to defaults",
        };
        Line::from(vec![
            Span::styled("  \u{2191}\u{2193}", Style::default().fg(ACCENT)),
            Span::styled(" navigate  ", Style::default().fg(HINT_FG)),
            Span::styled("Tab", Style::default().fg(ACCENT)),
            Span::styled(" switch panel  ", Style::default().fg(HINT_FG)),
            Span::styled("a", Style::default().fg(ACCENT)),
            Span::styled(" add  ", Style::default().fg(HINT_FG)),
            Span::styled("d", Style::default().fg(ACCENT)),
            Span::styled(" delete  ", Style::default().fg(HINT_FG)),
            Span::styled("r", Style::default().fg(ACCENT)),
            Span::styled(format!(" {panel_label}  "), Style::default().fg(HINT_FG)),
            Span::styled("Esc", Style::default().fg(ACCENT)),
            Span::styled(" back", Style::default().fg(HINT_FG)),
        ])
    };

    let mut line_spans = hints.spans;
    if !app.status.is_empty() {
        line_spans.push(Span::styled("    ", Style::default()));
        line_spans.push(Span::styled(
            &app.status,
            Style::default().fg(SUCCESS).italic(),
        ));
    }

    f.render_widget(Paragraph::new(Line::from(line_spans)), area);
}

// ── File prompt screen ──────────────────────────────────────────────────

fn draw_file_prompt(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::vertical([
        Constraint::Min(1),    // spacer / context
        Constraint::Length(5), // input box
        Constraint::Min(1),    // spacer
        Constraint::Length(2), // hints
    ])
    .split(area);

    // Context text
    let context = Paragraph::new(vec![
        Line::raw(""),
        Line::from(Span::styled(
            "  Enter a file path to save the workspace output:",
            Style::default().fg(Color::White),
        )),
    ]);
    f.render_widget(context, chunks[0]);

    // Input box
    let input_block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(INPUT_BORDER))
        .title(Span::styled(
            " file path ",
            Style::default().fg(INPUT_BORDER),
        ))
        .padding(Padding::horizontal(1));

    let input = Paragraph::new(Span::styled(
        &app.file_path_input,
        Style::default().fg(Color::White),
    ))
    .block(input_block);
    f.render_widget(input, chunks[1]);

    // Cursor
    #[allow(clippy::cast_possible_truncation)]
    f.set_cursor_position(Position::new(
        chunks[1].x + 2 + app.file_path_input.len() as u16,
        chunks[1].y + 1,
    ));

    // Hints
    let hints = Paragraph::new(Line::from(vec![
        Span::styled("  Enter", Style::default().fg(ACCENT)),
        Span::styled(" save  ", Style::default().fg(HINT_FG)),
        Span::styled("Esc", Style::default().fg(ACCENT)),
        Span::styled(" cancel", Style::default().fg(HINT_FG)),
    ]));
    f.render_widget(hints, chunks[3]);
}

// ── File tree screen ────────────────────────────────────────────────────

fn draw_file_tree(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::vertical([
        Constraint::Min(1),    // tree content
        Constraint::Length(2), // hints
    ])
    .split(area);

    let visible_height = chunks[0].height.saturating_sub(2) as usize; // account for block border
    let total = app.tree_lines.len();
    let scroll = app.tree_scroll;

    let lines: Vec<Line> = app
        .tree_lines
        .iter()
        .skip(scroll)
        .take(visible_height)
        .map(|l| {
            // Colour directories (end with /) differently from files
            let style = if l.ends_with('/') || l.contains('/') && !l.contains('.') {
                Style::default().fg(ACCENT)
            } else {
                Style::default().fg(Color::White)
            };
            Line::from(Span::styled(format!("  {l}"), style))
        })
        .collect();

    // Scroll indicator
    let scroll_info = if total > visible_height {
        format!(
            " {}\u{2013}{} of {} ",
            scroll + 1,
            (scroll + visible_height).min(total),
            total,
        )
    } else {
        String::new()
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(ACCENT_DIM))
        .title(Span::styled(
            " File Tree ",
            Style::default().fg(ACCENT).bold(),
        ))
        .title_bottom(Line::from(Span::styled(
            &scroll_info,
            Style::default().fg(HINT_FG),
        )).right_aligned());

    let tree_para = Paragraph::new(lines).block(block);
    f.render_widget(tree_para, chunks[0]);

    // Status message (e.g. "copied!") + hints
    let mut hint_spans = vec![
        Span::styled("  \u{2191}\u{2193}", Style::default().fg(ACCENT)),
        Span::styled(" scroll  ", Style::default().fg(HINT_FG)),
        Span::styled("c", Style::default().fg(ACCENT)),
        Span::styled(" copy to clipboard  ", Style::default().fg(HINT_FG)),
        Span::styled("Esc", Style::default().fg(ACCENT)),
        Span::styled(" back", Style::default().fg(HINT_FG)),
    ];

    if !app.status.is_empty() {
        hint_spans.push(Span::styled("    ", Style::default()));
        hint_spans.push(Span::styled(
            &app.status,
            Style::default().fg(SUCCESS).italic(),
        ));
    }

    let hints = Paragraph::new(Line::from(hint_spans));
    f.render_widget(hints, chunks[1]);
}

// ── Result screen ───────────────────────────────────────────────────────────

fn draw_result(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::vertical([
        Constraint::Min(6), // result info
        Constraint::Length(2), // hints
    ])
    .split(area);

    if let Some(ref result) = app.result {
        let icon = if result.success { "\u{2714}" } else { "\u{2718}" };
        let icon_color = if result.success { SUCCESS } else { ERROR };

        let mut lines = vec![
            Line::raw(""),
            Line::from(vec![
                Span::styled(
                    format!("   {icon} "),
                    Style::default().fg(icon_color).bold(),
                ),
                Span::styled(&result.message, Style::default().fg(Color::White).bold()),
            ]),
            Line::raw(""),
        ];

        if result.files_written > 0 || result.files_skipped > 0 {
            lines.push(Line::from(vec![
                Span::styled("   Files processed:  ", Style::default().fg(Color::Gray)),
                Span::styled(
                    format!("{}", result.files_written),
                    Style::default().fg(Color::White),
                ),
            ]));
            if result.files_skipped > 0 {
                lines.push(Line::from(vec![
                    Span::styled(
                        "   Binary skipped:   ",
                        Style::default().fg(Color::Gray),
                    ),
                    Span::styled(
                        format!("{}", result.files_skipped),
                        Style::default().fg(Color::Yellow),
                    ),
                ]));
            }
        }

        if result.estimated_tokens > 0 {
            lines.push(Line::from(vec![
                Span::styled(
                    "   Estimated tokens: ",
                    Style::default().fg(Color::Gray),
                ),
                Span::styled(
                    format_count(result.estimated_tokens),
                    Style::default().fg(ACCENT),
                ),
            ]));
        }

        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(ACCENT_DIM))
            .padding(Padding::vertical(1));
        let para = Paragraph::new(lines).block(block);
        f.render_widget(para, chunks[0]);
    }

    let hints = Paragraph::new(Line::from(vec![
        Span::styled("  Enter", Style::default().fg(ACCENT)),
        Span::styled(" back  ", Style::default().fg(HINT_FG)),
        Span::styled("q", Style::default().fg(ACCENT)),
        Span::styled(" quit", Style::default().fg(HINT_FG)),
    ]));
    f.render_widget(hints, chunks[1]);
}

// ── Helpers ─────────────────────────────────────────────────────────────────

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
