//! Both adapters against stand-in compositors, which give answers saved from
//! Hyprland 0.57.2 and Niri 26.04 in a VM.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::ops::ControlFlow;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tenrin_compositor::*;

const NIRI: &str = include_str!("saved/niri");
const HYPRLAND: &str = include_str!("saved/hyprland");
const HYPRLAND_NAMED: &str = include_str!("saved/hyprland-named");
const HYPRLAND_BINDS: &str = include_str!("saved/hyprland-binds");

/// An empty folder that goes when the test ends.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("tenrin-c-{}-{n}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Folder(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn serve(path: &Path, mut on: impl FnMut(UnixStream) + Send + 'static) {
    let listener = UnixListener::bind(path).unwrap();
    thread::spawn(move || listener.incoming().for_each(|s| on(s.unwrap())));
}

/// The saved answers, the requests made, and the event connections.
struct Fake {
    adapter: Arc<dyn CompositorAdapter>,
    answers: Arc<Mutex<String>>,
    asked: Arc<Mutex<Vec<String>>>,
    events: Receiver<UnixStream>,
    _folder: Folder,
}

impl Fake {
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }
    fn change(&self, from: &str, to: &str) {
        let mut answers = self.answers.lock().unwrap();
        assert!(answers.contains(from));
        *answers = answers.replace(from, to);
    }
}

fn hyprland(saved: &str, says: &'static str) -> Fake {
    let folder = Folder::new();
    let answers = Arc::new(Mutex::new(saved.to_string()));
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (a, q) = (answers.clone(), asked.clone());
    serve(&folder.0.join(".socket.sock"), move |mut s| {
        let mut buffer = [0; 4096];
        let n = s.read(&mut buffer).unwrap();
        let request = String::from_utf8_lossy(&buffer[..n]).into_owned();
        let answer = match request.as_str() {
            r if r.starts_with("[[BATCH]]") => a.lock().unwrap().clone(),
            "j/binds" => HYPRLAND_BINDS.into(),
            _ => says.into(),
        };
        q.lock().unwrap().push(request);
        s.write_all(answer.as_bytes()).unwrap();
    });
    let (send, events) = channel();
    serve(&folder.0.join(".socket2.sock"), move |s| {
        let _ = send.send(s);
    });
    Fake {
        adapter: Arc::new(Hyprland::at(&folder.0)),
        answers,
        asked,
        events,
        _folder: folder,
    }
}

fn niri(saved: &str, says: &'static str) -> Fake {
    let folder = Folder::new();
    let answers = Arc::new(Mutex::new(saved.to_string()));
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (send, events) = channel();
    let (a, q) = (answers.clone(), asked.clone());
    let path = folder.0.join("niri.sock");
    serve(&path, move |mut s| {
        let (a, q, send) = (a.clone(), q.clone(), send.clone());
        thread::spawn(move || {
            for request in BufReader::new(s.try_clone().unwrap()).lines() {
                let Ok(request) = request else { return };
                let name = request.trim_matches('"').to_string();
                let answer = match name.as_str() {
                    "EventStream" => "{\"Ok\":\"Handled\"}".into(),
                    "Outputs" | "Workspaces" | "Windows" => {
                        let start = format!("{{\"Ok\":{{\"{name}\"");
                        let saved = a.lock().unwrap();
                        let line = saved.lines().find(|l| l.starts_with(&start));
                        line.unwrap().to_string()
                    }
                    _ => says.into(),
                };
                q.lock().unwrap().push(request);
                writeln!(s, "{answer}").unwrap();
                if name == "EventStream" {
                    let _ = send.send(s);
                    return;
                }
            }
        });
    });
    Fake {
        adapter: Arc::new(Niri::at(path)),
        answers,
        asked,
        events,
        _folder: folder,
    }
}

const SOON: Duration = Duration::from_secs(5);

fn followed(fake: &Fake) -> Receiver<Update> {
    let (send, updates): (Sender<Update>, _) = channel();
    let adapter = fake.adapter.clone();
    thread::spawn(move || {
        adapter.follow(&mut |update| match send.send(update) {
            Ok(()) => ControlFlow::Continue(()),
            Err(_) => ControlFlow::Break(()),
        })
    });
    updates
}

