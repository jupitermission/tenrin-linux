#!/usr/bin/env bash
# Runs inside the live stick's session, in the test VM only, as the live user.
# tools/installer-vm-live.sh types its name on the serial line, where that user
# is signed in, and reads the TENRIN- line it ends with.
set -euo pipefail
export PATH=/usr/bin LC_ALL=C.UTF-8
[[ $(cat /sys/class/dmi/id/product_name) == tenrin-disk-test ]]
step=$1
number=$2
finish() {
  if [[ $? == 0 ]]; then echo "TENRIN-LIVE-$number-PASS"; else echo "TENRIN-LIVE-$number-FAIL ($step)"; fi
}
trap finish EXIT

fail() { echo "FAILED: $1"; exit 1; }
check() { # check <what> <command...>
  local what=$1
  shift
  if "$@"; then echo "ok: $what"; else fail "$what"; fi
}
refuse() { ! "$@"; }
same() { [[ $1 == "$2" ]] || { echo "  found '$1', expected '$2'"; return 1; }; }
wait_for() { # wait_for <seconds> <command...>
  local end=$((SECONDS + $1))
  shift
  until "$@"; do
    (( SECONDS < end )) || return 1
    sleep 0.5
  done
}

# The desktop this user is signed in to on the first screen.
export XDG_RUNTIME_DIR="/run/user/$UID"
HYPRLAND_INSTANCE_SIGNATURE=$(find "$XDG_RUNTIME_DIR/hypr" -mindepth 1 -maxdepth 1 -printf '%f\n' 2>/dev/null | head -1 || true) # none as text
export HYPRLAND_INSTANCE_SIGNATURE
# The shell answers only on the screen it is on, which the serial line isn't.
WAYLAND_DISPLAY=$(find "$XDG_RUNTIME_DIR" -maxdepth 1 -type s -name 'wayland-*' -printf '%f\n' | head -1)
export WAYLAND_DISPLAY
installers() { hyprctl -j clients | jq '[.[] | select(.class == "tenrin.installer")] | length'; }
has_installers() { [[ $(installers) == "$1" ]]; }
bar_up() { grep -q '"namespace": "noctalia-bar' < <(hyprctl -j layers); }

case $step in
# The installer is open: how the live session is set up.
start)
  check "an ordinary user" same "$(id -un) $(id -u)" "live 1000"
  check "one installer is open" has_installers 1
  # A keyring's password box once took the keyboard from the installer.
  check "nothing else is open" same "$(hyprctl -j clients | jq length)" 1
  check "and it has the keyboard" same "$(hyprctl -j activewindow | jq -r .class)" tenrin.installer
  full=$(hyprctl -j clients | jq '[.[] | select(.class == "tenrin.installer")][0].fullscreen')
  check "it fills the screen" same "$full" 2
  check "the bar is up behind it" wait_for 60 bar_up
  check "sudo needs no password" sudo -n true
  check "this user has no password that works" refuse grep -Eq '^live:[^!*]' <<<"$(sudo -n cat /etc/shadow)"
  check "nor has root" refuse grep -Eq '^root:[^!*]' <<<"$(sudo -n cat /etc/shadow)"
  check "set up as a new user is" test -s "$HOME/.local/share/tenrin/defaults/hypr/hyprland.lua"
  check "the packages are there" test -s /usr/lib/tenrin-live/packages/tenrin/tenrin.db.sig
  check "Noctalia answers" wait_for 60 noctalia msg status
  noctalia config export full > "$XDG_RUNTIME_DIR/noctalia.toml"
  # Every timed behaviour, of which there must be some.
  # shellcheck disable=SC2016 # awk's own $3
  check "nothing locks it by itself" awk '
    /^ *\[/ { here = /^ *\[idle\.behavior\./ }
    here && /^ *enabled *=/ { seen++; if ($3 != "false") on = 1 }
    END { exit on || !seen }' "$XDG_RUNTIME_DIR/noctalia.toml"
  check "asking it to lock is refused" refuse tenrin-lock
  sleep 2
  check "and it isn't locked" refuse pgrep -x hyprlock
  check "sleep is switched off" same "$(systemctl is-enabled sleep.target suspend.target 2>/dev/null | xargs)" "masked masked"
  check "it calls itself the live system" grep -qx 'VARIANT_ID=live' /etc/os-release
  listeners=$(sudo -n ss -Htuln | awk '$5 !~ /^(127\.|\[::1\]:)/ { print $5 }')
  check "nothing listens to the network" test -z "$listeners"
  timeout 120 systemctl is-system-running --wait >/dev/null || true
  check "no service failed" same "$(systemctl --failed --no-legend --plain)" ""
  sudo -n efibootmgr | tee "$XDG_RUNTIME_DIR/boot-list"
  check "the boot list can be read" test -s "$XDG_RUNTIME_DIR/boot-list"
  ;;
# Started with safe graphics: the installer, as text, and no desktop.
text)
  check "an ordinary user" same "$(id -un) $(id -u)" "live 1000"
  check "no desktop was started" refuse pgrep -x -i hyprland
  check "one installer is open" same "$(pgrep -x tenrin-installe | wc -l)" 1
  check "it is on the first screen" same "$(ps -o tty= -C tenrin-installe)" tty1
  check "sudo needs no password" sudo -n true
  ;;
# The root half of the installer, asked directly for something only a short
# password is wrong with. The line is what worker.rs reads.
short)
  request=$(lsblk --bytes --json --nodeps --output SERIAL,WWN,MODEL,SIZE |
    jq -c '.blockdevices[] | select(.serial == "tenrin-blank-02") | {
      full_name: "Ada Lovelace", username: "ada", layout: "gb", locale: "en_GB.UTF-8",
      disk: {serial, wwn, model, size}, confirmation: "erase", password_bytes: 7 }')
  answer=$(printf '%s\nabcdefg' "$request" | sudo -n /usr/bin/tenrin-installer install) || true
  echo "$answer"
  check "seven characters are refused, and the disk left alone" jq -es \
    'last | .event == "failed" and .disk == "unchanged" and (.reason | test("at least 8 characters"))' <<<"$answer"
  ;;
