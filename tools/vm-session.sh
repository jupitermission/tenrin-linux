#!/usr/bin/env bash
# The VM session in one command: installs packages GitHub built in the Arch
# VM, runs every check there, and prints PASS or FAIL for each, with the
# screenshots in one folder to look through.
#
#   tools/vm-session.sh                  the newest successful GitHub build
#   tools/vm-session.sh --run <id>       that GitHub build (gh run list --workflow build)
#   tools/vm-session.sh --packages <dir> packages already here, signed (tools/sign-repo.sh)
#   tools/vm-session.sh --no-update      install nothing: only the checks, on
#                                        what the save point has (to try the
#                                        session itself, without downloads)
#   --upgrade-from <dir>                 first set the VM up with this older
#                                        signed set, then move it to --packages
#                                        with tenrin update, as a person would
#   tools/vm-session.sh --prepare        once: make the save point it starts from
#   --yes                                kept for compatibility (downloads run
#                                        straight through)
#   --hands-on                           after the checks the VM stays on, for
#                                        the maintainer to try things by hand;
#                                        close its window to end it
#
# What it does: downloads the build's packages (about 140 MB, once per build:
# kept signed in ~/VMs/tenrin/builds, the newest three) and signs them
# with the maintainer's key (gpg asks for the passphrase in its own box),
# clones the committed state of this repository (commit first), then starts
# the VM from save point vm-session as a throwaway, so the disk is unchanged
# afterwards. In the VM nobody types anything: at start-up it installs the
# packages with pacman -Syu (which also brings Arch's own updates, kept
# between sessions in the package store, ~/VMs/tenrin/pkg-cache or
# VM_PKG_CACHE: the first session after the store is new or emptied downloads
# everything since the save point, about 1 GB; later ones only what's new,
# one package at a time with download timeouts off), runs the
# migrations and the checks that need no desktop (tests/vm-session/system.sh),
# then the test user logs in by itself, Hyprland starts and the desktop checks
# run inside it (tests/vm-session/desktop-checks.sh), screenshots taken in the
# VM with grim. The VM switches itself off.
#
# Out: out/vm-session/<date-time>/: results.txt (one "RESULT <check>:
# PASS|FAIL|SKIP|LOOK <detail>" line each; LOOK means a screenshot to look
# at), the logs and the screenshots. Exits 1 if any check failed or the VM
# didn't finish within VM_TIMEOUT minutes (default 240: a slow connection is
# slow, not stuck). VM_DESKTOP_MINUTES
# (default 20) is how long the desktop checks may take before the VM keeps
# its log and switches itself off.
#
# --prepare: puts the VM back to save point polish-current (or VM_FROM) and
# starts it keeping its changes. Log in and run the one line it prints
# (tests/vm-session/prepare-vm.sh): it sets the VM up to run a session by
# itself at start-up when the shares are there, and switches off. This saves
# that as save point vm-session. Only needed again if the save point is lost
# or a newer starting point is wanted.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
top="$(git -C "$here" rev-parse --show-toplevel)"
# shellcheck source=tools/vm.sh
source "$here/vm.sh"

usage() { sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//' >&2; exit 2; }

mode=run run_id="" packages="" update=yes hands_on=no upgrade_from=""
while (($#)); do
  case "$1" in
    --run) run_id="${2:?--run needs a run ID}"; shift 2 ;;
    --packages) packages="${2:?--packages needs a folder}"; shift 2 ;;
    --no-update) update=no; shift ;;
    --upgrade-from) upgrade_from="${2:?--upgrade-from needs a folder}"; shift 2 ;;
    --prepare) mode=prepare; shift ;;
    --yes) shift ;;
    --hands-on) hands_on=yes; shift ;;
    -h | --help) usage ;;
    *) echo "unknown: $1" >&2; usage ;;
  esac
done

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
git clone --quiet --no-local "$top" "$tmp/repo"
commit="$(git -C "$tmp/repo" rev-parse --short HEAD)"

# Waits for the VM to switch off, or ends it after VM_TIMEOUT minutes.
# Returns 1 if it had to end it.
wait_vm() {
  local limit=$((${VM_TIMEOUT:-240} * 60)) waited=0
  while kill -0 "$vm_pid" 2>/dev/null; do
    if ((waited >= limit)); then
      echo "The VM hasn't finished after ${VM_TIMEOUT:-240} minutes: ending it." >&2
      printf 'quit\n' | socat - UNIX-CONNECT:"$vm_dir/monitor.sock" >/dev/null 2>&1 ||
        kill "$vm_pid" 2>/dev/null || true
      wait "$vm_pid" 2>/dev/null || true
      return 1
    fi
    sleep 5
    waited=$((waited + 5))
  done
  wait "$vm_pid" 2>/dev/null || true
}

