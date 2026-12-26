//! `tenrin clipboard`: the last 500 things you copied, text and pictures
//! alike. Tenrin's shell runs `wl-paste --watch tenrin
//! clipboard store`, and shows the list on Super + Ctrl + V.
//!
//! Each copy is a file of its own in ~/.local/state/tenrin/clipboard, a folder
//! only you can open, named by when it was copied, so the newest sorts last.
//! Anything a password manager marks as secret — or copied while a password
//! manager such as Bitwarden is the active window — is never written down.

use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::collections::hash_map::DefaultHasher;
use std::fs::{self, File};
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};
use tenrin_core::files;
use tenrin_core::paths::Paths;

const MOST: usize = 500;
/// A copy bigger than this isn't kept, nor the oldest past this in all.
const BIGGEST: u64 = 20 << 20;
const IN_ALL: u64 = 300 << 20;
/// How much of a text the list shows.
const PREVIEW: usize = 300;

#[derive(Debug, Clone, Serialize)]
pub struct Copy {
    /// Its file's name, which `copy` and `delete` take.
    pub id: String,
    /// "text" or "picture"
    pub kind: &'static str,
    pub path: String,
    /// The start of a text, on one line; empty for a picture.
    pub preview: String,
    pub lines: usize,
    pub bytes: u64,
    /// Seconds since 1970.
    pub when: u64,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub on: bool,
    pub copies: Vec<Copy>,
}

fn kind(id: &str) -> Option<&'static str> {
    match Path::new(id).extension()?.to_str()? {
        "txt" => Some("text"),
        "png" => Some("picture"),
        _ => None,
    }
}

/// The files kept, newest first.
fn kept(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| kind(n).is_some())
        .collect();
    names.sort_unstable_by(|a, b| b.cmp(a));
    names
}

/// The part of the name that says what's in it: the same copy, the same mark.
fn mark(id: &str) -> Option<&str> {
    id.split_once('-')?.1.split('.').next()
}

pub fn is_on(paths: &Paths) -> bool {
    !paths.clipboard_off_file().exists()
}

fn lock_dir(dir: &Path) -> Result<File> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .context("making the clipboard history's folder")?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(dir.join(".lock"))
        .context("opening the clipboard history's lock")?;
    lock.lock()
        .context("waiting for the clipboard history's lock")?;
    Ok(lock)
}

/// Keep a copy. Returns false for one that isn't to be kept.
fn store(paths: &Paths, data: &[u8], picture: bool) -> Result<bool> {
    let blank = !picture && String::from_utf8_lossy(data).trim().is_empty();
    if data.is_empty() || blank || data.len() as u64 > BIGGEST {
        return Ok(false);
    }
    let dir = paths.clipboard_dir();
    let _lock = lock_dir(&dir)?;
    let mut hasher = DefaultHasher::new();
    (picture, data).hash(&mut hasher);
    let what = format!("{:016x}", hasher.finish());
    let before = kept(&dir);
    let mut now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    if let Some(latest) = before
        .first()
        .and_then(|id| id.split('-').next())
        .and_then(|ts| ts.parse::<u128>().ok())
    {
        if now <= latest {
            now = latest + 1;
        }
    }
    let name = format!("{now:020}-{what}.{}", if picture { "png" } else { "txt" });
    // Written under a name the list doesn't show, then given its own.
    let part = dir.join(format!("{name}.part"));
    File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&part)?
        .write_all(data)?;
    fs::rename(&part, dir.join(&name))?;
    // Copied before: only the newest stays.
    for old in kept(&dir)
        .into_iter()
        .filter(|n| n != &name && mark(n) == Some(&what))
    {
        let _ = fs::remove_file(dir.join(old));
    }
    prune(&dir);
    Ok(true)
}

fn prune(dir: &Path) {
    let mut total = 0;
    for (i, name) in kept(dir).iter().enumerate() {
        let path = dir.join(name);
        total += fs::metadata(&path).map_or(0, |m| m.len());
        if i >= MOST || (total > IN_ALL && i > 0) {
            let _ = fs::remove_file(path);
        }
    }
}

/// Window classes for password managers whose copies must never be kept,
/// even when the app doesn't set Wayland's `x-kde-passwordManagerHint`
/// (Bitwarden Desktop on Electron does not reliably set it).
fn is_password_manager_class(class: &str) -> bool {
    let lower = class.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "bitwarden"
            | "com.bitwarden.desktop"
            | "keepassxc"
            | "org.keepassxc.keepassxc"
            | "1password"
    ) || ((lower.starts_with("chrome-") || lower.starts_with("chromium-"))
        && lower.contains("bitwarden"))
}

