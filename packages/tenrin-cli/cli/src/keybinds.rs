//! `tenrin keybinds`: what is actually bound, from Hyprland itself
//! (`hyprctl binds -j`), so the user's own bindings in
//! `~/.config/hypr/custom.lua` show up beside Tenrin's.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::process::Command;

/// One binding as `hyprctl binds -j` reports it (only the fields we use).
#[derive(Deserialize)]
struct RawBind {
    #[serde(default)]
    modmask: u32,
    #[serde(default)]
    key: String,
    #[serde(default)]
    keycode: u32,
    #[serde(default)]
    mouse: bool,
    #[serde(default)]
    submap: String,
    #[serde(default)]
    has_description: bool,
    #[serde(default)]
    description: String,
}

/// One binding, in plain words.
#[derive(Serialize, Debug, PartialEq)]
pub struct Bind {
    /// The whole chord as a person would say it, e.g. "Super + Shift + B".
    pub keys: String,
    /// Modifiers in Tenrin's order: Super, Shift, Ctrl, Alt, then rare ones.
    pub modifiers: Vec<&'static str>,
    /// The key alone, e.g. "B", "Return", "Left drag".
    pub key: String,
    /// What it does, or null when the binding was made without one.
    pub description: Option<String>,
    /// The submap it belongs to, or null for ordinary bindings.
    pub submap: Option<String>,
    pub mouse: bool,
}

/// Hyprland's modifier bits, in the order Tenrin writes them
/// ("Super + Shift + Ctrl + arrows").
const MODIFIERS: [(u32, &str); 8] = [
    (64, "Super"),
    (1, "Shift"),
    (4, "Ctrl"),
    (8, "Alt"),
    (2, "Caps"),
    (16, "Mod2"),
    (32, "Mod3"),
    (128, "Mod5"),
];

/// Ask the running Hyprland for its bindings.
pub fn list() -> Result<Vec<Bind>> {
    let out = Command::new("hyprctl")
        .args(["binds", "-j"])
        .output()
        .context("couldn't run hyprctl (is Hyprland installed?)")?;
    if !out.status.success() {
        // hyprctl prints its reason on stdout, not stderr.
        let mut why = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if why.is_empty() {
            why = String::from_utf8_lossy(&out.stderr).trim().to_string();
        }
        bail!("couldn't ask Hyprland for its bindings (is it running?): {why}");
    }
    parse(&String::from_utf8_lossy(&out.stdout))
}

/// Turn `hyprctl binds -j` output into plain-words bindings, keeping
/// Hyprland's order (the order they appear in the config).
pub fn parse(json: &str) -> Result<Vec<Bind>> {
    let raw: Vec<RawBind> =
        serde_json::from_str(json).context("hyprctl gave bindings tenrin can't read")?;
    Ok(raw.into_iter().map(Bind::from).collect())
}

impl From<RawBind> for Bind {
    fn from(r: RawBind) -> Self {
        let modifiers: Vec<&'static str> = MODIFIERS
            .iter()
            .filter(|(bit, _)| r.modmask & bit != 0)
            .map(|(_, name)| *name)
            .collect();
        let key = if r.key.is_empty() {
            keycode_name(r.keycode)
        } else {
            key_name(&r.key)
        };
        let mut parts: Vec<&str> = modifiers.clone();
        parts.push(&key);
        let description = r.description.trim();
        Bind {
            keys: parts.join(" + "),
            modifiers,
            description: (r.has_description && !description.is_empty())
                .then(|| description.to_string()),
            submap: (!r.submap.is_empty()).then_some(r.submap),
            mouse: r.mouse,
            key,
        }
    }
}

/// A key bound by its number (`code:10`) rather than its name. The number
/// row is the common case; anything else is shown as its number.
fn keycode_name(code: u32) -> String {
    match code {
        10..=18 => (code - 9).to_string(),
        19 => "0".into(),
        20 => "-".into(),
        21 => "=".into(),
        49 => "`".into(),
        _ => format!("code:{code}"),
    }
}

