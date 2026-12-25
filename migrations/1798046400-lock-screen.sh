#!/usr/bin/env bash
# Gives someone already on Noctalia Tenrin's own lock screen in place of
# Noctalia's: the shortcut, the power menu, the timers and locking before sleep.
# Only layer 2 is replaced, never the user's own files, and what was there is
# kept in ~/.local/state/tenrin/before-lock-screen. Safe to run any number of
# times.
set -euo pipefail

share="${TENRIN_SHARE_DIR:-/usr/share/tenrin}"
defaults="${XDG_DATA_HOME:-$HOME/.local/share}/tenrin/defaults"
kept="${XDG_STATE_HOME:-$HOME/.local/state}/tenrin/before-lock-screen"

# The new files first: hypridle.conf and the lock screen's two templates.
tenrin-setup-user

for file in noctalia/00-tenrin.toml hypr/keybinds.lua hypr/autostart.lua; do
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

# If the desktop is running, start what locks before sleep now: Noctalia has
# just stopped doing it.
if [[ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]] && ! pgrep -u "$(id -u)" -x hypridle >/dev/null; then
  setsid -f hypridle --quiet --config "$defaults/hypr/hypridle.conf" >/dev/null 2>&1 || true
fi
