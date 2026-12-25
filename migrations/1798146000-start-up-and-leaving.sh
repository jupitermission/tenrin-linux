#!/usr/bin/env bash
# The name stays up until the desktop is ready, apps are asked to close before
# signing out, restarting or shutting down, the power button does the same, the
# Caffeine cup is dim while it's off, and closing the lid locks the screen. About
# shows a dot in each of the theme's colours.
# Only layer 2 is replaced, never the user's own files, and what was there is
# kept in ~/.local/state/tenrin/before-start-up-and-leaving. Safe to run any
# number of times. It all takes effect at the next start.
set -euo pipefail

share="${TENRIN_SHARE_DIR:-/usr/share/tenrin}/defaults"
defaults="${XDG_DATA_HOME:-$HOME/.local/share}/tenrin/defaults"
kept="${XDG_STATE_HOME:-$HOME/.local/state}/tenrin/before-start-up-and-leaving"

for file in hypr/autostart.lua hypr/keybinds.lua hypr/looknfeel.lua hypr/windowrules.lua \
  hypr/hypridle.conf noctalia/00-tenrin.toml noctalia/templates/tenrin-ui.json fastfetch/config.jsonc; do
  [[ -e "$defaults/$file" ]] || continue
  ! cmp -s "$share/$file" "$defaults/$file" || continue
  # The first copy is the one worth keeping.
  if [[ ! -e "$kept/$file" ]]; then
    mkdir -p "$(dirname "$kept/$file")"
    cp -p "$defaults/$file" "$kept/$file"
  fi
  # Written beside it and moved, so nothing reads half a file.
  cp "$share/$file" "$defaults/$file.new"
  mv "$defaults/$file.new" "$defaults/$file"
  echo "updated $file"
done
