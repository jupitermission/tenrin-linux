#!/usr/bin/env bash
# Tenrin has its own sign-in screen, always in the same colours as the disk's
# password, so Noctalia no longer sends the theme and wallpaper to the old one.
# Only layer 2 is replaced, never the user's own files, and what was there is
# kept in ~/.local/state/tenrin/before-sign-in-screen. Safe to run any number of
# times. (The screen itself is changed by the package: tenrin-desktop.install.)
set -euo pipefail

share="${TENRIN_SHARE_DIR:-/usr/share/tenrin}/defaults"
defaults="${XDG_DATA_HOME:-$HOME/.local/share}/tenrin/defaults"
kept="${XDG_STATE_HOME:-$HOME/.local/state}/tenrin/before-sign-in-screen"
file=noctalia/00-tenrin.toml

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
