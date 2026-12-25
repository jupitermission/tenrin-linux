//! Tenrin's installer: the five questions, and the disk and system steps they
//! lead to. Like any Arch-based installer it runs on any computer; Secure
//! Boot must be off, and nothing is erased until the person types `erase`.
use anyhow::{anyhow, ensure, Context, Result};
use serde::Deserialize;
use std::{
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, ErrorKind, Read, Seek, SeekFrom, Write},
    os::fd::AsRawFd,
    os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};
use uuid::Uuid;

mod choose;
mod describe;
mod erase;
mod files;
mod guard;
pub mod journal;
#[cfg(not(feature = "rehearsal-hooks"))]
mod live;
pub mod machine;
mod packages;
#[cfg(feature = "rehearsal-hooks")]
mod preview;
pub mod program;
mod progress;
#[cfg(not(feature = "rehearsal-hooks"))]
mod reset_password;
mod screens;
mod settings;
mod system;
#[cfg(not(feature = "rehearsal-hooks"))]
mod worker;
pub use choose::{choices, Choices};
pub use guard::{offer, Identity, Offer, Refused};
pub use packages::Folders;
pub use progress::{Progress, Stage, State};
pub use settings::{Secret, Settings};
pub use system::{install, install_chosen};

/// What a finished disk step or install made: the two partition IDs and the
/// one-time LUKS2 recovery key, held in memory that is wiped on drop.
#[derive(Debug)]
pub struct Installed {
    pub esp: Uuid,
    pub root: Uuid,
    pub recovery_key: Secret,
}

const TARGET: &str = "tenrin-blank-02";
const BYSTANDER: &str = "tenrin-keep-03";
const SECURE_BOOT: &str =
    "/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c";
const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub struct Disk {
    pub path: String,
    #[serde(rename = "maj:min")]
    pub device: String,
    pub serial: Option<String>,
    pub model: Option<String>,
    pub wwn: Option<String>,
    pub size: u64,
    #[serde(rename = "type")]
    pub kind: String,
    pub ro: bool,
    pub fstype: Option<String>,
    pub pttype: Option<String>,
    /// The file system's own ID, and the ISO's on the stick.
    pub uuid: Option<String>,
    /// How it is connected, such as usb.
    pub tran: Option<String>,
    /// What a partition says it is for.
    pub parttype: Option<String>,
    pub mountpoints: Vec<Option<String>>,
    #[serde(default)]
    pub children: Vec<Disk>,
}
#[derive(Deserialize)]
struct Inventory {
    blockdevices: Vec<Disk>,
}

fn command(tool: &str, args: &[&str]) -> Command {
    let mut c = Command::new(format!("/usr/bin/{tool}"));
    c.env_clear()
        .env("PATH", "/usr/bin")
        .env("LC_ALL", "C")
        .args(args)
        .stdin(Stdio::null());
    c
}
fn run(tool: &str, args: &[&str], input: Option<&[u8]>) -> Result<()> {
    finish(command(tool, args), tool, input)
}
/// Runs a prepared command. `tool` is what an error calls it.
fn finish(c: Command, tool: &str, input: Option<&[u8]>) -> Result<()> {
    finish_telling(c, tool, input, None)
}
/// The same, giving each line the tool prints to `line` as well. An error ends
/// with what the tool itself said last.
fn finish_telling(
    mut c: Command,
    tool: &str,
    input: Option<&[u8]>,
    line: Option<&mut dyn FnMut(&str)>,
) -> Result<()> {
    if input.is_some() {
        c.stdin(Stdio::piped());
    }
    if line.is_some() {
        c.stdout(Stdio::piped());
    }
    c.stderr(Stdio::piped());
    let mut child = c
        .spawn()
        .with_context(|| format!("Could not start {tool}"))?;
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let (status, sent, said) = std::thread::scope(|scope| {
        let said = scope.spawn(|| err.map(last_words).unwrap_or_default());
        let sent = input
            .map(|data| child.stdin.take().unwrap().write_all(data))
            .transpose();
        if let (Some(out), Some(line)) = (out, line) {
            each_line(out, &mut std::io::stdout(), line);
        }
        (child.wait(), sent, said.join().unwrap_or_default())
    });
    let said = if said.is_empty() {
        said
    } else {
        format!(": {said}")
    };
    ensure!(status?.success(), "{tool} failed{said}");
    sent?;
    Ok(())
}
/// Passes everything on to `copy`, whole, and each line to `line` as text.
fn each_line(from: impl Read, copy: &mut dyn Write, line: &mut dyn FnMut(&str)) {
    let mut from = BufReader::new(from);
    let mut bytes = vec![];
    while from.read_until(b'\n', &mut bytes).is_ok_and(|n| n > 0) {
        // Not being able to keep a copy is no reason to stop the tool.
        let _ = copy.write_all(&bytes);
        line(String::from_utf8_lossy(&bytes).trim());
        bytes.clear();
    }
}
/// The last lines a tool printed about what went wrong.
fn last_words(from: impl Read) -> String {
    let mut lines = std::collections::VecDeque::new();
    each_line(from, &mut std::io::stderr(), &mut |line| {
        if !line.is_empty() {
            lines.push_back(line.chars().take(200).collect::<String>());
            if lines.len() > 3 {
                lines.pop_front();
            }
        }
    });
    Vec::from(lines).join("; ")
}
/// Everything the kernel has as a block device, as a tree.
fn devices() -> Result<Vec<Disk>> {
    let out = command(
        "lsblk",
        &[
            "--bytes",
            "--json",
            "--tree",
            "--output",
            "PATH,MAJ:MIN,SERIAL,MODEL,WWN,SIZE,TYPE,RO,FSTYPE,PTTYPE,UUID,TRAN,PARTTYPE,MOUNTPOINTS",
        ],
    )
    .output()?;
    ensure!(out.status.success(), "Could not identify disks");
    Ok(serde_json::from_slice::<Inventory>(&out.stdout)?.blockdevices)
}
fn whole_disks(devices: Vec<Disk>) -> Vec<Disk> {
    devices
        .into_iter()
        .filter(|d| d.kind == "disk" && !is_zram(&d.device))
        .collect()
}
/// Every whole disk the computer can see.
pub fn inventory() -> Result<Vec<Disk>> {
    Ok(whole_disks(devices()?))
}

