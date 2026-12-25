#!/usr/bin/env bash
# Brings four of Tenrin's defaults up to date for someone already on Noctalia.
# Without it, their copy still lacks the wallpaper shortcuts, Wallhaven, the
# sign-in screen following the theme, a Command Bar that stays open, and the
# emblem in the theme's colours.
# Only layer 2 is replaced, never the user's own files, and what was there is
# kept in ~/.local/state/tenrin/before-wallhaven. Safe to run any number of
# times.
set -euo pipefail

shipped="${TENRIN_SHARE_DIR:-/usr/share/tenrin}/defaults"
defaults="${XDG_DATA_HOME:-$HOME/.local/share}/tenrin/defaults"
kept="${XDG_STATE_HOME:-$HOME/.local/state}/tenrin/before-wallhaven"

for file in hypr/keybinds.lua hypr/windowrules.lua noctalia/00-tenrin.toml \
  noctalia/templates/about-mark.svg; do
  [[ -e "$defaults/$file" ]] || continue
  ! cmp -s "$shipped/$file" "$defaults/$file" || continue
  # The first copy is the one worth keeping.
  if [[ ! -e "$kept/$file" ]]; then
    mkdir -p "$(dirname "$kept/$file")"
    cp -p "$defaults/$file" "$kept/$file"
  fi
  # Written beside it and moved, so nothing reads half a file.
  cp "$shipped/$file" "$defaults/$file.new"
  mv "$defaults/$file.new" "$defaults/$file"
  echo "updated $file"
done

# Adds only what is missing: here, the wallpaper folder.
tenrin-setup-user
