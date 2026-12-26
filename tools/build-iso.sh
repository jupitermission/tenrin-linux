#!/usr/bin/env bash
# Builds the Tenrin live ISO from archiso/ in the Arch VM.
#
#   tools/build-iso.sh             a VM window; log in and run the line it prints
#   tools/build-iso.sh --auto      no window: the VM builds by itself, from the
#                                  vm-session save point (tools/vm-session.sh)
#   tools/build-iso.sh --offline   no downloads at all: it stops if anything is
#                                  missing, and the VM has no network
#   tools/build-iso.sh --plan      only says what the stick needs and what would
#                                  be downloaded; no VM, nothing written
#
# --offline goes with either of the others.
#
# Needs out/repo/, Tenrin's signed packages (tools/build-local.sh), with
# tenrin-installer among them; and INSTALLER_STORE (default installer-store
# beside the VM's disk), Arch's saved packages (packages/) with the lists they
# were saved with (sync/). Those lists decide every version, in the VM, the
# live system and the installed one. tools/iso-packages.sh works out what each
# needs, stops if an install would lack anything, and says how much would be
# downloaded.
#
# On the host it clones the committed state of this repository (commit first),
# puts the VM back to its save point and starts it, with the clone shared
# read-only and out/ writable (tools/vm.sh). In the VM, this script runs again
# with --vm: it installs archiso, trusts Tenrin's key (from the repository's
# own copy, not from out/), checks every signature, runs mkarchiso, looks at
# what it made, and puts the ISO and its SHA-256 sum in out/iso/. Then the VM
# switches itself off. mkarchiso runs as root, which is why it runs in the VM
# and never on the laptop.
#
# The packages to install sit beside the system image on the stick
# (tenrin/packages), not inside it: they are compressed already, so packing
# them again would only take time, and an install reads them straight from the
# stick. It also keeps the system image well under 4 GB.
#
# Other Arch packages are kept between builds in VM_PKG_CACHE (default
# iso-cache beside the VM's disk). Every run starts from the save point, so the
# VM's own changes are lost. VM_DIR picks another copy of the VM, to build
# while the usual one is busy.
# Prints "RESULT <step>: PASS|FAIL" for each step; exits 1 if any failed.
set -euo pipefail

# The finished image must fit an 8 GB stick (docs/ROADMAP.md, the aims).
max_bytes=7500000000

host() {
  local here repo out auto=no offline=no plan=no
  here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  repo="$(git -C "$here" rev-parse --show-toplevel)"
  out="$repo/out"
  while (($#)); do
    case "$1" in
    --auto) auto=yes ;;
    --offline) offline=yes ;;
    --plan) plan=yes ;;
    *) usage ;;
    esac
    shift
  done
  if [[ $auto == yes ]]; then
    export VM_SNAP=vm-session VM_DISPLAY=none
  fi
  # shellcheck source=tools/vm.sh
  source "$here/vm.sh"
  # shellcheck disable=SC2154 # vm_dir is from vm.sh
  export VM_PKG_CACHE="${VM_PKG_CACHE:-$vm_dir/iso-cache}"
  export VM_STORE="${INSTALLER_STORE:-$vm_dir/installer-store}"
  if ! compgen -G "$out/repo/tenrin.db.sig" >/dev/null; then
    echo "no signed repository in out/repo/: run tools/build-local.sh first" >&2
    exit 2
  fi

  tmp="$(mktemp -d)" # global, so the EXIT trap still sees it
  trap 'rm -rf "$tmp"' EXIT
  git clone --quiet --no-local "$repo" "$tmp/repo"
  local packages=(--store "$VM_STORE" --tenrin "$out/repo" --cache "$VM_PKG_CACHE")
  [[ $offline == no ]] || packages+=(--offline)
  if [[ $plan == yes ]]; then
    "$tmp/repo/tools/iso-packages.sh" "${packages[@]}"
    return
  fi
  vm_check
  echo "Building the ISO from commit $(git -C "$tmp/repo" rev-parse --short HEAD)"
  rm -rf "$out/iso" "$out/iso-packages" "$out/iso-build.log" "$out/iso-build.rc"
  mkdir -p "$out/iso" "$VM_PKG_CACHE"
  laid_out="$out/iso-packages" # global, as tmp is
  trap 'rm -rf "$tmp" "$laid_out"' EXIT
  "$tmp/repo/tools/iso-packages.sh" "${packages[@]}" --out "$out/iso-packages"
  echo "The VM also brings itself up to the same lists. It says what that downloads before it starts."

  local inside="--vm"
  if [[ $offline == yes ]]; then
    inside="--vm --offline"
    export VM_NIC=none
  fi
  vm_restore
  if [[ $auto == yes ]]; then
    # The save point runs this file from the shared clone as it starts
    # (prepare-vm.sh), so in the clone it starts the build instead.
    printf '#!/usr/bin/env bash\nexec /mnt/tenrin/tools/build-iso.sh %s\n' "$inside" >"$tmp/repo/tests/vm-session/system.sh"
    echo "The VM is building by itself; the log is out/iso-build.log."
  else
    echo "In the VM window, log in and run:"
    echo
    echo "  sudo mount --mkdir -t 9p -o trans=virtio,version=9p2000.L,ro tenrin /mnt/tenrin && sudo /mnt/tenrin/tools/build-iso.sh $inside"
    echo
  fi
  echo "It switches itself off when done (about 20 to 30 minutes)."
  vm_start "$tmp/repo" "$out"

  echo
  if [[ ! -s "$out/iso-build.rc" ]]; then
    echo "The VM stopped before the build finished (no out/iso-build.rc)."
    exit 1
  fi
  grep -o 'RESULT .*\|SIZE .*\|ALL PASSED\|SOME STEPS FAILED' "$out/iso-build.log" || true
  [[ "$(cat "$out/iso-build.rc")" == 0 ]]
}