if [[ $mode == prepare ]]; then
  vm_snap="${VM_FROM:-polish-current}"
  vm_check
  if grep -qx vm-session < <(qemu-img snapshot -l "$vm_dir/arch.qcow2" | awk '{print $2}'); then
    echo "save point vm-session is already there; delete it first to make it again:" >&2
    echo "  qemu-img snapshot -d vm-session $vm_dir/arch.qcow2" >&2
    exit 2
  fi
  mkdir -p "$tmp/empty" "$tmp/out"
  vm_restore
  echo "In the VM window, log in as the test user and run:"
  echo
  echo "  sudo mount --mkdir -t 9p -o trans=virtio,version=9p2000.L,ro tenrin /mnt/tenrin && sudo /mnt/tenrin/tests/vm-session/prepare-vm.sh"
  echo
  echo "It switches the VM off when done."
  vm_start_session "$tmp/repo" "$tmp/empty" "$tmp/out" --keep
  wait_vm
  if [[ ! -e "$tmp/out/prepared" ]]; then
    echo "RESULT prepare: FAIL (the VM switched off before prepare-vm.sh finished; no save point made)"
    exit 1
  fi
  qemu-img snapshot -c vm-session "$vm_dir/arch.qcow2"
  echo "RESULT prepare: PASS (save point vm-session made from $vm_snap)"
  exit 0
fi

