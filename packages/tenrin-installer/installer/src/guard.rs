//! Which disks may be offered. Looks only at the list it is given and never
//! touches a disk; the step that writes still has to claim and check it.
use crate::{Disk, GIB};
use serde::{Deserialize, Serialize};

/// How a disk is known. Names such as sda can change between two looks.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub serial: String,
    pub wwn: Option<String>,
    /// Some disks have no model. They are offered only inside a virtual machine,
    /// but one can still be recognised as the disk the system started from.
    pub model: Option<String>,
    pub size: u64,
}

const UNKNOWN_START: &str = "The disk the installer started from could not be identified, so no disk can be offered safely.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub disk: Disk,
    pub reason: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offer {
    pub offered: Vec<Disk>,
    pub refused: Vec<Refused>,
}

pub(crate) fn text(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

impl Disk {
    /// None without a serial and a size, as the disk cannot then be known.
    pub fn identity(&self) -> Option<Identity> {
        Some(Identity {
            serial: text(&self.serial)?.to_owned(),
            wwn: text(&self.wwn).map(str::to_owned),
            model: text(&self.model).map(str::to_owned),
            size: Some(self.size).filter(|&size| size > 0)?,
        })
    }

    /// Mounted or used as swap anywhere, or with something other than a plain
    /// partition on top, such as an unlocked encrypted volume.
    /// Left for later: lsblk shows a mounted Btrfs of several disks on only one
    /// of them, so the others look unused here. The claim before writing is
    /// what stops those.
    pub(crate) fn in_use(&self) -> bool {
        self.mountpoints.iter().any(Option::is_some)
            || self.children.iter().any(|c| c.kind != "part" || c.in_use())
    }

    /// Open where the desktop puts the drives a person plugs in.
    fn opened_by_files(&self) -> bool {
        let place = |m: &Option<String>| m.as_deref().is_some_and(|m| m.starts_with("/run/media/"));
        self.mountpoints.iter().any(place) || self.children.iter().any(Disk::opened_by_files)
    }
}

pub(crate) fn shares_id(a: &Disk, b: &Disk) -> bool {
    let same = |a, b| text(a).is_some() && text(a) == text(b);
    same(&a.serial, &b.serial) || same(&a.wwn, &b.wwn)
}

/// `started` is the place in the list of the disk the installer started from,
/// or none when it started from something that is not a disk.
fn refusal(
    disks: &[Disk],
    index: usize,
    started: Option<usize>,
    model_needed: bool,
) -> Option<&'static str> {
    let d = &disks[index];
    let shared = disks
        .iter()
        .enumerate()
        .any(|(i, other)| i != index && shares_id(d, other));
    Some(if Some(index) == started {
        "The installer started from this disk."
    } else if d.kind != "disk" {
        "This is not a whole disk."
    } else if text(&d.serial).is_none() {
        "This disk does not give a serial number, so it cannot be told apart safely."
    } else if shared {
        "Another disk gives the same serial number or ID, so they cannot be told apart safely."
    } else if model_needed && text(&d.model).is_none() {
        "This disk does not give its model, so it cannot be told apart safely."
    } else if d.size == 0 {
        "This disk does not give its size."
    } else if d.in_use() && d.opened_by_files() {
        "This disk is in use: it's open in Files. Eject it there, then look again. If it has gone from the list, unplug it and plug it back in."
    } else if d.in_use() {
        "This disk, or part of it, is in use."
    } else if d.ro {
        "This disk is read-only."
    } else if d.size < 32 * GIB {
        "This disk is too small. Tenrin needs at least 34.4 GB."
    } else {
        return None;
    })
}

/// Sort the disks into those that may be offered and those that may not.
/// Anything already on an unused disk is allowed here: the person confirms
/// that it will be erased. Give every disk found, or a shared ID may be missed.
pub fn offer(disks: &[Disk], started_from: Option<&Identity>) -> Offer {
    let mut matches = disks
        .iter()
        .enumerate()
        .filter(|(_, d)| started_from.is_some() && d.identity().as_ref() == started_from)
        .map(|(i, _)| i);
    let started = match (matches.next(), matches.next()) {
        (Some(i), None) => Some(i),
        _ => None,
    };
    sort(disks, started.map(Some), true)
}

