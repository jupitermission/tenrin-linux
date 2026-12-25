//! Which packages go in, and where pacman may take them from.
use anyhow::{ensure, Context, Result};
use std::{collections::HashSet, fs, os::unix::fs::PermissionsExt, path::Path};

/// The folders on the stick. Nothing is fetched from anywhere else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folders {
    /// Arch's packages, each with its signature.
    pub arch: String,
    /// Arch's lists, core.db and extra.db.
    pub lists: String,
    /// Tenrin's packages and its signed list.
    pub tenrin: String,
}

const NAMES: &str = include_str!("../packages.txt");
const NVIDIA: [&str; 2] = ["nvidia-open", "nvidia-utils"];

pub(crate) fn wanted(nvidia: bool) -> Vec<&'static str> {
    NAMES
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .chain(NVIDIA.into_iter().filter(|_| nvidia))
        .collect()
}

/// name-version-release-architecture.pkg.tar.zst
fn package_name(file: &str) -> Option<&str> {
    let mut parts = file.strip_suffix(".pkg.tar.zst")?.rsplitn(4, '-');
    parts.nth(3)
}

impl Folders {
    /// Looks before anything is erased. pacman still does the real work: it
    /// finds what each package needs and checks every signature.
    pub(crate) fn check(&self, names: &[&str]) -> Result<()> {
        let mut files = HashSet::new();
        for folder in [&self.arch, &self.lists, &self.tenrin] {
            // It goes into pacman's settings and a file:// address as it is.
            ensure!(
                folder.starts_with('/')
                    && folder
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"/._-".contains(&c)),
                "The package folder's path has characters pacman can't take: {folder}"
            );
            for entry in fs::read_dir(folder)
                .with_context(|| format!("Could not look in the package folder {folder}"))?
            {
                files.insert(entry?.file_name().to_string_lossy().into_owned());
            }
        }
        for list in ["core.db", "extra.db", "tenrin.db", "tenrin.db.sig"] {
            ensure!(files.contains(list), "The package folders have no {list}");
        }
        let missing = missing(names, &files);
        ensure!(
            missing.is_empty(),
            "The package folders don't have, with a signature: {}",
            missing.join(" ")
        );
        Ok(())
    }

    /// pacman's settings for this one install. Every path is given, as pacman
    /// would otherwise use the live system's for some even with --root. Hooks
    /// matter most: the new system's own hook builds the start-up files, and
    /// the live system's hooks must not run. There is no address to download
    /// from, so a package the folders lack stops the install.
    ///
    /// Signatures are checked with the live system's keys; the new system gets
    /// its own afterwards.
    pub(crate) fn pacman_conf(&self, root: &str) -> String {
        let Self {
            arch,
            lists,
            tenrin,
        } = self;
        format!(
            "[options]
DBPath = {root}/var/lib/pacman/
CacheDir = {root}/var/cache/pacman/pkg/
CacheDir = {arch}/
CacheDir = {tenrin}/
LogFile = {root}/var/log/pacman.log
GPGDir = /etc/pacman.d/gnupg/
HookDir = {root}/etc/pacman.d/hooks/
Architecture = x86_64
SigLevel = Required DatabaseOptional

[core]
Server = file://{lists}

[extra]
Server = file://{lists}

[tenrin]
SigLevel = Required
Server = file://{tenrin}
"
        )
    }
}

/// Where the new system keeps Tenrin's packages, inside it.
pub(crate) const KEPT: &str = "var/lib/tenrin/repo";

