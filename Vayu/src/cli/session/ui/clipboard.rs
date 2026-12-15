//! Copy only the public invitation or fingerprint the user explicitly selected.

use std::env;
use std::io::Write;
use std::process::{Command, Stdio};

/// ### Try the local desktop before asking the terminal to copy
///
/// * `text` - One ASCII invitation or fingerprint, without a trailing newline
///
/// Keep the value out of command arguments. Over SSH the clipboard belongs to
/// the connecting terminal, so leave copying to that terminal.
pub(super) fn copy(text: &str) -> bool {
    if env::var_os("SSH_CONNECTION").is_some() {
        return false;
    }
    let send = |program: &str, args: &[&str]| {
        let Ok(mut child) = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        let sent = child
            .stdin
            .take()
            .is_some_and(|mut pipe| pipe.write_all(text.as_bytes()).is_ok());
        child.wait().is_ok_and(|status| status.success()) && sent
    };
    (env::var_os("WSL_DISTRO_NAME").is_some() && send("/mnt/c/Windows/System32/clip.exe", &[]))
        || (env::var_os("WAYLAND_DISPLAY").is_some() && send("wl-copy", &[]))
        || (env::var_os("DISPLAY").is_some() && send("xsel", &["--clipboard", "--input"]))
        || (cfg!(target_os = "macos") && send("/usr/bin/pbcopy", &[]))
}
