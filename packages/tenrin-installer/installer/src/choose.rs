//! The disks a person may choose from, and finding the chosen one again. The
//! stick the installer started from is known by the ISO's own ID, as it works
//! for one with no serial number and when the system was copied into memory.
use crate::{
    command, devices,
    guard::{self, Refused},
    run, whole_disks, Disk, Identity,
};
use anyhow::{bail, Result};
use std::{fs, process::Stdio};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choices {
    pub offered: Vec<Disk>,
    /// Never the disk the installer started from: that one is left out.
    pub refused: Vec<Refused>,
    /// False when the stick can't be told from the other disks. Nothing is
    /// offered then.
    pub start_known: bool,
}

/// What the installer started from.
#[derive(Debug, PartialEq, Eq)]
enum Start {
    /// The disk with this device number.
    Disk(String),
    /// An optical drive, so none of the disks.
    Optical,
}

/// The ISO's ID, from the line the kernel was started with.
fn iso_id(line: &str) -> Option<&str> {
    let mut ids = line
        .split_ascii_whitespace()
        .filter_map(|word| word.strip_prefix("archisosearchuuid="));
    let id = ids.next()?;
    (!id.is_empty()
        && id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
        && ids.all(|other| other == id))
    .then_some(id)
}

fn carries(device: &Disk, id: &str) -> bool {
    guard::text(&device.uuid).is_some_and(|uuid| uuid.eq_ignore_ascii_case(id))
        || device.children.iter().any(|child| carries(child, id))
}

/// `devices` is everything there is, optical drives included.
fn start(devices: &[Disk], id: &str) -> Option<Start> {
    let carrying = |kind: &str| {
        devices
            .iter()
            .filter(|d| d.kind == kind && carries(d, id))
            .collect::<Vec<_>>()
    };
    match carrying("disk")[..] {
        [disk] => Some(Start::Disk(disk.device.clone())),
        [] if !carrying("rom").is_empty() => Some(Start::Optical),
        _ => None,
    }
}

fn sort(devices: Vec<Disk>, id: Option<&str>, virtual_machine: bool) -> Choices {
    let start = id.and_then(|id| start(&devices, id));
    let disks = whole_disks(devices);
    // Some(None): started from an optical drive, so from none of the disks.
    let started = match &start {
        None => None,
        Some(Start::Optical) => Some(None),
        Some(Start::Disk(device)) => disks.iter().position(|d| d.device == *device).map(Some),
    };
    // Virtual disks often give no model. A real one that doesn't is refused.
    let offer = guard::sort(&disks, started, !virtual_machine);
    let stick = started.flatten().map(|i| disks[i].device.as_str());
    Choices {
        offered: offer.offered,
        refused: offer
            .refused
            .into_iter()
            .filter(|r| Some(r.disk.device.as_str()) != stick)
            .collect(),
        start_known: started.is_some(),
    }
}