// Ignore only kernel virtual zram devices, never a disk named by the caller.
pub fn is_zram(device: &str) -> bool {
    let Ok(path) = fs::canonicalize(format!("/sys/dev/block/{device}")) else {
        return false;
    };
    path.parent() == Some(std::path::Path::new("/sys/devices/virtual/block"))
        && path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("zram"))
            .is_some_and(|n| n.parse::<u32>().is_ok())
}

// Rehearsal fixture: exactly three QEMU disks, each known by its serial: the
// one the VM started from, the blank target and a bystander that must never be
// written to. The harness supplies the original boot serial from outside the
// guest, even after copying to RAM.
fn select(disks: &[Disk], boot: &str) -> Result<Disk> {
    let boot = boot.trim();
    ensure!(
        disks.len() == 3 && !boot.is_empty() && boot != TARGET && boot != BYSTANDER,
        "Cannot distinguish the three VM disks"
    );
    let find = |id: &str| {
        let mut named = disks
            .iter()
            .filter(|d| d.serial.as_deref().map(str::trim) == Some(id));
        match (named.next(), named.next()) {
            (Some(d), None) => Ok(d),
            _ => Err(anyhow!("Missing or ambiguous disk identity")),
        }
    };
    let others = [find(boot)?, find(BYSTANDER)?];
    let d = find(TARGET)?;
    ensure!(
        others
            .iter()
            .all(|o| o.device != d.device && o.path != d.path)
            && d.model.as_deref().map(str::trim) == Some("QEMU HARDDISK"),
        "Unexpected VM disk"
    );
    ensure!(
        d.wwn.as_deref().is_none_or(|id| !id.trim().is_empty())
            && !others.iter().any(|o| guard::shares_id(o, d)),
        "Missing or shared disk ID"
    );
    ensure!(
        d.size >= 32 * GIB
            && !d.ro
            && d.children.is_empty()
            && d.mountpoints.iter().all(Option::is_none)
            && d.fstype.is_none()
            && d.pttype.is_none(),
        "Need an unused blank VM disk of at least 32 GiB"
    );
    Ok(d.clone())
}

pub fn candidate(boot: &str) -> Result<Disk> {
    select(&inventory()?, boot)
}

/// Call before a passphrase exists. The tools we start inherit the limit.
///
/// A limit of 1, not 0: both stop core files, but the kernel ignores 0 when
/// dumps are piped to a program (as systemd-coredump is) and treats exactly 1
/// as "refuse". PR_SET_DUMPABLE covers this process alone, as starting a tool
/// resets it. Not covered: dumps sent to a socket, which the tools' limit may
/// not stop, and the passphrase being swapped out or read by another root
/// program.
pub fn no_crash_dumps() -> Result<()> {
    let limit = libc::rlimit {
        rlim_cur: 1,
        rlim_max: 1,
    };
    ensure!(
        unsafe {
            libc::setrlimit(libc::RLIMIT_CORE, &limit) == 0
                && libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) == 0
        },
        "Could not turn off crash dumps"
    );
    Ok(())
}

/// The parts of memory that hold pieces of files, as the kernel lists them.
#[cfg(not(feature = "rehearsal-hooks"))]
fn file_parts(maps: &str) -> Vec<(usize, usize)> {
    maps.lines()
        .filter_map(|line| {
            let mut fields = line.split_ascii_whitespace();
            let (start, end) = fields.next()?.split_once('-')?;
            let readable = fields.next()?.starts_with('r');
            let file = fields.nth(3)?.starts_with('/');
            let number = |text| usize::from_str_radix(text, 16).ok();
            let (start, end) = (number(start)?, number(end)?);
            (readable && file).then_some((start, end - start))
        })
        .collect()
}
/// Keeps this program and its libraries in memory, so it can still answer once
/// the stick they came from is out. Only those pieces, as an ordinary user may
/// keep no more than a few MiB; the rest never was on the stick. Where it isn't
/// allowed, the program carries on and may have to be fetched again.
#[cfg(not(feature = "rehearsal-hooks"))]
pub(crate) fn keep_in_memory() {
    let maps = fs::read_to_string("/proc/self/maps").unwrap_or_default();
    for (start, length) in file_parts(&maps) {
        unsafe { libc::mlock(start as *const libc::c_void, length) };
    }
}

/// Tenrin uses Limine and boot-menu restore points without signed shims or
/// keys, so Secure Boot must be off. In efivarfs the SecureBoot global variable
/// is four attribute bytes followed by one flag byte (0 off, 1 on); missing
/// means the firmware does not expose Secure Boot, so it is not on.
pub(crate) fn secure_boot_off() -> Result<()> {
    check_secure_boot(Path::new(SECURE_BOOT))
}

fn check_secure_boot(path: &Path) -> Result<()> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).context("Could not check whether Secure Boot is on"),
    };
    ensure!(bytes.len() == 5, "Could not tell whether Secure Boot is on");
    match bytes[4] {
        0 => Ok(()),
        1 => Err(anyhow!(
            "Secure Boot is on. Turn it off in this computer's firmware settings, then start from the stick again."
        )),
        _ => Err(anyhow!("Could not tell whether Secure Boot is on")),
    }
}

fn number(file: &File) -> Result<String> {
    let meta = file.metadata()?;
    ensure!(meta.file_type().is_block_device(), "Not a disk");
    let dev = meta.rdev();
    Ok(format!("{}:{}", libc::major(dev), libc::minor(dev)))
}

/// Names such as sda are only used to open things: what was opened is always
/// checked by its number.
fn open(path: &str, device: &str, write: bool, flags: i32) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(write)
        .custom_flags(flags | libc::O_NOFOLLOW)
        .open(path)
        .with_context(|| format!("Could not open {path}"))?;
    ensure!(number(&file)? == device, "Device changed");
    Ok(file)
}

