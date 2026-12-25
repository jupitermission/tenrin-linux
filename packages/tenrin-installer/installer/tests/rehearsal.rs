//! Invoked by tests/installer-guest.sh in a disposable QEMU guest only.
use anyhow::{anyhow, bail, ensure, Context, Result};
use std::{
    fs::{self, OpenOptions as FsOpenOptions},
    io::{Read, Write},
    os::fd::AsRawFd,
    os::unix::fs::OpenOptionsExt,
    path::Path,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};
use tenrin_installer::{
    candidate, install, inventory,
    journal::{Journal, Outcome, Phase},
    luks::{LuksControl, OpenOptions, Passphrase, RecoveryKey, UnlockKey},
    no_crash_dumps, offer, rehearse, rehearse_watched_with_journal, Disk, Folders, Moment, Offer,
    Settings,
};

const BOOT: &str = "tenrin-boot-01";
const TARGET: &str = "tenrin-blank-02";
const KEEP: &str = "tenrin-keep-03";
const STARTED: &str = "The installer started from this disk.";
const NO_SERIAL: &str =
    "This disk does not give a serial number, so it cannot be told apart safely.";
const UNKNOWN_START: &str = "The disk the installer started from could not be identified, so no disk can be offered safely.";
const REHEARSAL_JOURNAL: &str = "/run/rehearsal-journal.jsonl";
const WRONG_RECOVERY_KEY: &str =
    "aaaaaaaa-bbbbbbbb-cccccccc-dddddddd-eeeeeeee-ffffffff-gggggggg-hhhhhhhh";

fn check(tool: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(tool).args(args).output()?;
    ensure!(
        out.status.success(),
        "{tool} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}

struct SecretBuf(Vec<u8>);
impl SecretBuf {
    fn random_passphrase(prefix: &str) -> Result<Self> {
        let mut raw = [0u8; 16];
        fs::File::open("/dev/urandom")?.read_exact(&mut raw)?;
        let mut out = Vec::with_capacity(prefix.len() + 33);
        out.extend_from_slice(prefix.as_bytes());
        for byte in raw {
            out.extend_from_slice(format!("{byte:02x}").as_bytes());
        }
        out.push(b'!');
        for byte in &mut raw {
            unsafe { std::ptr::write_volatile(byte, 0) }
        }
        Ok(Self(out))
    }

    fn bytes(&self) -> &[u8] {
        &self.0
    }
}
impl Drop for SecretBuf {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            // The compiler must retain the wipe even when this is the last use.
            unsafe { std::ptr::write_volatile(byte, 0) }
        }
    }
}

/// Continuously inspects `/proc/*/cmdline` and `/proc/*/environ` across the
/// guest while real `cryptsetup` / `systemd-cryptenroll` / installer operations
/// run, failing if any watched secret or recovery-key-shaped token ever appears
/// in process arguments or environment variables.
struct ProcSecretWatcher {
    stop: Arc<AtomicBool>,
    snapshots: Arc<AtomicUsize>,
    needles: Arc<Mutex<Vec<Vec<u8>>>>,
    leaks: Arc<Mutex<Vec<String>>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl ProcSecretWatcher {
    fn start(initial_needles: &[&[u8]]) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let snapshots = Arc::new(AtomicUsize::new(0));
        let needles = Arc::new(Mutex::new(
            initial_needles
                .iter()
                .filter(|n| !n.is_empty())
                .map(|n| n.to_vec())
                .collect::<Vec<_>>(),
        ));
        let leaks = Arc::new(Mutex::new(Vec::new()));

        let stop_bg = Arc::clone(&stop);
        let snaps_bg = Arc::clone(&snapshots);
        let needles_bg = Arc::clone(&needles);
        let leaks_bg = Arc::clone(&leaks);

        let handle = thread::spawn(move || {
            while !stop_bg.load(Ordering::Relaxed) {
                scan_proc_once(&needles_bg, &leaks_bg);
                snaps_bg.fetch_add(1, Ordering::Relaxed);
                thread::sleep(Duration::from_millis(2));
            }
            scan_proc_once(&needles_bg, &leaks_bg);
            snaps_bg.fetch_add(1, Ordering::Relaxed);
        });

        Self {
            stop,
            snapshots,
            needles,
            leaks,
            handle: Some(handle),
        }
    }

