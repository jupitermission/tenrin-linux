//! `tenrin recovery-key`: check, add or replace the LUKS2 recovery key on an
//! existing Tenrin install.
//!
//! All cryptography and password prompting stay inside `systemd-cryptenroll`
//! and `cryptsetup`. Passphrases and recovery keys never pass through argv,
//! environment variables, JSON output or files.

use crate::sys;
use anyhow::{bail, ensure, Context, Result};
use serde::Serialize;
use std::fs;
use std::io::IsTerminal;
use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Status {
    pub device: Option<String>,
    pub encrypted: bool,
    pub has_recovery_key: bool,
    pub recovery_slots: Vec<u32>,
}

/// Checks whether the root disk (or `--device`) is LUKS2-encrypted and has a
/// `systemd-recovery` keyslot.
pub fn status(device: Option<&Path>) -> Result<Status> {
    let target = match device {
        Some(path) => {
            ensure!(path.exists(), "Device {} does not exist.", path.display());
            if !is_luks2(path)? {
                return Ok(Status {
                    device: Some(path.display().to_string()),
                    encrypted: false,
                    has_recovery_key: false,
                    recovery_slots: Vec::new(),
                });
            }
            Some(path.to_path_buf())
        }
        None => find_root_luks_device()?,
    };
    let Some(dev) = target else {
        return Ok(Status {
            device: None,
            encrypted: false,
            has_recovery_key: false,
            recovery_slots: Vec::new(),
        });
    };
    let slots = recovery_slots(&dev)?;
    Ok(Status {
        device: Some(dev.display().to_string()),
        encrypted: true,
        has_recovery_key: !slots.is_empty(),
        recovery_slots: slots,
    })
}

/// Enrols a new LUKS2 recovery key on a volume that does not have one yet.
pub fn add(device: Option<&Path>) -> Result<()> {
    let dev = require_luks_device(device)?;
    let existing = recovery_slots(&dev)?;
    if !existing.is_empty() {
        bail!(
            "A recovery key is already set on {}. To replace it with a new one, run: tenrin recovery-key replace",
            dev.display()
        );
    }
    run_cryptenroll(&dev, &["--recovery-key"])?;
    let after = recovery_slots(&dev)?;
    ensure!(
        !after.is_empty(),
        "No recovery key slot was found on {} after enrolment.",
        dev.display()
    );
    println!(
        "\nWrite this recovery key down on paper and keep it somewhere safe, away from this computer.\n\
         It is shown only once and is not saved anywhere."
    );
    Ok(())
}

/// Enrols a fresh LUKS2 recovery key and then wipes any previous recovery key
/// slots. `systemd-cryptenroll --recovery-key --wipe-slot=recovery` writes the
/// new keyslot first and removes old recovery slots only if enrolment succeeds.
pub fn replace(device: Option<&Path>) -> Result<()> {
    let dev = require_luks_device(device)?;
    let had_old = !recovery_slots(&dev)?.is_empty();
    run_cryptenroll(&dev, &["--recovery-key", "--wipe-slot=recovery"])?;
    let after = recovery_slots(&dev)?;
    ensure!(
        !after.is_empty(),
        "No recovery key slot was found on {} after replacement.",
        dev.display()
    );
    if had_old {
        println!(
            "\nWrite this new recovery key down on paper and keep it somewhere safe, away from this computer.\n\
             It is shown only once and is not saved anywhere. Your previous recovery key no longer works."
        );
    } else {
        println!(
            "\nWrite this recovery key down on paper and keep it somewhere safe, away from this computer.\n\
             It is shown only once and is not saved anywhere."
        );
    }
    Ok(())
}

fn require_luks_device(device: Option<&Path>) -> Result<PathBuf> {
    if sys::which("systemd-cryptenroll").is_none() {
        bail!("systemd-cryptenroll is not installed.");
    }
    match device {
        Some(path) => {
            ensure!(path.exists(), "Device {} does not exist.", path.display());
            ensure!(
                is_luks2(path)?,
                "{} is not a LUKS2 encrypted volume.",
                path.display()
            );
            Ok(path.to_path_buf())
        }
        None => {
            let Some(dev) = find_root_luks_device()? else {
                bail!("This system's root disk is not encrypted with LUKS2.");
            };
            Ok(dev)
        }
    }
}

/// Runs a command with sudo only when we are not root and the target is a
/// block device (or otherwise unreadable without root). Regular test files
/// owned by the current user run directly.
fn tool_for(program: &str, target: &Path) -> Command {
    let needs_root = !sys::is_root()
        && fs::metadata(target)
            .map(|m| m.file_type().is_block_device())
            .unwrap_or(true);
    if needs_root {
        let mut c = Command::new("sudo");
        c.arg(program);
        c
    } else {
        Command::new(program)
    }
}