/// A key's name as a person would say it.
fn key_name(key: &str) -> String {
    let named = match key.to_ascii_lowercase().as_str() {
        "return" => "Return",
        "space" => "Space",
        "tab" => "Tab",
        "escape" => "Escape",
        "backspace" => "Backspace",
        "delete" => "Delete",
        "print" => "Print",
        "home" => "Home",
        "end" => "End",
        "left" => "Left",
        "right" => "Right",
        "up" => "Up",
        "down" => "Down",
        "slash" => "/",
        "comma" => ",",
        "period" => ".",
        "minus" => "-",
        "equal" => "=",
        "grave" => "`",
        "mouse:272" => "Left drag",
        "mouse:273" => "Right drag",
        "mouse_down" => "Scroll down",
        "mouse_up" => "Scroll up",
        _ => "",
    };
    if !named.is_empty() {
        return named.into();
    }
    // Lid and other switches: "switch:on:Lid Switch" -> "Lid Switch (on)".
    if let Some(rest) = key.strip_prefix("switch:") {
        if let Some((state, name)) = rest.split_once(':') {
            return format!("{name} ({state})");
        }
    }
    // Media keys: "XF86AudioRaiseVolume" -> "Audio Raise Volume".
    if let Some(rest) = key.strip_prefix("XF86") {
        let mut words = String::new();
        for c in rest.chars() {
            if c.is_ascii_uppercase() && !words.is_empty() {
                words.push(' ');
            }
            words.push(c);
        }
        return words
            .replace("Mon Brightness", "Screen Brightness")
            .replace("Kbd ", "Keyboard ")
            .replace("Audio Prev", "Audio Previous");
    }
    let mut chars = key.chars();
    match chars.next() {
        Some(first) if key.chars().count() == 1 => first.to_uppercase().to_string(),
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The list for people: two columns, ordinary bindings first, then each
/// submap under its own heading. With `columns` (the window's width), long
/// descriptions break between words and carry on under themselves; without
/// it (output to a file or another command), each binding stays on one line.
pub fn render(binds: &[Bind], columns: Option<usize>) -> String {
    let width = binds
        .iter()
        .map(|b| b.keys.chars().count())
        .max()
        .unwrap_or(0)
        .min(36);
    let line = |b: &Bind| {
        let what = b.description.as_deref().unwrap_or("(no description)");
        let start = b.keys.chars().count().max(width) + 2;
        let room = columns.map(|c| c.saturating_sub(width + 2));
        let mut text = format!("{:<width$}  ", b.keys);
        match room {
            // Too narrow to help: leave the line whole for the terminal.
            Some(room) if room >= MIN_ROOM => {
                for (i, part) in wrap(what, room, room.saturating_sub(start - width - 2))
                    .iter()
                    .enumerate()
                {
                    if i > 0 {
                        text.push('\n');
                        text.push_str(&" ".repeat(width + 2));
                    }
                    text.push_str(part);
                }
            }
            _ => text.push_str(what),
        }
        text.push('\n');
        text
    };
    let mut out = String::new();
    for b in binds.iter().filter(|b| b.submap.is_none()) {
        out.push_str(&line(b));
    }
    let mut submaps: Vec<&str> = Vec::new();
    for name in binds.iter().filter_map(|b| b.submap.as_deref()) {
        if !submaps.contains(&name) {
            submaps.push(name);
        }
    }
    for name in submaps {
        out.push_str(&format!("\nIn the {name} submap:\n"));
        for b in binds.iter().filter(|b| b.submap.as_deref() == Some(name)) {
            out.push_str(&line(b));
        }
    }
    if out.is_empty() {
        out.push_str("Nothing is bound.\n");
    }
    out
}

/// Below this many columns for the description, wrapping does more harm than
/// good, so lines are left whole.
const MIN_ROOM: usize = 12;

/// Break `text` between words into lines of at most `room` characters (the
/// first at most `first`). A word longer than a line gets a line of its own.
fn wrap(text: &str, room: usize, first: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let limit = if lines.is_empty() { first } else { room };
        let len = cur.chars().count();
        if len > 0 && len + 1 + word.chars().count() > limit {
            lines.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(word);
    }
    lines.push(cur);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(json: &str) -> Bind {
        parse(&format!("[{json}]")).unwrap().remove(0)
    }

    #[test]
    fn names_modifiers_in_tenrins_order() {
        let b = one(
            r#"{"modmask":77,"key":"RIGHT","has_description":true,"description":"Move window to the monitor right"}"#,
        );
        assert_eq!(b.keys, "Super + Shift + Ctrl + Alt + Right");
        assert_eq!(b.modifiers, ["Super", "Shift", "Ctrl", "Alt"]);
        assert_eq!(
            b.description.as_deref(),
            Some("Move window to the monitor right")
        );
        assert_eq!(b.submap, None);
    }

    #[test]
    fn names_keys_as_people_say_them() {
        assert_eq!(key_name("RETURN"), "Return");
        assert_eq!(key_name("SLASH"), "/");
        assert_eq!(key_name("b"), "B");
        assert_eq!(key_name("mouse:272"), "Left drag");
        assert_eq!(key_name("mouse_down"), "Scroll down");
        assert_eq!(key_name("XF86AudioRaiseVolume"), "Audio Raise Volume");
        assert_eq!(key_name("XF86MonBrightnessUp"), "Screen Brightness Up");
        assert_eq!(key_name("XF86KbdLightOnOff"), "Keyboard Light On Off");
        assert_eq!(key_name("switch:on:Lid Switch"), "Lid Switch (on)");
        assert_eq!(key_name("Alt_R"), "Alt_R");
        assert_eq!(keycode_name(10), "1");
        assert_eq!(keycode_name(19), "0");
        assert_eq!(keycode_name(200), "code:200");
    }

    #[test]
    fn a_binding_by_number_and_one_without_words() {
        let b =
            one(r#"{"modmask":64,"key":"","keycode":19,"has_description":false,"description":""}"#);
        assert_eq!(b.keys, "Super + 0");
        assert_eq!(b.description, None);
    }

    #[test]
    fn render_lines_up_and_puts_submaps_last() {
        let binds = parse(
            r#"[{"modmask":64,"key":"W","submap":"resize","has_description":true,"description":"Wider"},
                {"modmask":64,"key":"RETURN","has_description":true,"description":"Terminal"},
                {"modmask":65,"key":"B","has_description":true,"description":"Web browser"},
                {"modmask":0,"key":"F1"}]"#,
        )
        .unwrap();
        assert_eq!(
            render(&binds, None),
            "Super + Return     Terminal\n\
             Super + Shift + B  Web browser\n\
             F1                 (no description)\n\
             \nIn the resize submap:\n\
             Super + W          Wider\n"
        );
        assert_eq!(render(&[], None), "Nothing is bound.\n");
    }

    #[test]
    fn long_descriptions_wrap_between_words_in_a_narrow_window() {
        let binds = parse(
            r#"[{"modmask":65,"key":"M","has_description":true,"description":"Move the window to the next monitor"},
                {"modmask":64,"key":"RETURN","has_description":true,"description":"Terminal"}]"#,
        )
        .unwrap();
        assert_eq!(
            render(&binds, Some(48)),
            "Super + Shift + M  Move the window to the next\n\
             \x20                  monitor\n\
             Super + Return     Terminal\n"
        );
        // Wide enough, or not a window at all: one line each.
        assert_eq!(render(&binds, Some(200)), render(&binds, None));
        assert!(!render(&binds, None).contains("next\n"));
        // Too narrow to help: left whole for the terminal.
        assert_eq!(render(&binds, Some(25)), render(&binds, None));
    }

    #[test]
    fn a_word_longer_than_the_room_gets_its_own_line() {
        assert_eq!(wrap("a verylongword b", 6, 6), ["a", "verylongword", "b"]);
        assert_eq!(wrap("", 10, 10), [""]);
    }
}