/// `started`: none when it isn't known, so nothing may be offered.
pub(crate) fn sort(disks: &[Disk], started: Option<Option<usize>>, model_needed: bool) -> Offer {
    let mut offer = Offer::default();
    for (i, disk) in disks.iter().enumerate() {
        let reason = match started {
            Some(started) => refusal(disks, i, started, model_needed),
            None => Some(UNKNOWN_START),
        };
        match reason {
            Some(reason) => offer.refused.push(Refused {
                disk: disk.clone(),
                reason,
            }),
            None => offer.offered.push(disk.clone()),
        }
    }
    offer
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn disk(serial: &str) -> Disk {
        Disk {
            path: format!("/dev/{serial}"),
            device: "8:0".into(),
            serial: Some(serial.into()),
            model: Some("Model".into()),
            size: 32 * GIB,
            kind: "disk".into(),
            mountpoints: vec![None],
            ..Disk::default()
        }
    }
    fn child(kind: &str) -> Disk {
        Disk {
            kind: kind.into(),
            serial: None,
            model: None,
            fstype: Some("ext4".into()),
            ..disk("child")
        }
    }
    /// The reason for `d`, next to a good start-up stick and a good disk.
    fn reason(d: Disk) -> Option<&'static str> {
        let stick = disk("stick");
        let disks = [stick.clone(), d.clone(), disk("good")];
        let offer = offer(&disks, stick.identity().as_ref());
        assert_eq!(offer.offered.len() + offer.refused.len(), 3);
        assert!(offer.offered.contains(&disk("good")));
        offer.refused.iter().find(|r| r.disk == d).map(|r| r.reason)
    }

    #[test]
    fn offers_unused_disks_even_with_data() {
        assert_eq!(reason(disk("a")), None);
        let mut d = disk("a");
        d.pttype = Some("gpt".into());
        d.children = vec![child("part")];
        assert_eq!(reason(d), None);
    }
    #[test]
    fn refuses_each_unsafe_disk() {
        for blank in [None, Some("  ".to_owned())] {
            let mut d = disk("a");
            d.serial = blank.clone();
            assert!(reason(d).unwrap().contains("serial number"));
            let mut d = disk("a");
            d.model = blank;
            assert!(reason(d).unwrap().contains("model"));
        }
        let mut d = disk("a");
        d.size = 0;
        assert!(reason(d).unwrap().contains("give its size"));
        let mut d = disk("a");
        d.size -= 1;
        assert!(reason(d).unwrap().contains("too small"));
        let mut d = disk("a");
        d.ro = true;
        assert!(reason(d).unwrap().contains("read-only"));
        let mut d = disk("a");
        d.kind = "rom".into();
        assert!(reason(d).unwrap().contains("whole disk"));
    }
    #[test]
    fn refuses_anything_in_use() {
        let mut mounted = child("part");
        mounted.mountpoints = vec![None, Some("[SWAP]".into())];
        let mut deep = child("part");
        deep.children = vec![child("crypt")];
        for part in [mounted, deep, child("raid1")] {
            let mut d = disk("a");
            d.children = vec![child("part"), part];
            assert!(reason(d).unwrap().contains("in use"));
        }
        let mut d = disk("a");
        d.mountpoints = vec![Some("/mnt".into())];
        assert!(!reason(d.clone()).unwrap().contains("Files"));
        // Opened by plugging it in, perhaps after a password.
        let mut unlocked = child("crypt");
        unlocked.mountpoints = vec![Some("/run/media/ada/Photos".into())];
        let mut part = child("part");
        part.children = vec![unlocked];
        d.mountpoints = vec![None];
        d.children = vec![part];
        let reason = reason(d).unwrap();
        assert!(reason.contains("in use") && reason.contains("Eject it there"));
    }
    #[test]
    fn refuses_both_disks_sharing_an_id() {
        let stick = disk("stick");
        let mut twin = disk(" a ");
        twin.size *= 2;
        let mut first = disk("b");
        let mut second = disk("c");
        first.wwn = Some("same".into());
        second.wwn = Some("same ".into());
        let disks = [stick.clone(), disk("a"), twin, first, second, disk("good")];
        let offer = offer(&disks, stick.identity().as_ref());
        assert_eq!(offer.offered, [disk("good")]);
        assert_eq!(
            offer
                .refused
                .iter()
                .filter(|r| r.reason.contains("same serial"))
                .count(),
            4
        );
    }
    #[test]
    fn refuses_the_start_up_disk() {
        let mut stick = disk("stick");
        stick.model = None;
        let offer = offer(&[stick.clone(), disk("a")], stick.identity().as_ref());
        assert_eq!(offer.offered, [disk("a")]);
        assert_eq!(offer.refused[0].disk, stick);
        assert!(offer.refused[0].reason.contains("started from this disk"));
    }
    #[test]
    fn offers_nothing_without_a_known_start_up_disk() {
        let disks = [disk("stick"), disk("a")];
        let gone = disk("gone").identity();
        let mut changed = disk("stick").identity().unwrap();
        changed.size += 1;
        for started in [None, gone.as_ref(), Some(&changed)] {
            let offer = offer(&disks, started);
            assert!(offer.offered.is_empty() && offer.refused.len() == 2);
        }
        // Two disks that both look like the start-up one.
        let disks = [disk("stick"), disk("stick"), disk("a")];
        assert!(offer(&disks, disk("stick").identity().as_ref())
            .offered
            .is_empty());
    }
}
