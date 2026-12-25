#!/usr/bin/env bash
# Moves someone set up on Phase 1 (Tenrin's own shell) to the Noctalia desktop.
# Without it, their copy of the defaults still starts a shell the update has
# removed: no bar, and Super + Space does nothing.
#   1. Sets aside layer 2, the generated colours and the old wallpaper's
#      settings, in ~/.local/state/tenrin/before-noctalia. They're Tenrin's
#      files, kept so the move can be undone.
#   2. Points foot.ini and btop.conf at Noctalia's colours, changing only the
#      lines that named the old ones, so the user's own edits stay.
#   3. Lets tenrin-setup-user add everything new, and keeps the text size.
# The user's own custom files are never touched. Safe to run any number of
# times, and if it's cut off, running it again finishes the job.
set -euo pipefail

data="${XDG_DATA_HOME:-$HOME/.local/share}/tenrin"
config="${XDG_CONFIG_HOME:-$HOME/.config}"
state="${XDG_STATE_HOME:-$HOME/.local/state}/tenrin"
kept="$state/before-noctalia"

# set_aside <file or folder> <name in $kept>: never over an earlier copy.
set_aside() {
  [[ -e "$1" || -L "$1" ]] || return 0
  local to="$kept/$2"
  [[ ! -e "$to" && ! -L "$to" ]] || to="$to.$(date +%s%N)"
  mkdir -p "$(dirname "$to")"
  mv "$1" "$to"
  echo "set aside $1"
}

# keep_copy <file> <name in $kept>: the first copy is the one worth keeping.
keep_copy() {
  [[ ! -e "$kept/$2" ]] || return 0
  mkdir -p "$(dirname "$kept/$2")"
  cp -pL "$1" "$kept/$2"
}

# 1. Only Phase 1's layer 2 starts the old shell. It goes last, because it is
# what says there's still work to do.
if grep -qs '/usr/share/tenrin/shell' "$data/defaults/hypr/autostart.lua"; then
  set_aside "$data/current" current
  set_aside "$state/hyprpaper.conf" hyprpaper.conf
  set_aside "$data/defaults" defaults
fi

# 2. sed writes through a link (--follow-symlinks), for people who keep their
# settings in a dotfiles folder.
foot="$config/foot/foot.ini"
if grep -qsE '^include=.*/tenrin/current/theme/foot\.ini$' "$foot"; then
  keep_copy "$foot" foot.ini
  sed -i --follow-symlinks -E \
    's|^include=.*/tenrin/current/theme/foot\.ini$|include=~/.config/foot/themes/noctalia\ninclude=~/.local/share/tenrin/current/foot-text-size.ini|' "$foot"
  echo "updated $foot"
fi

btop="$config/btop/btop.conf"
if grep -qsE '^color_theme *= *"current"' "$btop"; then
  keep_copy "$btop" btop.conf
  sed -i --follow-symlinks -E 's|^color_theme *= *"current"|color_theme = "noctalia"|' "$btop"
  echo "updated $btop"
fi
link="$config/btop/themes/current.theme"
if [[ -L "$link" && "$(readlink "$link")" == */tenrin/current/theme/btop.theme ]]; then
  rm "$link"
  echo "removed $link"
fi

# 3. Adds only what is missing.
tenrin-setup-user

# A text size chosen before now goes in a file of its own for foot.
size="$(sed -n 's/^text_size=//p' "$state/appearance" 2>/dev/null || true)"
if [[ -n "$size" && ! -s "$data/current/foot-text-size.ini" ]]; then
  # A size Tenrin doesn't offer (edited by hand) isn't worth stopping for.
  if tenrin text-size "$size" --no-reload >/dev/null; then
    echo "kept the text size, $size"
  fi
fi

if [[ -d "$kept/defaults" && ! -e "$kept/told" ]]; then
  touch "$kept/told"
  echo "The new desktop is ready. Save your work and restart now to use it."
  echo "Your old settings are in $kept."
fi