# With Secure Boot on (in an isolated mount namespace), both the root half and
# the screens must refuse before touching a disk.
secure_boot)
  request=$(lsblk --bytes --json --nodeps --output SERIAL,WWN,MODEL,SIZE |
    jq -c '.blockdevices[] | select(.serial == "tenrin-blank-02") | {
      full_name: "Ada Lovelace", username: "ada", layout: "gb", locale: "en_GB.UTF-8",
      disk: {serial, wwn, model, size}, confirmation: "erase", password_bytes: 12 }')
  answer=$(printf '%s\nopen sesame!' "$request" | sudo -n unshare --mount bash -euo pipefail -c '
    mount -t tmpfs -o mode=755 tmpfs /sys/firmware/efi/efivars
    printf "\x06\x00\x00\x00\x01" > /sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c
    chmod 644 /sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c
    /usr/bin/tenrin-installer install
  ') || true
  echo "$answer"
  check "the root half refuses when Secure Boot is on" jq -es \
    'last | .event == "failed" and .disk == "unchanged" and (.reason | test("Secure Boot is on"))' <<<"$answer"
  screen_rc=0
  screen_out=$(sudo -n unshare --mount bash -euo pipefail -c '
    mount -t tmpfs -o mode=755 tmpfs /sys/firmware/efi/efivars
    printf "\x06\x00\x00\x00\x01" > /sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c
    chmod 644 /sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c
    # sudo sets the core hard limit to 0, which prevents a non-root process from setting it to 1.
    ulimit -Hc unlimited
    su -s /bin/bash live -c "{ sleep 0.5; printf \"\\r\"; sleep 1; printf \"\\r\"; } | script -qec /usr/bin/tenrin-installer /dev/null"
  ' 2>&1) || screen_rc=$?
  screen_text=$(tr -d '\r' <<<"$screen_out" | sed -E 's/\x1b\[[0-9;?]*[A-Za-z]//g')
  check "the screens exit non-zero when Secure Boot is on" same "$screen_rc" 1
  check "the screens ask for the keyboard first even when Secure Boot is on" grep -q "Which keyboard do you have?" <<<"$screen_text"
  check "the screens say Secure Boot is on" grep -q "Secure Boot is on" <<<"$screen_text"
  check "the screens say nothing changed" grep -q "Nothing on this computer has been changed." <<<"$screen_text"
  check "the chosen keyboard was saved for the live session" grep -q 'kb_layout = "gb"' /run/tenrin-live/keyboard.lua
  ;;
# The target is a virtual NVMe drive: check how Linux sees it and where it sits
# in the installer's list (which keeps lsblk's order).
nvme)
  info=$(lsblk --json --nodeps --output PATH,TYPE,TRAN,SERIAL,MODEL)
  is_nvme() {
    jq -e '.blockdevices[] | select(.serial == "tenrin-blank-02")
      | .type == "disk" and .tran == "nvme" and (.path | test("^/dev/nvme[0-9]+n[0-9]+$"))
      and ((.model // "") | length > 0)' <<<"$info" >/dev/null
  }
  check "the target is an NVMe drive" is_nvme
  echo "TENRIN-TARGET-ROW $(jq '[.blockdevices[]
    | select(.type == "disk" and .serial != "tenrin-stick-01" and (.path | startswith("/dev/zram") | not))
    | .serial] | index("tenrin-blank-02")' <<<"$info")"
  ;;
# Used disks, one of them plugged in a moment ago. The installer offers only
# what nothing is using, and a person must still be able to open one.
disks)
  everything() { lsblk --json --tree --output PATH,TYPE,SERIAL,MOUNTPOINTS; }
  # As guard.rs has it: mounted, swap, or with more than partitions on it.
  # zram devices are swap made from memory (tenrin-desktop, #265), never a
  # disk; the installer skips them too (is_zram).
  taken() {
    everything | jq -e '[.blockdevices[] | select(.type == "disk" and .serial != "tenrin-stick-01")
      | select(.path | test("^/dev/zram[0-9]+$") | not)
      | .. | objects | select((.mountpoints // [] | any(. != null)) or (.type != "disk" and .type != "part"))
      | .path] | select(length > 0)'
  }
  old=/dev/disk/by-label/old-files
  check "the disk just plugged in is seen" wait_for 30 test -e "$old"
  sudo -n udevadm settle --timeout=30
  check "by UDisks too" wait_for 30 udisksctl info -b "$old"
  # Files mounts a disk as soon as UDisks tells of it.
  check "no disk is taken by itself" refuse wait_for 8 taken
  # Swap on a disk, that is: zram's is memory.
  check "and none is swap" same "$(swapon --noheadings --show=NAME | grep -v '^/dev/zram[0-9]*$')" ""
  check "a disk opens by hand" udisksctl mount --no-user-interaction --options ro -b "$old"
  check "and is then seen to be in use" taken
  check "with its files" grep -qx "an old letter" "$(findmnt -no TARGET "$(readlink -f "$old")")/letter.txt"
  check "and closes" udisksctl unmount --no-user-interaction -b "$old"
  # RAID: two pretend disks in memory, which make an array and are then found
  # again as if just plugged in.
  raid=()
  for n in 1 2; do
    truncate -s 64M "$XDG_RUNTIME_DIR/raid$n"
    raid+=("$(sudo -n losetup --find --show "$XDG_RUNTIME_DIR/raid$n")")
  done
  sudo -n mdadm --create /dev/md9 --run --assume-clean --metadata=1.2 --level=1 --raid-devices=2 "${raid[@]}"
  sudo -n mdadm --stop /dev/md9
  sudo -n udevadm trigger --action=add --settle "${raid[@]}"
  check "a RAID disk is known as one" grep -qx 'ID_FS_TYPE=linux_raid_member' \
    <<<"$(udevadm info --query=property "${raid[0]}")"
  check "but no RAID starts by itself" refuse grep -q '^md' /proc/mdstat
  sudo -n losetup --detach "${raid[@]}"
  rm "$XDG_RUNTIME_DIR"/raid[12]
  check "no disk is in use at the end" refuse taken
  # Where the target is in the installer's list, which has lsblk's order.
  echo "TENRIN-TARGET-ROW $(everything | jq '[.blockdevices[]
    | select(.type == "disk" and .serial != "tenrin-stick-01" and (.path | startswith("/dev/zram") | not))
    | .serial] | index("tenrin-blank-02")')"
  ;;
# The installer has been closed: the desktop is left, the chosen keyboard stays
# across a change of theme, and the Command Bar is opened, as its key does.
closed)
  check "the installer has gone" wait_for 20 has_installers 0
  check "the desktop is there" bar_up
  keyboard_is() {
    hyprctl -j devices | jq -e --arg want "$1" '
      [.keyboards[] | select(.name | startswith("hl-virtual-keyboard") | not)]
      | length > 0 and all(.layout == $want and .variant == "")
    ' >/dev/null
  }
  check "the chosen keyboard was saved for the live session" grep -q 'kb_layout = "gb"' /run/tenrin-live/keyboard.lua
  check "the desktop kept the chosen keyboard layout" wait_for 10 keyboard_is gb
  check "switching to Nord succeeds" noctalia msg color-scheme-set builtin Nord
  sleep 3 # the theme's files are written, and Hyprland reads them again
  check "Nord kept the chosen keyboard layout" keyboard_is gb
  check "switching back to Matte Black succeeds" noctalia msg color-scheme-set custom Matte-Black
  sleep 3
  check "Matte Black kept the chosen keyboard layout" keyboard_is gb
  # Leave the serial line's job control out of it: the bar must outlive this.
  setsid --fork tenrin-commandbar show </dev/null >/dev/null 2>&1
  ;;
