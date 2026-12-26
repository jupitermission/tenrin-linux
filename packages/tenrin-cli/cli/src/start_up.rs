//! `tenrin start-up`: will this computer start next time?
//!
//! The kernel's drivers are on the disk with the system; the kernel and the
//! files that start it are on the boot partition. An update changes both, and
//! one that stops half-way can leave them different, so the computer can't
//! start. pacman's hooks (tenrin-start-up-*.hook) ask before and after every
//! change, and this leaves what it found in PROBLEM for Restart and Shut down
//! (tenrin-cover), `tenrin update` and `tenrin doctor` to read.
//!
//! Only root can look on the boot partition; anyone may read the answer.

use crate::sys;
use anyhow::{bail, Context, Result};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};
use tenrin_core::files;

/// One plain sentence, there only while something is wrong.
const PROBLEM: &str = "var/lib/tenrin/start-up-problem";
/// There while the system is as it was when it last reached the desktop.
const WORKED: &str = "var/lib/tenrin/worked";
const PACMAN_LOCK: &str = "var/lib/pacman/db.lck";
/// pacman's record of each installed package, and the packages it saved.
const PACMAN_RECORDS: &str = "/var/lib/pacman/local";
const PACMAN_SAVED: &str = "/var/cache/pacman/pkg";
/// Half-written records are moved here, not deleted.
const ASIDE: &str = "/var/lib/tenrin/cut-off";
/// Tenrin's installer writes it, with the kernel line below in it.
const LIMINE_SETTINGS: &str = "etc/default/limine";
/// The system itself, as opposed to a restore point.
const SYSTEM: &str = "rootflags=subvol=/@";

const UNFINISHED: &str = "An update hasn't finished, or was cut off.";

/// What is wrong, as last found. None is good news, or no news.
pub fn problem() -> Option<String> {
    problem_in(Path::new("/"))
}

fn problem_in(root: &Path) -> Option<String> {
    let text = fs::read_to_string(root.join(PROBLEM)).ok()?;
    let line = text.lines().next().unwrap_or("").trim();
    Some(if line.is_empty() { UNFINISHED } else { line }.to_string())
}

/// The system reached the desktop, and no package has changed since.
pub fn worked() -> bool {
    Path::new("/").join(WORKED).is_file() && problem().is_none()
}

/// An update that lost its power leaves pacman's lock behind.
pub fn cut_off() -> bool {
    Path::new("/").join(PACMAN_LOCK).exists() && !pacman_running()
}

/// Before pacman changes anything (its hook, as root).
pub fn begin() -> Result<()> {
    begin_in(Path::new("/"))
}

fn begin_in(root: &Path) -> Result<()> {
    if !applies(root) {
        return Ok(());
    }
    remove(&root.join(WORKED))?;
    files::write_if_changed(&root.join(PROBLEM), &format!("{UNFINISHED}\n"))?;
    Ok(())
}

/// After pacman's other hooks (as root). pacman is still running, and holds
/// its lock, so that isn't looked at.
pub fn finish() -> Result<Option<String>> {
    let root = Path::new("/");
    if !applies(root) {
        return Ok(None);
    }
    record(root, look(root))
}

/// Looks again, asking for the password if need be.
pub fn check() -> Result<Option<String>> {
    if !sys::is_root() {
        return as_root("check");
    }
    let root = Path::new("/");
    if !applies(root) {
        return Ok(None);
    }
    if updating(Path::new("/")) {
        bail!("An update is still running. Try again when it has finished.");
    }
    if cut_off() {
        return record(root, Some(UNFINISHED.to_string()));
    }
    record(root, look(root))
}

/// Makes the start-up files again for the kernel that is installed, then looks.
pub fn repair() -> Result<Option<String>> {
    if !sys::is_root() {
        return as_root("repair");
    }
    if !applies(Path::new("/")) {
        bail!("Tenrin's installer didn't set up this computer's start-up, so there is nothing here to repair.");
    }
    if updating(Path::new("/")) {
        bail!("An update is still running. Try again when it has finished.");
    }
    if cut_off() {
        eprintln!("Clearing what the cut-off update left behind");
        remove(&Path::new("/").join(PACMAN_LOCK))?;
        mend_packages()?;
    }
    eprintln!("Making the start-up files again");
    // Both are looked at afterwards, whatever they answer.
    for program in ["limine-install", "limine-mkinitcpio"] {
        sys::command_to_stderr(program)?
            .status()
            .with_context(|| format!("running {program}"))?;
    }
    check()
}

