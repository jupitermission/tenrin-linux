#!/usr/bin/env bash
# The whole loop on the laptop, in one command, at work or at home: builds
# what this commit changed, signs it, and runs the VM session on it with this
# commit's own checks (decisions, 2026-12-15: everything built on the laptop).
#
#   tools/vm-local.sh           the checked-out commit
#   tools/vm-local.sh --all     every package rebuilt first (over 1 GB the
#                               first time; works on slow links too)
#   anything else goes to tools/vm-session.sh (--hands-on, for example)
#
# What it builds: tenrin-shell and tenrin-desktop always (small, and most work
# touches them), and any other package whose folder changed since main (for the
# CLI and the installer, the Rust they share too). The rest come from the newest
# signed set (tools/build-local.sh). A commit built before isn't built again.
#
# The VM session runs from a worktree of the commit in ~/VMs/tenrin/worktrees,
# so its checks always match its packages, whatever is checked out later.
# Commit first: uncommitted changes are left out.
set -euo pipefail

top="$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)"
vm_dir="${VM_DIR:-$HOME/VMs/tenrin}"
all=no
pass=()
for a in "$@"; do
  case $a in
  --all) all=yes ;;
  *) pass+=("$a") ;;
  esac
done

commit="$(git -C "$top" rev-parse --short HEAD)"
[[ -z $(git -C "$top" status --porcelain --untracked-files=no) ]] ||
  echo "Note: uncommitted changes are left out; this tests commit $commit."

# 1. The packages, unless this commit is built already.
set_dir="$vm_dir/local/$commit"
if [[ -e $set_dir/tenrin.db.tar.gz.sig ]]; then
  echo "Commit $commit is built already: $set_dir"
elif [[ $all == yes ]]; then
  "$top/tools/build-local.sh" --all
else
  git -C "$top" fetch --quiet origin main 2>/dev/null || echo "Note: couldn't reach GitHub; comparing with the main the laptop has."
  mapfile -t known < <(grep -v '^#' "$top/packages/build-order" | grep .)
  build=(tenrin-desktop)
  shared=(Cargo.toml Cargo.lock crates)
  for p in "${known[@]}"; do
    [[ " ${build[*]} " == *" $p "* ]] && continue
    paths=("packages/$p")
    [[ $p != tenrin-cli && $p != tenrin-installer ]] || paths+=("${shared[@]}")
    if [[ -n $(git -C "$top" diff --name-only origin/main...HEAD -- "${paths[@]}") ]]; then build+=("$p"); fi
  done
  echo "Building ${build[*]}; the rest from the newest signed set."
  "$top/tools/build-local.sh" "${build[@]}"
fi

# 2. This commit's own checks, from its own worktree.
wt="$vm_dir/worktrees/$commit"
if [[ ! -e $wt/.git ]]; then
  mkdir -p "$vm_dir/worktrees"
  git -C "$top" worktree add --quiet --detach "$wt" "$commit"
fi
# Keep the newest three worktrees made here. Only those: a folder this script
# made is named after its commit and is on no branch. One with changes in it is
# kept too, since git won't remove it without --force.
made="$(realpath "$vm_dir/worktrees")"
git -C "$top" worktree list --porcelain | awk '
  /^worktree / { dir = substr($0, 10) }
  /^HEAD /     { head = $2 }
  $0 == "detached" { print head, dir }' |
  while read -r head dir; do
    name="${dir##*/}"
    [[ $dir == "$made/$name" && $name =~ ^[0-9a-f]{7,40}$ && $head == "$name"* && -d $dir ]] || continue
    stat -c '%Y %n' "$dir"
  done | sort -rn | tail -n +4 | cut -d" " -f2- |
  while read -r old; do
    git -C "$top" worktree remove "$old" || echo "Kept $old: look inside before removing it."
  done

cd "$wt"
exec "$wt/tools/vm-session.sh" --packages "$set_dir" "${pass[@]}"
