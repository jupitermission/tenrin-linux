#!/usr/bin/env bash
# Builds Tenrin's packages in clean chroots and makes a local repository.
#
#   tools/build-repo.sh
#
# On the host it clones the committed state of this repository into a
# temporary folder (uncommitted changes are left out: commit first), puts an
# Arch VM back to its clean save point and starts it, with the clone shared
# read-only and out/ shared writable. Log in to the VM and run the one line
# this prints; it runs this script again with --vm. There, Arch's own devtools
# build each package with extra-x86_64-build, a fresh minimal Arch for every
# build, so a missing dependency fails the build instead of hiding. namcap
# checks each one, repo-add makes the index, and the VM switches itself off.
#
# Out: out/repo/ in this repository: the packages and tenrin.db, unsigned
# (tools/sign-repo.sh signs them on the host, where the key is), and
# out/build.log.
#
# Why a VM: the chroots are systemd-nspawn containers, which want a real
# systemd around them. Giving a docker container one needs --privileged, and
# that reached the host (2026-12-07): a VM can't. Nothing is installed on the
# host and it needs no root; the VM is any bare Arch install with a sudo user
# and a qcow2 save point; the settings (VM_DIR, VM_SNAP, VM_MEM) are in
# tools/vm.sh. VM_MEM stays at 8G or more: GraalVM, which compiles the Limine
# tools, runs short in 4G.
# Every run starts from the save point, so the VM's own changes are lost.
# Prints "RESULT <check>: PASS|FAIL" for each step; exits 1 if any failed.
set -euo pipefail

# The packages, in build order (packages/build-order, shared with
# tools/build-ci.sh). The script's own folder, so it works on the host and
# from the VM's share alike.
mapfile -t packages < <(grep -v '^#' "$(dirname "${BASH_SOURCE[0]}")/../packages/build-order" | grep .)

host() {
  local here repo out
  here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  repo="$(git -C "$here" rev-parse --show-toplevel)"
  out="$repo/out"
  # shellcheck source=tools/vm.sh
  source "$here/vm.sh"
  vm_check

  tmp="$(mktemp -d)" # global, so the EXIT trap still sees it
  trap 'rm -rf "$tmp"' EXIT
  git clone --quiet --no-local "$repo" "$tmp/repo"
  echo "Building commit $(git -C "$tmp/repo" rev-parse --short HEAD)"
  rm -rf "$out/repo" "$out/build.log" "$out/build.rc"
  mkdir -p "$out/repo"

  vm_restore
  echo "In the VM window, log in and run:"
  echo
  echo "  sudo mount --mkdir -t 9p -o trans=virtio,version=9p2000.L,ro tenrin /mnt/tenrin && sudo /mnt/tenrin/tools/build-repo.sh --vm"
  echo
  echo "It switches itself off when done (about 45 minutes: the Limine tools compile slowly)."
  vm_start "$tmp/repo" "$out"

  echo
  if [[ ! -s "$out/build.rc" ]]; then
    echo "The VM stopped before the build finished (no out/build.rc)."
    exit 1
  fi
  # -o: the build tools put terminal codes in front of some lines.
  grep -o 'RESULT .*\|ALL PASSED\|SOME STEPS FAILED' "$out/build.log" || true
  [[ "$(cat "$out/build.rc")" == 0 ]]
}

# In the VM, as root: copy the read-only share (makepkg writes next to each
# PKGBUILD), build into the writable one, keep the log there, switch off.
vm() {
  [[ "$(id -u)" -eq 0 ]] || { echo "run with sudo" >&2; exit 2; }
  mount --mkdir -t 9p -o trans=virtio,version=9p2000.L out /mnt/out
  rm -rf /var/tmp/work
  cp -a /mnt/tenrin /var/tmp/work
  local rc=0
  WORK=/var/tmp/work OUT=/mnt/out/repo inside 2>&1 | tee /mnt/out/build.log || rc=$?
  echo "$rc" >/mnt/out/build.rc
  sync
  umount /mnt/out
  systemctl poweroff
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

# step <name> <command…>: runs the command as the builder user (or as $as),
# keeps its output in /tmp/<name>.log, shows the end of it and records the
# result.
step() {
  local name="$1" rc=0
  shift
  echo
  echo "=== $name"
  su "${as:-builder}" -c "$*" >"/tmp/$name.log" 2>&1 || rc=$?
  tail -n 15 "/tmp/$name.log"
  result "$rc" "$name"
  return "$rc"
}

inside() {
  echo "=== install tools"
  if ! pacman -Syu --noconfirm --needed --disable-download-timeout \
    base-devel btrfs-progs devtools git namcap >/tmp/pacman.log 2>&1; then
    tail -n 25 /tmp/pacman.log
    result 1 tools
    return 1
  fi
  id builder >/dev/null 2>&1 || useradd -m builder
  # extra-x86_64-build runs as the builder and asks sudo for the chroot.
  echo 'builder ALL=(ALL) NOPASSWD: ALL' >/etc/sudoers.d/builder
  chown -R builder "$WORK"

  local pkg dir built=()
  for pkg in "${packages[@]}"; do
    dir="$WORK/packages/$pkg"
    # Tenrin's own packages build from a tarball of this commit; the others
    # download upstream's source, checked against the PKGBUILD's sums.
    local make_source=""
    [[ -x "$dir/make-source.sh" ]] && make_source="./make-source.sh && "
    # Signed sources: makepkg checks them against the builder's keyring, so
    # trust the upstream keys the package keeps in keys/pgp/ (only those).
    if compgen -G "$dir/keys/pgp/*.asc" >/dev/null; then
      step "$pkg-keys" "gpg --batch --import $dir/keys/pgp/*.asc" || continue
    fi
    step "$pkg-source" "cd $dir && ${make_source}makepkg --printsrcinfo > .SRCINFO" || continue
    # Tenrin's own packages aren't in Arch's repositories, so the chroot gets
    # the ones built before this one (-I). -c on the first build only: a
    # fresh chroot, then reuse it (each build still runs in a clean copy).
    local flags=() file
    [[ "$pkg" == "${packages[0]}" ]] && flags+=(-c)
    flags+=(--)
    for file in "${built[@]}"; do
      flags+=(-I "$file")
    done
    step "$pkg-build" "cd $dir && extra-x86_64-build ${flags[*]}" || continue
    file="$(find "$dir" -maxdepth 1 -name "$pkg-[0-9]*.pkg.tar.zst" | head -n1)"
    built+=("$file")
    # namcap exits 0 even when it reports errors, so fail on any "E:" line.
    # Errors are printed last, so the log's tail always shows them.
    step "$pkg-namcap" "set -o pipefail; cd $dir && namcap PKGBUILD $file >/tmp/namcap-$pkg.out || exit 1; grep -v ' E: ' /tmp/namcap-$pkg.out; ! grep ' E: ' /tmp/namcap-$pkg.out" || true
    cp "$file" "$OUT/"
  done

  if ((${#built[@]} == ${#packages[@]})); then
    # As root: only root may write to the shared folder from the VM.
    as=root step repo-add "cd $OUT && repo-add tenrin.db.tar.gz ./*.pkg.tar.zst" || true
  else
    result 1 repo-add
  fi

  echo
  if ((failed)); then
    echo "SOME STEPS FAILED"
    return 1
  fi
  echo "ALL PASSED"
}

case "${1:-}" in
--vm) vm ;;
"") host ;;
*)
  echo "usage: tools/build-repo.sh" >&2
  exit 2
  ;;
esac
