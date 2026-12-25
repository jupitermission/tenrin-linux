//! The text of every settings file the installer writes, and the check of the
//! start-up menu the installed tools make.
use crate::settings::Settings;
use anyhow::{ensure, Result};

/// The unlocked disk's name in the installed system.
pub(crate) const MAP: &str = "tenrin";

/// The new disk's own identities.
pub(crate) struct Ids {
    /// The encrypted partition.
    pub luks: String,
    /// The Btrfs inside it.
    pub system: String,
    /// The start-up partition.
    pub esp: String,
    /// The installed system's machine ID.
    pub machine: String,
}

/// Each subvolume and where it goes, in the order they are mounted.
pub(crate) const SUBVOLUMES: [(&str, &str); 5] = [
    ("@", "/"),
    ("@home", "/home"),
    ("@snapshots", "/.snapshots"),
    ("@var_log", "/var/log"),
    ("@pkg", "/var/cache/pacman/pkg"),
];
/// Always by name. A number would go on meaning the old system after a restore
/// point replaced it.
pub(crate) fn subvolume_options(name: &str) -> String {
    format!("noatime,compress=zstd,subvol=/{name}")
}
/// The start-up partition can't hold permissions, so root alone may look in.
pub(crate) const ESP_OPTIONS: &str = "fmask=0077,dmask=0077";

pub(crate) fn fstab(ids: &Ids) -> String {
    let mut text = "# Made by Tenrin's installer. See fstab(5).\n".to_owned();
    for (name, place) in SUBVOLUMES {
        let options = subvolume_options(name);
        text += &format!("UUID={} {place} btrfs rw,{options} 0 0\n", ids.system);
    }
    text + &format!("UUID={} /boot vfat rw,{ESP_OPTIONS} 0 2\n", ids.esp)
}

pub(crate) fn kernel_line(ids: &Ids) -> String {
    format!(
        "rd.luks.name={}={MAP} root=/dev/mapper/{MAP} rootflags=subvol=/@ rw quiet",
        ids.luks
    )
}

/// The Limine tools read this file last, so it wins over their packages' own.
pub(crate) fn limine_settings(ids: &Ids) -> String {
    format!(
        "# Tenrin's settings for the start-up menu, read by limine-install,
# limine-entry-tool and limine-snapper-sync.

# Limine goes only where every computer looks by itself (EFI/BOOT/BOOTX64.EFI).
# It is never added to the computer's own start-up list. The second line is what
# updates that file too: without it, only an unused copy would be.
SKIP_UEFI=yes
ENABLE_LIMINE_FALLBACK=yes
ESP_PATH=/boot
FIND_BOOTLOADERS=no

KERNEL_CMDLINE[default]={}

# snapper keeps up to 7 restore points, and one more is being made. The rest is
# to spare: when the menu is full it drops the oldest, which may be the good one.
MAX_SNAPSHOT_ENTRIES=10
RESTORE_METHOD=replace
",
        kernel_line(ids)
    )
}

/// The start of limine.conf, there before the tools first look. They keep every
/// line above the first entry and add their entries below (LimineReader and
/// LimineWriter in limine-entry-tool; limine-snapper-sync does the same).
pub(crate) const LIMINE_MENU: &str = "\
# Tenrin's start-up menu. The entries below are kept up to date for you.
# The menu stays hidden. Any key in the first second shows it.
timeout: 1
quiet: yes
# 1 is the folder; 2 is the system inside it.
default_entry: 2
# A changed start-up file gives a warning, not a computer that won't start.
hash_mismatch_panic: no
# Always dark: Tenrin's Obsidian colours.
interface_branding: Tenrin Linux
interface_branding_colour: F3F2EE
interface_help_colour: B0B2B8
interface_help_colour_bright: F3F2EE
# The first two digits are how see-through it is: not at all.
term_background: 000B0B0D
term_foreground: F3F2EE
term_background_bright: 35363B
term_foreground_bright: FFFFFF
term_palette: 0B0B0D;F1A6A0;A7C7AA;E3C28A;B4C9EC;C8B5E8;93CFC7;F3F2EE
term_palette_bright: B0B2B8;FFC0B9;C8E3C9;F5D7A4;D0E2FF;E0CFF8;B2E8DF;FFFFFF

";

/// `layout` is the text screen's name for it. The X names are for anything that
/// asks systemd which layout the computer has.
pub(crate) fn vconsole(layout: &str, settings: &Settings) -> String {
    format!("KEYMAP={layout}\nXKBLAYOUT={}\n", settings.layout)
}

