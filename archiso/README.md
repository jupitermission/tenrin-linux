# archiso

The profile that builds the Tenrin live ISO, written from archiso's own docs (`docs/README.profile.rst` in its source). Build it with `tools/build-iso.sh` (in the VM, never on your own computer: `mkarchiso` runs as root), then start it with `tests/boot-qemu.sh`. The ISO lands in `out/iso/`, with its SHA-256 sum.

| File | What it does |
| --- | --- |
| `profiledef.sh` | The ISO's name (`tenrin-YYYY.MM.DD-x86_64.iso`), label, publisher; UEFI only, started by systemd-boot; zstd squashfs; the serial line for the boot test |
| `packages.x86_64` | The live system's packages, each group with its reason: the whole desktop, the installer, and tools for mending a computer |
| `pacman.conf` | Where packages come from while building: Arch's from the saved packages and lists the build is given, and Tenrin's from `out/repo/` (signed) |
| `efiboot/` | The stick's boot menu: "Tenrin Linux (live)" and a safe-graphics entry, 3 seconds. The system is never copied into memory, as the packages stay on the stick |
| `airootfs/` | Files laid into the live system: its name (`os-release`, through a pacman hook, since the link belongs to `filesystem`), the sign-in banner and welcome, the live session (below), the live initramfs settings, pacman's settings and mirror, and the service that makes pacman's keys at each start |

Secure Boot must be off.

## The live session

The stick starts straight into the Tenrin desktop with the installer full screen. Closing it leaves the desktop to try; **Install Tenrin** in the menu opens it again.

- **The user** is `live`, an ordinary one with no password, set up by `tenrin-setup-user` as anyone new is. Root has no password either, and nothing signs in as root.
- **sudo asks for nothing,** for `live` alone. Mending a computer means unlocking its disks, mounting them and working inside them, and any of those is enough to become root, so a shorter list would only look safer.
- **It never locks or sleeps,** because there is no password to come back with: the lock screen is switched off in the live user's Noctalia settings (`usr/lib/tenrin-live/noctalia.toml`), and so is sleep.
- **It leaves the computer's disks alone.** A disk in use can't be chosen in the installer, so nothing mounts by itself, at the start or when plugged in: the Files service that does so on an installed Tenrin, systemd's own search for partitions, and the assembly of RAID and LVM are all switched off. Opening a disk in Files, or with `mount`, `mdadm --assemble --scan` or `cryptsetup open`, works as ever.
- **Without a desktop** (safe graphics, or graphics it can't use) the installer opens as text. The desktop is tried once a start, so nothing goes round in circles, and closing the installer always leaves a shell. **Ctrl + Alt + F2** has another.
- **The serial line** signs in, as `live`, only in a virtual machine, for the tests. On a real computer it shows messages and nothing else: some servers' serial lines can be reached over the network.

All of it is in `airootfs/` (mostly `usr/lib/tenrin-live/`), so an installed system, made from packages alone, has none of it. `tests/archiso-profile-test.sh` checks that.

## The packages on the stick

An install needs no network: the stick carries every package it may ask for, the NVIDIA driver included, with signatures and lists, in `tenrin/packages/` (`/usr/lib/tenrin-live/packages` in the live system). `tools/iso-packages.sh` works out the set with pacman from the saved lists and stops the build if a package, a signature or a named version is missing. The same lists choose the live system's versions, so the two agree. `tools/build-iso.sh --plan` shows the sums and what a build would download; `--offline` refuses to download anything. The hard cap in `tools/build-iso.sh` is 7.5 GB so the image always fits on an 8 GB USB stick (the roadmap aims to bring it under 5.5 GB).