fn desktop(updates: &Receiver<Update>) -> Desktop {
    match updates.recv_timeout(SOON).unwrap() {
        Update::Desktop(d) => d,
        lost => panic!("{lost:?}"),
    }
}

fn titles(d: &Desktop) -> Vec<&str> {
    d.windows.iter().map(|w| w.title.as_str()).collect()
}

#[test]
fn reads_the_same_desktop_from_both() {
    let of = |fake: Fake| fake.adapter.read().unwrap();
    for d in [of(hyprland(HYPRLAND, "ok")), of(niri(NIRI, ""))] {
        let screens: Vec<_> = d
            .outputs
            .iter()
            .map(|o| (o.name.as_str(), o.x, o.width, o.height, o.scale, o.focused))
            .collect();
        assert_eq!(
            screens,
            [
                ("Virtual-1", 0, 1920, 1080, 1.0, true),
                ("Virtual-2", 1920, 1280, 720, 1.5, false)
            ]
        );
        assert!(d
            .outputs
            .iter()
            .all(|o| (59_900..60_100).contains(&o.refresh_mhz)));

        let here = d.focused_workspace().unwrap();
        assert_eq!((here.number, &here.name), (Some(1), &None));
        assert_eq!(here.output.as_deref(), Some("Virtual-1"));
        assert_eq!(d.windows_on(&here.id).count(), 2);
        let shown = d.workspaces.iter().filter(|w| w.active).count();
        assert_eq!(shown, 2, "one on each screen");

        let on = d.windows.iter().find(|w| Some(w.id) == d.focused_window);
        let on = on.unwrap();
        assert_eq!((&*on.app_id, &*on.title), ("two", "Second window"));
        assert!(on.pid.is_some() && !on.floating);
    }
}

#[test]
fn hyprland_named_and_hidden_workspaces() {
    let fake = hyprland(HYPRLAND_NAMED, "ok");
    let d = fake.adapter.read().unwrap();
    assert_eq!(d.focused_window, None);
    let named = d.focused_workspace().unwrap().clone();
    assert_eq!(
        (named.number, named.name.as_deref()),
        (None, Some("it's \\ odd"))
    );
    let hidden = d.workspaces.iter().find(|w| w.hidden).unwrap().clone();
    assert_eq!(d.windows_on(&hidden.id).count(), 1);

    fake.asked();
    let go = |w: &Workspace| fake.adapter.act(&Action::FocusWorkspace(w.id.clone()));
    go(&named).unwrap();
    assert_eq!(
        fake.asked()[1],
        "dispatch hl.dsp.focus({ workspace = \"name:it\\039s \\092 odd\" })"
    );
    assert!(matches!(go(&hidden), Err(Error::Unsupported(_))));
}

#[test]
fn actions_use_each_compositors_own_words() {
    let fake = hyprland(HYPRLAND, "ok");
    let d = fake.adapter.read().unwrap();
    let window = d.focused_window.unwrap();
    fake.asked();
    let place = d.workspaces[1].id.clone();
    fake.adapter.act(&Action::FocusWorkspace(place)).unwrap();
    fake.adapter.act(&Action::FocusWindow(window)).unwrap();
    fake.adapter.act(&Action::CloseWindow(window)).unwrap();
    let asked = fake.asked();
    assert_eq!(asked[1], "dispatch hl.dsp.focus({ workspace = 2 })");
    let address = format!("window = \"address:0x{:x}\"", window.0);
    assert_eq!(asked[3], format!("dispatch hl.dsp.focus({{ {address} }})"));
    assert_eq!(
        asked[5],
        format!("dispatch hl.dsp.window.close({{ {address} }})")
    );

    let fake = niri(NIRI, "{\"Ok\":\"Handled\"}");
    let act = |a| fake.adapter.act(&a).unwrap();
    act(Action::FocusWorkspace(WorkspaceId("2".into())));
    act(Action::FocusWindow(WindowId(2)));
    act(Action::CloseWindow(WindowId(3)));
    let asked = fake.asked();
    let actions: Vec<_> = asked.iter().filter(|a| a.contains("Action")).collect();
    assert_eq!(
        actions,
        [
            r#"{"Action":{"FocusWorkspace":{"reference":{"Id":2}}}}"#,
            r#"{"Action":{"FocusWindow":{"id":2}}}"#,
            r#"{"Action":{"CloseWindow":{"id":3}}}"#
        ]
    );
}

