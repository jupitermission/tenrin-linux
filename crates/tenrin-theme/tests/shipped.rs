//! The themes and templates in this repository: every theme passes its
//! checks, has its wallpapers, and fills every template in.

use std::fs;
use std::path::Path;
use tenrin_core::paths::Paths;
use tenrin_theme::{render, wallpaper, Library};

fn paths(share: &Path) -> Paths {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let link = |from: &str, to: &str| {
        std::os::unix::fs::symlink(repo.join(from).canonicalize().unwrap(), share.join(to)).unwrap()
    };
    link("assets/themes", "themes");
    link("assets/wallpapers", "wallpapers");
    link("config", "defaults");
    let mut paths = Paths::from_env().unwrap();
    paths.share = share.to_path_buf();
    paths.config = share.join("nothing");
    paths
}

#[test]
fn every_theme_is_whole() {
    let share = tempfile::tempdir().unwrap();
    let paths = paths(share.path());
    let library = Library::open(&paths).unwrap();
    assert!(library.entries().count() > 0);
    for entry in library.entries() {
        let theme = entry.load().unwrap_or_else(|e| panic!("{}: {e}", entry.id));
        assert_eq!(library.find(&theme.name).unwrap(), entry);
        let pictures = wallpaper::of_theme(&paths, entry, &theme);
        assert_eq!(pictures.len(), theme.wallpapers.len(), "{}", entry.id);
        assert_eq!(
            render::all(&paths, &theme).unwrap().len(),
            render::FILES.len()
        );
    }
}

/// Until the bar takes its colours from here, Matte Black is written down
/// twice. They must agree.
#[test]
fn matte_black_matches_the_bars() {
    let share = tempfile::tempdir().unwrap();
    let paths = paths(share.path());
    let theme = Library::open(&paths)
        .unwrap()
        .find("matte-black")
        .unwrap()
        .load()
        .unwrap();
    let file = share
        .path()
        .join("defaults/noctalia/palettes/Matte-Black.json");
    let (mut prefix, mut compared) = (String::new(), 0);
    for line in fs::read_to_string(file).unwrap().lines() {
        let line = line.trim().trim_end_matches(',');
        match line {
            "\"terminal\": {" => prefix = "terminal_".into(),
            "\"normal\": {" => prefix = "terminal_normal_".into(),
            "\"bright\": {" => prefix = "terminal_bright_".into(),
            "}" => prefix = "terminal_".into(),
            _ => {}
        }
        let parts: Vec<&str> = line.split('"').collect();
        // Colours under the pointer are the bar's alone.
        if let ["", name, ": ", hex, ""] = parts[..] {
            if !name.ends_with("hover") {
                let ours = theme.color(&format!("{prefix}{name}"));
                assert_eq!(ours.map(|c| c.to_string()).as_deref(), Some(hex), "{name}");
                compared += 1;
            }
        }
    }
    assert_eq!(compared, 35);
}
