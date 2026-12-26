use crate::{wire, Action, CompositorAdapter, Desktop, Error, Modifier, Result, Update};
use crate::{Output, Shortcut, Window, WindowId, Workspace, WorkspaceId};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::ffi::OsString;
use std::io::{BufReader, Read, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

/// Hyprland, through the two sockets in its run folder.
pub struct Hyprland {
    folder: PathBuf,
}

/// Events that never change a [`Desktop`]. Anything new is taken to matter,
/// which costs one extra look.
const IGNORED: [&[u8]; 8] = [
    b"activelayout",
    b"openlayer",
    b"closelayer",
    b"submap",
    b"screencast",
    b"screencastv2",
    b"bell",
    b"urgent",
];

/// Hyprland's modifier bits, in the order Tenrin writes them.
const MODIFIERS: [(u32, Modifier); 8] = [
    (64, Modifier::Super),
    (1, Modifier::Shift),
    (4, Modifier::Ctrl),
    (8, Modifier::Alt),
    (2, Modifier::Caps),
    (16, Modifier::Mod2),
    (32, Modifier::Mod3),
    (128, Modifier::Mod5),
];

impl Hyprland {
    /// `folder` holds `.socket.sock` and `.socket2.sock`.
    pub fn at(folder: impl AsRef<Path>) -> Self {
        Self {
            folder: folder.as_ref().into(),
        }
    }

    pub(crate) fn from_env(var: &dyn Fn(&str) -> Option<OsString>) -> Option<Self> {
        let run = PathBuf::from(var("XDG_RUNTIME_DIR")?);
        let instance = var("HYPRLAND_INSTANCE_SIGNATURE")?;
        Some(Self::at(run.join("hypr").join(instance)))
    }

    /// Hyprland answers one request on each connection, then hangs up.
    fn ask(&self, request: &str) -> Result<String> {
        let mut stream = wire::connect(&self.folder.join(".socket.sock"))?;
        stream.write_all(request.as_bytes())?;
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer)?;
        Ok(String::from_utf8_lossy(&answer).into_owned())
    }
}

impl CompositorAdapter for Hyprland {
    fn name(&self) -> &'static str {
        "Hyprland"
    }

    fn read(&self) -> Result<Desktop> {
        // Asked together, so all four describe the same moment.
        parse(&self.ask("[[BATCH]]j/monitors;j/workspaces;j/clients;j/activewindow")?)
    }

    fn act(&self, action: &Action) -> Result<()> {
        let desktop = self.read()?;
        crate::check(&desktop, action)?;
        let answer = self.ask(&format!("dispatch {}", dispatcher(&desktop, action)?))?;
        match answer.trim() {
            "ok" => Ok(()),
            why => Err(Error::Refused(why.into())),
        }
    }

    fn shortcuts(&self) -> Result<Vec<Shortcut>> {
        let binds: Vec<RawBind> = serde_json::from_str(&self.ask("j/binds")?)?;
        Ok(binds.into_iter().map(Shortcut::from).collect())
    }

    fn follow(&self, on: &mut dyn FnMut(Update) -> ControlFlow<()>) {
        let source = wire::Source {
            open: &|| {
                Ok(BufReader::new(wire::connect(
                    &self.folder.join(".socket2.sock"),
                )?))
            },
            matters: &matters,
            read: &|| self.read(),
        };
        wire::follow(source, on)
    }
}

/// Events look like `workspacev2>>7,7`.
fn matters(line: &[u8]) -> bool {
    let end = line.iter().position(|b| *b == b'>').unwrap_or(line.len());
    !IGNORED.contains(&&line[..end])
}

/// The action in Hyprland's Lua.
fn dispatcher(desktop: &Desktop, action: &Action) -> Result<String> {
    Ok(match action {
        Action::FocusWindow(id) => {
            format!("hl.dsp.focus({{ window = \"address:0x{:x}\" }})", id.0)
        }
        Action::CloseWindow(id) => {
            format!(
                "hl.dsp.window.close({{ window = \"address:0x{:x}\" }})",
                id.0
            )
        }
        Action::FocusWorkspace(id) => {
            let workspace = desktop.workspaces.iter().find(|w| w.id == *id);
            match workspace.ok_or(Error::Gone)? {
                Workspace { hidden: true, .. } => {
                    return Err(Error::Unsupported(
                        "a hidden workspace can't be the one in use",
                    ))
                }
                Workspace {
                    number: Some(n), ..
                } => format!("hl.dsp.focus({{ workspace = {n} }})"),
                Workspace { name, .. } => format!(
                    "hl.dsp.focus({{ workspace = {} }})",
                    lua_text(&format!("name:{}", name.as_deref().unwrap_or(&id.0)))
                ),
            }
        }
    })
}

/// Text safe to put in Lua: a workspace's name can hold anything. Every byte
/// that isn't a plain letter or number is written as its code.
fn lua_text(text: &str) -> String {
    let mut out = String::from("\"");
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b == b':' || b == b' ' {
            out.push(b as char);
        } else {
            out.push_str(&format!("\\{b:03}"));
        }
    }
    out.push('"');
    out
}

