#!/usr/bin/env bash
# The text network menu (nmtui) gets colours that are easy to read.
# Only layer 2 is replaced, never the user's own files, and what was there is
# kept in ~/.local/state/tenrin/before-readable-nmtui. Safe to run any number of
# times.
set -euo pipefail

share="${TENRIN_SHARE_DIR:-/usr/share/tenrin}/defaults"
defaults="${XDG_DATA_HOME:-$HOME/.local/share}/tenrin/defaults"
kept="${XDG_STATE_HOME:-$HOME/.local/state}/tenrin/before-readable-nmtui"
file=hypr/env.lua

[[ -e "$defaults/$file" ]] || exit 0
! cmp -s "$share/$file" "$defaults/$file" || exit 0
# The first copy is the one worth keeping.
if [[ ! -e "$kept/$file" ]]; then
  mkdir -p "$(dirname "$kept/$file")"
  cp -p "$defaults/$file" "$kept/$file"
fi
# Written beside it and moved, so nothing reads half a file.
cp "$share/$file" "$defaults/$file.new"
mv "$defaults/$file.new" "$defaults/$file"
echo "updated $file"