/// Linux lets one user at a time open a disk with O_EXCL; mounting and the
/// disk tools all ask this way.
fn claim(path: &str, device: &str) -> Result<File> {
    open(path, device, false, libc::O_EXCL)
}

fn holders(device: &str) -> Result<Vec<String>> {
    fs::read_dir(format!("/sys/dev/block/{device}/holders"))?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect()
}

/// Where a partition goes. Start and size are in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub id: String,
    pub start: u64,
    pub size: u64,
}

pub(crate) fn layout(disk_size: u64, esp: &Uuid, root: &Uuid) -> [Slot; 2] {
    // The last MiB is left for the spare copy of the partition table.
    let end = disk_size / MIB * MIB - MIB;
    let start = MIB + 4 * GIB;
    [
        Slot {
            id: esp.to_string(),
            start: MIB,
            size: 4 * GIB,
        },
        Slot {
            id: root.to_string(),
            start,
            size: end - start,
        },
    ]
}

/// The table sfdisk reads. Whole sectors, so that it changes nothing.
fn table([esp, root]: &[Slot; 2], sector: u64) -> String {
    let line = |slot: &Slot, kind: &str| {
        format!(
            "start={}, size={}, type={kind}, uuid={}\n",
            slot.start / sector,
            slot.size / sector,
            slot.id
        )
    };
    format!(
        "label: gpt\n{}{}",
        line(esp, "C12A7328-F81F-11D2-BA4B-00A0C93EC93B"),
        line(root, "4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709")
    )
}

#[derive(Debug, PartialEq, Eq)]
struct Found {
    name: String,
    device: String,
    slot: Slot,
}

/// The disk's partitions as the kernel has them now, so nothing waits for, or
/// trusts, the links udev makes.
fn partitions(disk: &str) -> Result<Vec<Found>> {
    let mut found = vec![];
    for entry in fs::read_dir(format!("/sys/dev/block/{disk}/"))? {
        let dir = entry?.path();
        if !dir.join("partition").exists() {
            continue;
        }
        let read = |name: &str| fs::read_to_string(dir.join(name));
        // sysfs counts in 512-byte units whatever the disk's sector size.
        let bytes = |name: &str| Ok::<_, anyhow::Error>(read(name)?.trim().parse::<u64>()? * 512);
        let event = read("uevent")?;
        let field = |name: &str| {
            event
                .lines()
                .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
                .with_context(|| format!("The kernel did not give a partition's {name}"))
        };
        found.push(Found {
            name: field("DEVNAME")?.to_owned(),
            device: read("dev")?.trim().to_owned(),
            slot: Slot {
                id: field("PARTUUID")?.to_lowercase(),
                start: bytes("start")?,
                size: bytes("size")?,
            },
        });
    }
    Ok(found)
}

struct Part {
    path: String,
    device: String,
    slot: Slot,
    pin: File,
}

/// Our hold on the disk, kept until the step ends.
///
/// One exclusive claim cannot last the whole step: a claim on the disk shuts
/// the tools out of its partitions too. So it is passed along instead:
/// 1. The whole disk is claimed while it is checked, erased and partitioned.
/// 2. Both partitions are then opened and stay open, and the kernel will not
///    replace or re-read a partition table while a partition is open. Their
///    numbers and names cannot pass to another device either.
/// 3. The claim moves from the disk to both partitions. Each tool gets its own
///    partition's claim, while we keep the other; a claim on either partition
///    stops anyone claiming the whole disk.
///
/// What remains: an instant in step 3 when the disk is open but unclaimed, and
/// one between giving up a partition's claim and the tool taking it. Another
/// program claiming it then makes our claim or the tool fail, rather than
/// share it. Claims bind only programs that ask, so nothing here stops a root
/// program that writes to the disk without asking.
struct Held {
    disk: Disk,
    whole: File,
    esp: Part,
    root: Part,
}

impl Held {
    fn check(&self) -> Result<()> {
        // Let udev finish, as lsblk reads the serial from its records.
        run("udevadm", &["settle", "--timeout=15"], None)?;
        ensure!(number(&self.whole)? == self.disk.device, "Device changed");
        let size = (&self.whole).seek(SeekFrom::End(0))?;
        ensure!(size == self.disk.size, "Disk size changed");
        still_chosen(&inventory()?, &self.disk)?;
        ensure!(holders(&self.disk.device)?.is_empty(), "Disk in use");
        let found = partitions(&self.disk.device)?;
        ensure!(found.len() == 2, "Unexpected partitions");
        for part in [&self.esp, &self.root] {
            ensure!(
                found
                    .iter()
                    .any(|f| f.device == part.device && f.slot == part.slot),
                "A partition changed"
            );
            // Opening checks that the name still leads to the same partition.
            open(&part.path, &part.device, false, 0)?;
            ensure!(holders(&part.device)?.is_empty(), "Partition in use");
        }
        Ok(())
    }

    /// Has the disk itself finish, once everything on it is closed. A
    /// failed write to the start-up partition or to the disk itself is reported
    /// here. Btrfs writes pass through the encrypted volume, so their errors
    /// aren't: `finish_writing` is what hears of those.
    fn flush(&self) -> Result<()> {
        for file in [&self.esp.pin, &self.root.pin, &self.whole] {
            file.sync_all()
                .context("The disk could not finish writing")?;
        }
        Ok(())
    }
}

/// The chosen disk, now partitioned, is still there, still unique and unused.
fn still_chosen(disks: &[Disk], chosen: &Disk) -> Result<()> {
    let now = disks
        .iter()
        .find(|d| d.device == chosen.device)
        .context("The disk has gone")?;
    ensure!(
        now.identity().is_some() && now.identity() == chosen.identity() && !now.ro,
        "This is no longer the disk that was chosen"
    );
    ensure!(
        !disks
            .iter()
            .any(|d| d.device != chosen.device && guard::shares_id(d, chosen)),
        "Another disk reports the same identity"
    );
    ensure!(!now.in_use(), "Disk in use");
    Ok(())
}

