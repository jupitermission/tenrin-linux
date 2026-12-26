use crate::{wire, Action, CompositorAdapter, Desktop, Error, Result, Update};
use crate::{Output, Shortcut, Window, WindowId, Workspace, WorkspaceId};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Write};
use std::ops::ControlFlow;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

/// Niri, through the socket named in `NIRI_SOCKET`.
pub struct Niri {
    socket: PathBuf,
}

/// Events that never change a [`Desktop`]. Anything new is taken to matter,
/// which costs one extra look.
const IGNORED: [&str; 12] = [
    "CastStartedOrChanged",
    "CastStopped",
    "CastsChanged",
    "KeyboardLayoutSwitched",
    "KeyboardLayoutsChanged",
    "OverviewOpenedOrClosed",
    "ScreenshotCaptured",
    "TouchpadToggled",
    "WindowFocusTimestampChanged",
    "WindowLayoutsChanged",
    "WindowUrgencyChanged",
    "WorkspaceUrgencyChanged",
];

impl Niri {
    pub fn at(socket: impl AsRef<Path>) -> Self {
        Self {
            socket: socket.as_ref().into(),
        }
    }

    pub(crate) fn from_env(var: &dyn Fn(&str) -> Option<OsString>) -> Option<Self> {
        Some(Self::at(PathBuf::from(var("NIRI_SOCKET")?)))
    }

    fn open(&self) -> Result<BufReader<UnixStream>> {
        Ok(BufReader::new(wire::connect(&self.socket)?))
    }
}

/// Ask one thing. A connection takes as many as you like, one line each.
fn ask(socket: &mut BufReader<UnixStream>, request: &Value) -> Result<Value> {
    socket
        .get_mut()
        .write_all(format!("{request}\n").as_bytes())?;
    let mut line = String::new();
    if socket.read_line(&mut line)? == 0 {
        return Err(Error::Io(io::ErrorKind::UnexpectedEof.into()));
    }
    #[derive(Deserialize)]
    enum Reply {
        Ok(Value),
        Err(String),
    }
    match serde_json::from_str(&line)? {
        Reply::Ok(answer) => Ok(answer),
        Reply::Err(why) => Err(Error::Refused(why)),
    }
}

/// The answer to `"Windows"` comes as `{"Windows": ...}`.
fn get<T: DeserializeOwned>(socket: &mut BufReader<UnixStream>, what: &str) -> Result<T> {
    let mut answer = ask(socket, &json!(what))?;
    let inside = answer
        .get_mut(what)
        .ok_or_else(|| Error::Reply(format!("no {what} in the answer")))?;
    Ok(serde_json::from_value(inside.take())?)
}

impl CompositorAdapter for Niri {
    fn name(&self) -> &'static str {
        "Niri"
    }

    fn read(&self) -> Result<Desktop> {
        let mut socket = self.open()?;
        Ok(join(
            get(&mut socket, "Outputs")?,
            get(&mut socket, "Workspaces")?,
            get(&mut socket, "Windows")?,
        ))
    }

    fn act(&self, action: &Action) -> Result<()> {
        crate::check(&self.read()?, action)?;
        let action = match action {
            Action::FocusWorkspace(id) => {
                let id: u64 = id.0.parse().map_err(|_| Error::Gone)?;
                json!({ "FocusWorkspace": { "reference": { "Id": id } } })
            }
            Action::FocusWindow(id) => json!({ "FocusWindow": { "id": id.0 } }),
            Action::CloseWindow(id) => json!({ "CloseWindow": { "id": id.0 } }),
        };
        ask(&mut self.open()?, &json!({ "Action": action })).map(|_| ())
    }

    fn shortcuts(&self) -> Result<Vec<Shortcut>> {
        Err(Error::Unsupported("Niri doesn't share its shortcuts"))
    }

    fn follow(&self, on: &mut dyn FnMut(Update) -> ControlFlow<()>) {
        let source = wire::Source {
            open: &|| {
                let mut socket = self.open()?;
                ask(&mut socket, &json!("EventStream"))?;
                Ok(socket)
            },
            matters: &matters,
            read: &|| self.read(),
        };
        wire::follow(source, on)
    }
}

/// Events look like `{"WindowClosed":{"id":4}}`.
fn matters(line: &[u8]) -> bool {
    let name = line.split(|b| *b == b'"').nth(1).unwrap_or_default();
    !IGNORED.iter().any(|i| i.as_bytes() == name)
}

#[derive(Deserialize)]
struct RawOutput {
    name: String,
    make: String,
    model: String,
    modes: Vec<RawMode>,
    current_mode: Option<usize>,
    /// Missing when the screen is switched off.
    logical: Option<RawLogical>,
}

#[derive(Deserialize)]
struct RawMode {
    refresh_rate: u32,
}

#[derive(Deserialize)]
struct RawLogical {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    scale: f64,
}

#[derive(Deserialize)]
struct RawWorkspace {
    id: u64,
    idx: u32,
    name: Option<String>,
    output: Option<String>,
    is_active: bool,
    is_focused: bool,
}

#[derive(Deserialize)]
struct RawWindow {
    id: u64,
    title: Option<String>,
    app_id: Option<String>,
    pid: Option<i64>,
    workspace_id: Option<u64>,
    is_focused: bool,
    is_floating: bool,
}

fn join(
    outputs: HashMap<String, RawOutput>,
    workspaces: Vec<RawWorkspace>,
    windows: Vec<RawWindow>,
) -> Desktop {
    let in_use = workspaces
        .iter()
        .find(|w| w.is_focused)
        .and_then(|w| w.output.clone());
    let outputs = outputs
        .into_values()
        .filter_map(|o| {
            let place = o.logical?;
            let mode = o.current_mode.and_then(|i| o.modes.get(i));
            Some(Output {
                focused: in_use.as_ref() == Some(&o.name),
                name: o.name,
                make: o.make,
                model: o.model,
                x: place.x,
                y: place.y,
                width: place.width,
                height: place.height,
                scale: place.scale,
                refresh_mhz: mode.map_or(0, |m| m.refresh_rate),
            })
        })
        .collect();
    let focused_window = windows.iter().find(|w| w.is_focused);
    Desktop {
        outputs,
        focused_window: focused_window.map(|w| WindowId(w.id)),
        workspaces: workspaces
            .into_iter()
            .map(|w| Workspace {
                id: WorkspaceId(w.id.to_string()),
                number: Some(w.idx),
                name: w.name,
                output: w.output,
                active: w.is_active,
                focused: w.is_focused,
                hidden: false,
            })
            .collect(),
        windows: windows
            .into_iter()
            .map(|w| Window {
                id: WindowId(w.id),
                app_id: w.app_id.unwrap_or_default(),
                title: w.title.unwrap_or_default(),
                pid: w.pid.and_then(|p| u32::try_from(p).ok()),
                workspace: w.workspace_id.map(|id| WorkspaceId(id.to_string())),
                floating: w.is_floating,
            })
            .collect(),
    }
    .sorted()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_some_events_matter() {
        assert!(matters(br#"{"WindowClosed":{"id":4}}"#));
        assert!(matters(br#"{"SomethingNew":{}}"#));
        assert!(!matters(br#"{"CastsChanged":{"casts":[]}}"#));
    }
}
