//! Plain-text appearance settings (`~/.local/state/tenrin/appearance`),
//! one `key=value` pair per line (e.g. `text_size`, `reduce_motion`).
//! Tenrin's apps (`tenrin-ui`) watch this file too.

use crate::files;
use crate::paths::Paths;
use anyhow::{Context, Result};
use std::fs;
use std::io::ErrorKind;

/// Read one setting from the appearance file.
pub fn setting(paths: &Paths, key: &str) -> Option<String> {
    let appearance = fs::read_to_string(paths.appearance_file()).ok()?;
    appearance
        .lines()
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Write one setting to the appearance file, keeping every other line. A file
/// that is there but can't be read is left alone, and this fails.
pub fn set_setting(paths: &Paths, key: &str, value: &str) -> Result<()> {
    let file = paths.appearance_file();
    let appearance = match fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).with_context(|| format!("reading {}", file.display())),
    };
    files::write_if_changed(&file, &with_setting(&appearance, key, value))?;
    Ok(())
}

fn with_setting(appearance: &str, key: &str, value: &str) -> String {
    let line = format!("{key}={value}");
    let is_it = |l: &&str| l.split('=').next().map(str::trim) == Some(key);
    let mut lines: Vec<&str> = appearance.lines().collect();
    match lines.iter().position(is_it) {
        Some(at) => lines[at] = &line,
        None => lines.push(&line),
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_settings_are_kept() {
        assert_eq!(
            with_setting("reduce_motion=yes\ntext_size=14\n", "text_size", "16"),
            "reduce_motion=yes\ntext_size=16\n"
        );
        assert_eq!(with_setting("", "text_size", "16"), "text_size=16\n");
    }
    #[test]
    fn a_file_that_cannot_be_read_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let mut paths = Paths::from_env().unwrap();
        paths.state = dir.path().to_path_buf();
        set_setting(&paths, "text_size", "14").unwrap();
        assert_eq!(setting(&paths, "text_size").as_deref(), Some("14"));

        // Not text, so it can't be read as settings.
        let odd = b"reduce_motion=yes\n\xff\n";
        fs::write(paths.appearance_file(), odd).unwrap();
        assert!(set_setting(&paths, "text_size", "16").is_err());
        assert_eq!(fs::read(paths.appearance_file()).unwrap(), odd);
    }
}