/// Any doubt counts as a real computer.
fn in_virtual_machine() -> bool {
    command("systemd-detect-virt", &["--vm", "--quiet"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Looks at everything afresh. Needs no special rights and writes nothing.
pub fn choices() -> Result<Choices> {
    let line = fs::read_to_string("/proc/cmdline").unwrap_or_default();
    Ok(sort(devices()?, iso_id(&line), in_virtual_machine()))
}

/// The disk that was chosen, if it is still there, still offered and gives
/// exactly the identity that was shown.
pub(crate) fn chosen(identity: &Identity) -> Result<Disk> {
    // Let udev finish, as lsblk reads its records.
    run("udevadm", &["settle", "--timeout=15"], None)?;
    pick(&choices()?, identity)
}

pub(crate) fn pick(choices: &Choices, identity: &Identity) -> Result<Disk> {
    let same = |d: &&Disk| d.identity().as_ref() == Some(identity);
    let mut found = choices.offered.iter().filter(same);
    if let (Some(disk), None) = (found.next(), found.next()) {
        return Ok(disk.clone());
    }
    if let Some(refused) = choices.refused.iter().find(|r| same(&&r.disk)) {
        bail!("The disk you chose can't be used now. {}", refused.reason);
    }
    bail!("The disk you chose is no longer there, or no longer says it is the same disk")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::tests::disk;

    const ID: &str = "2026-12-18-19-30-00-00";

    /// A disk as lsblk gives it, each with a number of its own.
    fn numbered(serial: &str, minor: u32) -> Disk {
        Disk {
            device: format!("8:{minor}"),
            ..disk(serial)
        }
    }
    /// The whole stick and its first partition both show the ISO's ID.
    fn stick() -> Disk {
        let iso = |d: Disk| Disk {
            fstype: Some("iso9660".into()),
            uuid: Some(ID.into()),
            ..d
        };
        let part = iso(Disk {
            kind: "part".into(),
            serial: None,
            ..numbered("part", 1)
        });
        Disk {
            children: vec![part],
            ..iso(numbered("stick", 0))
        }
    }
    fn optical() -> Disk {
        Disk {
            kind: "rom".into(),
            device: "11:0".into(),
            children: vec![],
            ..stick()
        }
    }
    fn names(disks: &[Disk]) -> Vec<&str> {
        disks.iter().map(|d| d.path.as_str()).collect()
    }

    #[test]
    fn reads_the_isos_id() {
        let line = format!("initrd=x archisobasedir=tenrin archisosearchuuid={ID} quiet\n");
        assert_eq!(iso_id(&line), Some(ID));
        for bad in [
            "quiet",
            "archisosearchuuid=",
            "archisosearchuuid=../x",
            "xarchisosearchuuid=2026",
            "archisosearchuuid=1-1 archisosearchuuid=2-2",
        ] {
            assert_eq!(iso_id(bad), None, "{bad}");
        }
    }
    #[test]
    fn the_stick_is_found_by_the_isos_id_and_left_out() {
        for serial in [Some("stick".into()), None] {
            for only_partition in [false, true] {
                let mut stick = stick();
                stick.serial = serial.clone();
                if only_partition {
                    stick.uuid = None;
                }
                let all = vec![stick, numbered("a", 16)];
                let found = sort(all, Some(ID), false);
                assert!(found.start_known);
                assert_eq!(names(&found.offered), ["/dev/a"]);
                assert!(found.refused.is_empty());
            }
        }
    }
    #[test]
    fn from_an_optical_drive_no_disk_is_the_stick() {
        let found = sort(vec![optical(), numbered("a", 16)], Some(ID), false);
        assert!(found.start_known && found.refused.is_empty());
        assert_eq!(names(&found.offered), ["/dev/a"]);
        // A stick with the same ISO is kept safe too.
        let found = sort(vec![optical(), stick(), numbered("a", 16)], Some(ID), false);
        assert_eq!(names(&found.offered), ["/dev/a"]);
    }
    #[test]
    fn offers_nothing_when_the_stick_is_in_doubt() {
        let twin = Disk {
            device: "8:32".into(),
            ..stick()
        };
        let other = numbered("a", 16);
        let looped = Disk {
            kind: "loop".into(),
            ..stick()
        };
        for (all, id) in [
            (vec![stick(), other.clone()], None),
            (vec![other.clone()], Some(ID)),
            (vec![stick(), twin, other.clone()], Some(ID)),
            (vec![looped, other.clone()], Some(ID)),
            (vec![stick(), other], Some("2026-01-01-00-00-00-00")),
        ] {
            let found = sort(all, id, true);
            assert!(!found.start_known && found.offered.is_empty());
            assert!(!found.refused.is_empty());
        }
    }
    #[test]
    fn only_a_virtual_disk_may_lack_a_model() {
        let mut blank = numbered("a", 16);
        blank.model = None;
        let all = vec![stick(), blank.clone()];
        assert_eq!(sort(all.clone(), Some(ID), true).offered, [blank.clone()]);
        let real = sort(all, Some(ID), false);
        assert!(real.offered.is_empty() && real.refused[0].reason.contains("model"));
        // A serial number is needed everywhere.
        blank.serial = None;
        let found = sort(vec![stick(), blank], Some(ID), true);
        assert!(found.offered.is_empty() && found.refused[0].reason.contains("serial number"));
    }
    #[test]
    fn the_chosen_disk_must_match_all_that_was_shown() {
        let shown = numbered("a", 16);
        let identity = shown.identity().unwrap();
        let look = |d: Disk| pick(&sort(vec![stick(), d], Some(ID), false), &identity);
        // Its name and number may change. What is on it may too, until the
        // disk step, which compares everything.
        let moved = Disk {
            path: "/dev/sdz".into(),
            device: "8:48".into(),
            pttype: Some("gpt".into()),
            ..shown.clone()
        };
        assert_eq!(look(moved.clone()).unwrap(), moved);
        let changes: [fn(&mut Disk); 4] = [
            |d| d.serial = Some("b".into()),
            |d| d.wwn = Some("new".into()),
            |d| d.model = Some("Other".into()),
            |d| d.size += 512,
        ];
        for change in changes {
            let mut other = shown.clone();
            change(&mut other);
            let error = look(other).unwrap_err().to_string();
            assert!(error.contains("no longer"), "{error}");
        }
        let mounted = Disk {
            mountpoints: vec![Some("/mnt".into())],
            ..shown.clone()
        };
        assert!(look(mounted).unwrap_err().to_string().contains("in use"));
        // The stick itself can never be chosen.
        let found = sort(vec![stick(), shown], Some(ID), false);
        assert!(pick(&found, &stick().identity().unwrap()).is_err());
    }
}