impl Folders {
    /// Copies Tenrin's packages, their signatures and the signed list into
    /// `to`, so the new system can update from them. A link is copied as the
    /// file it leads to: repo-add's lists are links, the stick's are not.
    pub(crate) fn keep_tenrin(&self, to: &Path) -> Result<()> {
        fs::create_dir_all(to)?;
        let mut lists = 0;
        for entry in fs::read_dir(&self.tenrin)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let wanted = name.ends_with(".pkg.tar.zst")
                || name.ends_with(".pkg.tar.zst.sig")
                || name == "tenrin.db"
                || name == "tenrin.db.sig";
            if !wanted || !fs::metadata(entry.path())?.is_file() {
                continue;
            }
            lists += usize::from(name.starts_with("tenrin.db"));
            let target = to.join(&*name);
            fs::copy(entry.path(), &target).with_context(|| format!("Could not copy {name}"))?;
            fs::set_permissions(&target, fs::Permissions::from_mode(0o644))?;
        }
        ensure!(
            lists == 2,
            "The stick's Tenrin list or its signature is missing"
        );
        Ok(())
    }
}

fn missing<'a>(names: &[&'a str], files: &HashSet<String>) -> Vec<&'a str> {
    let have = files
        .iter()
        .filter(|file| files.contains(&format!("{file}.sig")))
        .filter_map(|file| package_name(file))
        .collect::<HashSet<_>>();
    names
        .iter()
        .copied()
        .filter(|name| !have.contains(name))
        .collect()
}