#[derive(Deserialize)]
struct RawMonitor {
    name: String,
    make: String,
    model: String,
    width: u32,
    height: u32,
    #[serde(rename = "refreshRate")]
    refresh: f64,
    x: i32,
    y: i32,
    scale: f64,
    transform: u32,
    focused: bool,
    #[serde(rename = "activeWorkspace")]
    active: RawPlace,
}

/// A workspace as windows and screens mention it.
#[derive(Deserialize)]
struct RawPlace {
    address: String,
}

#[derive(Deserialize)]
struct RawWorkspace {
    address: String,
    /// Missing for named and hidden ones.
    id: Option<i64>,
    name: String,
    monitor: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct RawClient {
    address: String,
    mapped: bool,
    class: String,
    title: String,
    pid: i64,
    floating: bool,
    workspace: RawPlace,
}

#[derive(Deserialize)]
struct RawFocus {
    /// Missing when no window has focus.
    address: Option<String>,
}

#[derive(Deserialize)]
struct RawBind {
    modmask: u32,
    key: String,
    keycode: u32,
    mouse: bool,
    submap: String,
    description: String,
}

impl From<RawBind> for Shortcut {
    fn from(b: RawBind) -> Self {
        let key = if b.key.is_empty() {
            format!("code:{}", b.keycode)
        } else {
            b.key
        };
        Shortcut {
            modifiers: MODIFIERS
                .iter()
                .filter(|(bit, _)| b.modmask & bit != 0)
                .map(|(_, m)| *m)
                .collect(),
            key,
            description: Some(b.description).filter(|d| !d.trim().is_empty()),
            mode: Some(b.submap).filter(|s| !s.is_empty()),
            mouse: b.mouse,
        }
    }
}

fn window_id(address: &str) -> Result<WindowId> {
    u64::from_str_radix(address.trim_start_matches("0x"), 16)
        .map(WindowId)
        .map_err(|_| Error::Reply(format!("a window called {address:?}")))
}

fn parse(answers: &str) -> Result<Desktop> {
    let mut answers = serde_json::Deserializer::from_str(answers);
    fn next<T: DeserializeOwned>(
        from: &mut serde_json::Deserializer<serde_json::de::StrRead>,
    ) -> Result<T> {
        Ok(T::deserialize(from)?)
    }
    let monitors: Vec<RawMonitor> = next(&mut answers)?;
    let workspaces: Vec<RawWorkspace> = next(&mut answers)?;
    let clients: Vec<RawClient> = next(&mut answers)?;
    let focus: RawFocus = next(&mut answers)?;

    let workspaces = workspaces
        .into_iter()
        .map(|w| {
            let showing_on = monitors.iter().find(|m| m.active.address == w.address);
            let number = w.id.and_then(|id| u32::try_from(id).ok());
            Workspace {
                active: showing_on.is_some(),
                focused: showing_on.is_some_and(|m| m.focused),
                hidden: w.kind == "special",
                name: (number.map(|n| n.to_string()) != Some(w.name.clone())).then_some(w.name),
                number,
                output: Some(w.monitor).filter(|m| !m.is_empty()),
                id: WorkspaceId(w.address),
            }
        })
        .collect();
    let windows = clients
        .into_iter()
        .filter(|c| c.mapped)
        .map(|c| {
            Ok(Window {
                id: window_id(&c.address)?,
                app_id: c.class,
                title: c.title,
                pid: u32::try_from(c.pid).ok(),
                workspace: Some(WorkspaceId(c.workspace.address)),
                floating: c.floating,
            })
        })
        .collect::<Result<_>>()?;
    let outputs = monitors
        .into_iter()
        .map(|m| {
            // Odd turns are quarter turns, which swap the sides.
            let (w, h) = match m.transform % 2 {
                0 => (m.width, m.height),
                _ => (m.height, m.width),
            };
            let size = |side: u32| (f64::from(side) / m.scale).round() as u32;
            Output {
                width: size(w),
                height: size(h),
                name: m.name,
                make: m.make,
                model: m.model,
                x: m.x,
                y: m.y,
                scale: m.scale,
                refresh_mhz: (m.refresh * 1000.0).round() as u32,
                focused: m.focused,
            }
        })
        .collect();
    Ok(Desktop {
        outputs,
        workspaces,
        windows,
        focused_window: focus.address.as_deref().map(window_id).transpose()?,
    }
    .sorted())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_run_lua() {
        assert_eq!(lua_text("name:web 2"), "\"name:web 2\"");
        assert_eq!(lua_text("a\"\\\n"), "\"a\\034\\092\\010\"");
        assert_eq!(lua_text("é"), "\"\\195\\169\"");
    }

    #[test]
    fn only_some_events_matter() {
        assert!(matters(b"workspacev2>>7,7\n"));
        assert!(matters(b"somethingnew>>\n"));
        assert!(!matters(b"openlayer>>bar\n"));
    }
}
