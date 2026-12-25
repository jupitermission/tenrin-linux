#!/usr/bin/env bash
# The clean-up of old installer test runs, on empty folders made for it:
# tools/installer-vm-tidy.sh deletes only what it should.
set -euo pipefail
# shellcheck source=tools/installer-vm-tidy.sh
source "$(dirname "$0")/../tools/installer-vm-tidy.sh"
vm=$(mktemp -d)
trap 'rm -rf "$vm"' EXIT

# make <name> <day>: a run last used on that day, with a disk in it.
make() {
  mkdir "$vm/$1"
  touch "$vm/$1/system.qcow2"
  touch -d "2026-01-$2" "$vm/$1"
}
left() { find "$vm" -mindepth 1 -maxdepth 1 -printf '%f\n' | sort | tr '\n' ' '; }
expect() {
  [[ $(left) == "$1 " ]] || { echo "FAILED: $2"; echo "wanted: $1"; echo "left:   $(left)"; exit 1; }
  echo "ok: $2"
}

make t.aaaaaaa1 01
make t.aaaaaaa2 02
make t.aaaaaaa3 03
make t.aaaaaaa4 04
make t.aaaaaaa5 05
touch "$vm/t.aaaaaaa1/keep"
touch -d 2026-01-01 "$vm/t.aaaaaaa1"
make t.live.aaaaaaa1 01
make t.gl.aaaaaa 01
make cover-try 01
touch "$vm/t.filefile"
ln -s cover-try "$vm/t.linklink"
# A test that is still going holds its folder.
exec {going}< "$vm/t.aaaaaaa2"
flock --shared "$going"

make t.aaaaaaa6 06
(keep_newest_runs "$vm" t "$vm/t.aaaaaaa6")
others="t.filefile t.gl.aaaaaa t.linklink t.live.aaaaaaa1"
expect "cover-try t.aaaaaaa1 t.aaaaaaa2 t.aaaaaaa4 t.aaaaaaa5 t.aaaaaaa6 $others" \
  "the newest three, a marked run, a run in use and everything else stay"

exec {going}<&-
(keep_newest_runs "$vm" t "$vm/t.aaaaaaa6")
expect "cover-try t.aaaaaaa1 t.aaaaaaa4 t.aaaaaaa5 t.aaaaaaa6 $others" \
  "a run that was in use goes once it has ended"

# However old its folder looks, the run that is starting is never deleted.
touch -d 2025-01-01 "$vm/t.aaaaaaa6"
(keep_newest_runs "$vm" t "$vm/t.aaaaaaa6")
expect "cover-try t.aaaaaaa1 t.aaaaaaa4 t.aaaaaaa5 t.aaaaaaa6 $others" "this run stays"
