//! One theme: its name, whether it's dark or light, its colours and its
//! wallpapers. A theme with anything missing or misspelt is refused, with
//! every problem listed at once, because an app would get half its colours.
//! How it looks is up to whoever made it.

use std::collections::BTreeMap;
use std::fmt;
use toml::{Table, Value};

/// Every colour under `[colors]`. Templates use the same names.
pub const COLORS: [&str; 25] = [
    "primary",
    "on_primary",
    "primary_container",
    "on_primary_container",
    "secondary",
    "on_secondary",
    "secondary_container",
    "on_secondary_container",
    "tertiary",
    "on_tertiary",
    "tertiary_container",
    "on_tertiary_container",
    "error",
    "on_error",
    "surface_container_lowest",
    "surface",
    "surface_container_low",
    "surface_container",
    "surface_container_high",
    "surface_container_highest",
    "on_surface",
    "on_surface_variant",
    "outline",
    "outline_variant",
    "shadow",
];

/// Every colour directly under `[terminal]`.
pub const TERMINAL: [&str; 6] = [
    "foreground",
    "background",
    "cursor",
    "cursor_text",
    "selection_fg",
    "selection_bg",
];

/// The eight colours in each of `[terminal.normal]` and `[terminal.bright]`.
pub const ANSI: [&str; 8] = [
    "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl Color {
    /// "#rrggbb", and nothing else.
    pub fn parse(text: &str) -> Option<Self> {
        let hex = text.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let part = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
        Some(Self {
            red: part(0)?,
            green: part(2)?,
            blue: part(4)?,
        })
    }
}

/// "#rrggbb"
impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.red, self.green, self.blue)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Dark,
    Light,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Dark => "dark",
            Mode::Light => "light",
        }
    }
}

/// A theme that passed every check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub mode: Mode,
    /// File names, in order. The first is the one to start with.
    pub wallpapers: Vec<String>,
    colors: BTreeMap<String, Color>,
}

/// Everything wrong with a theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problems(pub Vec<String>);

impl fmt::Display for Problems {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0.join("\n"))
    }
}

impl std::error::Error for Problems {}

impl Theme {
    pub fn parse(text: &str) -> Result<Self, Problems> {
        let table: Table = text
            .parse()
            .map_err(|e: toml::de::Error| Problems(vec![e.to_string().trim_end().to_string()]))?;
        let mut problems = Vec::new();
        let known = ["name", "mode", "wallpapers", "colors", "terminal"];
        unknown(&table, "", &known, &mut problems);

        let name = match table.get("name").and_then(Value::as_str).map(str::trim) {
            Some(name) if !name.is_empty() && !name.contains(char::is_control) => name.to_string(),
            _ => {
                problems.push("name: give the theme a name, in quotes".into());
                String::new()
            }
        };
        let mode = match table.get("mode").and_then(Value::as_str) {
            Some("light") => Mode::Light,
            Some("dark") => Mode::Dark,
            _ => {
                problems.push("mode: say \"dark\" or \"light\"".into());
                Mode::Dark
            }
        };
        let wallpapers = wallpapers(&table, &mut problems);

        let mut colors = BTreeMap::new();
        let mut read = |section: &str, prefix: &str, names: &[&str], also: &[&str]| {
            let mut at = Some(&table);
            for part in section.split('.') {
                at = at.and_then(|t| t.get(part)).and_then(Value::as_table);
            }
            let Some(at) = at else {
                problems.push(format!("[{section}]: missing"));
                return;
            };
            unknown(at, section, &[names, also].concat(), &mut problems);
            for name in names {
                match at.get(*name).map(|v| v.as_str().and_then(Color::parse)) {
                    Some(Some(color)) => {
                        colors.insert(format!("{prefix}{name}"), color);
                    }
                    Some(None) => problems.push(format!(
                        "{section}.{name}: write a colour as \"#rrggbb\", such as \"#e68e0d\""
                    )),
                    None => problems.push(format!("{section}.{name}: missing")),
                }
            }
        };
        read("colors", "", &COLORS, &[]);
        read("terminal", "terminal_", &TERMINAL, &["normal", "bright"]);
        read("terminal.normal", "terminal_normal_", &ANSI, &[]);
        read("terminal.bright", "terminal_bright_", &ANSI, &[]);

        if problems.is_empty() {
            Ok(Self {
                name,
                mode,
                wallpapers,
                colors,
            })
        } else {
            Err(Problems(problems))
        }
    }

    /// A colour by the name templates use: `primary`, `terminal_normal_red`.
    pub fn color(&self, name: &str) -> Option<Color> {
        let name = match name {
            // Two names for the same thing.
            "background" => "surface",
            "on_background" => "on_surface",
            _ => name,
        };
        self.colors.get(name).copied()
    }
}

