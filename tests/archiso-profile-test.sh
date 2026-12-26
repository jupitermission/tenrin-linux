#!/usr/bin/env bash
# Checks the archiso profile without building it (the build is
# tools/build-iso.sh, in the VM; this runs anywhere with pacman's lists):
#   - every package in packages.x86_64 is in Arch's repositories or is one
#     of Tenrin's own (a folder in packages/), and the Limine snapshot tools
#     aren't among them;
#   - the stick starts by UEFI only, and every boot entry finds the stick
#     by its build stamp and the system image by its folder, and leaves the
#     packages to install within reach;
#   - nothing in the profile says "Arch Linux": the live system is Tenrin
#     Linux, "Arch-based" at most;
#   - the live session: its files are there, with the right permissions; sudo
#     without a password is for the live user alone; nobody has a password in
#     the image; it never locks or sleeps;
#   - the live session never mounts a disk or starts swap, RAID or LVM by itself,
#     so the installer can offer every disk;
#   - the live session stays on the stick: no package installs any of it, and
#     the installer itself isn't on the new disk's list.
# Prints what it found; exits 1 on the first failure.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/.." && pwd)"
profile="$repo/archiso"
root="$profile/airootfs"
install_list="$repo/packages/tenrin-installer/installer/packages.txt"

fail() {
  echo "$1" >&2
  exit 1
}

