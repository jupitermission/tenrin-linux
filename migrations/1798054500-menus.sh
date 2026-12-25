#!/usr/bin/env bash
# Gives someone already on Noctalia Tenrin's own calendar, controls and power
# menu: what the bar and the shortcuts open.
# Only layer 2 is replaced, never the user's own files, and what was there is
# kept in ~/.local/state/tenrin/before-menus. Safe to run any number of times.
set -euo pipefail

share="${TENRIN_SHARE_DIR:-/usr/share/tenrin}"
defaults="${XDG_DATA_HOME:-$HOME/.local/share}/tenrin/defaults"
kept="${XDG_STATE_HOME:-$HOME/.local/state}/tenrin/before-menus"

for file in noctalia/00-tenrin.toml hypr/keybinds.lua; do
  [[ -e "$defaults/$file" ]] || continue
  ! cmp -s "$share/defaults/$file" "$defaults/$file" || continue
  # The first copy is the one worth keeping.
  if [[ ! -e "$kept/$file" ]]; then
    mkdir -p "$(dirname "$kept/$file")"
    cp -p "$defaults/$file" "$kept/$file"
  fi
  # Written beside it and moved, so nothing reads half a file.
  cp "$share/defaults/$file" "$defaults/$file.new"
  mv "$defaults/$file.new" "$defaults/$file"
  echo "updated $file"
done
