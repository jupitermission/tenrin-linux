//! The screens' real hands. They belong to an ordinary user: whatever needs
//! root is asked of the root half, through sudo.
use crate::{
    choose, keep_in_memory, no_crash_dumps,
    screens::{self, wake, Answers, Backend, News},
    secure_boot_off,
    settings::Secret,
    worker::Request,
    Choices, Progress,
};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use std::{
    fs,
    io::{Read, Write},
    os::unix::process::CommandExt,
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{channel, Receiver, Sender},
    thread,
    time::Duration,
};

const PROGRAM: &str = "/usr/bin/tenrin-installer";
const LIVE_DIR: &str = "/run/tenrin-live";
const LIVE_KEYBOARD: &str = "keyboard.lua";

pub(crate) fn run() -> Result<bool> {
    no_crash_dumps()?;
    screens::run(&mut Live { to_root: None })
}

#[derive(Default)]
struct Live {
    /// Kept open after an install: the word to restart goes down it.
    to_root: Option<ChildStdin>,
}

fn as_root(args: &[&str]) -> Command {
    let mut c = Command::new("/usr/bin/sudo");
    c.args(["-n", PROGRAM])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Away from this terminal: closing its window doesn't end an install, and
    // sudo can't take the keys typed here.
    unsafe {
        c.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    c
}

/// Hyprland says "ok", or what was wrong, and ends well either way.
fn hyprland(args: &[&str]) -> Result<String> {
    let out = Command::new("/usr/bin/hyprctl")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .context("Could not ask Hyprland")?;
    let said = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    ensure!(out.status.success(), "Hyprland said: {said}");
    Ok(said)
}

#[derive(Deserialize)]
struct Devices {
    keyboards: Vec<Device>,
}
#[derive(Deserialize)]
struct Device {
    name: String,
    layout: String,
    variant: String,
}
/// Whether every real keyboard has the layout now. Keyboards that programs make
/// for themselves are left out.
fn all_have(devices: &str, layout: &str) -> Result<bool> {
    let devices = serde_json::from_str::<Devices>(devices)
        .context("Hyprland's list of keyboards made no sense")?;
    let mut real = devices
        .keyboards
        .iter()
        .filter(|k| !k.name.starts_with("hl-virtual-keyboard"))
        .peekable();
    Ok(real.peek().is_some() && real.all(|k| k.layout == layout && k.variant.is_empty()))
}
fn hyprland_layout(layout: &str) -> String {
    format!("hl.config({{ input = {{ kb_layout = \"{layout}\", kb_variant = \"\" }} }})")
}

/// Keeps the chosen live keyboard across Hyprland reloads (such as switching
/// dark and light) until restart, without editing the user's custom.lua.
fn save_live_keyboard(dir: &Path, layout: &str) -> Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    let contents = format!(
        "-- Written by Tenrin's installer for this live session; gone on restart.\n{}\n",
        hyprland_layout(layout)
    );
    let path = dir.join(LIVE_KEYBOARD);
    let temp = dir.join(format!("{LIVE_KEYBOARD}.tmp.{}", std::process::id()));
    fs::write(&temp, contents).with_context(|| format!("Could not write {}", temp.display()))?;
    if let Err(error) = fs::rename(&temp, &path) {
        let _ = fs::remove_file(&temp);
        return Err(error).with_context(|| format!("Could not update {}", path.display()));
    }
    Ok(())
}

fn read_live_keyboard(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join(LIVE_KEYBOARD)).ok()?;
    let after = text.split("kb_layout = \"").nth(1)?;
    let layout = after.split('"').next()?;
    crate::settings::console_name(layout).ok()?;
    Some(layout.to_owned())
}

impl Backend for Live {
    fn refusal(&self) -> Option<String> {
        secure_boot_off().err().map(|error| format!("{error:#}"))
    }

    fn ask_keyboard_when_refused(&self) -> bool {
        Path::new(LIVE_DIR).is_dir()
    }