missing=()
while read -r pkg; do
  [[ -z "$pkg" || "$pkg" == \#* ]] && continue
  [[ -d "$repo/packages/$pkg" ]] && continue
  pacman -Si -- "$pkg" >/dev/null 2>&1 || missing+=("$pkg")
done <"$profile/packages.x86_64"
((${#missing[@]} == 0)) || fail "not in Arch's repositories or packages/: ${missing[*]}"
echo "every package in packages.x86_64 exists"
# The Limine snapshot tools' hook replaces the initramfs build and needs an
# EFI partition; in the live system it leaves the stick without an initramfs.
if grep -qx 'tenrin-limine-.*' "$profile/packages.x86_64"; then
  fail "the Limine snapshot tools can't be in the live system (decisions, 2026-12-09)"
fi
echo "no Limine snapshot tools in the live system"

# Read, not sourced: mkarchiso declares the profile's arrays before it reads it.
grep -qx "bootmodes=('uefi.systemd-boot')" "$profile/profiledef.sh" ||
  fail "bootmodes must be uefi.systemd-boot only (decisions, 2026-12-09)"
for entry in "$profile"/efiboot/loader/entries/*.conf; do
  for option in archisosearchuuid=%ARCHISO_UUID% archisobasedir=%INSTALL_DIR% copytoram=n systemd.gpt_auto=0; do
    grep -q "^options .*$option" "$entry" || fail "${entry##*/} lacks $option"
  done
done
grep -q '^options .* nomodeset ' "$profile/efiboot/loader/entries/02-tenrin-live-safe.conf" ||
  fail "the safe graphics entry lacks nomodeset"
echo "UEFI only; every boot entry finds the stick"

if grep -rn 'Arch Linux' "$profile"; then
  fail "the profile says \"Arch Linux\" (above)"
fi
echo "no \"Arch Linux\" in the profile"

# The live session's files, and who may run them. mkarchiso makes everything
# root's and 644 unless profiledef.sh says otherwise.
mode() { sed -nE "s|^ *\[\"$1\"\]=\"([0-9:]+)\"\$|\1|p" "$profile/profiledef.sh"; }
for file in installer.sh session.sh custom.lua os-release mkinitcpio.conf; do
  [[ -s $root/usr/lib/tenrin-live/$file ]] || fail "no /usr/lib/tenrin-live/$file"
done
for script in "$root"/usr/lib/tenrin-live/*.sh; do
  bash -n "$script"
  [[ $(mode "/usr/lib/tenrin-live/${script##*/}") == 0:0:755 ]] ||
    fail "profiledef.sh doesn't make ${script##*/} a program"
done
grep -qx 'tenrin-installer' "$profile/packages.x86_64" || fail "the live system lacks the installer"
grep -qx 'tenrin-desktop' "$profile/packages.x86_64" || fail "the live system lacks the desktop"
grep -qx 'Exec=/usr/lib/tenrin-live/installer.sh' "$root/usr/share/applications/tenrin-live-install.desktop" ||
  fail "Install Tenrin doesn't open the installer"
grep -qx "install_dir=\"tenrin\"" "$profile/profiledef.sh" &&
  [[ $(readlink "$root/usr/lib/tenrin-live/packages") == /run/archiso/bootmnt/tenrin/packages ]] ||
  fail "/usr/lib/tenrin-live/packages doesn't lead to the packages on the stick"
echo "the live session's files are there"

# sudo, and passwords.
rules="$root/etc/sudoers.d"
[[ $(find "$rules" -type f -printf '%f\n') == 10-tenrin-live ]] || fail "only one sudo rule belongs in the profile"
[[ $(grep -v '^#' "$rules/10-tenrin-live") == 'live ALL=(root) NOPASSWD: ALL' ]] ||
  fail "the sudo rule must be for the live user alone"
[[ $(mode /etc/sudoers.d/10-tenrin-live) == 0:0:440 && $(mode /etc/sudoers.d) == 0:0:750 ]] ||
  fail "profiledef.sh must keep the sudo rule to root"
if command -v visudo >/dev/null; then
  visudo --check --quiet --file="$rules/10-tenrin-live" || fail "sudo can't read the rule"
fi
for file in passwd shadow group gshadow; do
  [[ ! -e $root/etc/$file ]] || fail "the profile must not carry etc/$file: the live user is made from sysusers.d, without a password"
done
[[ ! -e $root/etc/pacman.d/gnupg ]] || fail "the profile must not carry pacman's keys"
if grep -rlE 'PRIVATE KEY|chpasswd|--password' "$profile"; then
  fail "a key or a password in the profile (above)"
fi
if grep -rn -e '--autologin root' "$root"; then
  fail "nothing may sign in as root by itself (above)"
fi
grep -qx 'ConditionVirtualization=vm' "$root/etc/systemd/system/serial-getty@ttyS0.service.d/autologin.conf" ||
  fail "the serial line must sign in by itself only in a virtual machine"
echo "sudo without a password is the live user's alone, and nobody has a password"

for target in sleep suspend hibernate hybrid-sleep suspend-then-hibernate; do
  [[ $(readlink "$root/etc/systemd/system/$target.target") == /dev/null ]] || fail "$target isn't switched off"
done
live_noctalia=usr/lib/tenrin-live/noctalia.toml
python3 - "$root/$live_noctalia" "$repo/config/noctalia/00-tenrin.toml" <<'PY' || fail "the live session would lock or auto-mount disks by itself"
import sys, tomllib
live, tenrin = (tomllib.load(open(path, "rb")) for path in sys.argv[1:])
assert live["lockscreen"]["enabled"] is False
# Every timed behaviour Tenrin has, so a new one can't be missed.
for name in tenrin["idle"]["behavior"]:
    assert live["idle"]["behavior"][name]["enabled"] is False, name
# Leave disks alone on the live stick: tenrin/drives auto-mounts USB volumes.
assert "tenrin/drives" not in live["plugins"]["enabled"]
assert "tenrin-drives" not in live["bar"]["default"]["end"]
PY
grep -qxE "C /home/live/.config/noctalia/99-custom.toml +0644 live live - /$live_noctalia" "$root/etc/tmpfiles.d/tenrin-live.conf" ||
  fail "the live user wouldn't get the settings that switch off locking"
echo "the live session never locks or sleeps"

# Without this, systemd switches on its own list at every start of the stick.
grep -qx 'disable \*' "$root/etc/systemd/system-preset/00-tenrin-live.preset" ||
  fail "systemd would switch on services of its own, and one listens to the network"
echo "the stick starts only the services it names"

# Disks. The installer refuses one that is in use, so nothing may take one.
for mask in udev/rules.d/64-md-raid-assembly.rules udev/rules.d/69-dm-lvm.rules; do
  [[ $(readlink "$root/etc/$mask") == /dev/null ]] || fail "etc/$mask isn't switched off: disks would be in use"
done
for file in fstab crypttab mdadm.conf; do
  [[ ! -e $root/etc/$file ]] || fail "the profile must not carry etc/$file: it could take a disk"
done
hooks=$(sed -n 's/^HOOKS=(\(.*\))$/\1/p' "$root/usr/lib/tenrin-live/mkinitcpio.conf")
[[ -n $hooks ]] || fail "the live initramfs names no hooks"
if grep -qwE 'mdadm_udev|lvm2|resume|encrypt|sd-encrypt' <<<"$hooks"; then
  fail "the live initramfs would open disks by itself: $hooks"
fi
echo "nothing on the stick takes a disk by itself"

# The installed system is made from packages alone, so nothing here can reach it
# unless a package carries it.
if grep -rnI -e 'tenrin-live' "$repo/packages" "$repo/config" "$repo/migrations" \
  --include=PKGBUILD --include='*.install' --include='*.service' --include='*.sh' --include='*.lua' \
  --include='*.hook' --include='*.tmpfiles' --exclude-dir=target | grep -v '/packages/tenrin-installer/'; then
  fail "a package mentions the live session (above)"
fi
for name in tenrin-installer mkinitcpio-archiso; do
  if grep -qx "$name" "$install_list"; then fail "$name would be installed on the new disk"; fi
  if grep -rn --include=PKGBUILD -E "^[^#]*'${name}([<>=][^']*)?'" "$repo"/packages; then
    fail "a package would bring $name to the new disk (above)"
  fi
done
echo "nothing of the live session reaches an installed system"

# tools/iso-packages.sh adds the NVIDIA driver to the stick by name.
read -ra drivers < <(sed -nE 's/^nvidia=\((.*)\)$/\1/p' "$repo/tools/iso-packages.sh")
((${#drivers[@]})) || fail "tools/iso-packages.sh names no NVIDIA driver"
for name in "${drivers[@]}"; do
  grep -q "\"$name\"" "$repo/packages/tenrin-installer/installer/src/packages.rs" ||
    fail "the installer no longer asks for $name: change tools/iso-packages.sh to match"
done
echo "the stick carries the NVIDIA driver the installer may ask for"

if command -v shellcheck >/dev/null; then
  shellcheck "$root"/usr/lib/tenrin-live/*.sh "$root"/etc/profile.d/*.sh
  echo "shellcheck passes"
fi
