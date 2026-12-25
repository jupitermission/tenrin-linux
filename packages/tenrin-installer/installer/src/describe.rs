//! Disks in words a person knows. Says only what the partition types and file
//! systems show.
use crate::{guard::text, Disk};

const ESP: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
const MICROSOFT_RESERVED: &str = "e3c9e316-0b5c-4db8-817d-f92df00215ae";
/// Windows's own repair system. 0x27 is the same on older partition tables.
const WINDOWS_RECOVERY: [&str; 2] = ["de94bba4-06d1-4d40-a16a-bfd50179d6ac", "0x27"];
/// A partition made to be a Linux system's root, 64-bit and 32-bit.
const LINUX_ROOT: [&str; 2] = [
    "4f68bce3-e8cd-4db1-96e7-fbcaf984b709",
    "44479540-f297-41b2-9af7-d131d5f0458a",
];
/// Where a system starts from, besides the ESP: BIOS boot and extended boot.
const BOOT: [&str; 2] = [
    "21686148-6449-6e6f-744e-656564454649",
    "bc13c2ff-59e6-4262-a352-b275fd6f7172",
];
const LINUX_FILES: [&str; 9] = [
    "btrfs",
    "ext2",
    "ext3",
    "ext4",
    "f2fs",
    "xfs",
    "bcachefs",
    "crypto_LUKS",
    "LVM2_member",
];