/// True when the focused Hyprland window is a password manager.
fn from_password_manager() -> bool {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
        return false;
    }
    let Ok(out) = Command::new("hyprctl")
        .args(["activewindow", "-j"])
        .output()
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let Ok(window) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        return false;
    };
    ["class", "initialClass"].iter().any(|field| {
        window
            .get(*field)
            .and_then(|v| v.as_str())
            .is_some_and(is_password_manager_class)
    })
}

/// What `wl-paste --watch` hands over: the copy on our input, and what kind
/// of copy it is in CLIPBOARD_STATE.
pub fn store_from_watch(paths: &Paths, picture: bool) -> Result<()> {
    let state = std::env::var("CLIPBOARD_STATE").unwrap_or_default();
    if state != "data" || !is_on(paths) || from_password_manager() {
        return Ok(());
    }
    let mut data = Vec::new();
    std::io::stdin().take(BIGGEST + 1).read_to_end(&mut data)?;
    store(paths, &data, picture)?;
    Ok(())
}

pub fn list(paths: &Paths) -> Report {
    let dir = paths.clipboard_dir();
    let copies = kept(&dir)
        .into_iter()
        .filter_map(|id| {
            let path = dir.join(&id);
            let kind = kind(&id)?;
            let bytes = fs::metadata(&path).ok()?.len();
            let (preview, lines) = if kind == "text" {
                let text = String::from_utf8_lossy(&fs::read(&path).ok()?).into_owned();
                let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
                (
                    words.chars().take(PREVIEW).collect(),
                    text.trim().lines().count(),
                )
            } else {
                (String::new(), 0)
            };
            let when = id.split('-').next()?.parse::<u128>().ok()? / 1_000_000_000;
            Some(Copy {
                path: path.display().to_string(),
                id,
                kind,
                preview,
                lines,
                bytes,
                when: when as u64,
            })
        })
        .collect();
    Report {
        on: is_on(paths),
        copies,
    }
}

/// One that's really in the history: a name, never a path to somewhere else.
fn find(paths: &Paths, id: &str) -> Result<PathBuf> {
    let dir = paths.clipboard_dir();
    if !kept(&dir).iter().any(|n| n == id) {
        bail!("that's no longer in the clipboard history");
    }
    Ok(dir.join(id))
}

/// Put one back on the clipboard.
pub fn copy(paths: &Paths, id: &str) -> Result<()> {
    let path = find(paths, id)?;
    let mime = match kind(id) {
        Some("picture") => "image/png",
        _ => "text/plain;charset=utf-8",
    };
    let mut copying = Command::new("wl-copy");
    copying
        .args(["--type", mime])
        .stdin(Stdio::from(File::open(path)?))
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let status = copying.status().context("running wl-copy")?;
    if !status.success() {
        bail!("wl-copy couldn't copy it ({status})");
    }
    Ok(())
}

pub fn delete(paths: &Paths, id: &str) -> Result<()> {
    Ok(fs::remove_file(find(paths, id)?)?)
}

pub fn clear(paths: &Paths) -> Result<usize> {
    let dir = paths.clipboard_dir();
    if !dir.exists() {
        return Ok(0);
    }
    let _lock = lock_dir(&dir)?;
    let names = kept(&dir);
    for name in &names {
        fs::remove_file(dir.join(name))?;
    }
    Ok(names.len())
}

/// Off: nothing more is kept. What's there stays until it's cleared.
pub fn switch(paths: &Paths, on: bool) -> Result<()> {
    let file = paths.clipboard_off_file();
    if on {
        if file.exists() {
            fs::remove_file(file)?;
        }
    } else {
        files::write_if_changed(
            &file,
            "The clipboard history is off (tenrin clipboard on).\n",
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::is_password_manager_class;

    #[test]
    fn recognises_password_manager_window_classes() {
        for secret in [
            "Bitwarden",
            "bitwarden",
            "com.bitwarden.desktop",
            "chrome-vault.bitwarden.com__-Default",
            "org.keepassxc.KeePassXC",
            "1Password",
        ] {
            assert!(is_password_manager_class(secret), "{secret}");
        }
        for ordinary in ["", "foot", "chromium", "tenrin-write", "firefox"] {
            assert!(!is_password_manager_class(ordinary), "{ordinary}");
        }
    }
}
