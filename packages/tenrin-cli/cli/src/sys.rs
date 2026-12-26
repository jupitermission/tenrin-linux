//! Small helpers for external commands.

use anyhow::{Context, Result};
use std::env;
use std::fs;
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Find an executable on PATH.
pub fn which(cmd: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .map(|dir| dir.join(cmd))
        .find(|candidate| candidate.is_file())
}

/// True when running as root (effective UID 0), read from /proc so we need no libc binding.
pub fn is_root() -> bool {
    fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find(|l| l.starts_with("Uid:"))
                .and_then(|l| l.split_whitespace().nth(2).map(|euid| euid == "0"))
        })
        .unwrap_or(false)
}

/// Build a command whose output goes to stderr instead of stdout, so that
/// `--json` output on stdout stays clean while the user still sees progress.
pub fn command_to_stderr(program: &str) -> Result<Command> {
    let mut cmd = Command::new(program);
    let fd = std::io::stderr().as_fd().try_clone_to_owned()?;
    cmd.stdout(Stdio::from(fd));
    Ok(cmd)
}

/// Prefix a command with sudo unless we are already root.
pub fn privileged(program: &str) -> Result<Command> {
    if is_root() {
        command_to_stderr(program)
    } else {
        let mut cmd = command_to_stderr("sudo")?;
        cmd.arg(program);
        Ok(cmd)
    }
}

/// Run a command and return what it printed.
pub fn output(cmd: &mut Command) -> Result<String> {
    let name = cmd.get_program().to_string_lossy().into_owned();
    let out = cmd.output().with_context(|| format!("running {name}"))?;
    if !out.status.success() {
        anyhow::bail!(
            "{name}: {}{}",
            String::from_utf8_lossy(&out.stdout).trim(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Run a command quietly. On failure, return its error output as the reason.
pub fn run_quiet(cmd: &mut Command) -> Result<(), String> {
    match cmd.output() {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// The width of the window that standard output is shown in, or None when
/// output goes to a file or another command. Asks `stty`, which every system
/// has, rather than adding a dependency.
pub fn terminal_columns() -> Option<usize> {
    use std::io::IsTerminal;
    if !std::io::stdout().is_terminal() {
        return None;
    }
    let tty = fs::File::open("/dev/tty").ok()?;
    let out = Command::new("stty")
        .arg("size")
        .stdin(tty)
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.split_whitespace()
        .nth(1)?
        .parse()
        .ok()
        .filter(|&c| c > 0)
}