/// Plain printable characters only: these words come from the hardware, so
/// nothing in them may steer the terminal.
fn plain(words: &str) -> String {
    words
        .split_whitespace()
        .map(|word| {
            word.chars()
                .map(|c| if c.is_ascii_graphic() { c } else { '?' })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl Disk {
    pub(crate) fn name(&self) -> String {
        text(&self.model).map_or_else(|| "A disk that gives no name".into(), plain)
    }

    /// As disks are sold: a GB is a thousand million bytes.
    pub(crate) fn size_words(&self) -> String {
        let gb = (self.size as f64 / 1e9).round();
        if gb < 1000.0 {
            return format!("{gb} GB");
        }
        format!("{} TB", (gb / 100.0).round() / 10.0)
    }

    pub(crate) fn connection(&self) -> Option<String> {
        Some(match text(&self.tran)? {
            "usb" => "USB".into(),
            "nvme" => "NVMe".into(),
            "mmc" => "memory card".into(),
            "virtio" => "virtual".into(),
            other => plain(other).to_uppercase(),
        })
    }

    /// The full serial number, sanitised for terminal display.
    pub(crate) fn serial_words(&self) -> String {
        text(&self.serial).map_or_else(|| "Unknown".into(), plain)
    }

    /// The end of the serial number, for telling two alike apart.
    pub(crate) fn serial_end(&self) -> String {
        let serial = plain(text(&self.serial).unwrap_or_default());
        serial[serial.len().saturating_sub(6)..].to_owned()
    }

    /// Rounded decimal size alongside the exact byte count.
    pub(crate) fn exact_size_words(&self) -> String {
        format!("{} ({} bytes)", self.size_words(), group_digits(self.size))
    }

    pub(crate) fn contents(&self) -> &'static str {
        let kinds = self
            .children
            .iter()
            .filter_map(|p| text(&p.parttype))
            .map(str::to_lowercase)
            .collect::<Vec<_>>();
        let has = |wanted: &[&str]| kinds.iter().any(|k| wanted.contains(&k.as_str()));
        let files = |wanted: &[&str]| {
            self.children
                .iter()
                .any(|p| text(&p.fstype).is_some_and(|f| wanted.contains(&f)))
        };
        // NTFS alone, or with the reserved partition Windows puts on any disk
        // it prepares, is only data.
        let windows = has(&WINDOWS_RECOVERY)
            || has(&[ESP]) && has(&[MICROSOFT_RESERVED]) && files(&["ntfs", "BitLocker"]);
        // Likewise a Linux file system by itself. With somewhere to start from,
        // or swap, it is a system.
        let linux = has(&LINUX_ROOT)
            || files(&LINUX_FILES) && (has(&[ESP]) && !windows || has(&BOOT) || files(&["swap"]));
        match (windows, linux) {
            (true, true) => "has Windows and Linux on it",
            (true, false) => "has Windows on it",
            (false, true) => "has Linux on it",
            _ if !self.children.is_empty() || text(&self.fstype).is_some() => "has data on it",
            _ => "looks empty",
        }
    }
}

/// Formats an integer with comma thousands separators for plain reading.
fn group_digits(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (digits.len() - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::tests::disk;

    fn holding(parts: &[(&str, &str)]) -> &'static str {
        let part = |&(kind, files): &(&str, &str)| Disk {
            kind: "part".into(),
            parttype: Some(kind.into()),
            fstype: (!files.is_empty()).then(|| files.into()),
            ..Disk::default()
        };
        Disk {
            children: parts.iter().map(part).collect(),
            ..disk("a")
        }
        .contents()
    }

    #[test]
    fn says_only_what_the_partitions_show() {
        const DATA: &str = "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7";
        const LINUX: &str = "0fc63daf-8483-4772-8e79-3d69d8477de4";
        let [root, _] = LINUX_ROOT;
        for (parts, words) in [
            (&[][..], "looks empty"),
            (
                &[(ESP, "vfat"), (MICROSOFT_RESERVED, ""), (DATA, "ntfs")],
                "has Windows on it",
            ),
            (
                &[(ESP, "vfat"), (MICROSOFT_RESERVED, ""), (DATA, "BitLocker")],
                "has Windows on it",
            ),
            (
                &[("DE94BBA4-06D1-4D40-A16A-BFD50179D6AC", "ntfs")],
                "has Windows on it",
            ),
            (&[("0x7", "ntfs"), ("0x27", "ntfs")], "has Windows on it"),
            // A drive Windows only prepared, and a plain one.
            (
                &[(MICROSOFT_RESERVED, ""), (DATA, "ntfs")],
                "has data on it",
            ),
            (&[(DATA, "exfat")], "has data on it"),
            (&[("0x7", "ntfs")], "has data on it"),
            (&[(ESP, "vfat"), (root, "crypto_LUKS")], "has Linux on it"),
            (&[(ESP, "vfat"), (LINUX, "ext4")], "has Linux on it"),
            (&[(BOOT[0], ""), (LINUX, "ext4")], "has Linux on it"),
            (&[("0x83", "ext4"), ("0x82", "swap")], "has Linux on it"),
            (&[(LINUX, "ext4")], "has data on it"),
            (&[("0x83", "")], "has data on it"),
            (
                &[
                    (ESP, "vfat"),
                    (MICROSOFT_RESERVED, ""),
                    (DATA, "ntfs"),
                    (root, "ext4"),
                ],
                "has Windows and Linux on it",
            ),
        ] {
            assert_eq!(holding(parts), words, "{parts:?}");
        }
        let mut d = disk("a");
        d.fstype = Some("exfat".into());
        assert_eq!(d.contents(), "has data on it");
    }
    #[test]
    fn sizes_are_as_sold() {
        for (bytes, words) in [
            (512_110_190_592, "512 GB"),
            (1_000_204_886_016, "1 TB"),
            (1_920_383_410_176, "1.9 TB"),
            (34_359_738_368, "34 GB"),
            (999_999_999_999, "1 TB"),
        ] {
            let mut d = disk("a");
            d.size = bytes;
            assert_eq!(d.size_words(), words);
        }
    }
    #[test]
    fn hardware_words_cannot_steer_the_terminal() {
        let mut d = disk("serial-é-123456\u{7}");
        d.model = Some(" Evil\u{1b}[2J \u{9b}31m\u{202e}  Disk\n ".into());
        d.tran = Some("x\u{1b}c".into());
        for words in [d.name(), d.connection().unwrap(), d.serial_end()] {
            assert!(
                words.chars().all(|c| c == ' ' || c.is_ascii_graphic()),
                "{words}"
            );
        }
        assert_eq!(d.name(), "Evil?[2J ?31m? Disk");
        assert_eq!(d.serial_words(), "serial-?-123456?");
        assert_eq!(d.exact_size_words(), "34 GB (34,359,738,368 bytes)");
        d.model = Some("  ".into());
        assert_eq!(d.name(), "A disk that gives no name");
        d.serial = None;
        assert_eq!(d.serial_words(), "Unknown");
        d.tran = None;
        assert_eq!(d.connection(), None);
    }
}
