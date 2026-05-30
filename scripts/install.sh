#!/usr/bin/env sh

set -eu

BIN_NAME="fastcopy"
SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
PROJECT_ROOT=$(CDPATH= cd -- "$SCRIPT_DIR/.." && pwd)
BUILT_BIN="$PROJECT_ROOT/target/release/$BIN_NAME"

say() {
  printf '%s\n' "$*"
}

fail() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

require_cmd() {
  command -v "$1" >/dev/null 2>&1 || fail "missing required command: $1"
}

detect_install_dir() {
  if command -v "$BIN_NAME" >/dev/null 2>&1; then
    existing_path=$(command -v "$BIN_NAME")
    existing_dir=$(dirname -- "$existing_path")
    if [ -w "$existing_dir" ]; then
      printf '%s\n' "$existing_dir"
      return
    fi
  fi

  printf '%s\n' "${COPYCAT_BIN_DIR:-$HOME/.local/bin}"
}

detect_shell_rc() {
  shell_name=$(basename -- "${SHELL:-}")

  case "$shell_name" in
    zsh)
      printf '%s\n' "$HOME/.zshrc"
      ;;
    bash)
      if [ -f "$HOME/.bash_profile" ]; then
        printf '%s\n' "$HOME/.bash_profile"
      else
        printf '%s\n' "$HOME/.bashrc"
      fi
      ;;
    fish)
      printf '%s\n' "$HOME/.config/fish/config.fish"
      ;;
    *)
      printf '%s\n' ""
      ;;
  esac
}

ensure_path() {
  target_dir=$1

  case ":$PATH:" in
    *":$target_dir:"*)
      say "$target_dir is already on PATH"
      return
      ;;
  esac

  rc_file=$(detect_shell_rc)
  if [ -z "$rc_file" ]; then
    say "installed to $target_dir"
    say "add $target_dir to your PATH manually"
    return
  fi

  rc_dir=$(dirname -- "$rc_file")
  mkdir -p "$rc_dir"
  [ -f "$rc_file" ] || : >"$rc_file"

  case "$rc_file" in
    *.fish)
      line="fish_add_path \"$target_dir\""
      ;;
    *)
      line="export PATH=\"$target_dir:\$PATH\""
      ;;
  esac

  if grep -Fqs "$line" "$rc_file"; then
    say "$rc_file already exports $target_dir"
    return
  fi

  {
    printf '\n# Added by fastcopy installer\n'
    printf '%s\n' "$line"
  } >>"$rc_file"

  say "updated $rc_file to include $target_dir on PATH"
}

main() {
  require_cmd cargo

  install_dir=$(detect_install_dir)

  say "building $BIN_NAME in release mode"
  cd "$PROJECT_ROOT"
  cargo build --release

  [ -x "$BUILT_BIN" ] || fail "build succeeded but $BUILT_BIN was not found"

  mkdir -p "$install_dir"
  tmp_bin="$install_dir/$BIN_NAME.tmp.$$"
  cp "$BUILT_BIN" "$tmp_bin"
  chmod 755 "$tmp_bin"
  mv "$tmp_bin" "$install_dir/$BIN_NAME"

  say "installed $BIN_NAME to $install_dir/$BIN_NAME"
  ensure_path "$install_dir"
  say "restart your shell or run: export PATH=\"$install_dir:\$PATH\""
}

main "$@"
