//! One way for Tenrin's programs to talk to the compositor, the program that
//! draws windows and looks after workspaces. It speaks to Hyprland and Niri.
//!
//! - [`CompositorAdapter::read`] says what is there now.
//! - [`CompositorAdapter::follow`] says so again each time it changes, and
//!   reconnects by itself.
//! - [`CompositorAdapter::act`] focuses or closes something.
//! - [`CompositorAdapter::shortcuts`] lists the shortcuts, where it can.
//!
//! Window positions are left out, because Niri doesn't report them. A change
//! to a screen's scale alone may not be noticed until something else changes;
//! a program that draws gets its scale from Wayland.

mod error;
mod hyprland;
mod niri;
mod wire;

pub use error::{Error, Result};
pub use hyprland::Hyprland;
pub use niri::Niri;

use serde::Serialize;
use std::ffi::OsString;
use std::ops::ControlFlow;

/// A window's name for itself. Only good for the compositor that gave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct WindowId(pub u64);

/// A workspace's name for itself. Only good for the compositor that gave it:
/// show people `number` or `name` instead.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct WorkspaceId(pub String);

/// Everything on the desktop at one moment.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Desktop {
    /// Screens in use, from left to right.
    pub outputs: Vec<Output>,
    /// Workspaces by screen, then number. Named ones without a number come last.
    pub workspaces: Vec<Workspace>,
    pub windows: Vec<Window>,
    /// The window that gets what you type, if a window does.
    pub focused_window: Option<WindowId>,
}

impl Desktop {
    pub fn focused_workspace(&self) -> Option<&Workspace> {
        self.workspaces.iter().find(|w| w.focused)
    }

    pub fn windows_on<'a>(&'a self, id: &'a WorkspaceId) -> impl Iterator<Item = &'a Window> {
        self.windows
            .iter()
            .filter(move |w| w.workspace.as_ref() == Some(id))
    }

    /// The same order whichever compositor it came from.
    fn sorted(mut self) -> Self {
        self.outputs
            .sort_by(|a, b| (a.x, a.y, &a.name).cmp(&(b.x, b.y, &b.name)));
        let place = |name: &Option<String>| {
            self.outputs
                .iter()
                .position(|o| Some(&o.name) == name.as_ref())
                .unwrap_or(usize::MAX)
        };
        self.workspaces.sort_by_cached_key(|w| {
            (
                place(&w.output),
                w.number.unwrap_or(u32::MAX),
                w.name.clone(),
            )
        });
        self.windows.sort_by_key(|w| w.id);
        self
    }
}

/// A screen.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Output {
    /// The connector, such as `eDP-1`.
    pub name: String,
    pub make: String,
    pub model: String,
    /// Place and size on the desktop, after scaling and turning.
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    /// Thousandths of a hertz: 60000 is 60 Hz.
    pub refresh_mhz: u32,
    pub focused: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Workspace {
    pub id: WorkspaceId,
    /// What to call it. Hyprland numbers across every screen, Niri from 1 on
    /// each screen, where the numbers move up when one goes.
    pub number: Option<u32>,
    /// Set only when someone named it.
    pub name: Option<String>,
    pub output: Option<String>,
    /// Showing on its screen.
    pub active: bool,
    /// Showing on the screen in use. At most one is.
    pub focused: bool,
    /// Where Hyprland keeps windows tucked out of sight. A bar leaves it out.
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Window {
    pub id: WindowId,
    pub app_id: String,
    pub title: String,
    pub pid: Option<u32>,
    pub workspace: Option<WorkspaceId>,
    pub floating: bool,
}

/// Something to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    FocusWorkspace(WorkspaceId),
    FocusWindow(WindowId),
    /// Asks the window to close. An app may still ask about unsaved work.
    CloseWindow(WindowId),
}

