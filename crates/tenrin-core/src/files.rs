//! Saving a file whole, or not at all.

use anyhow::{Context, Result};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Write `contents` to `path` only if it differs from what is there.
/// Writes go to a temporary file first and are renamed into place, so a
/// reader never sees a half-written file. Each write has a temporary file of
/// its own, so two programs saving at once never mix their contents: the last
/// one to finish wins. Returns true if the file changed.
pub fn write_if_changed(path: &Path, contents: &str) -> Result<bool> {
    if fs::read_to_string(path).ok().as_deref() == Some(contents) {
        return Ok(false);
    }
    let dir = path.parent().context("path has no parent directory")?;
    fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let (tmp, file) = temporary(path)?;
    let saved = fill(file, contents)
        .with_context(|| format!("writing {}", tmp.display()))
        .and_then(|()| {
            fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))
        });
    if saved.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    saved.map(|()| true)
}

fn fill(mut file: File, contents: &str) -> std::io::Result<()> {
    file.write_all(contents.as_bytes())?;
    file.sync_all()
}

/// A new, empty file beside `path` that nothing else is using.
fn temporary(path: &Path) -> Result<(PathBuf, File)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let name = path.file_name().context("path has no file name")?;
    loop {
        let mut own = name.to_os_string();
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        own.push(format!(".{}-{next}.tenrin-tmp", std::process::id()));
        let tmp = path.with_file_name(own);
        match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(file) => return Ok((tmp, file)),
            // Left by a program that stopped part-way: take the next number.
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("creating {}", tmp.display())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    #[test]
    fn only_a_change_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new/settings");
        assert!(write_if_changed(&path, "a\n").unwrap());
        assert!(!write_if_changed(&path, "a\n").unwrap());
        assert!(write_if_changed(&path, "b\n").unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), "b\n");
        assert_eq!(names(path.parent().unwrap()), ["settings"]);
    }

    #[test]
    fn a_failed_save_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings");
        fs::create_dir(&path).unwrap();
        assert!(write_if_changed(&path, "a\n").is_err());
        assert_eq!(names(dir.path()), ["settings"]);
    }

    #[test]
    fn saves_at_the_same_time_stay_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings");
        let texts: Vec<String> = (0..8)
            .map(|n| format!("{n}\n").repeat(1000 * (n + 1)))
            .collect();
        std::thread::scope(|s| {
            for text in &texts {
                s.spawn(|| {
                    for _ in 0..5 {
                        write_if_changed(&path, text).unwrap();
                    }
                });
            }
        });
        assert!(texts.contains(&fs::read_to_string(&path).unwrap()));
        assert_eq!(names(dir.path()), ["settings"]);
    }
}
