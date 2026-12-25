//! Invoked by tests/installer-guest.sh in a disposable QEMU guest only.
use anyhow::{bail, ensure, Context, Result};
use std::{
    fs,
    io::{Read, Write},
    os::fd::AsRawFd,
    os::unix::fs::OpenOptionsExt,
    path::Path,
    process::{Command, Stdio},
};
use tenrin_installer::{
    candidate, install, inventory,
    luks::{LuksControl, OpenOptions, Passphrase, RecoveryKey, UnlockKey},
    no_crash_dumps, offer, rehearse_watched, Disk, Folders, Moment, Offer, Settings,
};

const BOOT: &str = "tenrin-boot-01";
const TARGET: &str = "tenrin-blank-02";
const KEEP: &str = "tenrin-keep-03";
const STARTED: &str = "The installer started from this disk.";
const NO_SERIAL: &str =
    "This disk does not give a serial number, so it cannot be told apart safely.";
const UNKNOWN_START: &str = "The disk the installer started from could not be identified, so no disk can be offered safely.";

fn check(tool: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(tool).args(args).output()?;
    ensure!(
        out.status.success(),
        "{tool} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}
struct Secret([u8; 32]);
impl Drop for Secret {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            // The compiler must retain the wipe even when this is the last use.
            unsafe { std::ptr::write_volatile(byte, 0) }
        }
    }
}

fn verify_tree(device: &str) -> Result<()> {
    ensure!(check("blkid", &["-p", "-s", "TYPE", "-o", "value", device])? == "btrfs");
    let dir = "/run/tenrin-check";
    fs::create_dir(dir)?;
    check(
        "mount",
        &["-o", "ro,rescue=nologreplay,subvolid=5", device, dir],
    )?;
    let result = (|| -> Result<()> {
        let listing = check("btrfs", &["subvolume", "list", dir])?;
        let mut names = listing
            .lines()
            .map(|line| {
                line.split_once(" path ")
                    .map(|(_, path)| path)
                    .unwrap_or("")
            })
            .collect::<Vec<_>>();
        names.sort_unstable();
        ensure!(
            names == ["@", "@home", "@pkg", "@snapshots", "@var_log"],
            "Unexpected subvolumes: {names:?}"
        );
        Ok(())
    })();
    check("umount", &[dir])?;
    fs::remove_dir(dir)?;
    result
}

/// The guard's answer on this guest's real disks, printed for the log.
fn guard() -> Result<Offer> {
    let disks = inventory()?;
    let start = disks
        .iter()
        .filter_map(Disk::identity)
        .find(|id| id.serial == BOOT);
    ensure!(start.is_some(), "The start-up disk has no identity");
    let answer = offer(&disks, start.as_ref());
    for disk in &answer.offered {
        println!("guard offers {:?}", disk.identity());
    }
    for refused in &answer.refused {
        println!(
            "guard refuses {:?}: {}",
            refused.disk.identity(),
            refused.reason
        );
    }
    Ok(answer)
}
fn serial(disk: &Disk) -> String {
    disk.identity().map(|id| id.serial).unwrap_or_default()
}
/// The whole answer must match, in any order: serials offered, then serials
/// refused with the reason for each.
fn expect(answer: &Offer, offered: &[&str], refused: &[(&str, &str)]) -> Result<()> {
    let mut found = answer.offered.iter().map(serial).collect::<Vec<_>>();
    found.sort_unstable();
    ensure!(found == offered, "Guard offered {found:?}");
    let mut found = answer
        .refused
        .iter()
        .map(|r| (serial(&r.disk), r.reason))
        .collect::<Vec<_>>();
    found.sort_unstable();
    ensure!(
        found
            .iter()
            .map(|(id, why)| (id.as_str(), *why))
            .eq(refused.iter().copied()),
        "Guard refused {found:?}"
    );
    Ok(())
}

/// The kernel's answer to an exclusive open from outside the disk step.
fn rival(path: &str) -> std::io::Result<fs::File> {
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_EXCL)
        .open(path)
}
fn target_path() -> Result<String> {
    let list = check("lsblk", &["-dn", "-o", "PATH,SERIAL"])?;
    list.lines()
        .find_map(|line| line.trim().strip_suffix(TARGET))
        .map(|path| path.trim().to_owned())
        .context("No target disk")
}

