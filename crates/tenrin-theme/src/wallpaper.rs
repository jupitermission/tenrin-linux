//! Which wallpaper to show. Each theme brings its own, and your pictures in
//! `~/Pictures/Wallpapers` go with every theme.
//!
//! Changing theme changes the wallpaper too: to the one you last had with that
//! theme, or its first. With `keep` on, yours stays and only the colours
//! change. Each screen can have a wallpaper of its own.

use crate::library::Entry;
use crate::theme::Theme;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use tenrin_core::files;
use tenrin_core::paths::Paths;

/// The kinds of picture Tenrin shows.
const PICTURES: [&str; 4] = ["jpg", "jpeg", "png", "webp"];

pub(crate) fn is_picture(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| PICTURES.contains(&e.to_lowercase().as_str()))
}

/// The wallpapers in use: one for every screen, and any screen's own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Choice {
    /// None is a plain background in the theme's own colour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<PathBuf>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub screens: BTreeMap<String, PathBuf>,
}

impl Choice {
    /// What this screen shows.
    pub fn on(&self, screen: &str) -> Option<&Path> {
        self.screens
            .get(screen)
            .or(self.picture.as_ref())
            .map(PathBuf::as_path)
    }

    fn is_empty(&self) -> bool {
        self.picture.is_none() && self.screens.is_empty()
    }

    /// Without the pictures that have been moved or deleted.
    fn still_there(&self) -> Self {
        Self {
            picture: self.picture.clone().filter(|p| p.is_file()),
            screens: self
                .screens
                .iter()
                .filter(|(_, p)| p.is_file())
                .map(|(s, p)| (s.clone(), p.clone()))
                .collect(),
        }
    }
}

/// The one record of your wallpapers (`~/.local/state/tenrin/wallpapers.toml`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Record {
    /// Keep the wallpaper when the theme changes.
    pub keep: bool,
    /// What's showing now.
    pub current: Choice,
    /// What you last had with each theme, by its id.
    pub themes: BTreeMap<String, Choice>,
}

impl Record {
    /// Nothing chosen yet if there's no file. One that can't be read is an
    /// error, so it's never replaced by an empty one.
    pub fn load(paths: &Paths) -> Result<Self> {
        let file = paths.wallpapers_file();
        match fs::read_to_string(&file) {
            Ok(text) => {
                toml::from_str(&text).with_context(|| format!("reading {}", file.display()))
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("reading {}", file.display())),
        }
    }

    pub fn save(&self, paths: &Paths) -> Result<bool> {
        let text = toml::to_string(self).context("writing down your wallpapers")?;
        files::write_if_changed(&paths.wallpapers_file(), &text)
    }

    /// Move to a theme, given its pictures (`of_theme`), and return what to show.
    pub fn use_theme(&mut self, id: &str, pictures: &[PathBuf]) -> &Choice {
        let kept = self.current.still_there();
        self.current = if self.keep && !kept.is_empty() {
            kept
        } else {
            let mut choice = self
                .themes
                .get(id)
                .map(Choice::still_there)
                .unwrap_or_default();
            if choice.picture.is_none() {
                choice.picture = pictures.first().cloned();
            }
            choice
        };
        &self.current
    }

    /// Choose a picture for one screen, or for them all, and remember it for
    /// this theme.
    pub fn choose(&mut self, id: &str, screen: Option<&str>, picture: PathBuf) {
        match screen {
            Some(screen) => {
                self.current.screens.insert(screen.to_string(), picture);
            }
            None => {
                self.current = Choice {
                    picture: Some(picture),
                    screens: BTreeMap::new(),
                }
            }
        }
        self.themes.insert(id.to_string(), self.current.clone());
    }
}

/// The picture after `now`, going round to the first at the end.
pub fn next<'a>(pictures: &'a [PathBuf], now: Option<&Path>) -> Option<&'a PathBuf> {
    let same = |a: &Path, b: &Path| a == b || (real(a).is_some() && real(a) == real(b));
    let at = now.and_then(|now| pictures.iter().position(|p| same(p, now)));
    pictures.get(at.map_or(0, |at| (at + 1) % pictures.len()))
}

