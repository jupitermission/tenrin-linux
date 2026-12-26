//! `tenrin text-size`: one size for the bar, the menus, Tenrin's apps, other
//! apps and the terminal. It's the size of ordinary
//! text in px; everything else keeps its proportion to it.
//!
//! Tenrin's apps watch the appearance file themselves. New terminal windows
//! read the size from `~/.local/share/tenrin/current/foot-text-size.ini`; open
//! ones keep theirs, because foot can't reload its settings.

use crate::sys;
use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::process::Command;
use tenrin_core::appearance;
use tenrin_core::files;
use tenrin_core::paths::Paths;

pub const SIZES: [u32; 7] = [9, 10, 11, 12, 14, 16, 20];
const USUAL: u32 = 16;

#[derive(Debug, Serialize)]
pub struct ReloadResult {
    pub app: &'static str,
    /// "done", "skipped" or "failed"
    pub status: &'static str,
    pub detail: String,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub text_size: u32,
    pub sizes: [u32; 7],
    pub reloads: Vec<ReloadResult>,
}

/// The size chosen; 16 before any choice, or if the file says something else.
pub fn chosen(paths: &Paths) -> u32 {
    appearance::setting(paths, "text_size")
        .and_then(|v| v.parse().ok())
        .filter(|n| SIZES.contains(n))
        .unwrap_or(USUAL)
}

/// The size asked for: one of the seven, or "bigger" or "smaller" than now.
fn wanted(now: u32, asked: &str) -> Result<u32> {
    let at = SIZES.iter().position(|n| *n == now).unwrap_or(4);
    match asked {
        "bigger" => Ok(SIZES[(at + 1).min(SIZES.len() - 1)]),
        "smaller" => Ok(SIZES[at.saturating_sub(1)]),
        _ => match asked.parse() {
            Ok(n) if SIZES.contains(&n) => Ok(n),
            _ => bail!("choose one of 9, 10, 11, 12, 14, 16 or 20, or bigger or smaller"),
        },
    }
}

/// foot's lines for a size: the text, and a line in the same proportion as 14
/// on 20, in points (1 px is 0.75 points) so both grow on a scaled screen.
pub fn foot(size: u32) -> String {
    let points = |px: f64| px * 0.75;
    format!(
        "\n# The text size (`tenrin text-size`).\n[main]\nfont=JetBrains Mono:size={}\nline-height={}\n",
        points(f64::from(size)),
        points((f64::from(size) * 20.0 / 14.0).round())
    )
}

pub fn run(paths: &Paths, asked: Option<&str>, reload: bool) -> Result<Report> {
    let mut reloads = Vec::new();
    let mut size = chosen(paths);
    if let Some(asked) = asked {
        size = wanted(size, asked)?;
        appearance::set_setting(paths, "text_size", &size.to_string())
            .context("recording the size")?;
        files::write_if_changed(&paths.foot_text_size_file(), &foot(size))
            .context("writing foot text size")?;
        if reload {
            reloads.push(tell_apps(size));
        }
    }
    Ok(Report {
        text_size: size,
        sizes: SIZES,
        reloads,
    })
}

/// Other apps (GTK's, and Chromium) take the desktop's text scale: 1 at 14.
fn tell_apps(size: u32) -> ReloadResult {
    let scale = format!("{:.2}", f64::from(size) / f64::from(USUAL));
    let (status, detail) = if sys::which("gsettings").is_none() {
        ("skipped", "gsettings not installed".into())
    } else {
        match sys::run_quiet(Command::new("gsettings").args([
            "set",
            "org.gnome.desktop.interface",
            "text-scaling-factor",
            &scale,
        ])) {
            Ok(_) => ("done", format!("text scale set to {scale}")),
            Err(e) => ("failed", e),
        }
    };
    ReloadResult {
        app: "other apps",
        status,
        detail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_stop_at_the_ends() {
        assert_eq!(wanted(14, "bigger").unwrap(), 16);
        assert_eq!(wanted(14, "smaller").unwrap(), 12);
        assert_eq!(wanted(20, "bigger").unwrap(), 20);
        assert_eq!(wanted(9, "smaller").unwrap(), 9);
        assert_eq!(wanted(9, "20").unwrap(), 20);
        assert!(wanted(14, "13").is_err());
    }

    #[test]
    fn the_usual_size_is_foots_own_default() {
        let lines = foot(USUAL);
        assert!(lines.contains("size=12\n") && lines.contains("line-height=17.25\n"));
    }
}
