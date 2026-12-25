#!/usr/bin/env bash
# Moves someone from the Astronaut theme, which has gone, to Matte Black and its
# wallpaper. A theme or wallpaper they chose is left alone.
# Only layer 2 is replaced, never the user's own files, and what was there is
# kept in ~/.local/state/tenrin/before-matte-black. Safe to run any number of
# times.
set -euo pipefail

share="${TENRIN_SHARE_DIR:-/usr/share/tenrin}"
config="${XDG_CONFIG_HOME:-$HOME/.config}"
state="${XDG_STATE_HOME:-$HOME/.local/state}"
defaults="${XDG_DATA_HOME:-$HOME/.local/share}/tenrin/defaults"
kept="$state/tenrin/before-matte-black"
chosen="$state/noctalia/settings.toml"

# keep <file> <name>: the first copy is the one worth keeping.
keep() {
  [[ ! -e "$kept/$2" ]] || return 0
  mkdir -p "$(dirname "$kept/$2")"
  cp -p "$1" "$kept/$2"
}

# The theme's file first, so the settings below never name one that isn't there.
tenrin-setup-user

file=noctalia/00-tenrin.toml
if [[ -e "$defaults/$file" ]] && ! cmp -s "$share/defaults/$file" "$defaults/$file"; then
  keep "$defaults/$file" "$file"
  # Written beside it and moved, so nothing reads half a file.
  cp "$share/defaults/$file" "$defaults/$file.new"
  mv "$defaults/$file.new" "$defaults/$file"
  echo "updated $file"
fi

# Picked from the Command Bar, Astronaut and its picture are in Noctalia's own
# settings, which win over the defaults.
if [[ -f "$chosen" ]] && grep -qE '"Astronaut"|/astronaut\.jpg"' "$chosen"; then
  keep "$chosen" settings.toml
  sed -e 's/"Astronaut"/"Matte-Black"/' \
    -e "s|\"$share/wallpapers/astronaut\\.jpg\"|\"$share/wallpapers/dark-waters.webp\"|" \
    -e "s|\"[^\"]*/Pictures/Wallpapers/astronaut\\.jpg\"|\"$share/wallpapers/dark-waters.webp\"|" \
    "$chosen" >"$chosen.new"
  if cmp -s "$chosen" "$chosen.new"; then
    rm "$chosen.new"
  else
    mv "$chosen.new" "$chosen"
    echo "moved your theme to Matte Black"
  fi
fi

# The picker's pictures: Tenrin's link to the old one, then the new ones once.
pictures="$HOME/Pictures/Wallpapers"
if [[ -L "$pictures/astronaut.jpg" && "$(readlink "$pictures/astronaut.jpg")" == "$share/"* ]]; then
  rm "$pictures/astronaut.jpg"
  for picture in dark-waters.webp ship-at-sea.jpg dot-hands.webp; do
    if [[ -e "$share/wallpapers/$picture" && ! -e "$pictures/$picture" && ! -L "$pictures/$picture" ]]; then
      ln -s "$share/wallpapers/$picture" "$pictures/$picture"
    fi
  done
  echo "changed Tenrin's wallpapers"
fi

# The old theme's file, unless their own settings still ask for it.
old="$config/noctalia/palettes/Astronaut.json"
if [[ -L "$old" ]] && ! grep -qs 'Astronaut' "$config/noctalia/99-custom.toml"; then
  rm -f "$old" "$defaults/noctalia/palettes/Astronaut.json"
  echo "removed the Astronaut theme"
fi

# If the desktop is running, show it now, not at the next login.
if [[ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]]; then
  timeout 10 noctalia msg config-reload >/dev/null 2>&1 || true
  timeout 10 noctalia msg templates-apply >/dev/null 2>&1 || true
fi