/// One keyboard or mouse shortcut, as the compositor spells it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Shortcut {
    pub modifiers: Vec<Modifier>,
    /// A key's name such as `Return`, or `code:10` when bound by number.
    pub key: String,
    pub description: Option<String>,
    /// The set of shortcuts it belongs to, when that isn't the usual one.
    pub mode: Option<String>,
    pub mouse: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Modifier {
    Super,
    Shift,
    Ctrl,
    Alt,
    Caps,
    Mod2,
    Mod3,
    Mod5,
}

/// What [`CompositorAdapter::follow`] passes on.
#[derive(Debug)]
pub enum Update {
    /// The whole desktop, after a change. Also sent first, and after each
    /// reconnection.
    Desktop(Desktop),
    /// The connection dropped. It keeps trying; this comes again each time a
    /// try fails, with how many have.
    Lost { tries: u32, why: Error },
}

/// What every compositor Tenrin runs on can do.
pub trait CompositorAdapter: Send + Sync {
    /// `Hyprland` or `Niri`.
    fn name(&self) -> &'static str;

    /// What is on the desktop now.
    fn read(&self) -> Result<Desktop>;

    /// Do something. A window or workspace that has gone is an error.
    fn act(&self, action: &Action) -> Result<()>;

    /// Every shortcut bound now, or [`Error::Unsupported`].
    fn shortcuts(&self) -> Result<Vec<Shortcut>>;

    /// Calls `on` with the desktop now and after each change, until `on`
    /// returns `Break`. It waits in between, so give it a thread of its own.
    /// Changes close together arrive as one.
    fn follow(&self, on: &mut dyn FnMut(Update) -> ControlFlow<()>);
}

/// The compositor this program is running under.
pub fn detect() -> Result<Box<dyn CompositorAdapter>> {
    detect_from(&|name| std::env::var_os(name).filter(|v| !v.is_empty()))
}

/// Both can be set when one compositor runs in a window of the other, so
/// `XDG_CURRENT_DESKTOP` settles it.
fn detect_from(var: &dyn Fn(&str) -> Option<OsString>) -> Result<Box<dyn CompositorAdapter>> {
    let niri = Niri::from_env(var);
    let hyprland = Hyprland::from_env(var);
    let says_niri = var("XDG_CURRENT_DESKTOP")
        .is_some_and(|d| d.to_string_lossy().to_lowercase().contains("niri"));
    match (hyprland, niri) {
        (Some(_), Some(n)) if says_niri => Ok(Box::new(n)),
        (Some(h), _) => Ok(Box::new(h)),
        (None, Some(n)) => Ok(Box::new(n)),
        (None, None) => Err(Error::NotRunning),
    }
}

/// Neither compositor reliably objects to a window or workspace that has gone.
fn check(desktop: &Desktop, action: &Action) -> Result<()> {
    let there = match action {
        Action::FocusWorkspace(id) => desktop.workspaces.iter().any(|w| w.id == *id),
        Action::FocusWindow(id) | Action::CloseWindow(id) => {
            desktop.windows.iter().any(|w| w.id == *id)
        }
    };
    if there {
        Ok(())
    } else {
        Err(Error::Gone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(vars: &[(&str, &str)]) -> Option<&'static str> {
        let get = |name: &str| {
            vars.iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| OsString::from(v))
        };
        detect_from(&get).ok().map(|c| c.name())
    }

    #[test]
    fn picks_the_compositor_in_use() {
        let hypr = ("HYPRLAND_INSTANCE_SIGNATURE", "abc");
        let run = ("XDG_RUNTIME_DIR", "/run/user/1000");
        let niri = ("NIRI_SOCKET", "/run/user/1000/niri.sock");
        assert_eq!(found(&[]), None);
        assert_eq!(found(&[hypr]), None);
        assert_eq!(found(&[hypr, run]), Some("Hyprland"));
        assert_eq!(found(&[niri]), Some("Niri"));
        let both = [hypr, run, niri];
        assert_eq!(found(&both), Some("Hyprland"));
        let inside_niri = [hypr, run, niri, ("XDG_CURRENT_DESKTOP", "niri")];
        assert_eq!(found(&inside_niri), Some("Niri"));
    }
}
