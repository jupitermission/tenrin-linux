//! The themes on this computer: Tenrin's own in `/usr/share/tenrin/themes`,
//! and yours in `~/.config/tenrin/themes`. Each is a folder holding
//! `theme.toml` and, if it brings its own pictures, `wallpapers/`. The
//! folder's name is the theme's id. Yours wins over one of the same name.

use crate::theme::Theme;
use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use tenrin_core::paths::Paths;

/// A theme's folder, which may or may not hold a good theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub folder: PathBuf,
    /// In your own folder, not one of Tenrin's.
    pub yours: bool,
}

impl Entry {
    /// Read and check it.
    pub fn load(&self) -> Result<Theme> {
        let file = self.folder.join("theme.toml");
        let text =
            fs::read_to_string(&file).with_context(|| format!("reading {}", file.display()))?;
        Ok(Theme::parse(&text)?)
    }
}

#[derive(Debug, Clone)]
pub struct Library {
    entries: BTreeMap<String, Entry>,
}

impl Library {
    pub fn open(paths: &Paths) -> Result<Self> {
        let mut entries = BTreeMap::new();
        for (folder, yours) in [(paths.themes_dir(), false), (paths.own_themes_dir(), true)] {
            for id in folders(&folder)? {
                let folder = folder.join(&id);
                entries.insert(id.clone(), Entry { id, folder, yours });
            }
        }
        Ok(Self { entries })
    }

    /// Every theme, in order of id.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.values()
    }

    /// Find one by id, or by its name written any way: "Matte Black",
    /// "matte-black".
    pub fn find(&self, asked: &str) -> Result<&Entry> {
        let id = asked.trim().to_lowercase().replace(' ', "-");
        if let Some(entry) = self.entries.get(asked).or_else(|| self.entries.get(&id)) {
            return Ok(entry);
        }
        if self.entries.is_empty() {
            bail!("there are no themes on this computer");
        }
        let known: Vec<&str> = self.entries.keys().map(String::as_str).collect();
        bail!(
            "no theme called \"{}\". There is: {}",
            asked.escape_debug(),
            known.join(", ")
        )
    }
}

/// The folders in `dir` that hold a theme.toml. None if there's no `dir`.
fn folders(dir: &Path) -> Result<Vec<String>> {
    let read = match fs::read_dir(dir) {
        Ok(read) => read,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("reading {}", dir.display())),
    };
    let mut found = Vec::new();
    for entry in read {
        let entry = entry.with_context(|| format!("reading {}", dir.display()))?;
        if let Ok(id) = entry.file_name().into_string() {
            if !id.starts_with('.') && entry.path().join("theme.toml").is_file() {
                found.push(id);
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::sample;

    fn add(dir: &Path, id: &str, text: &str) {
        fs::create_dir_all(dir.join(id)).unwrap();
        fs::write(dir.join(id).join("theme.toml"), text).unwrap();
    }

    #[test]
    fn yours_wins_and_names_are_forgiving() {
        let dir = tempfile::tempdir().unwrap();
        let mut paths = Paths::from_env().unwrap();
        paths.share = dir.path().join("share");
        paths.config = dir.path().join("config");
        assert!(Library::open(&paths).unwrap().find("nord").is_err());

        add(&paths.themes_dir(), "matte-black", &sample());
        add(&paths.themes_dir(), "nord", &sample());
        add(&paths.own_themes_dir(), "nord", "broken");
        add(&paths.own_themes_dir(), ".hidden", &sample());
        fs::create_dir_all(paths.own_themes_dir().join("empty")).unwrap();

        let library = Library::open(&paths).unwrap();
        let ids: Vec<&str> = library.entries().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["matte-black", "nord"]);
        let entry = library.find("Matte Black").unwrap();
        assert!(!entry.yours && entry.load().is_ok());
        let entry = library.find("nord").unwrap();
        assert!(entry.yours && entry.load().is_err());
        let error = library.find("nrod").unwrap_err().to_string();
        assert!(error.contains("matte-black, nord"), "{error}");
    }
}