/// Installs again whatever package was being changed when the power went. pacman
/// takes the old one away and then unpacks the new one, so there is either a
/// record with files missing, or a record half-written, which stops pacman
/// from doing anything at all. The package itself was saved before it began.
fn mend_packages() -> Result<()> {
    let folder = Path::new(PACMAN_SAVED);
    let mut packages = Vec::new();
    let mut files = Vec::new();
    for package in half_recorded(Path::new(PACMAN_RECORDS))? {
        let Some(file) = saved(folder, &package) else {
            bail!(
                "{package} is only half installed, and isn't saved on this computer. \
                 Restart and choose a restore point in the boot menu."
            );
        };
        files.push(file);
        packages.push(package);
    }
    // Only once every one of them can be put back.
    for package in &packages {
        let aside = Path::new(ASIDE).join(package);
        fs::create_dir_all(ASIDE).with_context(|| format!("creating {ASIDE}"))?;
        if aside.exists() {
            fs::remove_dir_all(&aside)?;
        }
        fs::rename(Path::new(PACMAN_RECORDS).join(package), &aside)
            .with_context(|| format!("moving pacman's record of {package} aside"))?;
    }
    // It fails when files are missing, which is the question. One that isn't
    // saved may have lacked a file for years, so it doesn't stop the others.
    let out = Command::new("pacman").args(["-Qkq"]).output()?;
    let names: BTreeSet<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| Some(line.split_once(' ')?.0.to_string()))
        .collect();
    for name in names {
        let record = sys::output(Command::new("pacman").args(["-Q", &name]))?;
        let package = record.trim().replacen(' ', "-", 1);
        if let Some(file) = saved(folder, &package) {
            files.push(file);
            packages.push(package);
        }
    }
    if packages.is_empty() {
        return Ok(());
    }
    eprintln!("Installing again: {}", packages.join(", "));
    // The half that was unpacked is in the way, and belongs to no package.
    // What it needs isn't asked (-dd): other packages may be waiting for the
    // same update, which `tenrin update` finishes after this.
    let status = sys::command_to_stderr("pacman")?
        .args(["-Udd", "--noconfirm", "--overwrite", "*"])
        .args(&files)
        .status()
        .context("running pacman")?;
    if !status.success() {
        bail!(
            "Couldn't install them again (pacman's message is above). \
             Restart and choose a restore point in the boot menu."
        );
    }
    Ok(())
}

/// Packages whose record lacks one of its two parts, as name-version. The list
/// of files is there but empty for a package that only needs others.
fn half_recorded(records: &Path) -> Result<Vec<String>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(records).context("reading pacman's records")? {
        let entry = entry?;
        let whole = fs::metadata(entry.path().join("desc")).is_ok_and(|m| m.len() > 0)
            && entry.path().join("files").is_file();
        if entry.path().is_dir() && !whole {
            found.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    found.sort_unstable();
    Ok(found)
}

/// The saved file of a package: its name-version, the kind of computer, .pkg.
fn saved(folder: &Path, package: &str) -> Option<PathBuf> {
    fs::read_dir(folder).ok()?.flatten().find_map(|entry| {
        let name = entry.file_name().to_string_lossy().into_owned();
        let (arch, kind) = name
            .strip_prefix(package)?
            .strip_prefix('-')?
            .split_once('.')?;
        let is_it = !arch.contains('-') && kind.starts_with("pkg.tar") && !kind.ends_with(".sig");
        is_it.then(|| entry.path())
    })
}

/// Waits for the desktop, then notes that this system works (its service, as
/// root). A start that never gets there leaves no note.
pub fn note_worked(limit: Duration) -> Result<bool> {
    let root = Path::new("/");
    if !applies(root) {
        return Ok(false);
    }
    let end = Instant::now() + limit;
    while !desktop_up(Path::new("/run/user")) {
        if Instant::now() >= end {
            return Ok(false);
        }
        sleep(Duration::from_secs(2));
    }
    // A package being changed right now is no longer what started.
    if updating(Path::new("/")) || check()?.is_some() {
        return Ok(false);
    }
    files::write_if_changed(&root.join(WORKED), "")?;
    Ok(true)
}

/// Tenrin's bar and wallpaper say so in the session's own folder.
fn desktop_up(sessions: &Path) -> bool {
    fs::read_dir(sessions).is_ok_and(|people| {
        people.flatten().any(|person| {
            ["tenrin-bar-ready", "tenrin-wallpaper-ready"]
                .iter()
                .all(|name| person.path().join(name).exists())
        })
    })
}

/// The same command again through sudo. Its words are on the screen already,
/// so only the answer it left is read.
fn as_root(what: &str) -> Result<Option<String>> {
    let status = Command::new("sudo")
        .args(["tenrin", "start-up", what, "--quiet"])
        .status()
        .context("running sudo")?;
    match status.code() {
        Some(0) => Ok(None),
        Some(1) if problem().is_some() => Ok(problem()),
        _ => bail!("Couldn't check the start-up files."),
    }
}

/// Only where Tenrin's installer set up the start-up, and not inside a restore
/// point, where changes are kept only in memory.
fn applies(root: &Path) -> bool {
    let ours = fs::read_to_string(root.join(LIMINE_SETTINGS))
        .is_ok_and(|text| text.split_whitespace().any(|word| word == SYSTEM));
    let in_memory = fs::read_to_string("/proc/mounts").is_ok_and(|mounts| {
        mounts
            .lines()
            .map(|line| line.split(' ').collect::<Vec<_>>())
            .rfind(|m| m.len() > 2 && m[1] == "/")
            .is_some_and(|m| m[2] == "overlay")
    });
    // Tests have a root of their own, and run in containers, which are overlays.
    ours && !(in_memory && root == Path::new("/"))
}

fn record(root: &Path, found: Option<String>) -> Result<Option<String>> {
    match &found {
        Some(what) => {
            files::write_if_changed(&root.join(PROBLEM), &format!("{what}\n"))?;
        }
        None => remove(&root.join(PROBLEM))?,
    }
    Ok(found)
}

fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(e).with_context(|| format!("removing {}", path.display()))
        }
        _ => Ok(()),
    }
}