# In the VM, as root: build, keep the log in the writable share, switch off.
vm() {
  [[ "$(id -u)" -eq 0 ]] || { echo "run with sudo" >&2; exit 2; }
  mount --mkdir -t 9p -o trans=virtio,version=9p2000.L out /mnt/out
  offline="${1:-}"
  local rc=0
  inside 2>&1 | tee /mnt/out/iso-build.log || rc=$?
  echo "$rc" >/mnt/out/iso-build.rc
  sync
  umount /mnt/out
  systemctl poweroff
}

usage() {
  echo "usage: tools/build-iso.sh [--auto] [--offline] | --plan [--offline]" >&2
  exit 2
}

failed=0
result() { # result <exit code> <name>
  if [[ "$1" -eq 0 ]]; then
    echo "RESULT $2: PASS"
  else
    echo "RESULT $2: FAIL ($1)"
    failed=1
  fi
}

# step <name> <command…>: runs the command as root, keeps its whole output in
# /mnt/out/iso-<name>.log, shows the end of it and records the result.
step() {
  local name="$1" rc=0
  shift
  echo
  echo "=== $name"
  bash -c "$*" >"/mnt/out/iso-$name.log" 2>&1 || rc=$?
  tail -n 20 "/mnt/out/iso-$name.log"
  result "$rc" "$name"
  return "$rc"
}

# Tenrin's own packages never stay in the store: a new build can reuse a
# version number, and the stale copy would be taken instead.
drop_tenrin_from_store() {
  local f
  for f in /mnt/out/repo/*.pkg.tar.zst; do
    rm -f "/mnt/pkgcache/${f##*/}" "/mnt/pkgcache/${f##*/}.sig"
  done
}

# pacman, and so mkarchiso, takes packages from the two stores, and its lists
# from the installer's, so every version is the one an install will have. What
# neither has comes from Arch's mirrors, or from Arch's archive of that day if
# the mirrors have moved on. It downloads as root: on the share, files belong
# to the laptop's user, which pacman's own download user couldn't write as.
use_store() {
  mount --mkdir -t 9p -o trans=virtio,version=9p2000.L,msize=524288 pkgcache /mnt/pkgcache
  mount --mkdir -t 9p -o trans=virtio,version=9p2000.L,ro,msize=524288 store /mnt/store
  sed -i -e '/^#\{0,1\}CacheDir/d' -e '/^#\{0,1\}ParallelDownloads/d' -e '/^DisableDownloadTimeout/d' -e 's|^DownloadUser|#DownloadUser|' /etc/pacman.conf
  sed -i -e '/^\[options\]/a CacheDir = /mnt/pkgcache/ /mnt/store/packages/' \
    -e '/^\[options\]/a ParallelDownloads = 1' \
    -e '/^\[options\]/a DisableDownloadTimeout' /etc/pacman.conf
  local day
  day="$(date -u -r /mnt/store/sync/extra.db +%Y/%m/%d)"
  echo "Server = file:///mnt/store/sync" >/etc/pacman.d/mirrorlist
  if [[ $offline != --offline ]]; then
    # shellcheck disable=SC2016 # pacman fills in $repo and $arch
    printf 'Server = %s/$repo/os/$arch\n' https://geo.mirror.pkgbuild.com \
      "https://archive.archlinux.org/repos/$day" >>/etc/pacman.d/mirrorlist
  fi
  # The vm-session save point looks for Tenrin's packages in /mnt/repo.
  mountpoint -q /mnt/repo || { rmdir /mnt/repo 2>/dev/null || true; ln -sfn /mnt/out/repo /mnt/repo; }
  drop_tenrin_from_store
  pacman-conf CacheDir
}