    fn watch_secret(&self, secret: &[u8]) {
        if !secret.is_empty() {
            if let Ok(mut guard) = self.needles.lock() {
                guard.push(secret.to_vec());
            }
        }
    }

    fn finish(mut self) -> Result<usize> {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        if let Ok(mut guard) = self.needles.lock() {
            for needle in guard.iter_mut() {
                for byte in needle.iter_mut() {
                    unsafe { std::ptr::write_volatile(byte, 0) }
                }
            }
            guard.clear();
        }
        let leaks = self.leaks.lock().map(|g| g.clone()).unwrap_or_default();
        ensure!(
            leaks.is_empty(),
            "Secret leaked into process arguments or environment: {leaks:?}"
        );
        let count = self.snapshots.load(Ordering::Relaxed);
        ensure!(count > 0, "ProcSecretWatcher took zero snapshots");
        Ok(count)
    }
}

impl Drop for ProcSecretWatcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        if let Ok(mut guard) = self.needles.lock() {
            for needle in guard.iter_mut() {
                for byte in needle.iter_mut() {
                    unsafe { std::ptr::write_volatile(byte, 0) }
                }
            }
            guard.clear();
        }
    }
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack.len() >= needle.len()
        && haystack.windows(needle.len()).any(|w| w == needle)
}

fn contains_recovery_key_shape(haystack: &[u8]) -> bool {
    haystack.len() >= 71 && haystack.windows(71).any(RecoveryKey::is_valid_format)
}

fn scan_proc_once(needles: &Arc<Mutex<Vec<Vec<u8>>>>, leaks: &Arc<Mutex<Vec<String>>>) {
    let active_needles = match needles.lock() {
        Ok(g) => g.clone(),
        Err(_) => return,
    };
    let Ok(entries) = fs::read_dir("/proc") else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name
            .to_str()
            .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
        else {
            continue;
        };
        let proc_dir = entry.path();
        for kind in ["cmdline", "environ"] {
            let Ok(bytes) = fs::read(proc_dir.join(kind)) else {
                continue;
            };
            if bytes.is_empty() {
                continue;
            }
            let matched_needle = active_needles.iter().any(|n| contains_bytes(&bytes, n));
            let matched_rk = contains_recovery_key_shape(&bytes);
            if matched_needle || matched_rk {
                let comm = fs::read_to_string(proc_dir.join("comm"))
                    .unwrap_or_else(|_| "unknown".into())
                    .trim()
                    .to_owned();
                if let Ok(mut out) = leaks.lock() {
                    out.push(format!(
                        "pid={pid} comm={comm} source={kind} matched_needle={matched_needle} matched_recovery_key={matched_rk}"
                    ));
                }
            }
        }
    }
}

fn assert_no_secrets_in_bytes(where_label: &str, bytes: &[u8], needles: &[&[u8]]) -> Result<()> {
    for needle in needles {
        ensure!(
            !contains_bytes(bytes, needle),
            "Secret leaked into {where_label}"
        );
    }
    ensure!(
        !contains_recovery_key_shape(bytes),
        "Recovery-key-shaped token leaked into {where_label}"
    );
    Ok(())
}

fn assert_no_secrets_in_logs(journal_path: &Path, needles: &[&[u8]]) -> Result<()> {
    let journal_bytes = fs::read(journal_path)
        .with_context(|| format!("Could not read {}", journal_path.display()))?;
    assert_no_secrets_in_bytes("rehearsal journal", &journal_bytes, needles)?;

    if let Ok(out) = Command::new("dmesg").output() {
        assert_no_secrets_in_bytes("dmesg", &out.stdout, needles)?;
    }
    if let Ok(out) = Command::new("journalctl")
        .args(["--no-pager", "-o", "export"])
        .output()
    {
        if out.status.success() {
            assert_no_secrets_in_bytes("journalctl", &out.stdout, needles)?;
        }
    }
    Ok(())
}