/// Added to mkinitcpio's own settings.
pub(crate) const MKINITCPIO: &str = "\
# Tenrin: what is needed to unlock the disk and start the system.
# No autodetect, which keeps only this computer's drivers: the disk must start
# in another computer too. No kms either: without autodetect it would add every
# graphics driver and its firmware. The screen works without them until the
# disk is unlocked, and tenrin-unlock adds the one this computer uses.
# sd-vconsole: the password is typed with the right keyboard layout.
# tenrin-unlock: Tenrin's own disk password screen. systemd still asks; if
# graphics fail, the plain-text prompt still unlocks.
# sd-btrfs-overlayfs: restore points are read-only, so changes made while one is
# running are kept in memory. (btrfs-overlayfs is for systems without systemd.)
# vfat: the start-up partition must open even when the system no longer has the
# running kernel's drivers, as after an update that could not make these files.
# Named here, it is loaded early. Its character sets are part of the kernel.
MODULES+=(vfat)
HOOKS=(base systemd microcode modconf keyboard sd-vconsole tenrin-unlock block sd-encrypt filesystems sd-btrfs-overlayfs fsck)
";

pub(crate) const TENRIN_REPOSITORY: &str = "
# Tenrin's packages. The list and every package must be signed.
[tenrin]
SigLevel = Required
Include = /etc/pacman.d/tenrin-mirrorlist
";

/// Where the new system takes Tenrin's packages from. The folder holds the
/// stick's own signed packages (`Folders::keep_tenrin`), so updates work from
/// the first start while Tenrin's packages are not published anywhere. The
/// file is the person's to change: pacman keeps it on update. Once the
/// published repository is up, the folder's list falls behind it, and the
/// first line must go.
pub(crate) const TENRIN_MIRRORS: &str = "\
# Tenrin's packages, signed. First: those the USB stick installed, kept on this
# computer in /var/lib/tenrin/repo. Packages built here can be added there.
Server = file:///var/lib/tenrin/repo

# Tenrin's published packages, once they are published.
Server = https://github.com/jupitermission/tenrin-packages/releases/download/stable-$arch
";

pub(crate) const MIRRORS: &str = "\
# Where Arch's packages come from: Arch's own two worldwide mirrors, which send
# each download to a server near you.
Server = https://geo.mirror.pkgbuild.com/$repo/os/$arch
Server = https://fastly.mirror.pkgbuild.com/$repo/os/$arch
";

pub(crate) const SUDO: &str = "\
# Tenrin: people in the wheel group may run anything, after their password.
%wheel ALL=(ALL:ALL) ALL
";

/// Restore points are made before updates, not by the hour. The last 5 stay, and
/// the last 2 that worked (`tenrin restore create` marks those important).
pub(crate) const SNAPPER: &str = r#"# Tenrin's restore points. See snapper-configs(5).
SUBVOLUME="/"
FSTYPE="btrfs"
QGROUP=""

# Only root may make, see into or remove them.
ALLOW_USERS=""
ALLOW_GROUPS=""
SYNC_ACL="no"

NUMBER_CLEANUP="yes"
NUMBER_MIN_AGE="0"
NUMBER_LIMIT="5"
NUMBER_LIMIT_IMPORTANT="2"

TIMELINE_CREATE="no"
TIMELINE_CLEANUP="no"
EMPTY_PRE_POST_CLEANUP="no"
BACKGROUND_COMPARISON="no"
"#;
pub(crate) const SNAPPER_LIST: &str = "SNAPPER_CONFIGS=\"root\"\n";

/// Errors about a connection already open count as "related", so only what
/// starts by itself needs a line.
pub(crate) const FIREWALL: &str = r#"#!/usr/bin/nft -f
# Tenrin's firewall: nothing comes in unless this computer asked for it.
# Everything may go out. After a change: sudo systemctl restart nftables

destroy table inet tenrin
table inet tenrin {
  chain incoming {
    type filter hook input priority filter; policy drop;

    ct state established,related accept
    iifname "lo" accept

    # The messages networks rely on: finding neighbours and routers, and how
    # big a packet may be.
    icmp type { destination-unreachable, time-exceeded, parameter-problem } accept
    icmpv6 type {
      destination-unreachable, packet-too-big, time-exceeded, parameter-problem,
      nd-router-advert, nd-neighbor-solicit, nd-neighbor-advert,
      mld-listener-query
    } accept

    # Being given an IPv6 address. The answer comes from the router's own
    # address, not the one that was asked, so it isn't seen as a reply.
    ip6 saddr fe80::/10 udp sport 547 udp dport 546 accept

    # LocalSend: finding this computer and sending it files, from the same
    # network only. To close it, delete the two lines below.
    ip saddr { 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16, 169.254.0.0/16 } meta l4proto { tcp, udp } th dport 53317 accept
    ip6 saddr { fe80::/10, fc00::/7 } meta l4proto { tcp, udp } th dport 53317 accept
  }
}
"#;

