#!/usr/bin/env bash
# Gives someone already on Noctalia the Astronaut theme and its wallpaper, and puts
# the emblem on the bar. A theme or wallpaper they chose is kept in Noctalia's own settings, which win over these defaults.
# Only layer 2 is replaced, never the user's own files, and what was there is
# kept in ~/.local/state/tenrin/before-astronaut-theme. Safe to run any number of
# times.
set -euo pipefail

share="${TENRIN_SHARE_DIR:-/usr/share/tenrin}"
defaults="${XDG_DATA_HOME:-$HOME/.local/share}/tenrin/defaults"
kept="${XDG_STATE_HOME:-$HOME/.local/state}/tenrin/before-astronaut-theme"

# The theme's file first, so the settings below never name one that isn't there.
tenrin-setup-user

changed=""
for file in noctalia/templates/about-mark.svg noctalia/00-tenrin.toml hypr/autostart.lua; do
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
  changed=yes
done
[[ -n "$changed" ]] || exit 0

wallpaper="$HOME/Pictures/Wallpapers/astronaut.jpg"
if [[ -e "$share/wallpapers/astronaut.jpg" && ! -e "$wallpaper" && ! -L "$wallpaper" ]]; then
  ln -s "$share/wallpapers/astronaut.jpg" "$wallpaper"
fi

# If the desktop is running, draw the emblem's colours now, not at the next login.
if [[ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]]; then
  timeout 10 noctalia msg templates-apply >/dev/null 2>&1 || true
fi