/// Whether pacman is changing something now. Many things ask pacman a quick
/// question, Tenrin's own start-up look included; only changes take the lock.
fn updating(root: &Path) -> bool {
    root.join(PACMAN_LOCK).exists() && pacman_running()
}

fn pacman_running() -> bool {
    fs::read_dir("/proc").is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            fs::read_to_string(entry.path().join("comm")).is_ok_and(|name| name.trim() == "pacman")
        })
    })
}

/// A start-up file as the boot menu names it: its path on the boot partition,
/// and the checksum Limine holds it to.
#[derive(Debug, PartialEq)]
struct File {
    path: String,
    sum: Option<String>,
}

#[derive(Debug, Default)]
struct Entry {
    system: bool,
    kernel: Option<File>,
    modules: Vec<File>,
}

/// The menu's entries that start the system itself, leaving restore points out.
fn entries(menu: &str) -> Vec<Entry> {
    let mut all: Vec<Entry> = Vec::new();
    for line in menu.lines().map(str::trim) {
        if line.starts_with('/') {
            all.push(Entry::default());
            continue;
        }
        let (Some(entry), Some((name, value))) = (all.last_mut(), line.split_once(':')) else {
            continue;
        };
        let value = value.trim();
        match name {
            "cmdline" | "kernel_cmdline" => {
                entry.system = value.split_whitespace().any(|word| word == SYSTEM)
            }
            "path" | "kernel_path" => entry.kernel = file(value),
            "module_path" => entry.modules.extend(file(value)),
            _ => {}
        }
    }
    all.retain(|entry| entry.system);
    all
}

fn file(value: &str) -> Option<File> {
    let (_, rest) = value.split_once("():/")?;
    let (path, sum) = match rest.split_once('#') {
        Some((path, sum)) => (path, Some(sum.to_string())),
        None => (rest, None),
    };
    Some(File {
        path: path.to_string(),
        sum,
    })
}

/// What would stop the next start, in one sentence, or None.
fn look(root: &Path) -> Option<String> {
    let boot = root.join("boot");
    let first = fs::read(boot.join("EFI/BOOT/BOOTX64.EFI")).unwrap_or_default();
    if !first.starts_with(b"MZ") {
        return Some("The boot menu's program is missing or damaged.".into());
    }
    let menu = fs::read_to_string(boot.join("limine.conf")).unwrap_or_default();
    let entries = entries(&menu);
    if entries.is_empty() {
        return Some("The boot menu has no entry for this system.".into());
    }
    let kernels = kernels(root);
    if kernels.is_empty() {
        return Some("No kernel is installed.".into());
    }
    let mut started = BTreeSet::new();
    for entry in &entries {
        let Some(kernel) = &entry.kernel else {
            return Some("The boot menu's entry names no kernel.".into());
        };
        for file in entry.modules.iter().chain([kernel]) {
            if !whole(&boot, file) {
                return Some("A start-up file is missing or damaged.".into());
            }
        }
        let image = fs::read(boot.join(&kernel.path)).unwrap_or_default();
        let Some((version, _)) = kernels
            .iter()
            .find(|(_, own)| fs::read(own).is_ok_and(|bytes| bytes == image))
        else {
            return Some("The start-up files don't match the installed kernel.".into());
        };
        // The drivers that open the disk are inside one of these, by version.
        let inside: BTreeSet<String> = entry
            .modules
            .iter()
            .flat_map(|file| driver_versions(&boot.join(&file.path)))
            .collect();
        if !inside.is_empty() && !inside.contains(version) {
            return Some("The start-up files don't match the installed kernel.".into());
        }
        started.insert(version.clone());
    }
    if started.len() < kernels.len() {
        return Some("An installed kernel has no start-up files.".into());
    }
    None
}

