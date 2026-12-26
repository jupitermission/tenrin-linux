//! The files each app reads its colours from, made by filling a template in.
//!
//! A template holds `{{colors.<name>.default.hex}}` for "#e68e0d",
//! `{{colors.<name>.default.hex_stripped}}` for "e68e0d", and `{{mode}}`.
//! These are the names Noctalia uses too, so one set of templates serves both.

use crate::theme::Theme;
use anyhow::{bail, Context, Result};
use std::fs;
use std::path::PathBuf;
use tenrin_core::paths::Paths;

/// Which of your folders a file goes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base {
    /// `~/.config`
    Config,
    /// `~/.local/share`
    Data,
}

/// Each template, and the file it makes.
pub const FILES: [(&str, Base, &str); 16] = [
    ("foot.ini", Base::Config, "foot/themes/noctalia"),
    ("btop.theme", Base::Config, "btop/themes/noctalia.theme"),
    ("gtk3.css", Base::Config, "gtk-3.0/noctalia.css"),
    ("gtk4.css", Base::Config, "gtk-4.0/noctalia.css"),
    ("qtct.conf", Base::Config, "qt6ct/colors/noctalia.conf"),
    ("flea.toml", Base::Config, "flea/colors.toml"),
    (
        "hyprland.lua",
        Base::Data,
        "tenrin/current/theme/hyprland.lua",
    ),
    (
        "neovim.lua",
        Base::Data,
        "tenrin/current/theme/nvim/colors/tenrin.lua",
    ),
    (
        "tenrin-ui.json",
        Base::Data,
        "tenrin/current/theme/tenrin-ui.json",
    ),
    (
        "foot-live.env",
        Base::Data,
        "tenrin/current/theme/foot-live.env",
    ),
    (
        "about-mark.svg",
        Base::Data,
        "tenrin/current/theme/about-mark.svg",
    ),
    ("lock.conf", Base::Data, "tenrin/current/theme/lock.conf"),
    (
        "lock-finger.svg",
        Base::Data,
        "tenrin/current/theme/lock-finger.svg",
    ),
    (
        "capture.env",
        Base::Data,
        "tenrin/current/theme/capture.env",
    ),
    ("satty.toml", Base::Data, "tenrin/current/theme/satty.toml"),
    ("satty.css", Base::Data, "tenrin/current/theme/satty.css"),
];

/// One finished file, not saved yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    pub base: Base,
    /// Where it goes inside `base`.
    pub path: PathBuf,
    pub contents: String,
}

/// Fill in every template, or fail without having written anything.
pub fn all(paths: &Paths, theme: &Theme) -> Result<Vec<Rendered>> {
    let folder = paths.theme_templates_dir();
    FILES
        .iter()
        .map(|(template, base, path)| {
            let file = folder.join(template);
            let text =
                fs::read_to_string(&file).with_context(|| format!("reading {}", file.display()))?;
            Ok(Rendered {
                base: *base,
                path: path.into(),
                contents: fill(&text, theme).with_context(|| format!("in {}", file.display()))?,
            })
        })
        .collect()
}

/// Fill one template in. Anything in `{{ }}` it doesn't know is an error, so
/// an app never gets a half-filled file.
pub fn fill(template: &str, theme: &Theme) -> Result<String> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        rest = &rest[start + 2..];
        let end = rest
            .find("}}")
            .context("a \"{{\" with no \"}}\" after it")?;
        out.push_str(&value(rest[..end].trim(), theme)?);
        rest = &rest[end + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

fn value(asked: &str, theme: &Theme) -> Result<String> {
    if asked == "mode" {
        return Ok(theme.mode.as_str().to_string());
    }
    let parts: Vec<&str> = asked.split('.').collect();
    if let ["colors", name, "default", form] = parts[..] {
        if let Some(color) = theme.color(name) {
            let hex = color.to_string();
            match form {
                "hex" => return Ok(hex),
                "hex_stripped" => return Ok(hex[1..].to_string()),
                _ => {}
            }
        }
    }
    bail!("the template asks for \"{asked}\", which no theme has")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::sample;

    #[test]
    fn templates_are_filled_in() {
        let theme = Theme::parse(&sample()).unwrap();
        assert_eq!(
            fill(
                "{{mode}} a={{ colors.primary.default.hex }} b=#{{colors.surface.default.hex_stripped}}88 {é}",
                &theme
            )
            .unwrap(),
            "dark a=#e0e0e0 b=#10101088 {é}"
        );
        assert_eq!(fill("nothing here", &theme).unwrap(), "nothing here");
    }

    #[test]
    fn what_a_template_cannot_have_is_an_error() {
        let theme = Theme::parse(&sample()).unwrap();
        for bad in [
            "{{colors.pink.default.hex}}",
            "{{colors.primary.light.hex}}",
            "{{colors.primary.default.rgb}}",
            "{{}}",
            "{{mode",
        ] {
            assert!(fill(bad, &theme).is_err(), "{bad}");
        }
    }
}
