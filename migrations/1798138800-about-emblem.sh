#!/usr/bin/env bash
# About shows the emblem in outline. Replaces only Tenrin's own template (layer
# 2), keeps the old one in ~/.local/state/tenrin/before-about-emblem, and draws
# it in the current theme's colours. Safe to run any number of times.
set -euo pipefail

share="${TENRIN_SHARE_DIR:-/usr/share/tenrin}"
defaults="${XDG_DATA_HOME:-$HOME/.local/share}/tenrin/defaults"
kept="${XDG_STATE_HOME:-$HOME/.local/state}/tenrin/before-about-emblem"
file=noctalia/templates/about-mark.svg

[[ -e "$defaults/$file" ]] || exit 0
! cmp -s "$share/defaults/$file" "$defaults/$file" || exit 0
if [[ ! -e "$kept/$file" ]]; then
  mkdir -p "$(dirname "$kept/$file")"
  cp -p "$defaults/$file" "$kept/$file"
fi
cp "$share/defaults/$file" "$defaults/$file.new"
mv "$defaults/$file.new" "$defaults/$file"
echo "updated $file"

if [[ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]]; then
  timeout 10 noctalia msg templates-apply >/dev/null 2>&1 || true
fi
