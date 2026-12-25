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
    | select(.type == "disk" and .serial != "tenrin-stick-01") | .serial] | index("tenrin-blank-02")')"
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
  check "switching back to Tenrin's theme succeeds" noctalia msg color-scheme-set custom Tenrin
  sleep 3
  check "Tenrin's theme kept the chosen keyboard layout" keyboard_is gb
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
  rm "$XDG_RUNTIME_DIR/journal"
  no_password() { ! grep -qaF -f /mnt/tenrin/password < <(sudo -n cat "$1"); }
  check "nor in the installer's log" no_password /run/tenrin-installer/install.log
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