# It's open again: asking once more must not open a second.
reopened)
  check "one installer is open" wait_for 20 has_installers 1
  check "asking again works" /usr/lib/tenrin-live/installer.sh
  # A second window would come within a few seconds; none may.
  check "there is still one" refuse wait_for 5 has_installers 2
  check "one is open" has_installers 1
  ;;
# The install failed: what the tools said.
log) sudo -n tail -n 80 /run/tenrin-installer/install.log ;;
# Installed, and waiting for the restart.
installed)
  check "the boot list is unchanged" diff "$XDG_RUNTIME_DIR/boot-list" <(sudo -n efibootmgr)
  # The password file is on the share, so the password itself is in no command.
  sudo -n journalctl --no-pager -o export | cat > "$XDG_RUNTIME_DIR/journal"
  check "the password is not in the journal" refuse grep -qaF -f /mnt/tenrin/password "$XDG_RUNTIME_DIR/journal"
  check "no recovery key is in the journal" refuse grep -qaE '[a-z]{8}(-[a-z]{8}){7}' "$XDG_RUNTIME_DIR/journal"
  rm "$XDG_RUNTIME_DIR/journal"
  no_password() { ! grep -qaF -f /mnt/tenrin/password < <(sudo -n cat "$1"); }
  no_recovery_key() { ! grep -qaE '[a-z]{8}(-[a-z]{8}){7}' < <(sudo -n cat "$1"); }
  check "nor in the installer's log" no_password /run/tenrin-installer/install.log
  check "no recovery key in the installer's log" no_recovery_key /run/tenrin-installer/install.log
  check "the install journal exists and is root-only" same "$(sudo -n stat -c '%u %a' /run/tenrin-installer/journal.jsonl)" "0 600"
  check "no password in the install journal" no_password /run/tenrin-installer/journal.jsonl
  check "no recovery key in the install journal" no_recovery_key /run/tenrin-installer/journal.jsonl
  check "the install journal recorded all eight phases cleanly" sudo -n python3 - <<'PY'