# Before any download: print how big it's likely to be. Arch's part is a guess
# from the package store: empty, it's everything since the save point (the
# last session's own figure, from its log); filled recently, little; filled
# long ago, a lot again. Downloads run straight through (single-stream, with
# timeouts off inside the VM), so slow links like a phone's hotspot still work.
store="${VM_PKG_CACHE:-$vm_dir/pkg-cache}"
build_mb=0
check_download() {
  local kept days arch_mb arch_note log
  kept=$(find "$store" -maxdepth 1 -name '*.pkg.tar.*' ! -name '*.sig' 2> /dev/null | wc -l)
  if ((kept == 0)); then
    # The newest session's "Total Download Size: 822.66 MiB", in whole MB.
    arch_mb=""
    # Newest first: the folder names are dates, so they sort in order.
    local logs=("$top"/out/vm-session/*/system.log) i
    for ((i = ${#logs[@]} - 1; i >= 0; i--)); do
      log=${logs[i]}
      [[ -e $log ]] || continue
      arch_mb=$(sed -n 's/^Total Download Size: *\([0-9]*\).*MiB/\1/p' "$log" | sort -n | tail -1)
      [[ -n $arch_mb ]] && break
    done
    arch_mb=${arch_mb:-1000}
    arch_note="the package store is empty, so everything since the save point"
  else
    # .last-session is touched after each session (pacman gives its files
    # the server's dates, so theirs don't say when the store was filled).
    days=999
    [[ -e "$store/.last-session" ]] &&
      days=$((($(date +%s) - $(stat -c %Y "$store/.last-session")) / 86400))
    if ((days > 21)); then
      arch_mb=500
      arch_note="the package store was last filled $days days ago: a lot is new"
    else
      arch_mb=50
      arch_note="the package store has $kept packages, last filled $days days ago"
    fi
  fi
  local total=$((arch_mb + build_mb))
  echo "Download: about $total MB (Arch's updates about $arch_mb MB: $arch_note; Tenrin's build $build_mb MB)."
}

# The packages: a folder given, or a GitHub build downloaded and signed.
if [[ $update == no ]]; then
  packages="$tmp/empty"
  mkdir -p "$packages"
elif [[ -n $packages ]]; then
  check_download
else
  if [[ -z $run_id ]]; then
    run_id="$(gh run list --workflow build --status success --limit 1 --json databaseId --jq '.[0].databaseId')"
    [[ -n $run_id ]] || { echo "no successful GitHub build to use: gh workflow run build" >&2; exit 2; }
  fi
  # A build already downloaded and signed is used again from builds/, so a
  # second session on the same build downloads nothing from GitHub. The
  # newest three are kept.
  builds="$vm_dir/builds"
  [[ -e "$builds/$run_id/tenrin.db.tar.gz.sig" ]] || build_mb=140
  check_download
  if [[ -e "$builds/$run_id/tenrin.db.tar.gz.sig" ]]; then
    echo "Using GitHub build $run_id, downloaded and signed before"
  else
    echo "Downloading the packages of GitHub build $run_id"
    gh run download "$run_id" --dir "$tmp/download"
    packages="$(dirname "$(find "$tmp/download" -name tenrin.db.tar.gz -print -quit)")"
    [[ -d $packages && $packages != . ]] || { echo "no tenrin.db in build $run_id's download" >&2; exit 1; }
    "$here/sign-repo.sh" "$packages"
    mkdir -p "$builds"
    rm -rf "$builds/$run_id.part"
    cp -a "$packages" "$builds/$run_id.part" && mv "$builds/$run_id.part" "$builds/$run_id"
    # shellcheck disable=SC2012 # the names are GitHub run IDs, digits only
    ls -1dt "$builds"/*/ | tail -n +4 | while read -r old; do rm -rf "$old"; done
  fi
  packages="$builds/$run_id"
fi
packages="$(cd "$packages" && pwd)"

# The older set goes in a folder inside the packages share, so the VM needs no
# extra share: system.sh installs from /mnt/repo/from first.
if [[ -n $upgrade_from ]]; then
  [[ $update == yes ]] || { echo "--upgrade-from needs packages to move to, not --no-update" >&2; exit 2; }
  [[ -e $upgrade_from/tenrin.db.sig ]] || { echo "no signed package list (tenrin.db.sig) in $upgrade_from" >&2; exit 2; }
  mkdir -p "$tmp/both"
  # -p: pacman only fetches a package list newer than the one it has, so the
  # dates must stay as they were built.
  cp -RLp "$packages/." "$tmp/both/"
  cp -RLp "$upgrade_from" "$tmp/both/from"
  packages="$tmp/both"
fi

vm_snap=vm-session
vm_check

# The package store: Arch's packages kept between sessions (see system.sh).
# After each session paccache trims it to the newest two of each package.
export VM_PKG_CACHE="$store"
mkdir -p "$VM_PKG_CACHE"

results="$top/out/vm-session/$(date +%Y-%m-%d-%H%M)"
[[ ! -e $results ]] || results="$top/out/vm-session/$(date +%Y-%m-%d-%H%M%S)"
mkdir -p "$results"
{
  echo "update=$update"
  echo "commit=$commit"
  echo "run=${run_id:-none}"
  echo "desktop_minutes=${VM_DESKTOP_MINUTES:-20}"
  echo "hands_on=$hands_on"
  echo "upgrade_from=${upgrade_from:+yes}"
} > "$results/session.conf"

source_label="$packages"; [[ -n $run_id ]] && source_label="GitHub build $run_id"
echo "Session for commit $commit (packages: $source_label), results in $results"
vm_restore
echo "Starting the VM. Nothing to type: it runs by itself and switches off (about"
echo "20 to 40 minutes with updates). Leave its window alone while it runs."
[[ $hands_on == yes ]] && echo "Hands-on: when the checks are done (a notification says so), the VM is yours. Close its window to end it."
vm_start_session "$tmp/repo" "$packages" "$results"

# Prevent intermittent Limine boot-menu hangs (for example if a focus event
# cancels Limine's countdown during initial boot or after a kernel-upgrade
# reboot): if system.log has not started (or resumed after kernel-rebooted),
# nudge the guest via QEMU's monitor socket with `sendkey ret`. Once Linux is
# logging, this watcher stops touching the keyboard.
limine_nudge() {
  local waited=0 saw_reboot=no
  while kill -0 "$vm_pid" 2>/dev/null; do
    [[ -s "$results/system.log" || -e "$results/finished" ]] && break
    if ((waited >= 15 && waited <= 90)); then
      printf 'sendkey ret\n' | socat - "UNIX-CONNECT:$vm_dir/monitor.sock" >/dev/null 2>&1 || true
    fi
    sleep 5
    waited=$((waited + 5))
  done
  while kill -0 "$vm_pid" 2>/dev/null; do
    [[ ! -e "$results/finished" ]] || return 0
    if [[ $saw_reboot == no && -e "$results/kernel-rebooted" ]]; then
      saw_reboot=yes
      sleep 15
      waited=15
      while kill -0 "$vm_pid" 2>/dev/null && [[ ! -e "$results/finished" ]]; do
        if (($(grep -c '^Session for commit ' "$results/system.log" 2>/dev/null || true) >= 2)); then
          return 0
        fi
        if ((waited <= 90)); then
          printf 'sendkey ret\n' | socat - "UNIX-CONNECT:$vm_dir/monitor.sock" >/dev/null 2>&1 || true
        fi
        sleep 5
        waited=$((waited + 5))
      done
      return 0
    fi
    sleep 5
  done
}
limine_nudge &
limine_nudge_pid=$!

# When a desktop check asks (writes request-usb), hot-plug a small FAT USB disk
# through QEMU's monitor so automount can be proved. Keep the image under
# $results so it lasts the whole session; use a real partition table —
# whole-disk FAT often never shows a LABEL to the guest.
usb_img="$results/tenrin-files-usb.img"
usb_watch() {
  local i
  for i in $(seq 360); do
    kill -0 "$vm_pid" 2>/dev/null || return 0
    if [[ -f $results/request-usb && ! -f $results/usb-plugged ]]; then
      : >"$results/usb-host.txt"
      if ! command -v mkfs.vfat >/dev/null && ! command -v mkfs.fat >/dev/null; then
        echo "USB skip: no mkfs.vfat on the laptop" >>"$results/usb-host.txt"
        touch "$results/usb-plugged"
        return 0
      fi
      qemu-img create -f raw "$usb_img" 64M >/dev/null
      # FAT with a fake MBR partition (no losetup): guest sees LABEL=TENRINUSB.
      if command -v mkfs.vfat >/dev/null; then
        mkfs.vfat -n TENRINUSB --mbr=y "$usb_img" >>"$results/usb-host.txt" 2>&1
      else
        mkfs.fat -n TENRINUSB --mbr=y "$usb_img" >>"$results/usb-host.txt" 2>&1
      fi
      # xhci is on the QEMU command line (tools/vm.sh); only hot-plug the stick.
      {
        printf 'drive_add 0 if=none,id=tenrinusb,format=raw,file=%s\n' "$usb_img"
        sleep 0.5
        printf 'device_add usb-storage,bus=xhci.0,drive=tenrinusb,id=tenrinusbdev,removable=true\n'
        sleep 0.5
        printf 'info usb\n'
      } | socat - "UNIX-CONNECT:$vm_dir/monitor.sock" >>"$results/usb-host.txt" 2>&1 || true
      touch "$results/usb-plugged"
      echo "USB disk hot-plugged for Files automount check." | tee -a "$results/usb-host.txt"
      return 0
    fi
    sleep 5
  done
}
usb_watch &
usb_watch_pid=$!

# Signing in (tests/vm-session/signin-prove.sh): presses the keys and takes the
# pictures from outside, where no Wayland session is needed. The password is the
# test user's, made up in system.sh.
signin_watch() {
  local monitor="UNIX-CONNECT:$vm_dir/monitor.sock"
  tell_vm() { printf '%s\n' "$1" | socat - "$monitor" >/dev/null 2>&1 || true; }
  type_keys() {
    local key
    for key in "$@"; do tell_vm "sendkey $key"; sleep 0.15; done
  }
  picture() { # picture <name> <what to look for>
    # QEMU can't save a 3D screen (screendump writes nothing) and the sign-in
    # screen can't be photographed from inside, so this takes the VM's window,
    # and only that. Its workspace has to be showing: with it hidden, grim
    # waits for ever, and the password would never be typed.
    local window
    window="$(hyprctl clients -j | jq -r --argjson pid "$vm_pid" '.[] | select(.pid == $pid) | .stableId' | head -n 1)"
    if [[ -n $window ]] && timeout 10 grim -T "$window" "$results/$1.png" 2>/dev/null; then
      echo "RESULT screenshot-$1: LOOK ($1.png: $2)" >>"$results/results.txt"
    else
      echo "RESULT screenshot-$1: FAIL (no picture of the VM window)" >>"$results/results.txt"
    fi
  }
  asked() {
    until [[ -e $results/$1 ]]; do
      kill -0 "$vm_pid" 2>/dev/null || return 1
      sleep 1
    done
  }
  asked signin-wrong-please || return 0
  picture signin "Tenrin's sign-in screen, at the password"
  type_keys n o p e ret
  sleep 5
  picture signin-wrong "the wrong password refused"
  touch "$results/signin-wrong-done"
  asked signin-right-please || return 0
  type_keys v m minus l o c k minus t e s t ret
  sleep 9
  picture signin-desktop "the desktop after signing in"
}
signin_watch &
signin_watch_pid=$!

timed_out=no
wait_vm || timed_out=yes
kill "$limine_nudge_pid" "$usb_watch_pid" "$signin_watch_pid" 2>/dev/null || true
wait "$limine_nudge_pid" "$usb_watch_pid" "$signin_watch_pid" 2>/dev/null || true
touch "$VM_PKG_CACHE/.last-session"
if command -v paccache > /dev/null; then
  paccache -q -r -k 2 -c "$VM_PKG_CACHE" || true
fi
echo "Package store: $(du -sh "$VM_PKG_CACHE" | cut -f1) in $VM_PKG_CACHE"

echo
touch "$results/results.txt"
cat "$results/results.txt"
[[ $timed_out == no ]] || echo "RESULT session: FAIL (timed out)" | tee -a "$results/results.txt"
[[ -e "$results/finished" ]] || echo "RESULT session: FAIL (the checks didn't reach the end; see the logs)" | tee -a "$results/results.txt"

pass=$(grep -c ': PASS' "$results/results.txt" || true)
fail=$(grep -c ': FAIL' "$results/results.txt" || true)
look=$(grep -c ': LOOK' "$results/results.txt" || true)
echo
echo "$pass passed, $fail failed, $look to look at: $results"
((fail == 0))