/// Whether any NVIDIA card here is Turing or newer, which nvidia-open needs.
/// `devices` is /sys/bus/pci/devices, read as tenrin-gpu-detect reads it:
/// graphics chips are class 0x03xxxx, NVIDIA is 0x10de and Turing starts at
/// 0x1e00. Older cards get nothing; that's a later piece.
pub(crate) fn needs_nvidia(devices: &Path) -> Result<bool> {
    for entry in fs::read_dir(devices).context("Could not look for graphics cards")? {
        let dir = entry?.path();
        let hex = |name: &str| {
            let text = fs::read_to_string(dir.join(name)).ok()?;
            u32::from_str_radix(text.trim().strip_prefix("0x")?, 16).ok()
        };
        if hex("class").is_some_and(|class| class >> 16 == 0x03)
            && hex("vendor") == Some(0x10de)
            && hex("device").is_some_and(|id| id >= 0x1e00)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_for_the_right_packages() {
        let names = wanted(false);
        for name in [
            "base",
            "linux",
            "tenrin-desktop",
            "tenrin-limine-mkinitcpio-hook",
            "tenrin-limine-snapper-sync",
            "tenrin-plymouth",
            "nftables",
            "iptables",
            "gnome-keyring",
            "pipewire-jack",
            "zram-generator",
        ] {
            assert!(names.contains(&name), "{name}");
        }
        for name in ["nvidia-open", "nvidia-utils", "greetd", "greetd-agreety"] {
            assert!(!names.contains(&name), "{name}");
        }
        assert!(names.iter().all(|n| n
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-.+_@".contains(&c))
            && !n.starts_with('-')));
        assert_eq!(names.iter().collect::<HashSet<_>>().len(), names.len());
        assert_eq!(wanted(true)[names.len()..], NVIDIA);
    }
    #[test]
    fn notices_packages_the_folders_lack() {
        assert_eq!(
            package_name("nftables-1:1.1.7-3-x86_64.pkg.tar.zst"),
            Some("nftables")
        );
        assert_eq!(
            package_name("qt6-multimedia-ffmpeg-6.9-1-any.pkg.tar.zst"),
            Some("qt6-multimedia-ffmpeg")
        );
        assert_eq!(package_name("core.db"), None);
        let files = [
            "linux-7.3-1-x86_64.pkg.tar.zst",
            "linux-7.3-1-x86_64.pkg.tar.zst.sig",
            "linux-firmware-1-1-any.pkg.tar.zst",
            "base-3-3-any.pkg.tar.zst",
            "base-3-3-any.pkg.tar.zst.sig",
        ]
        .map(str::to_owned)
        .into();
        // linux-firmware has no signature.
        assert_eq!(
            missing(&["base", "linux", "linux-firmware", "sudo"], &files),
            ["linux-firmware", "sudo"]
        );
    }
    #[test]
    fn pacman_is_kept_to_the_folders_and_the_new_system() {
        let folders = Folders {
            arch: "/stick/arch".into(),
            lists: "/stick/lists".into(),
            tenrin: "/stick/tenrin".into(),
        };
        let conf = folders.pacman_conf("/run/new");
        for line in conf.lines().filter(|l| l.contains(" = /")) {
            assert!(
                line.contains(" = /run/new/")
                    || line.contains(" = /stick/")
                    || line == "GPGDir = /etc/pacman.d/gnupg/",
                "{line}"
            );
        }
        assert!(conf.lines().all(|l| !l.starts_with("Include")));
        assert!(conf
            .lines()
            .filter(|l| l.starts_with("Server"))
            .all(|l| l.starts_with("Server = file:///stick/")));
        assert!(conf.contains("\nSigLevel = Required DatabaseOptional\n"));
        assert!(conf.contains("[tenrin]\nSigLevel = Required\n"));
        for bad in ["relative", "/a b", "/a\nServer = x", "/nowhere-at-all"] {
            let folders = Folders {
                arch: bad.into(),
                lists: "/".into(),
                tenrin: "/".into(),
            };
            assert!(folders.check(&[]).is_err());
        }
    }
    #[test]
    fn keeps_tenrins_packages_and_list_only() {
        let top = std::env::temp_dir().join(format!("tenrin-keep-{}", uuid::Uuid::new_v4()));
        let stick = top.join("stick");
        fs::create_dir_all(stick.join("folder")).unwrap();
        let kept = [
            "tenrin.db",
            "tenrin.db.sig",
            "tenrin-cli-1-1-x86_64.pkg.tar.zst",
            "tenrin-cli-1-1-x86_64.pkg.tar.zst.sig",
        ];
        for name in kept.iter().skip(1).chain(&["versions", "notes.txt"]) {
            fs::write(stick.join(name), name).unwrap();
        }
        // As repo-add leaves it.
        fs::write(stick.join("tenrin.db.tar.gz"), "tenrin.db").unwrap();
        std::os::unix::fs::symlink("tenrin.db.tar.gz", stick.join("tenrin.db")).unwrap();
        let folders = Folders {
            arch: "/".into(),
            lists: "/".into(),
            tenrin: stick.to_string_lossy().into_owned(),
        };
        let to = top.join("new").join(KEPT);
        folders.keep_tenrin(&to).unwrap();
        let mut got = fs::read_dir(&to)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        got.sort();
        let mut want = kept.map(String::from).to_vec();
        want.sort();
        assert_eq!(got, want);
        assert_eq!(
            fs::read_to_string(to.join("tenrin.db")).unwrap(),
            "tenrin.db"
        );
        let mode = fs::metadata(to.join("tenrin.db"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o644);

        fs::remove_file(stick.join("tenrin.db.sig")).unwrap();
        assert!(folders.keep_tenrin(&top.join("again")).is_err());
        fs::remove_dir_all(&top).unwrap();
    }
    #[test]
    fn matches_turing_and_newer_only() {
        let top = std::env::temp_dir().join(format!("tenrin-pci-{}", uuid::Uuid::new_v4()));
        let card = |slot: &str, class: &str, vendor: &str, device: &str| {
            let dir = top.join(slot);
            fs::create_dir_all(&dir).unwrap();
            for (name, value) in [("class", class), ("vendor", vendor), ("device", device)] {
                fs::write(dir.join(name), format!("{value}\n")).unwrap();
            }
        };
        assert!(needs_nvidia(&top).is_err());
        card("0", "0x030000", "0x8086", "0x9a49"); // Intel
        card("1", "0x030000", "0x10de", "0x1db6"); // Volta
        card("2", "0x040300", "0x10de", "0x228e"); // a new card's sound chip
        fs::create_dir(top.join("3")).unwrap();
        assert!(!needs_nvidia(&top).unwrap());
        card("4", "0x030200", "0x10de", "0x1e00"); // the first Turing
        assert!(needs_nvidia(&top).unwrap());
        fs::remove_dir_all(&top).unwrap();
    }
}