/// A theme's own pictures that are on this computer, in its order: from its
/// own `wallpapers` folder, or from Tenrin's.
pub fn of_theme(paths: &Paths, entry: &Entry, theme: &Theme) -> Vec<PathBuf> {
    let folders = [entry.folder.join("wallpapers"), paths.wallpapers_dir()];
    theme
        .wallpapers
        .iter()
        .filter_map(|name| folders.iter().map(|f| f.join(name)).find(|p| p.is_file()))
        .collect()
}

/// Everything to choose from: the theme's pictures, then yours. Tenrin's are
/// linked into your folder too, so one that's there twice is listed once.
pub fn available(paths: &Paths, entry: &Entry, theme: &Theme) -> Result<Vec<PathBuf>> {
    let folder = paths.pictures_dir();
    let mut yours = Vec::new();
    match fs::read_dir(&folder) {
        Ok(read) => {
            for file in read {
                let path = file
                    .with_context(|| format!("reading {}", folder.display()))?
                    .path();
                // A name that isn't text couldn't be written down.
                if path.to_str().is_some() && is_picture(&path) && path.is_file() {
                    yours.push(path);
                }
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e).with_context(|| format!("reading {}", folder.display())),
    }
    yours.sort();
    let mut all = of_theme(paths, entry, theme);
    all.append(&mut yours);
    let mut seen = HashSet::new();
    all.retain(|p| seen.insert(real(p).unwrap_or_else(|| p.clone())));
    Ok(all)
}

fn real(path: &Path) -> Option<PathBuf> {
    fs::canonicalize(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::sample;

    struct Home {
        dir: tempfile::TempDir,
        paths: Paths,
        entry: Entry,
        theme: Theme,
    }

    /// A theme with a.png and b.jpg, in a made-up home.
    fn home() -> Home {
        let dir = tempfile::tempdir().unwrap();
        let mut paths = Paths::from_env().unwrap();
        paths.home = dir.path().join("home");
        paths.share = dir.path().join("share");
        paths.state = dir.path().join("state");
        fs::create_dir_all(paths.wallpapers_dir()).unwrap();
        fs::create_dir_all(paths.pictures_dir()).unwrap();
        for name in ["a.png", "b.jpg", "other.png"] {
            fs::write(paths.wallpapers_dir().join(name), name).unwrap();
        }
        let entry = Entry {
            id: "sample".into(),
            folder: dir.path().join("themes/sample"),
            yours: false,
        };
        let theme = Theme::parse(&sample()).unwrap();
        Home {
            dir,
            paths,
            entry,
            theme,
        }
    }

    fn names(pictures: &[PathBuf]) -> Vec<&str> {
        pictures
            .iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap())
            .collect()
    }

    #[test]
    fn a_themes_pictures_then_yours_each_once() {
        let h = home();
        let own = h.paths.pictures_dir();
        fs::write(own.join("z.WEBP"), "z").unwrap();
        fs::write(own.join("c.png"), "c").unwrap();
        fs::write(own.join("notes.txt"), "no").unwrap();
        fs::create_dir(own.join("folder.png")).unwrap();
        std::os::unix::fs::symlink(h.paths.wallpapers_dir().join("a.png"), own.join("a.png"))
            .unwrap();
        std::os::unix::fs::symlink("/nowhere.png", own.join("gone.png")).unwrap();
        let all = available(&h.paths, &h.entry, &h.theme).unwrap();
        assert_eq!(names(&all), ["a.png", "b.jpg", "c.png", "z.WEBP"]);

        // A picture in the theme's own folder comes before Tenrin's.
        let inside = h.entry.folder.join("wallpapers");
        fs::create_dir_all(&inside).unwrap();
        fs::write(inside.join("b.jpg"), "its own").unwrap();
        assert_eq!(
            of_theme(&h.paths, &h.entry, &h.theme)[1],
            inside.join("b.jpg")
        );

        // No folder of your own is fine.
        fs::remove_dir_all(&own).unwrap();
        assert_eq!(available(&h.paths, &h.entry, &h.theme).unwrap().len(), 2);
    }

    #[test]
    fn each_theme_remembers_its_wallpaper() {
        let h = home();
        let at = |name: &str| h.paths.wallpapers_dir().join(name);
        let pictures = of_theme(&h.paths, &h.entry, &h.theme);
        let mut record = Record::default();
        assert_eq!(
            record.use_theme("sample", &pictures).picture,
            Some(at("a.png"))
        );
        record.choose("sample", None, at("b.jpg"));
        assert_eq!(
            record.use_theme("nord", &[at("other.png")]).picture,
            Some(at("other.png"))
        );
        assert_eq!(
            record.use_theme("sample", &pictures).picture,
            Some(at("b.jpg"))
        );

        // The one you had has gone: back to the theme's first.
        fs::remove_file(at("b.jpg")).unwrap();
        assert_eq!(
            record.use_theme("sample", &pictures).picture,
            Some(at("a.png"))
        );
        // A theme with none is a plain colour.
        assert_eq!(record.use_theme("bare", &[]), &Choice::default());
    }

    #[test]
    fn keep_leaves_the_wallpaper_alone() {
        let h = home();
        let at = |name: &str| h.paths.wallpapers_dir().join(name);
        let mut record = Record {
            keep: true,
            ..Record::default()
        };
        // Nothing to keep yet, so the theme's own.
        assert_eq!(
            record.use_theme("sample", &[at("a.png")]).picture,
            Some(at("a.png"))
        );
        assert_eq!(
            record.use_theme("nord", &[at("other.png")]).picture,
            Some(at("a.png"))
        );
        fs::remove_file(at("a.png")).unwrap();
        assert_eq!(
            record.use_theme("nord", &[at("other.png")]).picture,
            Some(at("other.png"))
        );
    }

    #[test]
    fn a_screen_can_have_its_own() {
        let h = home();
        let at = |name: &str| h.paths.wallpapers_dir().join(name);
        let mut record = Record::default();
        record.use_theme("sample", &[at("a.png")]);
        record.choose("sample", Some("DP-1"), at("b.jpg"));
        record.use_theme("nord", &[]);
        let choice = record.use_theme("sample", &[at("a.png")]);
        assert_eq!(choice.on("DP-1"), Some(at("b.jpg").as_path()));
        assert_eq!(choice.on("eDP-1"), Some(at("a.png").as_path()));
        // Choosing for them all is for them all.
        record.choose("sample", None, at("other.png"));
        assert_eq!(record.current.on("DP-1"), Some(at("other.png").as_path()));
    }

    #[test]
    fn next_goes_round() {
        let h = home();
        let at = |name: &str| h.paths.wallpapers_dir().join(name);
        let pictures = [at("a.png"), at("b.jpg")];
        assert_eq!(next(&pictures, None), Some(&pictures[0]));
        assert_eq!(next(&pictures, Some(&pictures[0])), Some(&pictures[1]));
        assert_eq!(next(&pictures, Some(&pictures[1])), Some(&pictures[0]));
        assert_eq!(
            next(&pictures, Some(Path::new("/gone.png"))),
            Some(&pictures[0])
        );
        assert_eq!(next(&[], Some(&pictures[0])), None);
        // Your folder's link to it is the same picture.
        let link = h.dir.path().join("link.png");
        std::os::unix::fs::symlink(&pictures[0], &link).unwrap();
        assert_eq!(next(&pictures, Some(&link)), Some(&pictures[1]));
    }

    #[test]
    fn the_record_is_saved_and_a_broken_one_is_left_alone() {
        let h = home();
        assert_eq!(Record::load(&h.paths).unwrap(), Record::default());
        let mut record = Record {
            keep: true,
            ..Record::default()
        };
        record.choose("sample", None, "/a b/\"é\".png".into());
        record.choose("sample", Some("DP-1"), "/c.png".into());
        assert!(record.save(&h.paths).unwrap());
        assert!(!record.save(&h.paths).unwrap());
        assert_eq!(Record::load(&h.paths).unwrap(), record);

        fs::write(h.paths.wallpapers_file(), "keep = maybe").unwrap();
        assert!(Record::load(&h.paths).is_err());
        assert_eq!(
            fs::read_to_string(h.paths.wallpapers_file()).unwrap(),
            "keep = maybe"
        );
    }
}