fn open_journal(path: &Path) -> Result<Journal> {
    let file = FsOpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .with_context(|| format!("Could not open {}", path.display()))?;
    Ok(Journal::from_file(file))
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

fn target_partitions(disk: &str) -> Result<Vec<String>> {
    let name = disk.strip_prefix("/dev/").context("Unexpected disk path")?;
    let mut paths = Vec::new();
    for entry in fs::read_dir(format!("/sys/class/block/{name}/"))? {
        let dir = entry?.path();
        if dir.join("partition").exists() {
            let part = dir.file_name().unwrap().to_string_lossy();
            paths.push(format!("/dev/{part}"));
        }
    }
    paths.sort_unstable();
    Ok(paths)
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
    let parts = target_partitions(disk)?;
    for path in &parts {
        expect_busy(&format!("A claim on {path}"), rival(path).err())?;
    }
    ensure!(
        parts.len() == 2,
        "Expected two partitions, found {}",
        parts.len()
    );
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

fn interruption_moment(case: &str) -> Option<(Moment, &'static [&'static str])> {
    match case {
        "fail-partition" => Some((Moment::PartitionClaimed, &["partition"])),
        "fail-esp" => Some((Moment::EspFormatted, &["partition", "mkfs-fat"])),
        "fail-luks" => Some((
            Moment::LuksFormatted,
            &["partition", "mkfs-fat", "luks-format"],
        )),
        "fail-recovery" => Some((
            Moment::RecoveryKeyEnrolled,
            &["partition", "mkfs-fat", "luks-format", "recovery-key"],
        )),
        "failure" => Some((
            Moment::Mounted,
            &["partition", "mkfs-fat", "luks-format", "recovery-key"],
        )),
        _ => None,
    }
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
        "blank" | "failure" | "fail-partition" | "fail-esp" | "fail-luks" | "fail-recovery" => {
            ensure!(serials == [TARGET, BOOT, KEEP])
        }
        _ => bail!("Unknown VM fixture: {case}"),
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

    let key = SecretBuf::random_passphrase("tenrin-secret-pass1-")?;
    let wrong_key = SecretBuf::random_passphrase("tenrin-secret-wrong-")?;

    if case == "blank" {
        // Cancelled/empty password and wrong confirmation must refuse before
        // writing a single byte to the blank disk.
        let empty_err =
            rehearse(&d, BOOT, "erase", b"").expect_err("Empty passphrase should be refused");
        ensure!(
            empty_err
                .to_string()
                .contains("Confirmation and passphrase required"),
            "Unexpected empty-passphrase error: {empty_err:#}"
        );
        let confirm_err = rehearse(&d, BOOT, "cancel", key.bytes())
            .expect_err("Wrong confirmation should be refused");
        ensure!(
            confirm_err
                .to_string()
                .contains("Confirmation and passphrase required"),
            "Unexpected wrong-confirmation error: {confirm_err:#}"
        );
        ensure!(
            candidate(BOOT)? == d,
            "Refused pre-write calls modified the blank disk"
        );
        ensure!(ours()? == before, "Left behind after pre-write refusal");
    }

    let watcher = ProcSecretWatcher::start(&[key.bytes(), wrong_key.bytes()]);
    let journal_path = Path::new(REHEARSAL_JOURNAL);
    let mut journal = open_journal(journal_path)?;
    let stop_plan = interruption_moment(&case);
    let mut seen = vec![];
    // The step waits while this looks, so there is no race: the claim it made
    // is certainly held.
    let mut watch = |moment: Moment| -> Result<()> {
        seen.push(moment);
        expect_busy(
            &format!("A claim on the disk at {moment:?}"),
            rival(&path).err(),
        )?;
        if matches!(moment, Moment::PartitionClaimed | Moment::EspFormatted) {
            partitions_held(&path)?;
        }
        if moment == Moment::Mounted {
            let made = ours()?.len() - before.len();
            ensure!(made == 3, "Expected a mapping, folder and mount");
        }
        if let Some((stop_at, _)) = stop_plan {
            if moment == stop_at {
                return Err(anyhow!("Forced failure at {stop_at:?}"));
            }
        }
        Ok(())
    };
    let result =
        rehearse_watched_with_journal(&d, BOOT, "erase", key.bytes(), &mut watch, &mut journal);
    drop(journal);

    if let Some((stop_at, expected_ok_steps)) = stop_plan {
        let error = result.expect_err("The forced failure was lost");
        let expected_msg = format!("Forced failure at {stop_at:?}");
        ensure!(
            error.to_string() == expected_msg,
            "Unexpected failure text (expected {expected_msg:?}): {error:#}"
        );
        check("udevadm", &["settle"])?;
        ensure!(ours()? == before, "Left behind: {:?}", ours()?);
        rival(&path).context("The disk is still held after interruption")?;
        ensure!(
            candidate(BOOT).is_err(),
            "Interrupted disk was still accepted as blank"
        );

        let entries = Journal::read_file(journal_path)?;
        let ok_steps: Vec<&str> = entries
            .iter()
            .filter(|e| e.phase == Phase::Execute && e.outcome == Outcome::Ok)
            .filter_map(|e| e.step.as_deref())
            .collect();
        ensure!(
            ok_steps == expected_ok_steps,
            "Unexpected completed journal steps for {case}: got {ok_steps:?}, expected {expected_ok_steps:?}"
        );
        let last = entries.last().context("Empty journal after interruption")?;
        ensure!(
            last.phase == Phase::Execute && last.outcome == Outcome::Failed,
            "Journal did not record Execute/Failed at end: {last:?}"
        );

        // Verify the on-disk partial state matches the phase where we stopped.
        let parts = target_partitions(&path)?;
        ensure!(
            parts.len() == 2,
            "Expected 2 partitions on interrupted disk, found {parts:?}"
        );
        let mut luks = LuksControl::system();
        match stop_at {
            Moment::PartitionClaimed => {
                ensure!(
                    !luks.is_luks2(Path::new(&parts[1]))?,
                    "Root partition should not be LUKS2 after partition-only failure"
                );
            }
            Moment::EspFormatted => {
                ensure!(
                    check("blkid", &["-p", "-s", "TYPE", "-o", "value", &parts[0]])? == "vfat",
                    "ESP was not vfat after mkfs-fat"
                );
                ensure!(
                    !luks.is_luks2(Path::new(&parts[1]))?,
                    "Root partition should not be LUKS2 after ESP-only failure"
                );
            }
            Moment::LuksFormatted => {
                let info = luks
                    .inspect(Path::new(&parts[1]))?
                    .context("Expected LUKS2 header after luks-format")?;
                ensure!(
                    !info.has_recovery_key(),
                    "Recovery key should not exist yet when interrupted right after luks-format"
                );
                let pass = Passphrase::from_bytes(key.bytes())?;
                let bad = Passphrase::from_bytes(wrong_key.bytes())?;
                ensure!(luks.test_key(Path::new(&parts[1]), UnlockKey::Passphrase(&pass))?);
                ensure!(!luks.test_key(Path::new(&parts[1]), UnlockKey::Passphrase(&bad))?);
            }
            Moment::RecoveryKeyEnrolled | Moment::Mounted => {
                let info = luks
                    .inspect(Path::new(&parts[1]))?
                    .context("Expected LUKS2 header after recovery-key enrolment")?;
                ensure!(
                    info.has_recovery_key(),
                    "Expected recovery key slot after recovery-key enrolment: {info:?}"
                );
            }
            Moment::DiskClaimed => unreachable!(),
        }

        let snapshots = watcher.finish()?;
        println!("ok: {case} interrupted cleanly, {snapshots} /proc scans saw zero secrets");
        assert_no_secrets_in_logs(journal_path, &[key.bytes(), wrong_key.bytes()])?;
        ensure!(
            ours()? == before,
            "Left behind after interruption inspection"
        );
        return Ok(());
    }

    let installed = result?;
    let (esp, root, recovery_key) = (installed.esp, installed.root, installed.recovery_key);
    watcher.watch_secret(recovery_key.bytes());
    ensure!(
        recovery_key.bytes().len() == 71,
        "Unexpected recovery key length: {}",
        recovery_key.bytes().len()
    );
    ensure!(
        seen == [
            Moment::DiskClaimed,
            Moment::PartitionClaimed,
            Moment::EspFormatted,
            Moment::LuksFormatted,
            Moment::RecoveryKeyEnrolled,
            Moment::Mounted,
        ],
        "Unexpected moments seen: {seen:?}"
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

    let pass1 = Passphrase::from_bytes(key.bytes())?;
    let wrong_pass = Passphrase::from_bytes(wrong_key.bytes())?;
    let rec1 = RecoveryKey::from_secret(recovery_key)?;
    let wrong_rec = RecoveryKey::from_bytes(WRONG_RECOVERY_KEY.as_bytes())?;

    // Wrong and cancelled passwords on the real encrypted volume must fail
    // cleanly and leave zero mappings or mounts behind.
    ensure!(
        Passphrase::from_bytes(b"").is_err(),
        "Empty passphrase was accepted"
    );
    ensure!(
        RecoveryKey::from_bytes(b"not-a-recovery-key").is_err(),
        "Malformed recovery key was accepted"
    );
    ensure!(
        !luks.test_key(data_path, UnlockKey::Passphrase(&wrong_pass))?,
        "Wrong passphrase unexpectedly unlocked LUKS2 volume"
    );
    ensure!(
        luks.open(
            data_path,
            "tenrin-wrong-pass",
            UnlockKey::Passphrase(&wrong_pass),
            OpenOptions { readonly: true },
        )
        .is_err(),
        "Opening with wrong passphrase should fail"
    );
    ensure!(
        !luks.test_key(data_path, UnlockKey::RecoveryKey(&wrong_rec))?,
        "Wrong recovery key unexpectedly unlocked LUKS2 volume"
    );
    ensure!(
        luks.open(
            data_path,
            "tenrin-wrong-rec",
            UnlockKey::RecoveryKey(&wrong_rec),
            OpenOptions { readonly: true },
        )
        .is_err(),
        "Opening with wrong recovery key should fail"
    );
    ensure!(
        ours()? == before,
        "Left behind after wrong-password attempts: {:?}",
        ours()?
    );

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

    // Verify failed key rotation with wrong current passphrase leaves existing
    // passphrase and recovery key untouched, then verify real rotation.
    let key2 = SecretBuf::random_passphrase("tenrin-secret-pass2-")?;
    watcher.watch_secret(key2.bytes());
    let pass2 = Passphrase::from_bytes(key2.bytes())?;
    ensure!(
        luks.rotate_passphrase(data_path, &wrong_pass, &pass2)
            .is_err(),
        "Passphrase rotation succeeded with wrong current passphrase"
    );
    ensure!(
        luks.rotate_recovery_key(data_path, UnlockKey::Passphrase(&wrong_pass))
            .is_err(),
        "Recovery-key rotation succeeded with wrong current passphrase"
    );
    ensure!(
        luks.test_key(data_path, UnlockKey::Passphrase(&pass1))?,
        "Failed rotation damaged existing passphrase"
    );
    ensure!(
        luks.test_key(data_path, UnlockKey::RecoveryKey(&rec1))?,
        "Failed rotation damaged existing recovery key"
    );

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

    let rec2 = luks.rotate_recovery_key(data_path, UnlockKey::Passphrase(&pass2))?;
    watcher.watch_secret(rec2.as_bytes());
    ensure!(
        !luks.test_key(data_path, UnlockKey::RecoveryKey(&rec1))?,
        "Old recovery key still unlocked after rotation"
    );
    ensure!(
        luks.test_key(data_path, UnlockKey::RecoveryKey(&rec2))?,
        "New recovery key failed after rotation"
    );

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

    let entries = Journal::read_file(journal_path)?;
    let ok_steps: Vec<&str> = entries
        .iter()
        .filter(|e| e.phase == Phase::Execute && e.outcome == Outcome::Ok)
        .filter_map(|e| e.step.as_deref())
        .collect();
    ensure!(
        ok_steps
            == [
                "partition",
                "mkfs-fat",
                "luks-format",
                "recovery-key",
                "btrfs-layout",
                "flush",
            ],
        "Unexpected completed journal steps for blank: {ok_steps:?}"
    );
    let last = entries.last().context("Empty journal after blank run")?;
    ensure!(
        last.phase == Phase::Execute && last.outcome == Outcome::Ok && last.step.is_none(),
        "Journal did not record final Execute/Ok: {last:?}"
    );

    let snapshots = watcher.finish()?;
    println!("ok: blank rehearsal + LUKS2 checks finished cleanly, {snapshots} /proc scans saw zero secrets");
    assert_no_secrets_in_logs(
        journal_path,
        &[
            key.bytes(),
            key2.bytes(),
            wrong_key.bytes(),
            rec1.as_bytes(),
            rec2.as_bytes(),
        ],
    )?;

    drop(pass1);
    drop(wrong_pass);
    drop(pass2);
    drop(rec1);
    drop(rec2);
    drop(wrong_rec);
    drop(key);
    drop(key2);
    drop(wrong_key);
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
