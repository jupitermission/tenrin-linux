#!/usr/bin/env bash
# Builds Tenrin's packages on the laptop, signs them, and keeps them ready for
# the VM (decisions, 2026-12-15: everything built on the laptop; GitHub's
# minutes ran out).
#
#   tools/build-local.sh [package…]   only these (tenrin-shell tenrin-desktop),
#                                     every other package from the newest set
#   tools/build-local.sh --all        every package (well over 1 GB the first
#                                     time; downloads one at a time with
#                                     timeouts off so slow links still work)
#
# Each package builds in its own fresh Arch container (tools/build-ci.sh, with
# rootless podman: nothing runs as root on the laptop). The pacman cache and
# upstream's sources stay in ~/VMs/tenrin/build-cache, so later builds
# download only what's new. Commit first: it builds the committed state.
# gpg asks for the key's passphrase in its own box when signing.
#
# Out: ~/VMs/tenrin/local/<commit>, signed; then
#   tools/vm-session.sh --packages ~/VMs/tenrin/local/<commit>
# The newest three sets are kept.
set -euo pipefail

top="$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)"
vm_dir="${VM_DIR:-$HOME/VMs/tenrin}"
local_dir="$vm_dir/local"

# The newest complete signed set: a local one, or a GitHub build downloaded
# earlier.
newest_set() {
  local d
  for d in $(ls -1dt "$local_dir"/*/ "$vm_dir"/builds/*/ 2>/dev/null || true); do
    [[ -e "$d/tenrin.db.tar.gz.sig" ]] && { echo "${d%/}"; return; }
  done
  return 0
}

if [[ ${1:-} == --all ]]; then
  only=""
elif (($# == 0)); then
  echo "usage: tools/build-local.sh <package>… | --all" >&2
  exit 2
else
  only="$*"
  from="$(newest_set)"
  [[ -n $from ]] || { echo "No signed set to take the other packages from: run with --all first." >&2; exit 1; }
fi

commit="$(git -C "$top" rev-parse --short HEAD)"
[[ -z $(git -C "$top" status --porcelain --untracked-files=no) ]] ||
  echo "Note: uncommitted changes are left out; this builds commit $commit."

CONTAINER=podman BUILD_ONLY="$only" BUILD_FROM="${from:-}" BUILD_CACHE="$vm_dir/build-cache" \
  "$top/tools/build-ci.sh"
"$top/tools/sign-repo.sh" "$top/out/repo"

mkdir -p "$local_dir"
rm -rf "${local_dir:?}/${commit:?}"
cp -a "$top/out/repo" "$local_dir/$commit"
find "$local_dir" -mindepth 1 -maxdepth 1 -type d -printf '%T@ %p\n' | sort -rn | tail -n +4 | cut -d" " -f2- |
  while read -r old; do rm -rf "$old"; done
echo
echo "Ready: tools/vm-session.sh --packages $local_dir/$commit"
