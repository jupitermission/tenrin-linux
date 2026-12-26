#!/usr/bin/env bash
# Checks the CLI and its package on a clean Arch Linux, inside a container.
#
#   tests/container-check.sh
#
# On the host it clones the committed state of this repository into a
# temporary folder (the working copy is never touched or chowned), then runs
# itself inside archlinux:latest with --inside. Commit first: uncommitted
# changes are not tested. Auto-detects docker or podman (override with
# CONTAINER=docker|podman), set IMAGE=<name> to use a local image, and set
# CHECK_CACHE=<dir> (e.g. ~/VMs/tenrin/check-cache) to reuse pacman, Rust and
# Neovim downloads between runs.
# Prints "RESULT <check>: PASS|FAIL" for each check; exits 1 if any failed.
set -euo pipefail

host() {
  local here repo runtime image
  here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  repo="$(git -C "$here" rev-parse --show-toplevel)"
  if [[ -n "${CONTAINER:-}" ]]; then
    runtime="$CONTAINER"
  elif command -v docker >/dev/null 2>&1; then
    runtime=docker
  elif command -v podman >/dev/null 2>&1; then
    runtime=podman
  else
    echo "Need docker or podman (set CONTAINER= to choose)." >&2
    exit 2
  fi
  image="${IMAGE:-archlinux:latest}"
  tmp="$(mktemp -d)" # global, so the EXIT trap still sees it after host() returns
  trap 'rm -rf "$tmp"' EXIT

  # --no-local copies the objects instead of hard-linking them, so chown in
  # the container can never reach the real repository.
  git clone --quiet --no-local "$repo" "$tmp/repo"
  echo "Testing commit $(git -C "$tmp/repo" rev-parse --short HEAD) in $image"

  local sudo=()
  if [[ "$runtime" == docker && "$(id -u)" -ne 0 ]] && ! docker info >/dev/null 2>&1; then
    sudo=(sudo)
  fi
  # CHECK_CACHE=<dir>: keep the downloads there between runs (pacman's
  # packages, Rust, its crates and Neovim's plugins), so a slow connection
  # fetches only what's new.
  local cache=()
  if [[ -n "${CHECK_CACHE:-}" ]]; then
    mkdir -p "$CHECK_CACHE/cache" "$CHECK_CACHE/rustup" "$CHECK_CACHE/cargo" "$CHECK_CACHE/nvim"
    cache=(-v "$CHECK_CACHE/cache:/var/cache/pacman/pkg" -v "$CHECK_CACHE/rustup:/rustup" -e RUSTUP_HOME=/rustup
      -v "$CHECK_CACHE/cargo:/cargo" -e CARGO_HOME=/cargo -e CARGO_HTTP_MULTIPLEXING=false
      -v "$CHECK_CACHE/nvim:/nvim" -e NVIM_PLUGIN_CACHE=/nvim)
  fi
  # Who the files go back to. In Podman without root, the container's root is
  # you; any other number is someone you can't delete after.
  local owner
  owner="$(id -u)"
  [[ "$runtime" != podman ]] || owner=0
  "${sudo[@]}" "$runtime" run --rm "${cache[@]}" \
    -e HOST_UID="$owner" \
    -v "$tmp/repo:/work" \
    -v "$here/container-check.sh:/container-check.sh:ro" \
    "$image" bash /container-check.sh --inside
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

# check <name> <command…>: runs the command as the builder user, shows the
# last lines of its output and records the result without stopping.
check() {
  local name="$1" rc=0
  shift
  echo
  echo "=== $name"
  su builder -c "$*" >"/tmp/$name.log" 2>&1 || rc=$?
  tail -n 25 "/tmp/$name.log"
  result "$rc" "$name"
}

inside() {
  # Hand the clone back to the host user at the end, so the host can delete it.
  # pacman leaves an empty download folder behind each time.
  trap 'rmdir /var/cache/pacman/pkg/download-* 2>/dev/null || true; chown -R "${HOST_UID:-0}" /work; [[ -z "${RUSTUP_HOME:-}" ]] || chown -R "${HOST_UID:-0}" /rustup /cargo /nvim /var/cache/pacman/pkg' EXIT
  echo "=== install tools"
  # One download at a time keeps slow links (such as a phone's hotspot) steady.
  # A download that stalls is given up and tried again, up to five times:
  # with pacman's timeout off, one hung for good (2026-12-15).
  sed -i '/^#\{0,1\}ParallelDownloads/d' /etc/pacman.conf
  sed -i '/^\[options\]/a ParallelDownloads = 1' /etc/pacman.conf
  local try got=no
  for try in 1 2 3 4 5; do
    echo "try $try"
    if pacman -Syu --noconfirm --needed \
      base-devel diffutils git namcap python rustup shellcheck snapper \
      hyprland noctalia foot neovim starship fastfetch jq \
      curl fd fzf ripgrep tree-sitter-cli >/tmp/pacman.log 2>&1; then
      got=yes
      break
    fi
  done
  if [[ $got == no ]]; then
    tail -n 25 /tmp/pacman.log
    result 1 tools
    exit 1
  fi
  id builder >/dev/null 2>&1 || useradd -m builder
  chown -R builder /work
  [[ -z "${RUSTUP_HOME:-}" ]] || chown -R builder /rustup /cargo /nvim
  su builder -c 'rustup default stable >/dev/null 2>&1 && cargo --version && rustc --version'

  local cli=/work/packages/tenrin-cli
  # Only files whose first line says they are shell (a #! line ending in sh,
  # or "# shellcheck shell="): packages also ship data files named tenrin-*,
  # such as tenrin-keyring's trust lists and tenrin-mirrorlist.
  check shellcheck "cd /work && git ls-files -z '*.sh' ':(glob)packages/*/tenrin-*' ':(glob)config/bash/*' ':(exclude,glob)packages/*/tenrin-*.*' | xargs -0 awk 'FNR == 1 { if (/^#!.*sh\$/ || /^# shellcheck shell=/) print FILENAME; nextfile }' > /tmp/scripts && echo \"\$(wc -l < /tmp/scripts) scripts\" && xargs -r -d '\\n' shellcheck < /tmp/scripts"
  # Every recipe's committed .SRCINFO matches what its PKGBUILD says now, so a
  # recipe changed without regenerating it fails here and names the package.
  # Folders with no PKGBUILD yet are skipped.
  check srcinfo-every-recipe "cd /work/packages && bad='' && for d in */; do d=\${d%/}; if [ ! -f \$d/PKGBUILD ]; then echo \"\$d: no PKGBUILD yet, skipped\"; continue; fi; if (cd \$d && makepkg --printsrcinfo | diff -u .SRCINFO -) > /tmp/srcinfo-\$d.diff 2>&1; then echo \"\$d: matches\"; else bad=\"\$bad \$d\"; cat /tmp/srcinfo-\$d.diff; fi; done; if [ -n \"\$bad\" ]; then echo \"stale or missing .SRCINFO:\$bad (fix: cd packages/<name> && makepkg --printsrcinfo > .SRCINFO)\"; exit 1; fi"
  # Package folders are built on their own (a clean chroot gets only the
  # folder), so a symlink out of one breaks the build: keep real copies of
  # LICENSE, identical to the repository's.
  check package-files "cd /work && ! git ls-files -s packages | grep '^120000' && for f in packages/*/LICENSE; do cmp LICENSE \"\$f\" || exit 1; done && echo 'no symlinks; every LICENSE matches'"
  check fmt "cd $cli/cli && cargo fmt --check"
  check clippy "cd $cli/cli && cargo clippy --all-targets -- -D warnings"
  check test "cd $cli/cli && cargo test"
  # The installer's code, and its screens on made-up disks (installer-preview).
  # Its disk test is skipped here: it runs only in a throwaway VM
  # (tools/installer-vm.sh).
  local installer=/work/packages/tenrin-installer/installer
  check installer-fmt "cd $installer && cargo fmt --check"
  check installer-clippy "cd $installer && cargo clippy --locked --all-targets -- -D warnings && cargo clippy --locked --all-targets --features rehearsal-hooks -- -D warnings"
  check installer-test "cd $installer && cargo test --locked"
  check installer-preview "cd $installer && cargo test --locked --features rehearsal-hooks --lib --test preview"
  # The library Tenrin's programs use to talk to Hyprland and Niri. The tests
  # use stand-ins for both.
  local compositor=/work/crates/tenrin-compositor
  check compositor-fmt "cd $compositor && cargo fmt --check"
  check compositor-clippy "cd $compositor && cargo clippy --locked --all-targets -- -D warnings"
  check compositor-test "cd $compositor && cargo test --locked"
  check source "cd $cli && ./make-source.sh"
  check srcinfo "cd $cli && makepkg --printsrcinfo > .SRCINFO"
  check makepkg "cd $cli && makepkg --noconfirm"
  # snapper is installed above because `tenrin doctor` treats it as required;
  # Hyprland, foot, Neovim, Starship and fastfetch so the default
  # configs are checked. Not ttfx: Arch doesn't package it (Tenrin's tenrin-ttfx does),
  # and the screensaver it plays needs a screen, so it is tested in the VM.
  # namcap exits 0 even when it reports errors, so fail on any "E:" line,
  # and on a missing package.
  check namcap "set -o pipefail; cd $cli && pkg=\$(ls tenrin-cli-[0-9]*.pkg.tar.zst) && namcap PKGBUILD \"\$pkg\" | tee /tmp/namcap.out && ! grep -q ' E: ' /tmp/namcap.out"

  echo
  echo "=== install"
  local rc=0
  pacman -U --noconfirm "$cli"/tenrin-cli-[0-9]*.pkg.tar.zst >/tmp/install.log 2>&1 || rc=$?
  tail -n 5 /tmp/install.log
  result "$rc" install

  check version "tenrin --version"
  check doctor "tenrin doctor"
  check text-size "tenrin text-size 14 --no-reload && [ \"\$(tenrin text-size)\" = 14 ] && ! tenrin mode >/dev/null 2>&1 && ! tenrin wallpaper >/dev/null 2>&1"
  check update-dry-run "tenrin update --dry-run"
  # The default configs: setup run twice, the user's file kept, and Hyprland,
  # foot, Neovim (LazyVim, downloaded at its pinned versions) and
  # fastfetch each accepting their config.
  check lock-settings "/work/tests/lock-settings-test.sh"
  check setup-user "/work/tests/setup-user-test.sh"
  # Each migration on a user set up from an older commit, then run again. It
  # reads those commits, so the clone needs its whole history (check.yml).
  check migrations "/work/tests/migration-test.sh"
  check gpu-detect "/work/tests/gpu-detect-test.sh"
  check time-zone "/work/tests/time-zone-test.sh"
  check bash-cd "/work/tests/bash-cd-test.sh"
  check installer-tidy "/work/tests/installer-tidy-test.sh"
  check text-fallback "/work/tests/text-fallback-test.sh"
  # tenrin-desktop, built without its dependencies (-d; the full clean build
  # is tools/build-repo.sh), then a look inside it, and namcap.
  local desktop=/work/packages/tenrin-desktop
  check desktop-package "cd $desktop && ./make-source.sh && makepkg -d --noconfirm"
  check desktop-contents "/work/tests/desktop-package-test.sh $desktop/tenrin-desktop-[0-9]*.pkg.tar.zst"
  check drives-list /work/tests/drives-test.sh
  check controls-wifi /work/tests/controls-test.sh
  check desktop-namcap "set -o pipefail; cd $desktop && namcap PKGBUILD tenrin-desktop-[0-9]*.pkg.tar.zst | tee /tmp/namcap-desktop.out && ! grep -q ' E: ' /tmp/namcap-desktop.out"

  # The ISO's profile (the ISO itself is built in the VM: tools/build-iso.sh).
  check archiso-profile "/work/tests/archiso-profile-test.sh"

  echo
  if [[ "$failed" -eq 0 ]]; then echo "ALL PASSED"; else echo "SOME CHECKS FAILED"; fi
  exit "$failed"
}

if [[ "${1:-}" == --inside ]]; then
  inside
else
  host
fi