/// Moments the VM test can look in on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    DiskClaimed,
    PartitionClaimed,
    Mounted,
}
type Watch<'a> = &'a mut dyn FnMut(Moment) -> Result<()>;

/// Which disk may be written to, looked up afresh every time it is asked.
enum Target<'a> {
    /// The VM rehearsal's blank disk, found by its fixed serial.
    Rehearsal { boot: &'a str },
    /// The disk the person chose, known by everything they were shown.
    Chosen(&'a Identity),
}
impl Target<'_> {
    fn look(&self) -> Result<Disk> {
        match self {
            Target::Rehearsal { boot } => candidate(boot),
            Target::Chosen(identity) => choose::chosen(identity),
        }
    }
}

/// Every byte must be zero, as the rehearsal starts from a new disk.
fn check_blank(file: &mut File, size: u64) -> Result<()> {
    let mut buf = vec![0; 1024 * 1024];
    let mut bytes = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        ensure!(
            buf[..n].iter().all(|&b| b == 0),
            "The test disk contains data"
        );
        bytes += n as u64;
    }
    ensure!(bytes == size, "Disk size changed");
    Ok(())
}

/// Has the kernel read the partition table again, which it refuses while any
/// partition is open, claimed or not. A used disk's old partitions may be open
/// for a moment while udev looks at them, so busy is tried again.
fn read_table_again(file: &File) -> Result<()> {
    for tries in 0.. {
        // BLKRRPART on the still-held descriptor, Linux x86-64.
        if unsafe { libc::ioctl(file.as_raw_fd(), 0x125f) } >= 0 {
            break;
        }
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::EBUSY) || tries == 20 {
            return Err(error.into());
        }
        run("udevadm", &["settle", "--timeout=15"], None)?;
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

/// Whether nothing about the disk has changed between two looks. The kernel may
/// give a partition another number when it reads the table again, and may list
/// them in another order, so those two things are passed over. Everything else
/// counts, the number of the whole disk among it.
pub(crate) fn unchanged(before: &Disk, now: &Disk) -> bool {
    fn plain(parts: &[Disk]) -> Vec<Disk> {
        let mut parts = parts
            .iter()
            .map(|part| Disk {
                device: String::new(),
                children: plain(&part.children),
                ..part.clone()
            })
            .collect::<Vec<_>>();
        parts.sort_by(|a, b| a.path.cmp(&b.path));
        parts
    }
    let whole = |d: &Disk| Disk {
        children: plain(&d.children),
        ..d.clone()
    };
    whole(before) == whole(now)
}

fn partition(
    d: &Disk,
    target: &Target,
    slots: [Slot; 2],
    watch: Watch,
    tell: progress::Tell,
) -> Result<Held> {
    let whole = open(&d.path, &d.device, false, 0)?;
    let mut file = open(&d.path, &d.device, true, libc::O_EXCL)?;
    ensure!(holders(&d.device)?.is_empty(), "Disk in use");
    watch(Moment::DiskClaimed)?;
    match target {
        Target::Rehearsal { .. } => check_blank(&mut file, d.size)?,
        Target::Chosen(_) => {
            let size = file.seek(SeekFrom::End(0))?;
            ensure!(size == d.size, "Disk size changed");
        }
    }
    let sector = fs::read_to_string(format!(
        "/sys/dev/block/{}/queue/logical_block_size",
        d.device
    ))?
    .trim()
    .parse()?;
    let table = table(&slots, sector);
    let held = format!("/proc/{}/fd/{}", std::process::id(), file.as_raw_fd());
    // With the old table still as it was. Something that has a partition open
    // without claiming it, such as a loop device, shows only here, and must show
    // before anything is written. The disk is looked at afresh after this.
    read_table_again(&file).context("Part of the disk is still open somewhere else")?;
    ensure!(
        unchanged(d, &target.look()?),
        "Disk changed since selection"
    );
    ensure!(
        number(&file)? == d.device && holders(&d.device)?.is_empty(),
        "Disk in use"
    );
    // Nothing above writes. Everything from here on does.
    tell(Progress::at(Stage::Erase));
    if let Target::Chosen(_) = target {
        erase::wipe(&file, &erase::stale(d.size, &slots))?;
    }
    run(
        "sfdisk",
        &[
            "--no-reread",
            "--no-tell-kernel",
            "--wipe=never",
            "--wipe-partitions=never",
            &held,
        ],
        Some(table.as_bytes()),
    )?;
    file.sync_all()?;
    read_table_again(&file).context("Could not read the new partitions")?;
    let found = partitions(&d.device)?;
    let pin = |slot: &Slot| -> Result<Part> {
        let f = found
            .iter()
            .find(|f| f.slot == *slot)
            .context("The new partitions are not as asked for")?;
        let path = format!("/dev/{}", f.name);
        Ok(Part {
            pin: open(&path, &f.device, false, 0)?,
            path,
            device: f.device.clone(),
            slot: slot.clone(),
        })
    };
    let held = Held {
        disk: d.clone(),
        esp: pin(&slots[0])?,
        root: pin(&slots[1])?,
        whole,
    };
    held.check()?;
    drop(file);
    Ok(held)
}

/// Something we made and must take away again.
#[derive(Debug, PartialEq, Eq)]
enum Made {
    Mapping(String),
    Folder(String),
    Mount(String),
}

fn mapped(name: &str) -> Result<bool> {
    for entry in fs::read_dir("/sys/class/block")? {
        // Other devices have no such file, or may go while we look.
        if fs::read_to_string(entry?.path().join("dm/name")).is_ok_and(|n| n.trim() == name) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn mounted(dir: &str) -> Result<bool> {
    Ok(fs::read_to_string("/proc/self/mountinfo")?
        .lines()
        .any(|line| line.split(' ').nth(4) == Some(dir)))
}

/// Mappings and mounts are noted before they are tried, as a tool can fail
/// after the kernel has done its part. Their names hold our new random ID, so
/// one that is there can only be ours.
fn remove(made: &Made) -> Result<()> {
    match made {
        Made::Mount(dir) if mounted(dir)? => run("umount", &[dir], None),
        Made::Mapping(name) if mapped(name)? => run("cryptsetup", &["close", name], None),
        Made::Folder(dir) => fs::remove_dir(dir).with_context(|| format!("Could not remove {dir}")),
        Made::Mount(_) | Made::Mapping(_) => Ok(()),
    }
}

/// Something could not be taken away, so the disk is still in use.
#[derive(Debug)]
pub struct NotCleaned(String);
impl std::fmt::Display for NotCleaned {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for NotCleaned {}

/// Take everything away, newest first, carrying on past anything that fails.
/// The first error stays first; a clean-up problem alone is also a failure.
/// Left for later: nothing is cleaned up if the installer is killed or panics.
fn clean_up(
    result: Result<()>,
    made: &[Made],
    mut remove: impl FnMut(&Made) -> Result<()>,
) -> Result<()> {
    let problems = made
        .iter()
        .rev()
        .filter_map(|m| remove(m).err())
        .map(|e| format!("{e:#}"))
        .collect::<Vec<_>>();
    if problems.is_empty() {
        return result;
    }
    let problems = format!("Clean-up also failed: {}", problems.join("; "));
    Err(anyhow!(NotCleaned(match result {
        Ok(()) => problems,
        Err(e) => format!("{e:#}\n{problems}"),
    })))
}

fn fill(root: &Part, map: &str, key: &[u8], made: &mut Vec<Made>, watch: Watch) -> Result<()> {
    made.push(Made::Mapping(map.into()));
    run(
        "cryptsetup",
        &["open", "--key-file", "-", &root.path, map],
        Some(key),
    )?;
    let on_top = holders(&root.device)?;
    ensure!(
        on_top.len() == 1
            && fs::read_to_string(format!("/sys/class/block/{}/dm/name", on_top[0]))?.trim() == map,
        "The encrypted volume is not on the new partition"
    );
    let path = format!("/dev/mapper/{map}");
    run("mkfs.btrfs", &[&path], None)?;
    let dir = format!("/run/{map}");
    // Noted only once made: a folder that was already there is not ours.
    fs::create_dir(&dir)?;
    made.push(Made::Folder(dir.clone()));
    made.push(Made::Mount(dir.clone()));
    run("mount", &[&path, &dir], None)?;
    for name in ["@", "@home", "@snapshots", "@var_log", "@pkg"] {
        run(
            "btrfs",
            &["subvolume", "create", &format!("{dir}/{name}")],
            None,
        )?;
    }
    watch(Moment::Mounted)
}

/// Checks that bytes look like a recovery key from `systemd-cryptenroll`:
/// eight groups of eight lowercase ASCII letters separated by `-` (71 bytes).
pub(crate) fn is_recovery_key(bytes: &[u8]) -> bool {
    bytes.len() == 71
        && bytes.split(|&b| b == b'-').count() == 8
        && bytes
            .split(|&b| b == b'-')
            .all(|g| g.len() == 8 && g.iter().all(u8::is_ascii_lowercase))
}

/// Enrols a LUKS2 recovery key using `systemd-cryptenroll --recovery-key`.
/// The unlock key arrives on stdin; stdout (the recovery key itself) is read
/// straight into wiped memory and never reaches the install log.
fn enrol_recovery_key(device: &str, key: &[u8]) -> Result<Secret> {
    let mut c = command(
        "systemd-cryptenroll",
        &["--unlock-key-file=/dev/stdin", "--recovery-key", device],
    );
    c.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().context("Could not start systemd-cryptenroll")?;
    let (out, err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let (status, sent, secret, said) = std::thread::scope(|scope| {
        let secret = scope.spawn(move || Secret::read_trimmed(&mut { out }));
        let said = scope.spawn(move || {
            // Copy non-secret progress lines to the log, never anything shaped
            // like a recovery key.
            let mut lines = std::collections::VecDeque::new();
            let mut reader = BufReader::new(err);
            let mut buf = vec![];
            while reader.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
                let text = String::from_utf8_lossy(&buf);
                let trimmed = text.trim();
                if !trimmed
                    .split_whitespace()
                    .any(|w| is_recovery_key(w.as_bytes()))
                {
                    let _ = std::io::stderr().write_all(&buf);
                    if !trimmed.is_empty() {
                        lines.push_back(trimmed.chars().take(200).collect::<String>());
                        if lines.len() > 3 {
                            lines.pop_front();
                        }
                    }
                }
                buf.clear();
            }
            Vec::from(lines).join("; ")
        });
        let sent = child.stdin.take().unwrap().write_all(key);
        let status = child.wait();
        let secret = secret
            .join()
            .map_err(|_| anyhow!("Could not read the recovery key"))
            .and_then(|r| r);
        (status, sent, secret, said.join().unwrap_or_default())
    });
    let said = if said.is_empty() {
        said
    } else {
        format!(": {said}")
    };
    ensure!(status?.success(), "systemd-cryptenroll failed{said}");
    sent?;
    let secret = secret?;
    ensure!(
        is_recovery_key(secret.bytes()),
        "systemd-cryptenroll did not print a recovery key"
    );
    Ok(secret)
}

/// VM harness only. Caller owns and clears the passphrase buffer, and calls
/// `no_crash_dumps` before filling it.
pub fn rehearse(d: &Disk, boot: &str, confirmation: &str, key: &[u8]) -> Result<Installed> {
    let job = Job::rehearsal(d, boot, confirmation, key);
    let mut journal = journal::Journal::null();
    step(job, &mut |_| Ok(()), &mut journal, |_, _, _| Ok(()))
}

/// The same step, stopping at each moment for the test to look or to fail.
#[cfg(feature = "rehearsal-hooks")]
pub fn rehearse_watched(
    d: &Disk,
    boot: &str,
    confirmation: &str,
    key: &[u8],
    watch: Watch,
) -> Result<Installed> {
    let job = Job::rehearsal(d, boot, confirmation, key);
    let mut journal = journal::Journal::null();
    step(job, watch, &mut journal, |_, _, _| Ok(()))
}

/// The prepared disk, unlocked and still held, as the next step gets it.
struct Open<'a> {
    esp: &'a Part,
    root: &'a Part,
    /// The unlocked volume's name under /dev/mapper.
    map: &'a str,
    /// Ours until the next step mounts the start-up partition, which needs it.
    esp_claim: &'a mut Option<File>,
}

/// What the disk step is asked to do.
struct Job<'a> {
    disk: &'a Disk,
    target: Target<'a>,
    confirmation: &'a str,
    key: &'a [u8],
    tell: progress::Tell<'a>,
    esp: Uuid,
    root: Uuid,
    slots: [Slot; 2],
}
impl<'a> Job<'a> {
    fn rehearsal(disk: &'a Disk, boot: &'a str, confirmation: &'a str, key: &'a [u8]) -> Self {
        let esp = Uuid::new_v4();
        let root = Uuid::new_v4();
        let slots = layout(disk.size, &esp, &root);
        Self {
            disk,
            target: Target::Rehearsal { boot },
            confirmation,
            key,
            tell: &|_| (),
            esp,
            root,
            slots,
        }
    }
}

/// Prepares the disk, then hands it to `next` before anything is closed. What
/// `next` makes goes on the same list, so one clean-up covers both.
fn step(
    job: Job,
    watch: Watch,
    journal: &mut journal::Journal,
    next: impl FnOnce(Open, &mut Vec<Made>, &mut journal::Journal) -> Result<()>,
) -> Result<Installed> {
    let Job {
        disk: d,
        target,
        confirmation,
        key,
        tell,
        esp,
        root,
        slots,
    } = job;
    let id = d.identity();
    no_crash_dumps()?;
    secure_boot_off()?;
    ensure!(
        confirmation == "erase" && !key.is_empty(),
        "Confirmation and passphrase required"
    );
    ensure!(target.look()? == *d, "Disk selection changed");
    journal.step(
        journal::Phase::Execute,
        "partition",
        journal::Outcome::Started,
        id.as_ref(),
        None,
    );
    let held = partition(d, &target, slots, watch, tell)?;
    journal.step(
        journal::Phase::Execute,
        "partition",
        journal::Outcome::Ok,
        id.as_ref(),
        None,
    );

    let root_claim = claim(&held.root.path, &held.root.device)?;
    let esp_claim = claim(&held.esp.path, &held.esp.device)?;
    watch(Moment::PartitionClaimed)?;
    held.check()?;
    drop(esp_claim);
    journal.step(
        journal::Phase::Execute,
        "mkfs-fat",
        journal::Outcome::Started,
        id.as_ref(),
        None,
    );
    run("mkfs.fat", &["-F", "32", &held.esp.path], None)?;
    journal.step(
        journal::Phase::Execute,
        "mkfs-fat",
        journal::Outcome::Ok,
        id.as_ref(),
        None,
    );

    let mut esp_claim = Some(claim(&held.esp.path, &held.esp.device)?);
    held.check()?;
    drop(root_claim);
    journal.step(
        journal::Phase::Execute,
        "luks-format",
        journal::Outcome::Started,
        id.as_ref(),
        None,
    );
    run(
        "cryptsetup",
        &[
            "luksFormat",
            "--batch-mode",
            "--type",
            "luks2",
            "--key-file",
            "-",
            &held.root.path,
        ],
        Some(key),
    )?;
    journal.step(
        journal::Phase::Execute,
        "luks-format",
        journal::Outcome::Ok,
        id.as_ref(),
        None,
    );
    journal.step(
        journal::Phase::Execute,
        "recovery-key",
        journal::Outcome::Started,
        id.as_ref(),
        None,
    );
    let recovery_key = enrol_recovery_key(&held.root.path, key)?;
    journal.step(
        journal::Phase::Execute,
        "recovery-key",
        journal::Outcome::Ok,
        id.as_ref(),
        None,
    );

    let mut made = vec![];
    let map = format!("tenrin-{root}");
    journal.step(
        journal::Phase::Execute,
        "btrfs-layout",
        journal::Outcome::Started,
        id.as_ref(),
        None,
    );
    let result = fill(&held.root, &map, key, &mut made, watch).and_then(|()| {
        journal.step(
            journal::Phase::Execute,
            "btrfs-layout",
            journal::Outcome::Ok,
            id.as_ref(),
            None,
        );
        let open = Open {
            esp: &held.esp,
            root: &held.root,
            map: &map,
            esp_claim: &mut esp_claim,
        };
        next(open, &mut made, journal)
    });
    clean_up(result, &made, remove)?;
    journal.step(
        journal::Phase::Execute,
        "flush",
        journal::Outcome::Started,
        id.as_ref(),
        None,
    );
    held.flush()?;
    journal.step(
        journal::Phase::Execute,
        "flush",
        journal::Outcome::Ok,
        id.as_ref(),
        None,
    );
    Ok(Installed {
        esp,
        root,
        recovery_key,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> [Disk; 3] {
        let d = Disk {
            path: "/dev/sdb".into(),
            device: "8:16".into(),
            serial: Some(TARGET.into()),
            model: Some("QEMU HARDDISK".into()),
            size: 32 * GIB,
            kind: "disk".into(),
            mountpoints: vec![None],
            ..Disk::default()
        };
        [
            Disk {
                path: "/dev/sda".into(),
                device: "8:0".into(),
                serial: Some("boot".into()),
                ..d.clone()
            },
            d.clone(),
            Disk {
                path: "/dev/sdc".into(),
                device: "8:32".into(),
                serial: Some(BYSTANDER.into()),
                ..d
            },
        ]
    }
    #[test]
    fn rejects_ambiguous_identity() {
        let mut disks = fixture();
        assert_eq!(select(&disks, "boot").unwrap(), disks[1]);
        assert!(select(&disks, TARGET).is_err());
        assert!(select(&disks, BYSTANDER).is_err());
        for id in [None, Some("".into()), Some("boot".into())] {
            disks[1].serial = id;
            assert!(select(&disks, "boot").is_err());
        }
        for other in [0, 2] {
            let mut disks = fixture();
            disks[1].wwn = Some("shared".into());
            disks[other].wwn = Some("shared".into());
            assert!(select(&disks, "boot").is_err());
        }
    }
    #[test]
    fn rejects_two_targets() {
        // Three disks in each, so only the repeated serial can be the reason.
        for other in [0, 2] {
            let mut disks = fixture();
            disks[other].serial = Some(TARGET.into());
            let error = select(&disks, "boot").unwrap_err();
            assert_eq!(error.to_string(), "Missing or ambiguous disk identity");
        }
        // Both other disks are in place, and a second target is the extra one.
        let mut disks = fixture().to_vec();
        disks.push(disks[1].clone());
        assert!(select(&disks, "boot").is_err());
    }
    #[test]
    fn rejects_any_other_set_of_disks() {
        let [source, d, keep] = fixture();
        assert!(select(&[source.clone(), d.clone()], "boot").is_err());
        let stranger = Disk {
            serial: Some("other".into()),
            ..keep
        };
        assert!(select(&[source, d, stranger], "boot").is_err());
    }
    #[test]
    fn rejects_unsafe_target() {
        let [source, d, keep] = fixture();
        for bad in [
            Disk {
                model: None,
                ..d.clone()
            },
            Disk {
                size: 31 * GIB,
                ..d.clone()
            },
            Disk {
                ro: true,
                ..d.clone()
            },
            Disk {
                mountpoints: vec![Some("/".into())],
                ..d.clone()
            },
            Disk {
                children: vec![d.clone()],
                ..d.clone()
            },
            Disk {
                pttype: Some("gpt".into()),
                ..d.clone()
            },
        ] {
            assert!(select(&[source.clone(), bad, keep.clone()], "boot").is_err());
        }
    }
    #[test]
    fn partitions_fit_the_disk() {
        let (esp, root) = (Uuid::new_v4(), Uuid::new_v4());
        // An odd size, as real disks are rarely a whole number of MiB.
        let size = 32 * GIB + 12345 * 512;
        let slots = layout(size, &esp, &root);
        assert_eq!(slots[0].start + slots[0].size, slots[1].start);
        let end = slots[1].start + slots[1].size;
        assert!(end <= size - MIB && end > size - 2 * MIB);
        for sector in [512, 4096] {
            assert!(slots
                .iter()
                .all(|s| s.start % sector == 0 && s.size % sector == 0));
        }
        assert!(table(&slots, 512).contains(&format!(
            "start=2048, size=8388608, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, uuid={esp}\n"
        )));
        assert!(table(&slots, 4096).contains("start=256, size=1048576,"));
    }
    #[test]
    fn notices_a_changed_disk() {
        let [source, d, _] = fixture();
        let part = Disk {
            kind: "part".into(),
            device: "8:17".into(),
            serial: None,
            model: None,
            ..d.clone()
        };
        let now = Disk {
            children: vec![part.clone(), part.clone()],
            pttype: Some("gpt".into()),
            ..d.clone()
        };
        still_chosen(&[source.clone(), now.clone()], &d).unwrap();
        assert!(still_chosen(std::slice::from_ref(&source), &d).is_err());
        let mounted = Disk {
            mountpoints: vec![Some("/mnt".into())],
            ..part
        };
        for bad in [
            Disk {
                serial: Some("other".into()),
                ..now.clone()
            },
            Disk {
                size: now.size + 512,
                ..now.clone()
            },
            Disk {
                model: Some("other".into()),
                ..now.clone()
            },
            Disk {
                wwn: Some("new".into()),
                ..now.clone()
            },
            Disk {
                children: vec![mounted],
                ..now.clone()
            },
        ] {
            assert!(still_chosen(&[source.clone(), bad], &d).is_err());
        }
        let twin = Disk {
            serial: d.serial.clone(),
            ..source
        };
        assert!(still_chosen(&[twin, now], &d).is_err());
    }
    #[test]
    fn clean_up_carries_on_and_keeps_the_first_error() {
        let made = [
            Made::Mapping("map".into()),
            Made::Folder("dir".into()),
            Made::Mount("dir".into()),
        ];
        let mut seen = vec![];
        let error = clean_up(Err(anyhow!("first")), &made, |m| {
            seen.push(format!("{m:?}"));
            ensure!(matches!(m, Made::Folder(_)), "stuck");
            Ok(())
        })
        .unwrap_err();
        assert_eq!(
            seen,
            [r#"Mount("dir")"#, r#"Folder("dir")"#, r#"Mapping("map")"#]
        );
        assert_eq!(
            error.to_string(),
            "first\nClean-up also failed: stuck; stuck"
        );
        assert!(error.is::<NotCleaned>());
        assert!(clean_up(Ok(()), &made, |_| Ok(())).is_ok());
        assert!(clean_up(Ok(()), &made, |_| Err(anyhow!("stuck"))).is_err());
        let error = clean_up(Err(anyhow!("first")), &made, |_| Ok(())).unwrap_err();
        assert_eq!(error.to_string(), "first");
        assert!(!error.is::<NotCleaned>());
    }
    #[test]
    fn secure_boot_check_reads_efivar_bytes() {
        let dir = std::env::temp_dir().join(format!("tenrin-secure-boot-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("SecureBoot");

        // Missing means the firmware does not expose Secure Boot.
        assert!(check_secure_boot(&path).is_ok());

        // Four attribute bytes followed by 0 (off) or 1 (on).
        fs::write(&path, [6, 0, 0, 0, 0]).unwrap();
        assert!(check_secure_boot(&path).is_ok());

        fs::write(&path, [6, 0, 0, 0, 1]).unwrap();
        let on = check_secure_boot(&path).unwrap_err();
        assert!(on.to_string().contains("Secure Boot is on"), "{on:#}");

        // Short, long, empty or unknown values refuse rather than guessing.
        for bad in [
            &[][..],
            &[6, 0, 0, 0],
            &[6, 0, 0, 0, 0, 0],
            &[6, 0, 0, 0, 2],
            &[6, 0, 0, 0, 0xff],
        ] {
            fs::write(&path, bad).unwrap();
            let err = check_secure_boot(&path).unwrap_err();
            assert!(
                err.to_string()
                    .contains("Could not tell whether Secure Boot is on"),
                "{bad:?}: {err:#}"
            );
        }

        // Non-NotFound read error refuses too (reading a directory fails with EISDIR).
        let err = check_secure_boot(&dir).unwrap_err();
        assert!(
            err.to_string()
                .contains("Could not check whether Secure Boot is on"),
            "{err:#}"
        );

        let _ = fs::remove_dir_all(&dir);
    }
    #[test]
    fn only_partition_numbers_may_change_on_a_second_look() {
        let [_, d, _] = fixture();
        let part = |n: u32| Disk {
            path: format!("/dev/sdb{n}"),
            device: format!("259:{n}"),
            kind: "part".into(),
            uuid: Some(format!("{n}")),
            ..d.clone()
        };
        let before = Disk {
            children: vec![part(1), part(2)],
            ..d.clone()
        };
        let renumbered = |n, device: &str| Disk {
            device: device.into(),
            ..part(n)
        };
        let now = Disk {
            children: vec![renumbered(2, "259:8"), renumbered(1, "259:9")],
            ..before.clone()
        };
        assert!(unchanged(&before, &now));
        let mut mounted = now.clone();
        mounted.children[0].mountpoints = vec![Some("/mnt".into())];
        let mut other = now.clone();
        other.children[1].uuid = Some("3".into());
        let mut fewer = now.clone();
        fewer.children.pop();
        let mut on_top = now.clone();
        on_top.children[0].children = vec![part(3)];
        let device = Disk {
            device: "8:32".into(),
            ..now.clone()
        };
        let serial = Disk {
            serial: Some("other".into()),
            ..now
        };
        for changed in [mounted, other, fewer, on_top, device, serial] {
            assert!(!unchanged(&before, &changed), "{changed:?}");
        }
    }
    #[test]
    fn reads_what_lsblk_prints() {
        // As lsblk from util-linux 2.42 writes it.
        let text = r#"{"blockdevices": [{"path":"/dev/sda", "maj:min":"8:0", "serial":"1",
            "model":"Stick", "wwn":null, "size":8000000000, "type":"disk", "ro":false,
            "fstype":"iso9660", "pttype":"gpt", "uuid":"2026-12-18-19-30-00-00",
            "tran":"usb", "parttype":null, "mountpoints":[null], "children":[
            {"path":"/dev/sda1", "maj:min":"8:1", "serial":null, "model":null, "wwn":null,
            "size":4000000000, "type":"part", "ro":false, "fstype":"vfat", "pttype":"gpt",
            "uuid":"ABCD-1234", "tran":null, "parttype":"c12a7328-f81f-11d2-ba4b-00a0c93ec93b",
            "mountpoints":["/mnt"]}]}]}"#;
        let disks = serde_json::from_str::<Inventory>(text)
            .unwrap()
            .blockdevices;
        let [disk] = &disks[..] else { panic!() };
        assert_eq!(disk.uuid.as_deref(), Some("2026-12-18-19-30-00-00"));
        assert_eq!(disk.tran.as_deref(), Some("usb"));
        assert!(disk.in_use() && disk.children[0].parttype.is_some());
    }
    #[test]
    #[cfg(not(feature = "rehearsal-hooks"))]
    fn finds_the_pieces_of_files_to_keep() {
        let maps = "\
55d0-65d0 r-xp 00000000 00:1f 123                        /usr/bin/a b
65d0-75d0 ---p 00000000 00:1f 123                        /usr/bin/a b
75d0-85d0 rw-p 00000000 00:00 0                          [heap]
85d0-95d0 rw-p 00000000 00:00 0\x20
";
        assert_eq!(file_parts(maps), [(0x55d0, 0x1000)]);
        // Still readable once no one else may look at this program.
        no_crash_dumps().unwrap();
        let own = fs::read_to_string("/proc/self/maps").unwrap();
        assert!(!file_parts(&own).is_empty());
        keep_in_memory();
    }
    #[test]
    fn recognises_a_recovery_key() {
        assert!(is_recovery_key(
            b"rrgrnkjb-bvijhncj-tebtjutv-ccrenkif-itdjvkjv-drbbinnk-tjktibhc-jlgfidbn"
        ));
        for bad in [
            &b""[..],
            b"rrgrnkjb-bvijhncj-tebtjutv-ccrenkif-itdjvkjv-drbbinnk-tjktibhc",
            b"RRGRNKJB-bvijhncj-tebtjutv-ccrenkif-itdjvkjv-drbbinnk-tjktibhc-jlgfidbn",
            b"rrgrnkj1-bvijhncj-tebtjutv-ccrenkif-itdjvkjv-drbbinnk-tjktibhc-jlgfidbn",
            b"rrgrnkjb-bvijhncj-tebtjutv-ccrenkif-itdjvkjv-drbbinnk-tjktibhc-jlgfidbn\n",
        ] {
            assert!(!is_recovery_key(bad), "{:?}", String::from_utf8_lossy(bad));
        }
    }

    #[test]
    fn an_error_carries_the_tools_own_words() {
        let long = "first\n\nsecond \nthird\nfourth";
        assert_eq!(last_words(long.as_bytes()), "second; third; fourth");
        let mut lines = vec![];
        let mut copy = vec![];
        each_line(&b"one\n\xfftwo"[..], &mut copy, &mut |l| {
            lines.push(l.to_owned())
        });
        assert_eq!(lines, ["one", "\u{fffd}two"]);
        assert_eq!(copy, b"one\n\xfftwo");
        let error = run("ls", &["/nowhere-at-all"], None).unwrap_err();
        let error = error.to_string();
        assert!(error.starts_with("ls failed: ") && error.contains("/nowhere-at-all"));
    }
}