/// The new person's own Hyprland file, with their layout in it. Only theirs is
/// right: the defaults must say something, and say us.
pub(crate) fn hyprland_layout(settings: &Settings) -> String {
    format!(
        "-- Your own Hyprland settings: anything here wins over Tenrin's.
-- The keyboard layout you chose when installing:
hl.config({{ input = {{ kb_layout = \"{}\" }} }})
",
        settings.layout
    )
}

/// Looks for what the tools' hooks should have made in limine.conf, as pacman
/// carries on when a hook fails. Gives back the files the menu starts, as paths
/// on the start-up partition.
pub(crate) fn check_menu(menu: &str, ids: &Ids) -> Result<[String; 2]> {
    let lines = menu.lines().map(str::trim).collect::<Vec<_>>();
    let entries = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.starts_with('/'))
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    ensure!(
        entries.len() == 2
            && lines[entries[0]] == "/+Tenrin Linux"
            && lines[entries[1]] == "//linux",
        "The start-up menu does not have just Tenrin Linux in it"
    );
    let (top, system) = (&lines[..entries[0]], &lines[entries[1]..]);
    ensure!(
        LIMINE_MENU
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .all(|setting| top.contains(&setting)),
        "The start-up menu lost its settings"
    );
    let kernel_line = format!("cmdline: {}", kernel_line(ids));
    ensure!(
        system.contains(&kernel_line.as_str()),
        "The start-up menu does not start the new system"
    );
    let folder = format!("{}/linux", ids.machine);
    let files = [format!("{folder}/vmlinuz"), format!("{folder}/initramfs")];
    for (key, file) in ["path", "module_path"].iter().zip(&files) {
        // A checksum follows the name.
        let start = format!("{key}: boot():/{file}#");
        ensure!(
            system.iter().any(|line| line.starts_with(&start)),
            "The start-up menu does not name {file}"
        );
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::tests::good;

    fn ids() -> Ids {
        Ids {
            luks: "11111111-aaaa-4aaa-8aaa-111111111111".into(),
            system: "22222222-bbbb-4bbb-8bbb-222222222222".into(),
            esp: "ABCD-1234".into(),
            machine: "0123456789abcdef0123456789abcdef".into(),
        }
    }
    #[test]
    fn mounts_by_id_and_name_never_number() {
        let text = fstab(&ids());
        let places = text
            .lines()
            .filter(|line| !line.starts_with('#'))
            .map(|line| {
                let fields = line.split(' ').collect::<Vec<_>>();
                assert!(fields.len() == 6 && fields[0].starts_with("UUID="));
                fields[1]
            })
            .collect::<Vec<_>>();
        assert_eq!(
            places,
            [
                "/",
                "/home",
                "/.snapshots",
                "/var/log",
                "/var/cache/pacman/pkg",
                "/boot"
            ]
        );
        assert!(text.contains(
            "UUID=22222222-bbbb-4bbb-8bbb-222222222222 /.snapshots btrfs rw,noatime,compress=zstd,subvol=/@snapshots 0 0\n"
        ));
        assert!(text.ends_with("UUID=ABCD-1234 /boot vfat rw,fmask=0077,dmask=0077 0 2\n"));
        assert!(!text.contains("subvolid"));
    }
    #[test]
    fn limine_is_kept_off_the_computers_list() {
        let text = limine_settings(&ids());
        for line in [
            "SKIP_UEFI=yes",
            "ESP_PATH=/boot",
            "FIND_BOOTLOADERS=no",
            "MAX_SNAPSHOT_ENTRIES=10",
            "ENABLE_LIMINE_FALLBACK=yes",
            "RESTORE_METHOD=replace",
            "KERNEL_CMDLINE[default]=rd.luks.name=11111111-aaaa-4aaa-8aaa-111111111111=tenrin root=/dev/mapper/tenrin rootflags=subvol=/@ rw quiet",
        ] {
            assert!(text.lines().any(|l| l == line), "{line}");
        }
    }
    #[test]
    fn start_up_files_suit_any_computer() {
        let hooks = MKINITCPIO.lines().last().unwrap();
        let hooks = hooks.strip_prefix("HOOKS=(").unwrap().strip_suffix(')');
        let hooks = hooks.unwrap().split(' ').collect::<Vec<_>>();
        for hook in [
            "systemd",
            "sd-vconsole",
            "tenrin-unlock",
            "sd-encrypt",
            "sd-btrfs-overlayfs",
        ] {
            assert!(hooks.contains(&hook), "{hook}");
        }
        assert!(MKINITCPIO.lines().any(|line| line == "MODULES+=(vfat)"));
        for hook in ["autodetect", "udev", "encrypt", "btrfs-overlayfs"] {
            assert!(!hooks.contains(&hook), "{hook}");
        }
    }
    #[test]
    fn writes_the_layout_for_both_screens() {
        assert_eq!(vconsole("uk", &good()), "KEYMAP=uk\nXKBLAYOUT=gb\n");
        assert!(
            hyprland_layout(&good()).ends_with("hl.config({ input = { kb_layout = \"gb\" } })\n")
        );
    }
    #[test]
    fn keeps_five_restore_points() {
        for line in [
            "SUBVOLUME=\"/\"",
            "TIMELINE_CREATE=\"no\"",
            "NUMBER_CLEANUP=\"yes\"",
            "NUMBER_LIMIT=\"5\"",
            "NUMBER_LIMIT_IMPORTANT=\"2\"",
            "NUMBER_MIN_AGE=\"0\"",
        ] {
            assert!(SNAPPER.lines().any(|l| l == line), "{line}");
        }
    }
    #[test]
    fn other_settings_stay_strict() {
        assert!(FIREWALL.contains("policy drop;"));
        assert!(!FIREWALL.contains("dport ssh"));
        // LocalSend's port, only from local addresses.
        let rules = FIREWALL.lines().map(str::trim);
        let localsend = rules.filter(|l| l.contains("53317")).collect::<Vec<_>>();
        let only = "} meta l4proto { tcp, udp } th dport 53317 accept";
        assert_eq!(
            localsend,
            [
                format!(
                    "ip saddr {{ 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16, 169.254.0.0/16 {only}"
                ),
                format!("ip6 saddr {{ fe80::/10, fc00::/7 {only}"),
            ]
        );
        assert!(TENRIN_REPOSITORY.contains("\nSigLevel = Required\n"));
        assert!(!SUDO.contains("NOPASSWD"));
        assert!(MIRRORS
            .lines()
            .filter(|l| !l.starts_with('#'))
            .all(|l| l.starts_with("Server = https://")));
    }
    #[test]
    fn the_menu_sets_dark_branding_and_palette_colours() {
        for setting in [
            "interface_branding: Tenrin Linux",
            "interface_branding_colour: ",
            "interface_help_colour: ",
            "interface_help_colour_bright: ",
            "term_background: 00",
            "term_foreground: ",
            "term_background_bright: ",
            "term_foreground_bright: ",
            "term_palette: ",
            "term_palette_bright: ",
        ] {
            assert!(
                LIMINE_MENU.lines().any(|l| l.starts_with(setting)),
                "missing {setting}"
            );
        }
    }
    #[test]
    fn checks_the_menu_the_tools_made() {
        // As limine-entry-tool 1.41 writes it.
        let made = format!(
            "{LIMINE_MENU}/+Tenrin Linux
### This OS entry is auto-generated by limine-entry-tool
comment: Tenrin Linux
comment: machine-id=0123456789abcdef0123456789abcdef order-priority=50
  //linux
  ### This kernel entry is auto-generated by limine-entry-tool
  comment: Kernel version: 7.3.9-arch1-1
  comment: kernel-id=linux
  protocol: linux
  module_path: boot():/0123456789abcdef0123456789abcdef/linux/initramfs#12ab
  path: boot():/0123456789abcdef0123456789abcdef/linux/vmlinuz#34cd
  cmdline: {}

",
            kernel_line(&ids())
        );
        assert_eq!(
            check_menu(&made, &ids()).unwrap(),
            [
                "0123456789abcdef0123456789abcdef/linux/vmlinuz",
                "0123456789abcdef0123456789abcdef/linux/initramfs"
            ]
        );
        for (from, to) in [
            ("timeout: 1", "timeout: 3"),
            ("quiet: yes", "quiet: no"),
            ("default_entry: 2", "default_entry: 1"),
            ("term_background: 000B0B0D", "term_background: 00000000"),
            ("  //linux", "  //other"),
            ("/+Tenrin Linux", "/+Arch Linux"),
            ("rd.luks.name", "x"),
            ("linux/vmlinuz", "linux/gone"),
            ("linux/initramfs", "linux/gone"),
        ] {
            assert!(made.contains(from), "{from}");
            assert!(check_menu(&made.replace(from, to), &ids()).is_err(), "{to}");
        }
        // A hook that failed leaves the menu as it was written before.
        assert!(check_menu(LIMINE_MENU, &ids()).is_err());
    }
}