# What bringing the VM up to the lists, and installing archiso, downloads.
# Stops if that's anything and downloads aren't allowed.
say_downloads() {
  pacman -Syy
  pacman -Su --needed --noconfirm --print --print-format '%r %s %f' archiso >/tmp/targets
  local repository size file count=0 bytes=0
  while read -r repository size file; do
    [[ $size =~ ^[0-9]+$ && $repository != tenrin ]] || continue
    [[ -s /mnt/pkgcache/$file || -s /mnt/store/packages/$file ]] && continue
    echo "  $file"
    count=$((count + 1)) bytes=$((bytes + size))
  done </tmp/targets
  echo "The VM downloads $count packages, $((bytes / 1000000)) MB"
  [[ $count == 0 || $offline != --offline ]]
}

# Every signature on the packages to install, with the keys the build trusts. A
# bad one would otherwise be found only once somebody's disk had been erased.
check_signatures() {
  local folder=/mnt/out/iso-packages bad=/tmp/bad-signatures
  : >"$bad"
  pacman-key --updatedb
  # shellcheck disable=SC2016 # the inner shell fills these in
  find "$folder" -name '*.sig' -print0 | xargs -0 -P 4 -n 1 sh -c '
    gpg --homedir /etc/pacman.d/gnupg --no-permission-warning --batch --status-fd 1 \
      --verify "$1" "${1%.sig}" 2>/dev/null | grep -q "^\[GNUPG:\] TRUST_\(FULLY\|ULTIMATE\)" ||
      echo "$1" >>/tmp/bad-signatures' sh
  if [[ -s $bad ]]; then
    echo "These signatures aren't good:"
    cat "$bad"
    return 1
  fi
  echo "$(find "$folder" -name '*.sig' | wc -l) signatures are good"
}

# systemd-boot updates its seed on writable media. The read-only FAT attribute
# makes it skip the file, so starting the live system leaves the stick alone.
protect_usb_seed() {
  local iso=$1 partitions sector volume
  partitions=$(LC_ALL=C sfdisk --list --output Start,Type-UUID "$iso") || return 1
  sector=$(awk '$2 == "C12A7328-F81F-11D2-BA4B-00A0C93EC93B" { print $1 }' <<<"$partitions")
  if [[ ! $sector =~ ^[0-9]+$ ]]; then
    echo "The image should have one EFI partition" >&2
    return 1
  fi
  volume="$iso@@$((sector * 512))"
  mcopy -o -i "$volume" /dev/null ::/loader/random-seed &&
    mattrib -i "$volume" +r ::/loader/random-seed
}

# The finished system and image, against what the stick promises.
# shellcheck disable=SC2317,SC2329 # expect runs the small functions
check_image() {
  local root=$1 iso=$2 wrong=0 found size
  expect() { # expect <what> <command…>
    local what=$1
    shift
    if "$@"; then echo "ok: $what"; else echo "WRONG: $what"; wrong=1; fi
  }
  no_password() { [[ "$(awk -F: -v u="$1" '$1 == u { print $2 }' "$root/etc/shadow")" =~ ^[!*] ]]; }
  none() { [[ -z "$(find "$@" 2>/dev/null)" ]]; }
  # Every package both systems have is the same version in both.
  versions_agree() {
    pacman -Q --sysroot "$root" >/tmp/live-versions
    awk 'NR == FNR { v[$1] = $2; next }
      ($1 in v) && v[$1] != $2 { print "  " $1 ": " v[$1] " live, " $2 " to install"; bad = 1 }
      END { exit bad }' /tmp/live-versions /mnt/out/iso-packages/versions
  }
  found="$(xorriso -indev "$iso" -find /tenrin/packages -type f 2>/dev/null | grep -c "^'/")"
  size="$(stat -c %s "$iso")"
  expect "the installer is in the live system" test -x "$root/usr/bin/tenrin-installer"
  expect "the password-reset recovery helper is in the live system" test -x "$root/usr/bin/tenrin-reset-password"
  expect "the live user is an ordinary one" grep -q '^live:[^:]*:1000:1000:' "$root/etc/passwd"
  expect "the live user has no password that works" no_password live
  expect "root has no password that works" no_password root
  expect "sudo accepts its rules" chroot "$root" /usr/bin/visudo --check --quiet
  expect "only root can read the sudo rule" test "$(stat -c '%u %a' "$root/etc/sudoers.d/10-tenrin-live")" = "0 440"
  expect "the live system has no pacman keys yet" none "$root/etc/pacman.d/gnupg" -type f
  expect "no private keys for signing in from elsewhere" none "$root/etc/ssh" -name 'ssh_host_*'
  expect "the live session has its settings against locking" test -s "$root/usr/lib/tenrin-live/noctalia.toml"
  # Each of these takes disks by rules of its own, and the profile only switches
  # off RAID's and LVM's. zram-generator is not one: it makes swap out of memory
  # (tenrin-desktop, since PR #265), and the installer never offers a zram device.
  expect "nothing else that takes disks by itself" none "$root/var/lib/pacman/local" -maxdepth 1 \
    '(' -name 'autofs-*' -o -name 'bcache-tools-*' -o -name 'dmraid-*' -o -name 'multipath-tools-*' \
    -o -name 'udiskie-*' -o -name 'zfs-*' ')'
  expect "the Limine snapshot tools are only for the new disk" none "$root/usr/share/libalpm/hooks" -name '*limine*snapper*'
  expect "the two systems' versions agree" versions_agree
  expect "every package to install is on the stick" \
    test "$found" = "$(find /mnt/out/iso-packages/{arch,lists,tenrin} -type f | wc -l)"
  expect "the image fits an 8 GB stick" test "$size" -lt "$max_bytes"
  return "$wrong"
}