import json
from pathlib import Path

want = [
    "discover",
    "answers",
    "plan",
    "validate",
    "confirm",
    "preflight-revalidate",
    "execute",
    "verify",
]
entries = [
    json.loads(line)
    for line in Path("/run/tenrin-installer/journal.jsonl").read_text().splitlines()
    if line.strip()
]
assert entries, "journal is empty"
assert all(e["outcome"] != "failed" for e in entries), f"failed entry in journal: {entries}"
seen = []
for e in entries:
    if e["phase"] not in seen:
        seen.append(e["phase"])
assert seen == want, f"phase order mismatch: {seen} != {want}"
assert any(e["phase"] == "verify" and e["outcome"] == "ok" for e in entries), "verify did not succeed"
assert any((e.get("disk") or {}).get("serial") == "tenrin-blank-02" for e in entries), "target serial missing"
PY
  ;;
# Older encrypted Tenrin install recovery: enrol/replace recovery key, unlock
# with recovery key and passphrase, reset sign-in password via
# tenrin-reset-password, rotate LUKS2 passphrase, and verify zero secret leaks.
recovery)
  disk=/dev/$(lsblk -dno NAME,SERIAL | awk '$2 == "tenrin-blank-02" { print $1 }')
  check "target encrypted disk is present" test -b "$disk"
  root=$(lsblk -lno PATH,FSTYPE "$disk" | awk '$2 == "crypto_LUKS" { print $1 }')
  check "target has one LUKS2 partition" test -b "$root"
  keep_disk=/dev/$(lsblk -dno NAME,SERIAL | awk '$2 == "tenrin-keep-03" { print $1 }')
  check "bystander disk is present" test -b "$keep_disk"
  check "neither target nor bystander is mounted" same \
    "$(lsblk -no MOUNTPOINTS "$disk" "$keep_disk" | grep -v '^$' || true)" ""
  mode=$(cat /mnt/tenrin/recovery-mode)

  work=/run/tenrin-recovery-test
  sudo -n rm -rf "$work"
  sudo -n install -d -m 700 "$work"
  cleanup_recovery() {
    sudo -n bash -c '
      for m in /run/tenrin-recovery-test/mnt /run/tenrin-reset-*; do
        mountpoint -q "$m" 2>/dev/null && umount -R "$m" 2>/dev/null || true
      done
      for d in /dev/mapper/tenrin-rec-* /dev/mapper/tenrin-reset-*; do
        [[ -e "$d" ]] && cryptsetup close "${d##*/}" 2>/dev/null || true
      done
      rm -rf /run/tenrin-recovery-test
    ' || true
  }
  finish_recovery() {
    local rc=$?
    cleanup_recovery
    if (( rc == 0 )); then echo "TENRIN-LIVE-$number-PASS"; else echo "TENRIN-LIVE-$number-FAIL ($step)"; fi
  }
  trap finish_recovery EXIT

  # Store test reset passwords in root-only files so sudo's audit log and
  # serial output never receive them via command arguments.
  sudo -n python3 - "$work" <<'PY'
