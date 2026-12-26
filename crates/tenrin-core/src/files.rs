//! Saving a file whole, or not at all, and several files together.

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
    let saved = fill(file, contents.as_bytes())
        .with_context(|| format!("writing {}", tmp.display()))
        .and_then(|()| {
            fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))
        });
    if saved.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    saved.map(|()| true)
}

/// Write several files, or none of them. Every one is written beside its place
/// first; only then are they moved in. If one can't be, those already moved go
/// back to what they were. (A power cut during the moves, which take a moment,
/// can still leave some old and some new, but never half a file.)
/// Returns how many changed.
pub fn write_together(all: &[(PathBuf, String)]) -> Result<usize> {
    let mut waiting = Vec::new();
    let mut moved = 0;
    let result: Result<()> = (|| {
        for (path, contents) in all {
            let before = match fs::read(path) {
                Ok(before) if before == contents.as_bytes() => continue,
                Ok(before) => Some(before),
                Err(e) if e.kind() == ErrorKind::NotFound => None,
                Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
            };
            let dir = path.parent().context("path has no parent directory")?;
            fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
            let (tmp, file) = temporary(path)?;
            waiting.push((tmp.clone(), path, before));
            fill(file, contents.as_bytes())
                .with_context(|| format!("writing {}", tmp.display()))?;
        }
        for (tmp, path, _) in &waiting {
            fs::rename(tmp, path).with_context(|| format!("replacing {}", path.display()))?;
            moved += 1;
        }
        Ok(())
    })();
    let Err(error) = result else {
        return Ok(moved);
    };
    for (tmp, _, _) in &waiting {
        let _ = fs::remove_file(tmp);
    }
    let mut stuck = Vec::new();
    for (_, path, before) in waiting[..moved].iter().rev() {
        if put_back(path, before.as_deref()).is_err() {
            stuck.push(path.display().to_string());
        }
    }
    if stuck.is_empty() {
        Err(error)
    } else {
        Err(error.context(format!("couldn't put back {}", stuck.join(", "))))
    }
}

fn put_back(path: &Path, before: Option<&[u8]>) -> Result<()> {
    let Some(before) = before else {
        return Ok(fs::remove_file(path)?);
    };
    let (tmp, file) = temporary(path)?;
    let saved = fill(file, before).and_then(|()| fs::rename(&tmp, path));
    if saved.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(saved?)
}

fn fill(mut file: File, contents: &[u8]) -> std::io::Result<()> {
    file.write_all(contents)?;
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
    fn several_files_change_together() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        fs::write(at("a"), "same").unwrap();
        let all = [
            (at("a"), "same".to_string()),
            (at("new/b"), "b".to_string()),
        ];
        assert_eq!(write_together(&all).unwrap(), 1);
        assert_eq!(write_together(&all).unwrap(), 0);
        assert_eq!(fs::read_to_string(at("new/b")).unwrap(), "b");
        assert_eq!(names(&at("new")), ["b"]);
    }

    #[test]
    fn if_one_file_fails_the_others_go_back() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        fs::write(at("a"), b"old \xff").unwrap();
        // "c" can't be moved in: by then it's the folder "c/d" needed.
        let all = ["a", "b", "c", "c/d"].map(|name| (at(name), "new".to_string()));
        let error = write_together(&all).unwrap_err().to_string();
        assert!(error.starts_with("replacing"), "{error}");
        assert_eq!(fs::read(at("a")).unwrap(), b"old \xff");
        assert!(!at("b").exists());
        let mut left = names(dir.path());
        left.sort();
        assert_eq!(left, ["a", "c"]);
        assert!(names(&at("c")).is_empty());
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
