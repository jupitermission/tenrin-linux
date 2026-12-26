//! Where Tenrin reads and writes files.
//!
//! Every location can be overridden by an environment variable so tests and
//! development builds never touch the real system:
//!
//! | What                    | Default                                   | Override              |
//! |-------------------------|-------------------------------------------|-----------------------|
//! | Package data (layer 1)  | `/usr/share/tenrin`                       | `TENRIN_SHARE_DIR`    |
//! | Per-user data (layer 2) | `$XDG_DATA_HOME/tenrin` (`~/.local/share`)| `XDG_DATA_HOME`       |
//! | Per-user state          | `$XDG_STATE_HOME/tenrin` (`~/.local/state`)| `XDG_STATE_HOME`     |
//! | Your own files          | `$XDG_CONFIG_HOME/tenrin` (`~/.config`)   | `XDG_CONFIG_HOME`     |
//! | PCI devices (GPUs)      | `/sys/bus/pci/devices`                    | `TENRIN_PCI_DEVICES`  |
//!
//! Layer 3 (`~/.config/<app>/custom.conf`) is owned by the user and is never
//! written by Tenrin.

use anyhow::{Context, Result};
use std::env;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Paths {
    /// The user's home directory.
    pub home: PathBuf,
    /// Package-owned data, e.g. `/usr/share/tenrin`.
    pub share: PathBuf,
    /// Per-user Tenrin data, e.g. `~/.local/share/tenrin`.
    pub data: PathBuf,
    /// Per-user Tenrin state, e.g. `~/.local/state/tenrin`.
    pub state: PathBuf,
    /// The kernel's list of PCI devices, read for the GPU check.
    pub pci_devices: PathBuf,
    /// The kernel's list of running programs, read to find AI agent sessions.
    pub proc: PathBuf,
    /// Your own files: ~/.config/tenrin
    pub config: PathBuf,
}

impl Paths {
    pub fn from_env() -> Result<Self> {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .context("HOME is not set")?;
        let xdg = |var: &str, fallback: &str| -> PathBuf {
            match env::var_os(var) {
                Some(v) if !v.is_empty() => PathBuf::from(v),
                _ => home.join(fallback),
            }
        };
        let share = env::var_os("TENRIN_SHARE_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/usr/share/tenrin"));
        let pci_devices = env::var_os("TENRIN_PCI_DEVICES")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/sys/bus/pci/devices"));
        Ok(Self {
            home: home.clone(),
            share,
            pci_devices,
            proc: PathBuf::from("/proc"),
            data: xdg("XDG_DATA_HOME", ".local/share").join("tenrin"),
            state: xdg("XDG_STATE_HOME", ".local/state").join("tenrin"),
            config: xdg("XDG_CONFIG_HOME", ".config").join("tenrin"),
        })
    }

    /// Theme files rendered by Noctalia's Tenrin templates.
    pub fn generated_colours_dir(&self) -> PathBuf {
        self.data.join("current").join("theme")
    }

    /// Tenrin's own themes, a folder each.
    pub fn themes_dir(&self) -> PathBuf {
        self.share.join("themes")
    }

    /// Themes you've added or made, a folder each: ~/.config/tenrin/themes
    pub fn own_themes_dir(&self) -> PathBuf {
        self.config.join("themes")
    }

    /// The templates a theme's colours go into, one for each app's file.
    pub fn theme_templates_dir(&self) -> PathBuf {
        self.share.join("defaults/noctalia/templates")
    }

    /// Tenrin's wallpapers.
    pub fn wallpapers_dir(&self) -> PathBuf {
        self.share.join("wallpapers")
    }

    /// Your own wallpapers: ~/Pictures/Wallpapers
    pub fn pictures_dir(&self) -> PathBuf {
        self.home.join("Pictures/Wallpapers")
    }

    /// The wallpaper in use, and the last one you had with each theme.
    pub fn wallpapers_file(&self) -> PathBuf {
        self.state.join("wallpapers.toml")
    }

    /// foot's text-size override written by `tenrin text-size`.
    pub fn foot_text_size_file(&self) -> PathBuf {
        self.data.join("current").join("foot-text-size.ini")
    }

    /// Noctalia's Tenrin defaults link (~/.config/noctalia/00-tenrin.toml).
    pub fn noctalia_config_file(&self) -> PathBuf {
        self.config
            .parent()
            .unwrap_or(&self.home)
            .join("noctalia")
            .join("00-tenrin.toml")
    }

    /// The person's appearance settings, one "key=value" a line: text_size
    /// and reduce_motion. Tenrin's apps read and watch it too.
    pub fn appearance_file(&self) -> PathBuf {
        self.state.join("appearance")
    }

    /// Your reminders, written by `tenrin reminder`.
    pub fn reminders_file(&self) -> PathBuf {
        self.config.join("reminders")
    }

    /// Your AI agents and accounts, written by `tenrin agent` (or by hand).
    pub fn agents_file(&self) -> PathBuf {
        self.config.join("agents")
    }

    /// Cached meters, last-switch undo record, and per-account auth snapshots.
    pub fn agents_state_dir(&self) -> PathBuf {
        self.state.join("agents")
    }

    /// The user's home directory, for locating agent CLI config folders.
    pub fn home_dir(&self) -> Result<PathBuf> {
        Ok(self.home.clone())
    }

    /// The clipboard history, one file a copy.
    pub fn clipboard_dir(&self) -> PathBuf {
        self.state.join("clipboard")
    }

    /// There while the clipboard history is switched off.
    pub fn clipboard_off_file(&self) -> PathBuf {
        self.state.join("clipboard-off")
    }

    /// The GPU settings `tenrin-gpu-detect` wrote for this computer.
    pub fn gpu_env_file(&self) -> PathBuf {
        self.state.join("gpu.env")
    }

    /// Packaged migrations, run in order by `tenrin update`.
    pub fn migrations_dir(&self) -> PathBuf {
        self.share.join("migrations")
    }

    /// One line per migration that has completed for this user.
    pub fn migrations_done_file(&self) -> PathBuf {
        self.state.join("migrations.done")
    }
}
