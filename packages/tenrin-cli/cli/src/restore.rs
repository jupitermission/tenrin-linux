//! `tenrin restore`: restore points, thin wrappers round snapper's root config.
//!
//! A restore point is a Btrfs snapshot. Limine with limine-snapper-sync lists
//! every one in the boot menu, so a restore point made here is also a
//! bootable way back.

use crate::start_up;
use crate::sys;
use anyhow::{bail, Context, Result};
use std::path::Path;
use std::process::{Command, Stdio};

/// Where snapper keeps its configs; Tenrin's restore points use "root".
const CONFIG_DIR: &str = "/etc/snapper/configs";

/// What to tell someone whose restore points aren't set up, instead of
/// snapper's own error ("The config 'root' does not exist…").
const NOT_SET_UP: &str =
    "Restore points aren't set up on this computer. Run `tenrin doctor` to see what's missing.";

/// Checks that restore points can be made or listed, before snapper is asked.
pub fn ready() -> Result<()> {
    check_set_up(Path::new(CONFIG_DIR), sys::which("snapper").is_some())
}

/// Fails in plain words unless snapper is installed and has a root config.
fn check_set_up(config_dir: &Path, have_snapper: bool) -> Result<()> {
    if !have_snapper || !config_dir.join("root").is_file() {
        bail!(NOT_SET_UP);
    }
    Ok(())
}

fn snapper() -> Result<Command> {
    ready()?;
    Ok(if sys::is_root() {
        Command::new("snapper")
    } else {
        let mut c = Command::new("sudo");
        c.arg("snapper");
        c
    })
}

/// The boot menu puts this exact subvolume on the kernel command line.
fn boot_number(cmdline: &str) -> Option<u32> {
    let flags = cmdline
        .split_ascii_whitespace()
        .find_map(|arg| arg.strip_prefix("rootflags="))?;
    let number = flags
        .split(',')
        .find_map(|flag| flag.strip_prefix("subvol=/@snapshots/"))?
        .strip_suffix("/snapshot")?;
    if !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    number.parse().ok().filter(|&n| n > 0)
}

pub fn current() -> Result<Option<u32>> {
    let cmdline =
        std::fs::read_to_string("/proc/cmdline").context("reading the boot menu choice")?;
    let Some(n) = boot_number(&cmdline) else {
        return Ok(None);
    };
    let mount = Command::new("findmnt")
        .args(["-n", "-o", "FSTYPE", "--mountpoint", "/"])
        .output()
        .context("checking the running system")?;
    if !mount.status.success() {
        bail!("Couldn't check which system is running.");
    }
    Ok((mount.stdout == b"overlay\n").then_some(n))
}

/// Keep the interactive restore tool on the caller's terminal. It saves the
/// previous system and restores the matching kernel before offering a reboot.
pub fn keep() -> Result<()> {
    if current()?.is_none() {
        bail!("Start from a restore point in the boot menu before choosing to keep it.");
    }
    let mut cmd = if sys::is_root() {
        Command::new("/usr/bin/flock")
    } else {
        let mut sudo = Command::new("sudo");
        sudo.arg("/usr/bin/flock");
        sudo
    };
    let status = cmd
        .args([
            "--nonblock",
            "/run/tenrin-restore.lock",
            "/usr/bin/limine-snapper-restore",
        ])
        .status()
        .context("opening the restore tool")?;
    if !status.success() {
        bail!("Couldn't keep the restore point. Check whether another restore is running.");
    }
    Ok(())
}

/// Take a single snapshot of the root config and return its number.
pub fn create(description: &str) -> Result<u32> {
    // The boot menu has only so many places, and gives up its oldest when they
    // are full: that could be the last one that worked. So make room first,
    // rather than wait for the daily clean-up. If it can't, still make one.
    let _ = snapper()?
        .args(["-c", "root", "cleanup", "number"])
        .stdout(Stdio::null())
        .status();
    let mut cmd = snapper()?;
    cmd.args(["-c", "root", "create", "--type", "single"]);
    // The clean-up keeps the newest two of these however many come after, so
    // failed updates can't push out the last system that worked.
    if start_up::worked() {
        cmd.args(["--userdata", "important=yes"]);
    }
    let out = cmd
        // "number" cleanup keeps the most recent N snapshots, so updates
        // never fill the disk.
        .args(["--cleanup-algorithm", "number", "--print-number"])
        .args(["--description", description])
        .stderr(Stdio::inherit())
        .output()
        .context("running snapper")?;
    if !out.status.success() {
        bail!("Couldn't make a restore point (snapper failed; its message is above).");
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.trim()
        .parse()
        .with_context(|| format!("snapper printed {text:?}, not a snapshot number"))
}

/// List snapshots. With `json`, returns snapper's own JSON for printing.
pub fn list(json: bool) -> Result<Option<String>> {
    let mut cmd = snapper()?;
    if json {
        let out = cmd
            .args(["-c", "root", "--jsonout", "list"])
            .stderr(Stdio::inherit())
            .output()
            .context("running snapper")?;
        if !out.status.success() {
            bail!("Couldn't list the restore points (snapper failed; its message is above).");
        }
        Ok(Some(String::from_utf8_lossy(&out.stdout).into_owned()))
    } else {
        let status = cmd
            .args(["-c", "root", "list"])
            .status()
            .context("running snapper")?;
        if !status.success() {
            bail!("Couldn't list the restore points (snapper failed; its message is above).");
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_only_a_boot_menu_restore_point() {
        assert_eq!(
            boot_number("ro rootflags=subvol=/@snapshots/17/snapshot,compress=zstd quiet"),
            Some(17)
        );
        for flags in [
            "subvol=/@",
            "subvol=/@snapshots/0/snapshot",
            "subvol=/@snapshots/abc/snapshot",
            "subvol=/@snapshots/17/snapshot/child",
        ] {
            assert_eq!(boot_number(&format!("rootflags={flags}")), None);
        }
        assert_eq!(
            boot_number("other=rootflags=subvol=/@snapshots/1/snapshot"),
            None
        );
    }

    #[test]
    fn says_plainly_when_restore_points_are_not_set_up() {
        let dir = tempfile::tempdir().unwrap();
        let err = check_set_up(dir.path(), true).unwrap_err().to_string();
        assert!(err.starts_with("Restore points aren't set up"), "{err}");
        assert!(err.contains("tenrin doctor"));
        assert!(!err.contains("man snapper"));
    }

    #[test]
    fn says_the_same_without_snapper() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("root"), "").unwrap();
        assert!(check_set_up(dir.path(), false).is_err());
        assert!(check_set_up(dir.path(), true).is_ok());
    }
}
