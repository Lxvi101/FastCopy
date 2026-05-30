//! Copy text to the system clipboard (macOS / Linux).

use std::io::Write;
use std::process::{Command, Stdio};

/// Copy `text` to the system clipboard. Returns `true` on success.
pub fn copy_to_clipboard(text: &str) -> bool {
    if cfg!(target_os = "macos") {
        return pipe_to("pbcopy", &[], text);
    }

    // Linux — try each clipboard tool in order
    pipe_to("xclip", &["-selection", "clipboard"], text)
        || pipe_to("xsel", &["--clipboard", "--input"], text)
        || pipe_to("wl-copy", &[], text)
}

fn pipe_to(cmd: &str, args: &[&str], text: &str) -> bool {
    let mut child = match Command::new(cmd)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return false,
    };

    if let Some(ref mut stdin) = child.stdin {
        let _ = stdin.write_all(text.as_bytes());
    }
    // Close stdin to signal EOF
    drop(child.stdin.take());

    matches!(child.wait(), Ok(s) if s.success())
}