inside() {
  local src=/mnt/tenrin keyring=/mnt/tenrin/packages/tenrin-keyring
  export -f use_store drop_tenrin_from_store say_downloads check_signatures protect_usb_seed check_image
  export offline max_bytes
  step store "set -e; use_store" || return 1
  step downloads "set -e; say_downloads" || return 1
  # A full update first: installing archiso alone onto an older save point
  # would be a partial upgrade, which Arch doesn't support.
  # --overwrite and --ask=4: see tests/vm-session/system.sh; only that save
  # point needs them (voxtype file ownership and hyprland/aquamarine swap).
  step tools "pacman -Syu --noconfirm --ask=4 --needed --disable-download-timeout --overwrite /usr/bin/voxtype archiso" || return 1

  # Trust Tenrin's key for this build only (the VM goes back to its save
  # point). From the repository's committed copy, so out/ can't vouch for
  # itself; mkarchiso checks every Tenrin package against it.
  local fpr
  fpr="$(cut -d: -f1 "$keyring/tenrin-trusted")"
  step key "pacman-key --add $keyring/tenrin.gpg && pacman-key --lsign-key $fpr" || return 1
  step signatures check_signatures || return 1

  # The work folder on the VM's own disk (about 12 GB), never in the share.
  local work=/var/tmp/tenrin-iso
  rm -rf "$work"
  # mkarchiso takes its package folders from the profile, not from the system's
  # settings, so a copy of the profile names the stores. Otherwise it downloads
  # everything again, and finds the save point's old copies of Tenrin's packages.
  local profile=/var/tmp/tenrin-profile
  rm -rf "$profile"
  cp -R "$src/archiso" "$profile"
  sed -i -e '/^#\{0,1\}ParallelDownloads/d' -e '/^DisableDownloadTimeout/d' "$profile/pacman.conf"
  sed -i -e '/^\[options\]/a CacheDir = /mnt/pkgcache/ /mnt/store/packages/' \
    -e '/^\[options\]/a ParallelDownloads = 1' \
    -e '/^\[options\]/a DisableDownloadTimeout' "$profile/pacman.conf"
  # What goes on the stick beside the system image. mkarchiso gathers the
  # stick's files in iso/ in its work folder and adds to what is there; "tenrin"
  # is install_dir in profiledef.sh. check_image makes sure they arrived.
  local folder
  for folder in arch lists tenrin; do
    mount --mkdir --bind "/mnt/out/iso-packages/$folder" "$work/iso/tenrin/packages/$folder"
  done
  step mkarchiso "mkarchiso -v -w $work -o /mnt/out/iso $profile" || return 1
  drop_tenrin_from_store

  local iso
  iso="$(find /mnt/out/iso -maxdepth 1 -name 'tenrin-*-x86_64.iso' | head -n1)"
  step usb-seed "protect_usb_seed '$iso'" || return 1
  step image "check_image $work/x86_64/airootfs $iso" || true
  step checksum "cd /mnt/out/iso && sha256sum ${iso##*/} >${iso##*/}.sha256" || true
  echo
  echo "SIZE of ${iso##*/}: $(stat -c %s "$iso" | awk '{ printf "%.2f GB", $1 / 1e9 }')," \
    "of which the live system is $(stat -c %s "$work/iso/tenrin/x86_64/airootfs.sfs" | awk '{ printf "%.2f GB", $1 / 1e9 }')" \
    "and the packages to install $(du -s --apparent-size -B1 /mnt/out/iso-packages | awk '{ printf "%.2f GB", $1 / 1e9 }')"

  echo
  if ((failed)); then
    echo "SOME STEPS FAILED"
    return 1
  fi
  echo "ALL PASSED"
}

if [[ ${1:-} == --vm ]]; then
  vm "${2:-}"
else
  host "$@"
fi
