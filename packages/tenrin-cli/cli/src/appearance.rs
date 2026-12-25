//! Plain-text appearance settings (`~/.local/state/tenrin/appearance`),
//! one `key=value` pair per line (e.g. `text_size`, `reduce_motion`).
//! Tenrin's apps (`tenrin-ui`) watch this file too.

use crate::paths::Paths;
use crate::sys;
use anyhow::Result;
use serde::Serialize;
use std::fs;

#[derive(Debug, Serialize)]
pub struct ReloadResult {
    pub app: &'static str,
    /// "done", "skipped" or "failed"
    pub status: &'static str,
    pub detail: String,
}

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

/// Write one setting to the appearance file, keeping every other line.
pub fn set_setting(paths: &Paths, key: &str, value: &str) -> Result<()> {
    let appearance = fs::read_to_string(paths.appearance_file()).unwrap_or_default();
    sys::write_if_changed(
        &paths.appearance_file(),
        &with_setting(&appearance, key, value),
    )?;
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
}