    fn current_keyboard(&self) -> Option<String> {
        read_live_keyboard(Path::new(LIVE_DIR))
    }

    fn set_keyboard(&mut self, layout: &str) -> Result<()> {
        // From the list here, never typed, but it goes into a command.
        crate::settings::console_name(layout)?;
        if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
            let out = as_root(&["keyboard", layout])
                .output()
                .context("Could not start sudo")?;
            let said = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            ensure!(out.status.success(), "{said}");
            save_live_keyboard(Path::new(LIVE_DIR), layout)?;
            return Ok(());
        }
        let said = hyprland(&["eval", &hyprland_layout(layout)])?;
        ensure!(said == "ok", "Hyprland said: {said}");
        // It said yes. Look that it did it, as a password depends on it.
        let mut applied = false;
        for _ in 0..20 {
            if all_have(&hyprland(&["devices", "-j"])?, layout)? {
                applied = true;
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        ensure!(applied, "Hyprland still has the old layout");
        save_live_keyboard(Path::new(LIVE_DIR), layout)?;
        // Best-effort: keep text consoles (Ctrl + Alt + F2) in step too.
        let _ = as_root(&["keyboard", layout]).output();
        Ok(())
    }

    fn choices(&mut self) -> Result<Choices> {
        // Give a disk just plugged in a moment to be looked at. Not needed for
        // safety: the root half looks again for itself.
        let _ = crate::command("udevadm", &["settle", "--timeout=5"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        choose::choices()
    }

    fn install(&mut self, answers: &Answers, password: Secret) -> Result<Receiver<News>> {
        let request = Request::new(answers, password.bytes().len());
        let mut line = serde_json::to_vec(&request)?;
        line.push(b'\n');
        let mut child = as_root(&["install"])
            .stdin(Stdio::piped())
            .spawn()
            .context("Could not start sudo")?;
        let mut to_root = child.stdin.take().context("No way to send the answers")?;
        // If this fails it has ended already, and what it said tells why.
        let _ = to_root
            .write_all(&line)
            .and_then(|()| to_root.write_all(password.bytes()));
        self.to_root = Some(to_root);
        let (sender, receiver) = channel();
        thread::spawn(move || listen(child, &sender));
        Ok(receiver)
    }

    fn restart(&mut self) -> Result<bool> {
        let to_root = self.to_root.as_mut().context("The installer has gone")?;
        to_root
            .write_all(b"restart\n")
            .context("The installer has gone")?;
        Ok(false)
    }

    fn banner(&self) -> Option<&'static str> {
        None
    }
}

/// Reads one newline-terminated line byte-by-byte so any raw secret bytes
/// following `Progress::Done` are never pulled into an unzeroed read buffer.
fn read_progress_line(from: &mut impl Read, most: usize) -> Option<String> {
    let mut line = vec![];
    let mut byte = [0];
    loop {
        match from.read(&mut byte) {
            Ok(0) => {
                return (!line.is_empty()).then(|| String::from_utf8_lossy(&line).into_owned())
            }
            Ok(_) => {
                if byte[0] == b'\n' {
                    return Some(String::from_utf8_lossy(&line).into_owned());
                }
                if line.len() < most {
                    line.push(byte[0]);
                }
            }
            Err(_) => return None,
        }
    }
}

/// Passes on what the root half says until it ends.
fn listen(mut child: Child, sender: &Sender<News>) {
    let errors = child.stderr.take().map(|err| {
        thread::spawn(move || {
            let mut said = vec![];
            let _ = err.take(2000).read_to_end(&mut said);
            String::from_utf8_lossy(&said).trim().to_owned()
        })
    });
    let mut ended = false;
    if let Some(mut out) = child.stdout.take() {
        while let Some(line) = read_progress_line(&mut out, 8192) {
            // Anything else isn't from the root half.
            if let Ok(progress) = serde_json::from_str::<Progress>(&line) {
                if let Progress::Done { recovery_key_bytes } = progress {
                    // The next thing the person does is take the stick out.
                    keep_in_memory();
                    let key = (recovery_key_bytes > 0)
                        .then(|| Secret::read(&mut out, recovery_key_bytes).ok())
                        .flatten();
                    ended = true;
                    let _ = sender.send(News::Done(key));
                    wake();
                    break;
                }
                ended |= matches!(progress, Progress::Busy | Progress::Failed { .. });
                let _ = sender.send(News::Progress(progress));
                wake();
            }
        }
    }
    let _ = child.wait();
    if !ended {
        let said = errors.and_then(|e| e.join().ok()).unwrap_or_default();
        let _ = sender.send(News::Lost(said));
        wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_hyprland_and_looks_at_every_real_keyboard() {
        assert_eq!(
            hyprland_layout("gb"),
            r#"hl.config({ input = { kb_layout = "gb", kb_variant = "" } })"#
        );
        let devices = |a: &str, b: &str, variant: &str| {
            format!(
                r#"{{"mice": [], "keyboards": [
                {{"name": "power-button", "layout": "{a}", "variant": "", "main": false}},
                {{"name": "a-keyboard", "layout": "{b}", "variant": "{variant}", "main": true}},
                {{"name": "hl-virtual-keyboard-wtype", "layout": "us", "variant": ""}}]}}"#
            )
        };
        assert!(all_have(&devices("de", "de", ""), "de").unwrap());
        assert!(!all_have(&devices("de", "us", ""), "de").unwrap());
        assert!(!all_have(&devices("de", "de", "neo"), "de").unwrap());
        assert!(!all_have(r#"{"keyboards": []}"#, "de").unwrap());
        assert!(all_have("no", "de").is_err());
    }
    #[test]
    fn remembers_live_keyboard_in_run_folder() {
        let dir = std::env::temp_dir().join(format!("tenrin-live-kb-{}", uuid::Uuid::new_v4()));
        assert_eq!(read_live_keyboard(&dir), None);
        save_live_keyboard(&dir, "gb").unwrap();
        assert!(!dir.exists());

        fs::create_dir_all(&dir).unwrap();
        save_live_keyboard(&dir, "gb").unwrap();
        assert_eq!(read_live_keyboard(&dir).as_deref(), Some("gb"));
        let text = fs::read_to_string(dir.join(LIVE_KEYBOARD)).unwrap();
        assert!(text.contains(&hyprland_layout("gb")));

        save_live_keyboard(&dir, "fr").unwrap();
        assert_eq!(read_live_keyboard(&dir).as_deref(), Some("fr"));

        fs::write(dir.join(LIVE_KEYBOARD), "kb_layout = \"xx\"\n").unwrap();
        assert_eq!(read_live_keyboard(&dir), None);
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn says_when_the_root_half_ends_without_a_word() {
        let end = |script: &str| {
            let child = Command::new("/usr/bin/sh")
                .args(["-c", script])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let (sender, receiver) = channel();
            listen(child, &sender);
            drop(sender);
            receiver.into_iter().collect::<Vec<_>>()
        };
        let news = end(r#"echo noise; echo '{"event":"stage","stage":"erase"}'; echo no >&2"#);
        assert!(matches!(
            &news[..],
            [News::Progress(Progress::Stage { .. }), News::Lost(said)] if said == "no"
        ));
        let news = end(r#"echo '{"event":"done"}'"#);
        assert!(matches!(&news[..], [News::Done(None)]));
        let key = "rrgrnkjb-bvijhncj-tebtjutv-ccrenkif-itdjvkjv-drbbinnk-tjktibhc-jlgfidbn";
        let news = end(&format!(
            r#"printf '{{"event":"done","recovery_key_bytes":{}}}\n%s' '{key}'"#,
            key.len()
        ));
        assert!(matches!(&news[..], [News::Done(Some(k))] if k.bytes() == key.as_bytes()));
    }
}