fn expect_busy(what: &str, error: Option<std::io::Error>) -> Result<()> {
    match error {
        Some(e) if e.raw_os_error() == Some(libc::EBUSY) => Ok(()),
        other => bail!("{what} was not refused as busy: {other:?}"),
    }
}
/// With the partitions claimed, nobody else may claim them or the whole disk,
/// or make the kernel read the partition table again.
fn partitions_held(disk: &str) -> Result<()> {
    let name = disk.strip_prefix("/dev/").context("Unexpected disk path")?;
    let mut parts = 0;
    for entry in fs::read_dir(format!("/sys/class/block/{name}/"))? {
        let dir = entry?.path();
        if dir.join("partition").exists() {
            let part = dir.file_name().unwrap().to_string_lossy();
            let path = format!("/dev/{part}");
            expect_busy(&format!("A claim on {path}"), rival(&path).err())?;
            parts += 1;
        }
    }
    ensure!(parts == 2, "Expected two partitions, found {parts}");
    let fresh = fs::File::open(disk)?;
    // BLKRRPART, Linux x86-64.
    let done = unsafe { libc::ioctl(fresh.as_raw_fd(), 0x125f) };
    let error = (done < 0).then(std::io::Error::last_os_error);
    expect_busy("Reading the partition table again", error)
}

/// Mappings, mounts and folders with the disk step's name on them.
fn ours() -> Result<Vec<String>> {
    let mut found = vec![];
    for entry in fs::read_dir("/sys/class/block")? {
        if let Ok(name) = fs::read_to_string(entry?.path().join("dm/name")) {
            found.push(format!("mapping {}", name.trim()));
        }
    }
    for entry in fs::read_dir("/run")? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name.starts_with("tenrin-") {
            found.push(format!("folder {name}"));
        }
    }
    for line in fs::read_to_string("/proc/self/mountinfo")?.lines() {
        let dir = line.split(' ').nth(4).unwrap_or_default();
        if dir.starts_with("/run/tenrin-") {
            found.push(format!("mount {dir}"));
        }
    }
    found.sort_unstable();
    Ok(found)
}