/// Installed kernels: their version, and pacman's own copy of each.
fn kernels(root: &Path) -> Vec<(String, PathBuf)> {
    let Ok(folders) = fs::read_dir(root.join("usr/lib/modules")) else {
        return Vec::new();
    };
    folders
        .flatten()
        .filter_map(|folder| {
            let own = folder.path().join("vmlinuz");
            let whole = own.is_file()
                && folder.path().join("pkgbase").is_file()
                && folder.path().join("modules.dep").is_file();
            whole.then(|| (folder.file_name().to_string_lossy().into_owned(), own))
        })
        .collect()
}

fn whole(boot: &Path, file: &File) -> bool {
    let path = boot.join(&file.path);
    if !fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() > 0) {
        return false;
    }
    let Some(expected) = &file.sum else {
        return true;
    };
    // Limine's checksums are BLAKE2b, as coreutils makes.
    sys::output(Command::new("b2sum").arg("--").arg(&path)).is_ok_and(|text| {
        text.trim_start_matches('\\')
            .split_whitespace()
            .next()
            .is_some_and(|sum| sum.eq_ignore_ascii_case(expected))
    })
}

/// The kernel versions whose drivers are in a start-up image. None can be read
/// from one that isn't an initramfs (processor updates, say).
fn driver_versions(image: &Path) -> BTreeSet<String> {
    sys::output(Command::new("lsinitcpio").arg("--list").arg(image))
        .map(|text| versions_in(&text))
        .unwrap_or_default()
}

