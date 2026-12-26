//! `tenrin theme`: the themes on this computer. Noctalia still sets the
//! colours in use, so nothing here changes them.

use crate::{print_json, ThemeCommand};
use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tenrin_core::files;
use tenrin_core::paths::Paths;
use tenrin_theme::library::Entry;
use tenrin_theme::render::{self, Base};
use tenrin_theme::theme::Problems;
use tenrin_theme::{wallpaper, Library, Theme};

/// A theme, with enough to draw it in a list of them.
#[derive(Debug, Serialize)]
struct Listed {
    id: String,
    name: String,
    yours: bool,
    /// Empty for a good theme. A theme with any can't be used.
    problems: Vec<String>,
    #[serde(flatten)]
    look: Option<Look>,
}

#[derive(Debug, Serialize)]
struct Look {
    mode: &'static str,
    background: String,
    text: String,
    accent: String,
    /// The terminal's red, yellow, green, cyan, blue and magenta.
    palette: Vec<String>,
    wallpapers: Vec<PathBuf>,
}

pub fn run(paths: &Paths, command: &ThemeCommand, json: bool) -> Result<ExitCode> {
    let library = Library::open(paths)?;
    match command {
        ThemeCommand::List => {
            let themes: Vec<Listed> = library.entries().map(|e| listed(paths, e)).collect();
            if json {
                print_json(&themes)?;
            } else if themes.is_empty() {
                println!("There are no themes on this computer.");
            }
            for theme in themes.iter().filter(|_| !json) {
                let yours = if theme.yours { "  (yours)" } else { "" };
                if theme.problems.is_empty() {
                    println!("{}{yours}", theme.name);
                } else {
                    println!(
                        "{}{yours}  can't be used: tenrin theme check {}",
                        theme.name, theme.id
                    );
                }
            }
        }
        ThemeCommand::Check { theme } => {
            let theme = listed(paths, library.find(theme)?);
            let good = theme.problems.is_empty();
            if json {
                print_json(&theme)?;
            } else if good {
                println!("✓ {} is ready to use", theme.name);
            } else {
                println!("✗ {} can't be used yet:", theme.name);
                for problem in &theme.problems {
                    println!("  {problem}");
                }
            }
            if !good {
                return Ok(ExitCode::FAILURE);
            }
        }
        ThemeCommand::Preview { theme, folder } => {
            let entry = library.find(theme)?;
            let theme = entry
                .load()
                .with_context(|| format!("{} can't be used", entry.id))?;
            let written = preview(paths, &theme, folder)?;
            if json {
                print_json(&serde_json::json!({ "theme": theme.name, "files": written }))?;
            } else {
                println!(
                    "✓ {}: {} files in {}",
                    theme.name,
                    written.len(),
                    folder.display()
                );
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn listed(paths: &Paths, entry: &Entry) -> Listed {
    let (name, problems, look) = match entry.load() {
        Ok(theme) => {
            let wallpapers = wallpaper::of_theme(paths, entry, &theme);
            let problems = theme
                .wallpapers
                .iter()
                .filter(|name| !wallpapers.iter().any(|p| p.ends_with(name)))
                .map(|name| format!("wallpapers: there's no picture called {name}"))
                .collect();
            let look = look(&theme, wallpapers);
            (theme.name, problems, Some(look))
        }
        Err(e) => match e.downcast::<Problems>() {
            Ok(problems) => (entry.id.clone(), problems.0, None),
            Err(e) => (entry.id.clone(), vec![format!("{e:#}")], None),
        },
    };
    Listed {
        id: entry.id.clone(),
        name,
        yours: entry.yours,
        problems,
        look,
    }
}

fn look(theme: &Theme, wallpapers: Vec<PathBuf>) -> Look {
    let color = |name: &str| theme.color(name).map(|c| c.to_string()).unwrap_or_default();
    Look {
        mode: theme.mode.as_str(),
        background: color("surface"),
        text: color("on_surface"),
        accent: color("primary"),
        palette: ["red", "yellow", "green", "cyan", "blue", "magenta"]
            .map(|name| color(&format!("terminal_normal_{name}")))
            .to_vec(),
        wallpapers,
    }
}

/// Only into an empty folder, so it can never replace anyone's settings.
fn preview(paths: &Paths, theme: &Theme, folder: &Path) -> Result<Vec<PathBuf>> {
    match fs::read_dir(folder) {
        Ok(mut inside) => {
            if inside.next().is_some() {
                bail!("{} isn't empty; choose a new folder", folder.display());
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e).with_context(|| format!("reading {}", folder.display())),
    }
    let all: Vec<(PathBuf, String)> = render::all(paths, theme)?
        .into_iter()
        .map(|file| {
            let base = match file.base {
                Base::Config => "config",
                Base::Data => "data",
            };
            (folder.join(base).join(file.path), file.contents)
        })
        .collect();
    files::write_together(&all)?;
    Ok(all.into_iter().map(|(path, _)| path).collect())
}