#[test]
#[ignore = "Requires an isolated three-disk QEMU fixture"]
fn disk_rehearsal() -> Result<()> {
    ensure!(fs::read_to_string("/sys/class/dmi/id/product_name")?.trim() == "tenrin-disk-test");
    ensure!(unsafe { libc::geteuid() } == 0);
    let case = std::env::var("TENRIN_REHEARSAL")?;
    let inventory = check("lsblk", &["-dn", "-o", "MAJ:MIN,TYPE,SERIAL"])?;
    let mut serials = inventory
        .lines()
        .filter_map(|line| {
            let (dev, fields) = line.trim().split_once(char::is_whitespace)?;
            if tenrin_installer::is_zram(dev) {
                return None;
            }
            fields.trim().strip_prefix("disk").map(str::trim)
        })
        .collect::<Vec<_>>();
    serials.sort_unstable();
    match case.as_str() {
        "missing" => ensure!(serials == ["", BOOT, KEEP]),
        "duplicate" => ensure!(serials == [BOOT, BOOT, KEEP]),
        "blank" | "failure" => ensure!(serials == [TARGET, BOOT, KEEP]),
        _ => bail!("Unknown VM fixture"),
    }
    let answer = guard()?;
    if matches!(case.as_str(), "missing" | "duplicate") {
        if case == "missing" {
            expect(&answer, &[KEEP], &[("", NO_SERIAL), (BOOT, STARTED)])?;
        } else {
            // The twin is also the start-up disk's size, so nothing can tell
            // which of them the system started from.
            expect(
                &answer,
                &[],
                &[
                    (BOOT, UNKNOWN_START),
                    (BOOT, UNKNOWN_START),
                    (KEEP, UNKNOWN_START),
                ],
            )?;
        }
        let refusal = candidate(BOOT).expect_err("Unsafe disk offered");
        ensure!(
            refusal.to_string() == "Missing or ambiguous disk identity",
            "Unexpected refusal: {refusal:#}"
        );
        return Ok(());
    }
    // The unused bystander is a fair choice for a person, so the guard offers
    // it. The rehearsal must still pick only the target.
    expect(&answer, &[TARGET, KEEP], &[(BOOT, STARTED)])?;
    let d = candidate(BOOT)?;
    ensure!(serial(&d) == TARGET, "The wrong disk was chosen");
    let path = target_path()?;
    let before = ours()?;
    no_crash_dumps()?;
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    ensure!(unsafe { libc::getrlimit(libc::RLIMIT_CORE, &mut limit) } == 0);
    ensure!(limit.rlim_cur == 1 && limit.rlim_max == 1);
    ensure!(unsafe { libc::prctl(libc::PR_GET_DUMPABLE, 0, 0, 0, 0) } == 0);
    let mut key = Secret([0; 32]);
    fs::File::open("/dev/urandom")?.read_exact(&mut key.0)?;
    let mut seen = vec![];
    // The step waits while this looks, so there is no race: the claim it made
    // is certainly held.
    let mut watch = |moment: Moment| -> Result<()> {
        seen.push(moment);
        if moment == Moment::Mounted {
            let made = ours()?.len() - before.len();
            ensure!(made == 3, "Expected a mapping, folder and mount");
            ensure!(case != "failure", "Forced failure");
            return Ok(());
        }
        expect_busy(
            &format!("A claim on the disk at {moment:?}"),
            rival(&path).err(),
        )?;
        if moment == Moment::PartitionClaimed {
            partitions_held(&path)?;
        }
        Ok(())
    };
    let result = rehearse_watched(&d, BOOT, "erase", &key.0, &mut watch);
    if case == "failure" {
        drop(key);
        // Exactly this text: the first error, with no clean-up problems added.
        let error = result.expect_err("The forced failure was lost");
        ensure!(
            error.to_string() == "Forced failure",
            "Unexpected: {error:#}"
        );
        check("udevadm", &["settle"])?;
        ensure!(ours()? == before, "Left behind: {:?}", ours()?);
        rival(&path).context("The disk is still held")?;
        return Ok(());
    }
    let installed = result?;
    let (esp, root, recovery_key) = (installed.esp, installed.root, installed.recovery_key);
    ensure!(
        recovery_key.bytes().len() == 71,
        "Unexpected recovery key length: {}",
        recovery_key.bytes().len()
    );
    ensure!(
        seen == [
            Moment::DiskClaimed,
            Moment::PartitionClaimed,
            Moment::Mounted
        ]
    );
    check("udevadm", &["settle"])?;
    ensure!(ours()? == before, "Left behind: {:?}", ours()?);
    // Used but idle: the guard may offer it, the rehearsal must not.
    expect(&guard()?, &[TARGET, KEEP], &[(BOOT, STARTED)])?;
    ensure!(
        candidate(BOOT).is_err(),
        "A used disk was accepted as blank"
    );
    let fat = format!("/dev/disk/by-partuuid/{esp}");
    let data = format!("/dev/disk/by-partuuid/{root}");
    for (path, expected) in [
        (&fat, "c12a7328-f81f-11d2-ba4b-00a0c93ec93b"),
        (&data, "4f68bce3-e8cd-4db1-96e7-fbcaf984b709"),
    ] {
        let actual = check("lsblk", &["-dn", "-o", "PARTTYPE", path])?;
        ensure!(
            actual.eq_ignore_ascii_case(expected),
            "Unexpected GPT type on {path}: {actual}"
        );
    }
    ensure!(check("blockdev", &["--getsize64", &fat])? == "4294967296");
    ensure!(check("blkid", &["-p", "-s", "TYPE", "-o", "value", &fat])? == "vfat");
    let data_path = Path::new(&data);
    let mut luks = LuksControl::system();
    ensure!(luks.is_luks2(data_path)?, "{data} is not LUKS2");
    let info = luks
        .inspect(data_path)?
        .context("LUKS2 inspection returned None")?;
    ensure!(!info.uuid.is_empty(), "Missing LUKS2 UUID");
    ensure!(
        info.has_recovery_key(),
        "Expected a recovery key slot in LUKS2 metadata: {info:?}"
    );
    ensure!(!Path::new(&format!("/dev/mapper/tenrin-{root}")).try_exists()?);
    ensure!(!Path::new(&format!("/run/tenrin-{root}")).try_exists()?);

    let pass1 = Passphrase::from_bytes(&key.0)?;
    let rec1 = RecoveryKey::from_secret(recovery_key)?;
    let open_and_check =
        |luks: &mut LuksControl, unlock: UnlockKey<'_>, name: &str| -> Result<()> {
            let vol = luks.open(data_path, name, unlock, OpenOptions { readonly: true })?;
            let res = verify_tree(vol.path().to_str().context("non-UTF-8 mapper path")?);
            let closed = luks.close(vol.name());
            res.and(closed)
        };
    open_and_check(&mut luks, UnlockKey::Passphrase(&pass1), "tenrin-check")?;
    open_and_check(
        &mut luks,
        UnlockKey::RecoveryKey(&rec1),
        "tenrin-check-recovery",
    )?;

    // Verify key rotation (verify-before-remove) and USB repair unlock on the
    // real encrypted VM partition.
    let mut key2_buf = Secret([0; 32]);
    fs::File::open("/dev/urandom")?.read_exact(&mut key2_buf.0)?;
    let pass2 = Passphrase::from_bytes(&key2_buf.0)?;
    drop(key2_buf);
    let rotated = luks.rotate_passphrase(data_path, &pass1, &pass2)?;
    ensure!(
        !rotated.added_slots.is_empty(),
        "Expected a new keyslot after passphrase rotation"
    );
    ensure!(
        !luks.test_key(data_path, UnlockKey::Passphrase(&pass1))?,
        "Old passphrase still unlocked after rotation"
    );
    ensure!(
        luks.test_key(data_path, UnlockKey::Passphrase(&pass2))?,
        "New passphrase failed after rotation"
    );
    drop(pass1);
    drop(key);

    let rec2 = luks.rotate_recovery_key(data_path, UnlockKey::Passphrase(&pass2))?;
    ensure!(
        !luks.test_key(data_path, UnlockKey::RecoveryKey(&rec1))?,
        "Old recovery key still unlocked after rotation"
    );
    ensure!(
        luks.test_key(data_path, UnlockKey::RecoveryKey(&rec2))?,
        "New recovery key failed after rotation"
    );
    drop(rec1);

    // Exercise USB repair unlock path with the rotated recovery key and clean close.
    let repair_vol = luks.repair_open_with_key(
        data_path,
        "tenrin-repair-check",
        UnlockKey::RecoveryKey(&rec2),
    )?;
    let tree_ok = verify_tree(
        repair_vol
            .path()
            .to_str()
            .context("non-UTF-8 repair mapper path")?,
    );
    luks.close(repair_vol.name())?;
    tree_ok?;
    drop(pass2);
    drop(rec2);
    ensure!(
        ours()? == before,
        "Left behind after LUKS2 checks: {:?}",
        ours()?
    );
    Ok(())
}