fn versions_in(list: &str) -> BTreeSet<String> {
    list.lines()
        .filter_map(|line| line.split_once("lib/modules/")?.1.split_once('/'))
        .map(|(version, _)| version.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KERNEL: &str = "6.0.1-arch1-1";

    fn put(root: &Path, path: &str, text: &str) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn sum(root: &Path, path: &str) -> String {
        let text = sys::output(Command::new("b2sum").arg(root.join(path))).unwrap();
        text.split_whitespace().next().unwrap().to_string()
    }

    /// A pacman that only reads isn't an update; one holding the lock is.
    #[test]
    fn a_question_to_pacman_is_not_an_update() {
        let dir = tempfile::tempdir().unwrap();
        let pacman = dir.path().join("pacman");
        std::os::unix::fs::symlink("/usr/bin/sleep", &pacman).unwrap();
        let mut asking = Command::new(&pacman).arg("30").spawn().unwrap();
        while !pacman_running() {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let reading = updating(dir.path());
        put(dir.path(), PACMAN_LOCK, "");
        let changing = updating(dir.path());
        asking.kill().unwrap();
        asking.wait().unwrap();
        assert!(!reading);
        assert!(changing);
    }

    /// A small system as the installer leaves it, with one restore point whose
    /// files are gone: that is not what the computer starts by itself.
    fn system() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        put(
            root,
            LIMINE_SETTINGS,
            &format!("KERNEL_CMDLINE[default]=rw {SYSTEM} quiet\n"),
        );
        put(root, "boot/EFI/BOOT/BOOTX64.EFI", "MZ limine");
        put(root, "boot/id/linux/vmlinuz", "kernel one");
        put(root, "boot/id/linux/initramfs", "not really one");
        for file in ["pkgbase", "modules.dep"] {
            put(root, &format!("usr/lib/modules/{KERNEL}/{file}"), "linux");
        }
        put(
            root,
            &format!("usr/lib/modules/{KERNEL}/vmlinuz"),
            "kernel one",
        );
        let menu = format!(
            "timeout: 1\n/+Tenrin Linux\ncomment: machine-id=x\n  //linux\n  protocol: linux\n  \
             path: boot():/id/linux/vmlinuz#{}\n  cmdline: rw {SYSTEM} quiet\n  \
             module_path: boot():/id/linux/initramfs#{}\n  //Snapshots\n    ///one\n    \
             cmdline: rw rootflags=subvol=/@snapshots/1/snapshot\n    path: boot():/gone#00\n",
            sum(root, "boot/id/linux/vmlinuz"),
            sum(root, "boot/id/linux/initramfs"),
        );
        put(root, "boot/limine.conf", &menu);
        dir
    }

    #[test]
    fn a_whole_system_is_fine() {
        assert_eq!(look(system().path()), None);
    }

    #[test]
    fn a_kernel_that_moved_on_alone_is_found() {
        let dir = system();
        put(
            dir.path(),
            &format!("usr/lib/modules/{KERNEL}/vmlinuz"),
            "kernel two",
        );
        assert!(look(dir.path()).unwrap().contains("don't match"));
    }

    #[test]
    fn a_damaged_or_missing_file_is_found() {
        let dir = system();
        put(dir.path(), "boot/id/linux/initramfs", "half");
        assert!(look(dir.path()).unwrap().contains("damaged"));
        fs::remove_file(dir.path().join("boot/id/linux/initramfs")).unwrap();
        assert!(look(dir.path()).unwrap().contains("missing"));
        let dir = system();
        put(dir.path(), "boot/EFI/BOOT/BOOTX64.EFI", "");
        assert!(look(dir.path()).unwrap().contains("boot menu's program"));
    }

    #[test]
    fn a_kernel_without_start_up_files_is_found() {
        let dir = system();
        for file in ["pkgbase", "modules.dep", "vmlinuz"] {
            put(dir.path(), &format!("usr/lib/modules/7.0.0/{file}"), "new");
        }
        assert!(look(dir.path()).unwrap().contains("no start-up files"));
    }

    #[test]
    fn a_change_is_unfinished_until_it_has_been_looked_at() {
        let dir = system();
        let root = dir.path();
        put(root, WORKED, "");
        begin_in(root).unwrap();
        assert_eq!(problem_in(root).as_deref(), Some(UNFINISHED));
        assert!(!root.join(WORKED).exists());
        record(root, look(root)).unwrap();
        assert_eq!(problem_in(root), None);
    }

    #[test]
    fn other_computers_are_left_alone() {
        let dir = system();
        put(
            dir.path(),
            LIMINE_SETTINGS,
            "KERNEL_CMDLINE[default]=root=/dev/sda2\n",
        );
        begin_in(dir.path()).unwrap();
        assert_eq!(problem_in(dir.path()), None);
    }

    #[test]
    fn reads_the_drivers_versions() {
        let list = "usr/lib/modules/6.1-a/kernel/x.ko\nlib/modules/6.1-a/modules.dep\nusr/bin/sh\n";
        assert_eq!(versions_in(list), BTreeSet::from(["6.1-a".to_string()]));
    }

    #[test]
    fn finds_a_half_written_record_and_its_saved_package() {
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), "local/ALPM_DB_VERSION", "9");
        for part in ["desc", "files", "mtree"] {
            put(dir.path(), &format!("local/bash-5.3-1/{part}"), "x");
        }
        put(dir.path(), "local/linux-7.0-1/mtree", "x");
        put(dir.path(), "local/base-3-3/desc", "x");
        put(dir.path(), "local/base-3-3/files", "");
        let half = half_recorded(&dir.path().join("local")).unwrap();
        assert_eq!(half, ["linux-7.0-1"]);
        for name in [
            "linux-7.0-1-x86_64.pkg.tar.zst.sig",
            "linux-7.0-1-x86_64.pkg.tar.zst",
            "linux-7.0-10-x86_64.pkg.tar.zst",
        ] {
            put(dir.path(), &format!("saved/{name}"), "x");
        }
        let folder = dir.path().join("saved");
        let file = saved(&folder, "linux-7.0-1").unwrap();
        assert_eq!(file.file_name().unwrap(), "linux-7.0-1-x86_64.pkg.tar.zst");
        assert_eq!(saved(&folder, "linux-6.0-1"), None);
    }

    #[test]
    fn the_desktop_needs_both_its_parts() {
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), "1000/tenrin-bar-ready", "");
        assert!(!desktop_up(dir.path()));
        put(dir.path(), "1000/tenrin-wallpaper-ready", "");
        assert!(desktop_up(dir.path()));
    }
}
