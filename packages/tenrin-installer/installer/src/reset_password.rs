//! `tenrin-reset-password`: live-USB helper to reset a user's sign-in password
//! on an installed Tenrin system once its encrypted disk is unlocked (or by
//! unlocking it first via `cryptsetup open`, which accepts either the disk
//! password or a LUKS2 recovery key).
//!
//! Passwords are read with terminal echo off into wiped `Secret` buffers and
//! piped straight to `chpasswd` inside an isolated `chroot`. Nothing is saved
//! or logged, and any mount or LUKS mapping opened here is always cleaned up.

use crate::{
    clean_up, command, devices, finish, no_crash_dumps, remove, run,
    settings::{wipe, Secret, LONGEST},
    Disk, Made,
};
use anyhow::{bail, ensure, Context, Result};
use std::{
    fs,
    io::{self, BufRead, Read, Write},
    os::fd::AsRawFd,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use uuid::Uuid;

const SHORTEST: usize = 8;
const USAGE: &str = "\
usage: tenrin-reset-password [--device <path>] [--user <username>]

Reset a user's sign-in password on an installed Tenrin disk from the live USB.
If the disk is already unlocked (e.g. /dev/mapper/...), pass it or pick it from
the list. If it is still locked, pick the encrypted partition and enter your
disk password or recovery key when cryptsetup asks.";

#[derive(Debug, Default, PartialEq, Eq)]
struct Args {
    device: Option<PathBuf>,
    user: Option<String>,
    help: bool,
}

fn parse_args(args: &[&str]) -> Result<Args, String> {
    let mut out = Args::default();
    let mut i = 0;
    while i < args.len() {
        match args[i] {
            "-h" | "--help" => {
                out.help = true;
                i += 1;
            }
            "--device" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "missing value after --device".to_owned())?;
                out.device = Some(PathBuf::from(value));
                i += 2;
            }
            "--user" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "missing value after --user".to_owned())?;
                out.user = Some((*value).to_owned());
                i += 2;
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Candidate {
    path: String,
    label: String,
    locked: bool,
}

/// Flattens the lsblk tree into unlocked Btrfs crypt mappings and locked LUKS
/// partitions that could hold a Tenrin install.
fn candidates_from(disks: &[Disk]) -> Vec<Candidate> {
    fn walk(disk: &Disk, parent_model: Option<&str>, out: &mut Vec<Candidate>) {
        let model = disk
            .model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or(parent_model);
        let size = format_size(disk.size);
        if disk.kind == "crypt" && disk.fstype.as_deref() == Some("btrfs") {
            let extra = model.map(|m| format!(" on {m}")).unwrap_or_default();
            out.push(Candidate {
                path: disk.path.clone(),
                label: format!("{} ({size}{extra}, unlocked)", disk.path),
                locked: false,
            });
        } else if disk.fstype.as_deref() == Some("crypto_LUKS") && disk.children.is_empty() {
            let extra = model.map(|m| format!(" on {m}")).unwrap_or_default();
            out.push(Candidate {
                path: disk.path.clone(),
                label: format!("{} ({size}{extra}, locked LUKS)", disk.path),
                locked: true,
            });
        }
        for child in &disk.children {
            walk(child, model, out);
        }
    }
    let mut out = Vec::new();
    for disk in disks {
        walk(disk, None, &mut out);
    }
    out
}

fn format_size(bytes: u64) -> String {
    const GB: u64 = 1_000_000_000;
    const MB: u64 = 1_000_000;
    if bytes >= GB {
        format!("{} GB", (bytes + GB / 2) / GB)
    } else {
        format!("{} MB", (bytes + MB / 2) / MB)
    }
}

/// Human login accounts in `/etc/passwd` (UID >= 1000, not `nobody`, real shell).
fn login_users(passwd: &str) -> Vec<String> {
    let mut users = Vec::new();
    for line in passwd.lines() {
        let fields: Vec<&str> = line.split(':').collect();
        if fields.len() < 7 {
            continue;
        }
        let name = fields[0];
        let Ok(uid) = fields[2].parse::<u32>() else {
            continue;
        };
        let shell = fields[6];
        if uid >= 1000
            && uid != 65534
            && name != "nobody"
            && !shell.is_empty()
            && !shell.ends_with("/nologin")
            && !shell.ends_with("/false")
        {
            users.push(name.to_owned());
        }
    }
    users
}

fn check_new_password(password: &[u8]) -> Result<()> {
    let text = std::str::from_utf8(password)
        .ok()
        .filter(|t| t.len() <= LONGEST && !t.chars().any(char::is_control))
        .context("The password can't be very long or contain control characters.")?;
    ensure!(
        text.chars().count() >= SHORTEST,
        "The password needs at least {SHORTEST} characters."
    );
    Ok(())
}

/// Restores terminal echo when dropped, even on error.
struct EchoGuard {
    fd: i32,
    saved: libc::termios,
}
impl EchoGuard {
    fn disable(fd: i32) -> Result<Option<Self>> {
        if unsafe { libc::isatty(fd) } != 1 {
            return Ok(None);
        }
        let mut saved = unsafe { std::mem::zeroed::<libc::termios>() };
        ensure!(
            unsafe { libc::tcgetattr(fd, &mut saved) } == 0,
            "Could not read terminal settings"
        );
        let mut quiet = saved;
        quiet.c_lflag &= !libc::ECHO;
        ensure!(
            unsafe { libc::tcsetattr(fd, libc::TCSANOW, &quiet) } == 0,
            "Could not hide typed password on this terminal"
        );
        Ok(Some(Self { fd, saved }))
    }
}
impl Drop for EchoGuard {
    fn drop(&mut self) {
        unsafe {
            libc::tcsetattr(self.fd, libc::TCSANOW, &self.saved);
        }
    }
}

/// Reads one password line straight into a `Secret` without echoing it.
fn read_secret_line(prompt: &str) -> Result<Secret> {
    let stdin = io::stdin();
    let fd = stdin.as_raw_fd();
    let is_tty = unsafe { libc::isatty(fd) } == 1;
    if is_tty {
        print!("{prompt}");
        io::stdout().flush()?;
    }
    let _guard = EchoGuard::disable(fd)?;
    let mut secret = Secret::empty();
    let mut byte = [0u8; 1];
    let mut reader = stdin.lock();
    loop {
        let n = reader.read(&mut byte)?;
        if n == 0 || byte[0] == b'\n' {
            break;
        }
        if byte[0] == b'\r' {
            continue;
        }
        if secret.bytes().len() >= LONGEST {
            wipe(&mut byte);
            if is_tty {
                println!();
            }
            bail!("The password is too long.");
        }
        // Push raw byte into Secret safely.
        secret.push_raw_byte(byte[0]);
        wipe(&mut byte);
    }
    drop(_guard);
    if is_tty {
        println!();
    }
    Ok(secret)
}

fn prompt_line(prompt: &str) -> Result<String> {
    print!("{prompt}");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    Ok(line.trim().to_owned())
}

fn choose_device(explicit: Option<&Path>) -> Result<(PathBuf, bool)> {
    if let Some(path) = explicit {
        ensure!(path.exists(), "Device {} does not exist.", path.display());
        let is_luks = command("cryptsetup", &["isLuks"])
            .arg(path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        return Ok((path.to_path_buf(), is_luks));
    }
    let found = candidates_from(&devices()?);
    if found.is_empty() {
        bail!(
            "No unlocked Tenrin volume or locked LUKS partition was found.\n\
             You can pass a device directly with: tenrin-reset-password --device /dev/..."
        );
    }
    if found.len() == 1 {
        println!("Found: {}", found[0].label);
        return Ok((PathBuf::from(&found[0].path), found[0].locked));
    }
    println!("Choose the Tenrin disk:");
    for (idx, item) in found.iter().enumerate() {
        println!("  {}) {}", idx + 1, item.label);
    }
    let answer = prompt_line("Number: ")?;
    let pick: usize = answer
        .parse()
        .ok()
        .filter(|&n| (1..=found.len()).contains(&n))
        .context("That isn't one of the listed numbers.")?;
    let chosen = &found[pick - 1];
    Ok((PathBuf::from(&chosen.path), chosen.locked))
}

fn choose_user(users: &[String], explicit: Option<&str>) -> Result<String> {
    ensure!(
        !users.is_empty(),
        "No user accounts were found in /etc/passwd on that disk."
    );
    if let Some(wanted) = explicit {
        ensure!(
            users.iter().any(|u| u == wanted),
            "User '{wanted}' was not found on that disk (available: {}).",
            users.join(", ")
        );
        return Ok(wanted.to_owned());
    }
    if users.len() == 1 {
        println!("Account: {}", users[0]);
        return Ok(users[0].clone());
    }
    println!("Choose the account whose sign-in password to reset:");
    for (idx, user) in users.iter().enumerate() {
        println!("  {}) {user}", idx + 1);
    }
    let answer = prompt_line("Number: ")?;
    let pick: usize = answer
        .parse()
        .ok()
        .filter(|&n| (1..=users.len()).contains(&n))
        .context("That isn't one of the listed numbers.")?;
    Ok(users[pick - 1].clone())
}

fn sync_root(root: &Path) -> Result<()> {
    let dir = fs::File::open(root)?;
    if unsafe { libc::syncfs(dir.as_raw_fd()) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

/// Runs the password reset flow. Re-execs through `sudo` if not already root.
pub(crate) fn run_cli(args: &[&str]) -> Option<Result<bool>> {
    let parsed = match parse_args(args) {
        Ok(parsed) => parsed,
        Err(msg) => {
            eprintln!("{msg}\n\n{USAGE}");
            return None;
        }
    };
    if parsed.help {
        println!("{USAGE}");
        return Some(Ok(true));
    }
    Some(execute(parsed).map(|()| true))
}

fn execute(args: Args) -> Result<()> {
    no_crash_dumps()?;
    if unsafe { libc::geteuid() } != 0 {
        let exe = std::env::current_exe().context("Could not find this program")?;
        let mut cmd = Command::new("/usr/bin/sudo");
        cmd.arg(exe).arg("reset-password");
        if let Some(dev) = &args.device {
            cmd.arg("--device").arg(dev);
        }
        if let Some(user) = &args.user {
            cmd.arg("--user").arg(user);
        }
        let err = cmd.exec();
        bail!("Could not run sudo: {err}. Run this command as root instead.");
    }

    let (device, locked) = choose_device(args.device.as_deref())?;
    let id = Uuid::new_v4().simple().to_string();
    let mut made = Vec::new();
    let result = (|| -> Result<String> {
        let volume = if locked {
            let map = format!("tenrin-reset-{id}");
            println!(
                "Unlocking {} (enter your disk password or recovery key):",
                device.display()
            );
            made.push(Made::Mapping(map.clone()));
            let status = Command::new("/usr/bin/cryptsetup")
                .arg("open")
                .arg(&device)
                .arg(&map)
                .status()
                .context("Could not start cryptsetup")?;
            ensure!(status.success(), "Could not unlock {}.", device.display());
            PathBuf::from(format!("/dev/mapper/{map}"))
        } else {
            device.clone()
        };

        let mount_dir = format!("/run/tenrin-reset-{id}");
        fs::create_dir(&mount_dir).with_context(|| format!("Could not make {mount_dir}"))?;
        made.push(Made::Folder(mount_dir.clone()));
        made.push(Made::Mount(mount_dir.clone()));

        let vol_str = volume.to_str().context("Volume path is not valid UTF-8")?;
        let fstype = command("blkid", &["-p", "-s", "TYPE", "-o", "value", vol_str])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_default();
        if fstype == "btrfs" {
            run(
                "mount",
                &["-t", "btrfs", "-o", "subvol=/@", vol_str, &mount_dir],
                None,
            )
            .context("Could not mount the Tenrin system subvolume (@)")?;
        } else {
            run("mount", &[vol_str, &mount_dir], None)
                .context("Could not mount the unlocked volume")?;
        }

        let root = Path::new(&mount_dir);
        let passwd_path = root.join("etc/passwd");
        ensure!(
            passwd_path.is_file() && root.join("usr/bin/chpasswd").exists(),
            "{} does not look like an installed Tenrin system.",
            device.display()
        );
        // Mount /proc and /dev inside the chroot so PAM and chpasswd have
        // /dev/null and /dev/urandom; tracked in `made` so clean_up always
        // unmounts them in reverse order.
        for (inside, fstype, opts, src) in [
            ("proc", "proc", "nosuid,nodev,noexec", "proc"),
            ("dev", "devtmpfs", "mode=0755,nosuid", "dev"),
        ] {
            let dir = format!("{mount_dir}/{inside}");
            fs::create_dir_all(&dir)?;
            made.push(Made::Mount(dir.clone()));
            run("mount", &["-t", fstype, "-o", opts, src, &dir], None)
                .with_context(|| format!("Could not mount /{inside} in the target system"))?;
        }
        let passwd = fs::read_to_string(&passwd_path)?;
        let users = login_users(&passwd);
        let user = choose_user(&users, args.user.as_deref())?;

        let first = read_secret_line(&format!("New sign-in password for {user}: "))?;
        check_new_password(first.bytes())?;
        let second = read_secret_line("Enter it again: ")?;
        ensure!(
            first.bytes() == second.bytes(),
            "The two passwords did not match. Nothing was changed."
        );
        drop(second);

        let line = Secret::join(&[user.as_bytes(), b":", first.bytes(), b"\n"]);
        drop(first);
        let mut chroot = command(
            "unshare",
            &[
                "--fork",
                "--pid",
                "--kill-child",
                "/usr/bin/chroot",
                &mount_dir,
                "/usr/bin/chpasswd",
            ],
        );
        chroot.env("LC_ALL", "C.UTF-8");
        finish(chroot, "chpasswd", Some(line.bytes()))?;
        drop(line);
        sync_root(root)?;
        Ok(user)
    })();

    let user = match result {
        Ok(user) => {
            clean_up(Ok(()), &made, remove)?;
            user
        }
        Err(err) => return clean_up(Err(err), &made, remove),
    };
    println!("✓ Sign-in password updated for {user}.");
    println!(
        "  Your disk password has not changed. After signing in, you can change your\n  \
         disk password or run `tenrin recovery-key replace` if needed."
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_reset_password_arguments() {
        assert_eq!(parse_args(&[]).unwrap(), Args::default());
        assert_eq!(
            parse_args(&["--device", "/dev/mapper/root", "--user", "ada"]).unwrap(),
            Args {
                device: Some(PathBuf::from("/dev/mapper/root")),
                user: Some("ada".into()),
                help: false,
            }
        );
        assert!(parse_args(&["--help"]).unwrap().help);
        assert!(parse_args(&["--device"]).is_err());
        assert!(parse_args(&["--unknown"]).is_err());
    }

    #[test]
    fn lists_only_human_login_accounts() {
        let passwd = "\
root:x:0:0::/root:/usr/bin/bash
daemon:x:2:2::/:/usr/bin/nologin
nobody:x:65534:65534:Kernel Overflow User:/:/usr/bin/nologin
greeter:x:970:970::/var/lib/greetd:/usr/bin/nologin
ada:x:1000:1000:Ada Lovelace:/home/ada:/usr/bin/bash
bob:x:1001:1001:Bob:/home/bob:/usr/bin/zsh
locked:x:1002:1002::/home/locked:/usr/bin/false
";
        assert_eq!(login_users(passwd), vec!["ada", "bob"]);
    }

    #[test]
    fn finds_unlocked_and_locked_luks_candidates() {
        let unlocked_map = Disk {
            path: "/dev/mapper/cryptroot".into(),
            kind: "crypt".into(),
            fstype: Some("btrfs".into()),
            size: 500_000_000_000,
            ..Disk::default()
        };
        let open_part = Disk {
            path: "/dev/nvme0n1p2".into(),
            kind: "part".into(),
            fstype: Some("crypto_LUKS".into()),
            size: 500_000_000_000,
            children: vec![unlocked_map],
            ..Disk::default()
        };
        let locked_part = Disk {
            path: "/dev/sda2".into(),
            kind: "part".into(),
            fstype: Some("crypto_LUKS".into()),
            size: 128_000_000_000,
            ..Disk::default()
        };
        let nvme = Disk {
            path: "/dev/nvme0n1".into(),
            model: Some("Nimbus 900".into()),
            kind: "disk".into(),
            children: vec![open_part],
            ..Disk::default()
        };
        let sda = Disk {
            path: "/dev/sda".into(),
            model: Some("Harbour T7".into()),
            kind: "disk".into(),
            children: vec![locked_part],
            ..Disk::default()
        };
        let found = candidates_from(&[nvme, sda]);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].path, "/dev/mapper/cryptroot");
        assert!(!found[0].locked);
        assert!(found[0].label.contains("Nimbus 900"));
        assert_eq!(found[1].path, "/dev/sda2");
        assert!(found[1].locked);
        assert!(found[1].label.contains("Harbour T7"));
    }

    #[test]
    fn validates_new_password_length_and_characters() {
        assert!(check_new_password(b"short").is_err());
        assert!(check_new_password(b"bad\npassword").is_err());
        assert!(check_new_password(b"good password").is_ok());
    }
}