fn wallpapers(table: &Table, problems: &mut Vec<String>) -> Vec<String> {
    let Some(value) = table.get("wallpapers") else {
        return Vec::new();
    };
    let names: Option<Vec<&str>> = value
        .as_array()
        .and_then(|list| list.iter().map(Value::as_str).collect());
    let Some(names) = names else {
        problems.push("wallpapers: write a list of file names in quotes".into());
        return Vec::new();
    };
    for name in &names {
        // Only a name, so a theme can't point at the rest of the computer.
        if name.contains('/') || !crate::wallpaper::is_picture(name.as_ref()) {
            problems.push(format!(
                "wallpapers: \"{}\" isn't the file name of a picture",
                name.escape_debug()
            ));
        }
    }
    names.into_iter().map(String::from).collect()
}

fn unknown(table: &Table, section: &str, known: &[&str], problems: &mut Vec<String>) {
    for name in table.keys().filter(|k| !known.contains(&k.as_str())) {
        let dot = if section.is_empty() { "" } else { "." };
        problems.push(format!(
            "{section}{dot}{}: not something a theme has",
            name.escape_debug()
        ));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A theme that passes: light grey on near-black.
    pub(crate) fn sample() -> String {
        let mut text = String::from(
            "name = \"Sample\"\nmode = \"dark\"\nwallpapers = [\"a.png\", \"b.jpg\"]\n[colors]\n",
        );
        for name in COLORS {
            let accent = ["primary", "secondary", "tertiary", "error"].contains(&name);
            let on_accent =
                ["on_primary", "on_secondary", "on_tertiary", "on_error"].contains(&name);
            let light = accent || (name.starts_with("on_") && !on_accent);
            text += &format!(
                "{name} = \"{}\"\n",
                if light { "#e0e0e0" } else { "#101010" }
            );
        }
        text += "[terminal]\n";
        for name in TERMINAL {
            let light = ["foreground", "cursor", "selection_fg"].contains(&name);
            text += &format!(
                "{name} = \"{}\"\n",
                if light { "#e0e0e0" } else { "#101010" }
            );
        }
        for section in ["normal", "bright"] {
            text += &format!("[terminal.{section}]\n");
            for name in ANSI {
                text += &format!("{name} = \"#808080\"\n");
            }
        }
        text
    }

    fn problems(text: &str) -> Vec<String> {
        Theme::parse(text).unwrap_err().0
    }

    #[test]
    fn a_whole_theme_is_read() {
        let theme = Theme::parse(&sample()).unwrap();
        assert_eq!(theme.name, "Sample");
        assert_eq!(theme.mode, Mode::Dark);
        assert_eq!(theme.wallpapers, ["a.png", "b.jpg"]);
        assert_eq!(theme.color("primary").unwrap().to_string(), "#e0e0e0");
        assert_eq!(theme.color("background"), theme.color("surface"));
        assert!(theme.color("terminal_bright_cyan").is_some());
        assert!(theme.color("nothing").is_none());
    }

    #[test]
    fn every_problem_is_listed_at_once() {
        let text = sample()
            .replace("name = \"Sample\"", "nmae = \"Sample\"")
            .replace("\nprimary = \"#e0e0e0\"", "\nprimary = \"orange\"")
            .replace("\noutline = \"#101010\"", "");
        assert_eq!(
            problems(&text),
            [
                "nmae: not something a theme has",
                "name: give the theme a name, in quotes",
                "colors.primary: write a colour as \"#rrggbb\", such as \"#e68e0d\"",
                "colors.outline: missing",
            ]
        );
    }

    #[test]
    fn a_missing_section_and_a_broken_file_are_refused() {
        let cut = sample();
        let cut = &cut[..cut.find("[terminal.bright]").unwrap()];
        assert_eq!(problems(cut), ["[terminal.bright]: missing"]);
        assert!(problems("name = \"half")[0].contains("line 1"));
        assert!(!problems("").is_empty());
    }

    #[test]
    fn any_colours_will_do() {
        let same = sample().replace("#e0e0e0", "#101010");
        assert!(Theme::parse(&same).is_ok());
        let light = sample().replace("mode = \"dark\"", "mode = \"light\"");
        assert!(Theme::parse(&light).is_ok());
    }

    #[test]
    fn wallpapers_are_only_file_names() {
        for bad in ["../a.png", "/etc/a.png", "notes.txt", "", ".."] {
            let text = sample().replace("a.png", bad);
            assert_eq!(problems(&text).len(), 1, "{bad}");
        }
        let text = sample().replace("[\"a.png\", \"b.jpg\"]", "\"a.png\"");
        assert_eq!(problems(&text).len(), 1);
        let none = sample().replace("wallpapers = [\"a.png\", \"b.jpg\"]\n", "");
        assert!(Theme::parse(&none).unwrap().wallpapers.is_empty());
    }

    #[test]
    fn colours_are_six_digits() {
        for bad in [
            "e68e0d",
            "#e68",
            "#e68e0g",
            "#e68e0d00",
            "#+68e0d",
            "#é8e0d",
        ] {
            assert_eq!(Color::parse(bad), None, "{bad}");
        }
        assert_eq!(Color::parse("#E68E0D").unwrap().to_string(), "#e68e0d");
    }
}