import os, pathlib, sys
work = pathlib.Path(sys.argv[1])
for name, val in [
    ("pw1", "ResetPass-One-42!"),
    ("pw2", "ResetPass-Two-99!"),
    ("pw3", "ResetPass-Three-77!"),
    ("pw_bad", "WrongPass-000!"),
]:
    p = work / name
    p.write_text(val)
    os.chmod(p, 0o600)
PY

  if [[ $mode == fixture ]]; then
    # Populate an older-style Btrfs /@ root with user ada and chpasswd inside
    # the standalone LUKS2 fixture so tenrin-reset-password runs for real.
    # shellcheck disable=SC2016 # inner bash expands $1, $2, $root, $work, $lib
    check "populate standalone older encrypted Tenrin root" sudo -n bash -euo pipefail -c '
      root=$1 work=$2
      cryptsetup open --key-file /mnt/tenrin/password "$root" tenrin-rec-init
      mkfs.btrfs -q -L tenrin-older /dev/mapper/tenrin-rec-init
      mkdir -p "$work/mnt"
      mount /dev/mapper/tenrin-rec-init "$work/mnt"
      btrfs subvolume create "$work/mnt/@" >/dev/null
      umount "$work/mnt"
      mount -o subvol=/@ /dev/mapper/tenrin-rec-init "$work/mnt"
      mkdir -p "$work/mnt"/{etc,etc/pam.d,usr/bin,usr/lib,proc,dev,home/ada}
      ln -s usr/bin "$work/mnt/bin"
      ln -s usr/lib "$work/mnt/lib"
      ln -s usr/lib "$work/mnt/lib64"
      printf "ID=tenrin\nID_LIKE=arch\n" > "$work/mnt/etc/os-release"
      printf "root:x:0:0:root:/root:/usr/bin/bash\nada:x:1000:1000:Ada Lovelace:/home/ada:/usr/bin/bash\n" > "$work/mnt/etc/passwd"
      printf "root:!:19000::::::\nada:\$6\$oldfixture\$invalidhashforoldpassword:19000:0:99999:7:::\n" > "$work/mnt/etc/shadow"
      chmod 600 "$work/mnt/etc/shadow"
      printf "root:x:0:\nada:x:1000:\n" > "$work/mnt/etc/group"
      cp -a /etc/login.defs "$work/mnt/etc/"
      cp -a /etc/pam.d/{chpasswd,system-auth,system-login,other} "$work/mnt/etc/pam.d/" 2>/dev/null || cp -a /etc/pam.d/* "$work/mnt/etc/pam.d/"
      cp -a /usr/bin/chpasswd "$work/mnt/usr/bin/"
      cp -a /usr/lib/security "$work/mnt/usr/lib/"
      ldd /usr/bin/chpasswd /usr/lib/security/pam_unix.so /usr/lib/security/pam_deny.so /usr/lib/security/pam_warn.so 2>/dev/null \
        | awk "/=> \// { print \$3 } /^\t\// { print \$1 }" | sort -u \
        | while read -r lib; do
            [[ -e $lib ]] || continue
            install -Dm755 -T "$(readlink -f "$lib")" "$work/mnt$lib"
          done
      umount "$work/mnt"
      cryptsetup close tenrin-rec-init
    ' _ "$root" "$work"
  else
    # Real installed Tenrin disk: verify it currently has a recovery key, then
    # wipe the recovery slot to simulate an older pre-recovery-key install.
    check "fresh install has a recovery key before older-install simulation" sudo -n bash -c \
      "tenrin recovery-key status --device '$root' --json | jq -e '.encrypted and .has_recovery_key'"
    check "simulate older pre-recovery-key install by wiping recovery slot" \
      sudo -n systemd-cryptenroll --wipe-slot=recovery "$root"
  fi

  check "older install reports encrypted with no recovery key yet" sudo -n bash -c \
    "tenrin recovery-key status --device '$root' --json | jq -e '.encrypted and (.has_recovery_key | not)'"

  # 1. Enrol a recovery key via tenrin recovery-key add (secret never printed to serial).
  # shellcheck disable=SC2016 # inner bash expands $1, $2, $root, $work, $rk
  check "enrol a recovery key on the older encrypted install" sudo -n bash -euo pipefail -c '
    root=$1 work=$2
    tenrin recovery-key add --device "$root" < /mnt/tenrin/password > "$work/add.out"
    rk=$(grep -oE "[a-z]{8}(-[a-z]{8}){7}" "$work/add.out" | head -n1)
    [[ ${#rk} == 71 ]]
    printf %s "$rk" > "$work/rk1"
    chmod 600 "$work/rk1"
    rm -f "$work/add.out"
  ' _ "$root" "$work"
  check "recovery-key status now reports an enrolled recovery key" sudo -n bash -c \
    "tenrin recovery-key status --device '$root' --json | jq -e '.encrypted and .has_recovery_key'"
  check "enrolled recovery key unlocks the LUKS2 partition" \
    sudo -n cryptsetup open --test-passphrase --key-file "$work/rk1" "$root"

  verify_ada_password() {
    local dev=$1 want_file=$2 reject_file=$3
    sudo -n python3 - "$dev" "$want_file" "$reject_file" <<'PY'
import ctypes, os, subprocess, sys, tempfile

dev, want_file, reject_file = sys.argv[1], sys.argv[2], sys.argv[3]
want = open(want_file, "rb").read().strip()
reject = open(reject_file, "rb").read().strip()
mnt = tempfile.mkdtemp(prefix="tenrin-verify-", dir="/run/tenrin-recovery-test")
try:
    subprocess.run(["mount", "-o", "ro,subvol=/@", dev, mnt], check=True)
    shadow = open(os.path.join(mnt, "etc/shadow"), "rb").read().decode()
    ada_hash = None
    for line in shadow.splitlines():
        parts = line.split(":")
        if parts and parts[0] == "ada":
            ada_hash = parts[1]
            break
    assert ada_hash and not ada_hash.startswith(("!", "*")), f"unexpected shadow entry: {ada_hash!r}"
    lib = ctypes.CDLL("libcrypt.so.2")
    lib.crypt.restype = ctypes.c_char_p
    lib.crypt.argtypes = [ctypes.c_char_p, ctypes.c_char_p]
    h = ada_hash.encode()
    assert lib.crypt(want, h) == h, "new password did not verify against /etc/shadow"
    assert lib.crypt(reject, h) != h, "old/rejected password unexpectedly verified"
finally:
    subprocess.run(["umount", mnt], check=False)
    os.rmdir(mnt)
PY
  }

  # 2. Unlock with recovery key and run tenrin-reset-password on the unlocked mapper.
  check "open encrypted partition with recovery key" \
    sudo -n cryptsetup open --key-file "$work/rk1" "$root" tenrin-rec-open
  # shellcheck disable=SC2016 # inner bash expands $1
  check "tenrin-reset-password updates ada on unlocked mapper" sudo -n bash -euo pipefail -c '
    pw=$(cat "$1")
    printf "%s\n%s\n" "$pw" "$pw" | tenrin-reset-password --device /dev/mapper/tenrin-rec-open --user ada
  ' _ "$work/pw1"
  check "no leftover reset mounts after unlocked reset" same "$(find /run -maxdepth 1 -name 'tenrin-reset-*' -printf '%p\n')" ""
  check "ada shadow hash matches first reset password" verify_ada_password /dev/mapper/tenrin-rec-open "$work/pw1" "$work/pw_bad"
  check "close unlocked mapper" sudo -n cryptsetup close tenrin-rec-open

  # Helper that drives interactive tenrin-reset-password on a locked partition over a PTY.
  pty_reset_locked() {
    local unlock_file=$1 new_pw_file=$2
    sudo -n python3 - "$root" "$unlock_file" "$new_pw_file" <<'PY'
import fcntl, os, pty, select, subprocess, sys, termios, time

root, unlock_file, new_pw_file = sys.argv[1], sys.argv[2], sys.argv[3]
unlock_secret = open(unlock_file, "rb").read().strip()
new_pw = open(new_pw_file, "rb").read().strip()

master, slave = pty.openpty()
def make_ctty():
    os.setsid()
    fcntl.ioctl(slave, termios.TIOCSCTTY, 0)

proc = subprocess.Popen(
    ["/usr/bin/tenrin-reset-password", "--device", root, "--user", "ada"],
    stdin=slave,
    stdout=slave,
    stderr=slave,
    preexec_fn=make_ctty,
    close_fds=True,
)
os.close(slave)

buf = b""
stage = 0
deadline = time.monotonic() + 120
try:
    while time.monotonic() < deadline:
        r, _, _ = select.select([master], [], [], 0.5)
        if r:
            try:
                chunk = os.read(master, 4096)
            except OSError:
                break
            if not chunk:
                break
            buf += chunk
            lower = buf.lower()
            if stage == 0 and b"enter passphrase" in lower:
                os.write(master, unlock_secret + b"\n")
                buf = b""
                stage = 1
            elif stage == 1 and b"new sign-in password" in lower:
                os.write(master, new_pw + b"\n")
                buf = b""
                stage = 2
            elif stage == 2 and b"enter it again" in lower:
                os.write(master, new_pw + b"\n")
                buf = b""
                stage = 3
        if proc.poll() is not None:
            break
    if proc.poll() is None:
        proc.kill()
    rc = proc.wait(timeout=30)
finally:
    os.close(master)

assert stage == 3, f"did not complete all prompts (stage={stage})"
assert rc == 0, f"tenrin-reset-password exited {rc}"
PY
  }

  # 3. Locked-partition reset via recovery key, then via disk passphrase.
  check "tenrin-reset-password unlocks locked partition with recovery key and resets ada" \
    pty_reset_locked "$work/rk1" "$work/pw2"
  check "no leftover reset mapping or mount after recovery-key reset" same \
    "$(find /run /dev/mapper -maxdepth 1 -name 'tenrin-reset-*' -printf '%p\n' 2>/dev/null)" ""
  sudo -n cryptsetup open --key-file "$work/rk1" "$root" tenrin-rec-check
  check "ada shadow hash matches second reset password" verify_ada_password /dev/mapper/tenrin-rec-check "$work/pw2" "$work/pw1"
  sudo -n cryptsetup close tenrin-rec-check

  check "tenrin-reset-password unlocks locked partition with disk passphrase and resets ada" \
    pty_reset_locked /mnt/tenrin/password "$work/pw3"
  check "no leftover reset mapping or mount after passphrase reset" same \
    "$(find /run /dev/mapper -maxdepth 1 -name 'tenrin-reset-*' -printf '%p\n' 2>/dev/null)" ""
  sudo -n cryptsetup open --key-file /mnt/tenrin/password "$root" tenrin-rec-check
  check "ada shadow hash matches third reset password" verify_ada_password /dev/mapper/tenrin-rec-check "$work/pw3" "$work/pw2"
  sudo -n cryptsetup close tenrin-rec-check

  # 4. Recovery-key replacement (rotation) via tenrin recovery-key replace.
  # shellcheck disable=SC2016 # inner bash expands $1, $2, $root, $work, $rk
  check "replace recovery key via tenrin recovery-key replace" sudo -n bash -euo pipefail -c '
    root=$1 work=$2
    tenrin recovery-key replace --device "$root" < /mnt/tenrin/password > "$work/replace.out"
    rk=$(grep -oE "[a-z]{8}(-[a-z]{8}){7}" "$work/replace.out" | head -n1)
    [[ ${#rk} == 71 ]]
    printf %s "$rk" > "$work/rk2"
    chmod 600 "$work/rk2"
    rm -f "$work/replace.out"
  ' _ "$root" "$work"
  check "new recovery key differs from old recovery key" refuse sudo -n cmp -s "$work/rk1" "$work/rk2"
  check "old recovery key no longer unlocks after replacement" refuse \
    sudo -n cryptsetup open --test-passphrase --key-file "$work/rk1" "$root"
  check "new recovery key unlocks after replacement" \
    sudo -n cryptsetup open --test-passphrase --key-file "$work/rk2" "$root"

  # 5. LUKS2 passphrase rotation (add & verify new keyslot before removing old).
  check "add rotated disk passphrase keyslot" sudo -n cryptsetup luksAddKey --batch-mode \
    --pbkdf pbkdf2 --pbkdf-force-iterations 1000 \
    --key-file /mnt/tenrin/password "$root" /mnt/tenrin/rotated-password
  check "rotated disk passphrase unlocks before old is removed" \
    sudo -n cryptsetup open --test-passphrase --key-file /mnt/tenrin/rotated-password "$root"
  check "remove old disk passphrase keyslot" \
    sudo -n cryptsetup luksRemoveKey --batch-mode --key-file /mnt/tenrin/password "$root"
  check "old disk passphrase no longer unlocks" refuse \
    sudo -n cryptsetup open --test-passphrase --key-file /mnt/tenrin/password "$root"
  check "rotated disk passphrase still unlocks" \
    sudo -n cryptsetup open --test-passphrase --key-file /mnt/tenrin/rotated-password "$root"
  check "replaced recovery key still unlocks after passphrase rotation" \
    sudo -n cryptsetup open --test-passphrase --key-file "$work/rk2" "$root"

  # 6. Clean up secrets and verify zero leaks in journalctl or /run.
  cleanup_recovery
  sudo -n journalctl --no-pager -o export | cat > "$XDG_RUNTIME_DIR/journal"
  check "original passphrase is not in the journal" refuse grep -qaF -f /mnt/tenrin/password "$XDG_RUNTIME_DIR/journal"
  check "rotated passphrase is not in the journal" refuse grep -qaF -f /mnt/tenrin/rotated-password "$XDG_RUNTIME_DIR/journal"
  check "reset sign-in passwords are not in the journal" refuse grep -qaE 'ResetPass-(One-42|Two-99|Three-77)!' "$XDG_RUNTIME_DIR/journal"
  check "no recovery key is in the journal" refuse grep -qaE '[a-z]{8}(-[a-z]{8}){7}' "$XDG_RUNTIME_DIR/journal"
  rm -f "$XDG_RUNTIME_DIR/journal"
  sync
  ;;
# The checks for the disk's own first start, as tests/installer-guest.sh puts
# them there. The installer never does, and they are all the test adds.
plant)
  disk=/dev/$(lsblk -dno NAME,SERIAL | awk '$2 == "tenrin-blank-02" { print $1 }')
  check "the installer has let go of the disk" same "$(lsblk -no TYPE "$disk" | sort -u | xargs)" "disk part"
  root=$(lsblk -lno PATH,FSTYPE "$disk" | awk '$2 == "crypto_LUKS" { print $1 }')
  check "one encrypted partition" test -b "$root"
  if [[ $disk == /dev/nvme* ]]; then
    check "NVMe partition names have a p" grep -Eq '^/dev/nvme[0-9]+n[0-9]+p[0-9]+$' <<<"$root"
  fi
  new=/run/installed
  sudo -n cryptsetup open --key-file /mnt/tenrin/password "$root" installed
  sudo -n mount --mkdir -o subvol=/@ /dev/mapper/installed "$new"
  check "it has a machine ID" grep -qE '^[0-9a-f]{32}$' "$new/etc/machine-id"
  check "not the live system's" refuse cmp -s "$new/etc/machine-id" /etc/machine-id
  check "nothing of the live session" same \
    "$(sudo -n find "$new/etc" "$new/usr/lib" "$new/usr/bin" "$new/usr/share/applications" -xdev -name '*tenrin-live*' -o -name tenrin-installer)" ""
  check "the lock screen can check a password" test -x "$new/usr/lib/noctalia/noctalia-pam-helper"
  check "and isn't switched off" refuse sudo -n test -e "$new/etc/skel/.config/noctalia/99-custom.toml"
  sudo -n install -Dm755 /mnt/tenrin/tests/installed-check.sh "$new/usr/local/bin/tenrin-installed-check"
  sudo -n tee "$new/etc/systemd/system/tenrin-installed-check.service" >/dev/null <<'UNIT'
[Unit]
Description=Tenrin test: check the installed system
[Service]
ExecStart=/usr/local/bin/tenrin-installed-check
UNIT
  sudo -n ln -s ../tenrin-installed-check.service "$new/etc/systemd/system/multi-user.target.wants/"
  sudo -n umount "$new"
  sudo -n cryptsetup close installed
  sync
  ;;
*) fail "no step called $step" ;;
esac