fn is_luks2(device: &Path) -> Result<bool> {
    if sys::which("cryptsetup").is_none() {
        bail!("cryptsetup is not installed.");
    }
    let status = tool_for("cryptsetup", device)
        .args(["isLuks", "--type", "luks2"])
        .arg(device)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("running cryptsetup")?;
    Ok(status.success())
}

fn recovery_slots(device: &Path) -> Result<Vec<u32>> {
    if sys::which("systemd-cryptenroll").is_none() {
        bail!("systemd-cryptenroll is not installed.");
    }
    let out = tool_for("systemd-cryptenroll", device)
        .arg(device)
        .stdin(Stdio::null())
        .output()
        .context("running systemd-cryptenroll")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        bail!(
            "Couldn't read encryption slots on {}: {}",
            device.display(),
            err.trim()
        );
    }
    Ok(parse_recovery_slots(&String::from_utf8_lossy(&out.stdout)))
}

fn run_cryptenroll(device: &Path, args: &[&str]) -> Result<()> {
    let mut cmd = tool_for("systemd-cryptenroll", device);
    if !std::io::stdin().is_terminal() {
        cmd.arg("--unlock-key-file=/dev/stdin");
    }
    let status = cmd
        .args(args)
        .arg(device)
        .status()
        .context("running systemd-cryptenroll")?;
    if !status.success() {
        bail!(
            "Couldn't update the recovery key on {} (systemd-cryptenroll stopped before finishing).",
            device.display()
        );
    }
    Ok(())
}

/// Strips a Btrfs subvolume suffix such as `/dev/mapper/cryptroot[/@]`.
fn strip_mount_source(source: &str) -> &str {
    let trimmed = source.trim();
    match trimmed.find('[') {
        Some(idx) => &trimmed[..idx],
        None => trimmed,
    }
}

/// Walks down from the mounted root source to its backing LUKS2 partition.
fn find_root_luks_device() -> Result<Option<PathBuf>> {
    if sys::which("findmnt").is_none() || sys::which("lsblk").is_none() {
        return Ok(None);
    }
    let mount = Command::new("findmnt")
        .args(["-n", "-o", "SOURCE", "--mountpoint", "/"])
        .output()
        .context("checking the root mount")?;
    if !mount.status.success() {
        return Ok(None);
    }
    let raw = String::from_utf8_lossy(&mount.stdout);
    let source = strip_mount_source(&raw);
    if !source.starts_with('/') {
        return Ok(None);
    }
    let out = Command::new("lsblk")
        .args(["-s", "-n", "-o", "PATH,FSTYPE", source])
        .output()
        .context("checking the root disk")?;
    if !out.status.success() {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(parse_lsblk_luks(&text).map(PathBuf::from))
}

/// Parses `lsblk -s -n -o PATH,FSTYPE <source>` output for the first
/// `crypto_LUKS` backing device.
fn parse_lsblk_luks(output: &str) -> Option<String> {
    for line in output.lines() {
        let mut fields = line.split_whitespace();
        let path = fields.next()?;
        let fstype = fields.next();
        if fstype == Some("crypto_LUKS") && path.starts_with('/') {
            return Some(path.to_owned());
        }
    }
    None
}

/// Parses `systemd-cryptenroll <device>` table output and returns recovery
/// keyslot numbers in order.
fn parse_recovery_slots(output: &str) -> Vec<u32> {
    let mut slots = Vec::new();
    for line in output.lines() {
        let mut fields = line.split_whitespace();
        let Some(slot_str) = fields.next() else {
            continue;
        };
        let Some(kind) = fields.next() else {
            continue;
        };
        if kind == "recovery" {
            if let Ok(slot) = slot_str.parse::<u32>() {
                slots.push(slot);
            }
        }
    }
    slots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_recovery_slots_from_cryptenroll_output() {
        let sample = "\
SLOT TYPE
   0 password
   1 recovery
   2 tpm2
   4 recovery
";
        assert_eq!(parse_recovery_slots(sample), vec![1, 4]);
        assert_eq!(
            parse_recovery_slots("SLOT TYPE\n   0 password\n"),
            Vec::<u32>::new()
        );
    }

    #[test]
    fn finds_backing_luks_partition_from_lsblk() {
        let sample = "\
/dev/mapper/cryptroot btrfs
/dev/nvme0n1p2 crypto_LUKS
/dev/nvme0n1
";
        assert_eq!(parse_lsblk_luks(sample).as_deref(), Some("/dev/nvme0n1p2"));
        assert_eq!(parse_lsblk_luks("/dev/vda2 btrfs\n/dev/vda\n"), None);
    }

    #[test]
    fn strips_btrfs_subvolume_from_mount_source() {
        assert_eq!(
            strip_mount_source("/dev/mapper/cryptroot[/@]\n"),
            "/dev/mapper/cryptroot"
        );
        assert_eq!(strip_mount_source("/dev/sda2\n"), "/dev/sda2");
    }
}
