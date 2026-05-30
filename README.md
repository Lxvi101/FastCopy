# fastcopy

**Concatenate your source files into one clean, formatted blob you can hand to an LLM as context.**

`fastcopy` walks your project, respects an ignore file you control, and emits a single Markdown document — each file in a fenced code block, optionally prefixed with a file tree — plus an estimated token count. Copy it to your clipboard, pipe it to a file, or browse and cherry-pick exactly what to include from an interactive TUI.

> ⚠️ Replace `your-username` below with your GitHub handle once you push the repo.

---

## Why?

**Give agents context up front instead of making them go find it.**

When you drop a coding agent into a repo cold, it spends its first chunk of work *spelunking* — spawning sub-agents, grepping, opening files one at a time, reconstructing a mental model of your project before it can do anything useful. That's slow, it burns tokens, and it's non-deterministic: the agent might miss the file that actually mattered.

`fastcopy` flips that around. You assemble the relevant slice of your codebase **once**, in a format models read well, and paste it straight in:

- **Faster.** No round-trips. The context is already there — the agent starts on the actual task, not on discovery.
- **Cheaper & more predictable.** You're not paying for an agent to repeatedly call tools and re-read the tree every session.
- **Fine-grained control over what you share.** A `.copyignore` file (gitignore syntax) plus an interactive file browser let you decide *exactly* which files, folders, and file types go in — and which never leave your machine. Nothing is shipped that you didn't choose.

It's the difference between handing someone a curated briefing and pointing them at a filing cabinet.

---

## Features

- 📋 **One-shot context** — whole workspace → Markdown, to clipboard, file, or stdout.
- 🌳 **Optional file tree** header so the model sees your project's shape.
- 🎯 **Interactive TUI** — a lazy-loading file browser to include/exclude files and folders by hand.
- 🔢 **Live token estimates** — see the approximate size of your selection before you copy, per-folder and total (toggleable, and bounded so it never stalls).
- 🛡️ **`.copyignore`** — gitignore-compatible patterns, per-project and global, so secrets/build artifacts/deps stay out by default.
- ⚡ **Fast & dependency-light** — a single small Rust binary.

---

## Install

Requires a [Rust toolchain](https://rustup.rs/) (`cargo`).

### From source (recommended)

```sh
git clone https://github.com/your-username/fastcopy.git
cd fastcopy
./scripts/install.sh
```

The installer builds in release mode, drops the `fastcopy` binary in `~/.local/bin` (or alongside an existing `fastcopy` on your `PATH`), and adds that directory to your shell `rc` if needed.

### Manual build

```sh
cargo build --release
# binary at ./target/release/fastcopy
```

---

## Usage

### Interactive mode

Run with no arguments to launch the TUI:

```sh
fastcopy
```

From the home screen you can copy the whole workspace, save it to a file, **browse & select files** by hand, view the file tree, edit ignore patterns, or (re)initialize `.copyignore`. Press `t` to toggle the live token estimate.

### Command line

```sh
# Copy the whole project (respecting .copyignore) to the clipboard
fastcopy workspace -c

# Same, but write to a file
fastcopy workspace -o context.md

# Format specific files or directories
fastcopy files src/ README.md -c

# Print just the file/folder tree
fastcopy tree

# Create a default .copyignore in the current directory
fastcopy init
```

**Subcommands**

| Command | What it does |
| --- | --- |
| *(none)* | Launch the interactive TUI |
| `files <paths…>` | Format the given files/directories |
| `workspace [dir]` | Format the whole project (alias: `ws`), respecting `.copyignore` |
| `tree [dir]` | Print the file/folder tree |
| `init [dir] [--force]` | Write a default `.copyignore` (`--force` resets, backing up the old one) |

**Global flags**

| Flag | Effect |
| --- | --- |
| `-c`, `--clipboard` | Copy output to the system clipboard |
| `-o`, `--output <FILE>` | Write output to `FILE` instead of stdout |

---

## Controlling what gets shared

### `.copyignore`

Each project gets a `.copyignore` (created on first use, or via `fastcopy init`). It uses **the same syntax as `.gitignore`**, and `fastcopy init` seeds it with sensible defaults — VCS dirs, build output, `node_modules`, lock files, env files, binaries — and appends your existing `.gitignore` entries.

```gitignore
# Special flags (prefix with @):
@include-tree        # prepend a file tree to the output

node_modules/
dist/
.env
*.png
secrets/
```

- **`@include-tree`** — when present, the output starts with a tree of the included files.
- Nested `.copyignore` files are honored per-directory, just like `.gitignore`.

### Global ignores

Patterns in `~/.config/fastcopy/ignore` (manage them under **Edit ignore patterns** in the TUI) apply to *every* project — handy for things you never want to share anywhere.

### The file browser

For one-off selections, open **Browse & select files** in the TUI. Toggle individual files or whole folders in/out with `Space`; your choices are written to the `.copyignore` browser section so they persist. The browser loads directories lazily, so it opens instantly even on large repos.

---

## Configuration

`fastcopy` stores user settings under your platform config dir (e.g. `~/.config/fastcopy/`):

- `ignore` — global ignore patterns.
- `settings` — preferences such as whether token estimates are shown (`show_tokens=…`).

---

## Token estimates

Counts shown live in the TUI are **fast approximations** derived from file size (no contents are read), so they update instantly and never block the UI — the walk is bounded by a short deadline and falls back to a partial (`~N+`) estimate if a workspace is enormous. The precise, content-based count is shown on the result screen when you actually copy or save.

---

## Contributing

Issues and PRs welcome. To hack on it:

```sh
cargo build      # debug build
cargo test       # run the test suite
cargo clippy     # lints
```

---

## License

[MIT](LICENSE) © Levi B