/// Puts the whole system on the target. tests/installer-guest.sh compares the
/// other disks and the firmware's boot list, and the disk is then started alone.
#[test]
#[ignore = "Requires an isolated three-disk QEMU fixture and the package folders"]
fn system_install() -> Result<()> {
    ensure!(fs::read_to_string("/sys/class/dmi/id/product_name")?.trim() == "tenrin-disk-test");
    ensure!(unsafe { libc::geteuid() } == 0);
    let d = candidate(BOOT)?;
    ensure!(serial(&d) == TARGET, "The wrong disk was chosen");
    let path = target_path()?;
    let before = ours()?;
    no_crash_dumps()?;
    let folders = Folders {
        arch: "/mnt/store/packages".into(),
        lists: "/mnt/store/sync".into(),
        tenrin: "/mnt/repo".into(),
    };
    let mut settings = Settings {
        full_name: "Ada Test".into(),
        username: "root".into(),
        layout: "gb".into(),
        locale: "en_GB.UTF-8".into(),
    };
    // The test's own password, not a secret.
    let password = fs::read("/mnt/tenrin/password")?;
    let try_it = |settings: &Settings| install(&d, BOOT, "erase", &password, settings, &folders);
    let refusal = try_it(&settings).expect_err("A system account was accepted");
    ensure!(
        refusal.to_string().contains("uses the username"),
        "Unexpected refusal: {refusal:#}"
    );
    ensure!(
        candidate(BOOT)? == d,
        "A refused answer still changed the disk"
    );
    settings.username = "ada".into();
    let installed = try_it(&settings).map_err(|e| anyhow::anyhow!("{e:#}"))?;
    let root = installed.root;
    check("udevadm", &["settle"])?;
    ensure!(ours()? == before, "Left behind: {:?}", ours()?);
    let data = format!("/dev/disk/by-partuuid/{root}");
    let mut test_key = Command::new("cryptsetup")
        .args(["open", "--test-passphrase", "--key-file", "-", &data])
        .stdin(Stdio::piped())
        .spawn()?;
    test_key
        .stdin
        .take()
        .unwrap()
        .write_all(installed.recovery_key.bytes())?;
    ensure!(
        test_key.wait()?.success(),
        "Recovery key did not unlock installed LUKS2 volume"
    );
    drop(installed);
    rival(&path).context("The disk is still held")?;
    // For tests/installer-guest.sh, which puts the next start's checks on it.
    fs::write("/run/installed-partition", root.to_string())?;
    Ok(())
}
