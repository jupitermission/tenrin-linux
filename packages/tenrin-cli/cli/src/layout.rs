//! `tenrin layout`: Tenrin's scrolling-only desktop layout and column stacking.
//!
//! Workspaces always use Hyprland's scrolling layout (configured in
//! config/hypr/layouts.lua). `tenrin layout stack` stacks or unstacks the
//! focused window with its neighbour, the same action as Super + Shift + L.

use crate::sys;
use anyhow::{bail, Context, Result};
use clap::ValueEnum;
use serde::Serialize;
use std::process::Command;
use tenrin_core::paths::Paths;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    /// Report the scrolling layout.
    Scrolling,
    /// Stack or unstack the focused window on the current scrolling workspace.
    Stack,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub workspace: u32,
    pub layout: String,
}

/// What to ask Hyprland for.
fn request(choice: Choice) -> Option<&'static str> {
    match choice {
        Choice::Stack => Some("tenrin_layouts.stack()"),
        Choice::Scrolling => None,
    }
}

/// Show a workspace's layout (`scrolling`), or stack/unstack windows in place.
pub fn run(_paths: &Paths, choice: Option<Choice>, workspace: Option<u32>) -> Result<Report> {
    if choice == Some(Choice::Stack) && workspace.is_some() {
        bail!("Stack windows on the workspace in use");
    }
    let workspace = match workspace {
        Some(id) => id,
        None => in_use()?,
    };
    if let Some(eval) = choice.and_then(request) {
        let out = sys::output(Command::new("hyprctl").args(["eval", eval]))?;
        // hyprctl answers "ok", or the error, and exits 0 for both.
        if out.trim() != "ok" {
            bail!("Hyprland didn't change the layout: {}", out.trim());
        }
    }
    Ok(Report {
        workspace,
        layout: "scrolling".into(),
    })
}

fn in_use() -> Result<u32> {
    let out = sys::output(Command::new("hyprctl").args(["activeworkspace", "-j"]))?;
    let answer: serde_json::Value =
        serde_json::from_str(&out).context("asking Hyprland for the workspace in use")?;
    answer["id"]
        .as_u64()
        .and_then(|id| u32::try_from(id).ok())
        .context("the workspace in use has no number, so it has no layout of its own")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyprland_is_asked_only_for_stack() {
        assert_eq!(request(Choice::Stack), Some("tenrin_layouts.stack()"));
        assert_eq!(request(Choice::Scrolling), None);
    }
}