#[test]
fn says_when_something_has_gone_or_is_refused() {
    for fake in [hyprland(HYPRLAND, "no"), niri(NIRI, "{\"Err\":\"no\"}")] {
        let d = fake.adapter.read().unwrap();
        fake.asked();
        let gone = fake.adapter.act(&Action::CloseWindow(WindowId(9)));
        assert!(matches!(gone, Err(Error::Gone)));
        let sent = fake.asked();
        assert!(!sent
            .iter()
            .any(|a| a.contains("dispatch") || a.contains("Action")));
        let refused = fake
            .adapter
            .act(&Action::CloseWindow(d.focused_window.unwrap()));
        assert!(matches!(refused, Err(Error::Refused(why)) if why == "no"));
    }
}

#[test]
fn shortcuts() {
    let binds = hyprland(HYPRLAND, "ok").adapter.shortcuts().unwrap();
    assert_eq!(binds[0].key, "RETURN");
    assert_eq!(binds[0].modifiers, [Modifier::Super]);
    assert_eq!(binds[0].description.as_deref(), Some("Terminal"));
    assert_eq!(binds[1].modifiers, [Modifier::Super, Modifier::Shift]);
    assert!(binds[2].mouse && binds[2].mode.is_none());
    let none = niri(NIRI, "").adapter.shortcuts();
    assert!(matches!(none, Err(Error::Unsupported(_))));
}

/// The part a bar depends on: hears changes, joins bursts, ignores what
/// doesn't matter, and comes back right after the connection drops.
fn follows(fake: Fake, matters: &str, ignored: &str) {
    let updates = followed(&fake);
    assert!(titles(&desktop(&updates)).contains(&"First window"));
    let mut events = fake.events.recv_timeout(SOON).unwrap();

    // A burst, cut in the middle of a line, is one change.
    fake.change("First window", "Renamed");
    let burst = matters.repeat(5);
    let (a, b) = burst.split_at(burst.len() - 4);
    fake.asked();
    events.write_all(a.as_bytes()).unwrap();
    thread::sleep(Duration::from_millis(25));
    events.write_all(b.as_bytes()).unwrap();
    assert!(titles(&desktop(&updates)).contains(&"Renamed"));
    thread::sleep(Duration::from_millis(100));

    // Nothing changed, or nothing that matters: silence.
    events.write_all(matters.as_bytes()).unwrap();
    thread::sleep(Duration::from_millis(100));
    fake.asked();
    events.write_all(ignored.as_bytes()).unwrap();
    thread::sleep(Duration::from_millis(100));
    assert!(fake.asked().is_empty(), "looked for no reason");
    assert!(updates.try_recv().is_err());

    // A change while disconnected is there on return, with no event for it.
    fake.change("Renamed", "While away");
    drop(events);
    let lost = updates.recv_timeout(SOON).unwrap();
    assert!(matches!(lost, Update::Lost { tries: 1, .. }), "{lost:?}");
    assert!(titles(&desktop(&updates)).contains(&"While away"));
    let mut events = fake.events.recv_timeout(SOON).unwrap();
    fake.change("While away", "Back");
    events.write_all(matters.as_bytes()).unwrap();
    assert!(titles(&desktop(&updates)).contains(&"Back"));
}

#[test]
fn hyprland_follows() {
    follows(
        hyprland(HYPRLAND, "ok"),
        "windowtitlev2>>1,x\n",
        "openlayer>>bar\n",
    );
}

#[test]
fn niri_follows() {
    follows(
        niri(NIRI, ""),
        "{\"WindowClosed\":{\"id\":4}}\n",
        "{\"CastsChanged\":{\"casts\":[]}}\n",
    );
}

#[test]
fn keeps_trying_until_told_to_stop() {
    let started = Instant::now();
    let mut seen = Vec::new();
    Niri::at("/nonexistent/niri.sock").follow(&mut |update| {
        if let Update::Lost { tries, .. } = update {
            seen.push(tries);
        }
        if seen.len() == 3 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    assert_eq!(seen, [1, 2, 3]);
    assert!(started.elapsed() >= Duration::from_millis(300));
}
