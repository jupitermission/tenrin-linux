#!/usr/bin/env bash
# Tests the migrations in a throwaway home folder.
#
#   tests/migration-test.sh
#
# Needs `tenrin` on PATH. Uses this repo's config/ as the package data, so
# nothing is installed. Checks that:
#   - every migration's name follows the rule, and every one parses;
#   - 1797944283-noctalia-desktop.sh moves a Phase 1 user to the Noctalia
#     desktop: pending for them, layer 2 brought up to date, the old one set
#     aside, their own edits, custom files and text size kept, a run that was
#     cut off finished by the next one, and a second run changes nothing;
#   - the same migration changes nothing for someone already on Noctalia.
#   - 1797960310-wallpapers-and-sign-in.sh brings four defaults up to date
#     for someone on the first Noctalia desktop, keeps the old ones and the
#     user's own files, and a second run changes nothing.
# The Phase 1 home is made here by hand: this repository's history starts
# after Phase 1. The real packages are tried by tools/vm-session.sh
# --upgrade-from.
# Exits 1 on the first failure.
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

fail() {
  echo "FAIL: $*" >&2
  exit 1
}
pass() { echo "ok: $*"; }

fingerprint() {
  (cd "$HOME" && find . \( -type f -o -type l \) -print0 | sort -z |
    xargs -0 -I{} sh -c 'if [ -L "$1" ]; then printf "%s -> %s\n" "$1" "$(readlink "$1")"; else sha256sum "$1"; fi' _ {})
}

# Names and syntax.
shopt -s nullglob
migrations=("$repo"/migrations/*.sh)
shopt -u nullglob
for m in "${migrations[@]}"; do
  name="$(basename "$m")"
  [[ "$name" =~ ^[0-9]{10,}-[a-z0-9-]+\.sh$ ]] || fail "badly named migration $name"
  bash -n "$m" || fail "$name doesn't parse"
done
pass "every migration is well named and parses"

mkdir -p "$work/share" "$work/bin"
ln -s "$repo/config" "$work/share/defaults"
ln -s "$repo/assets/wallpapers" "$work/share/wallpapers"
ln -s "$repo/migrations" "$work/share/migrations"
ln -s "$repo/packages/tenrin-desktop/tenrin-setup-user" "$work/bin/tenrin-setup-user"
printf '# Arch default\n' >"$work/skel-bashrc"
export PATH="$work/bin:$PATH" TENRIN_SKEL_BASHRC="$work/skel-bashrc" TENRIN_SHARE_DIR="$work/share"
unset XDG_DATA_HOME XDG_CONFIG_HOME XDG_STATE_HOME XDG_CACHE_HOME HYPRLAND_INSTANCE_SIGNATURE

# phase_1_home <folder>: what Phase 1 left that matters here, and becomes HOME.
phase_1_home() {
  export HOME="$1"
  local data="$HOME/.local/share/tenrin" state="$HOME/.local/state/tenrin"
  mkdir -p "$data/defaults/hypr" "$data/defaults/foot" "$data/current/theme" "$state" \
    "$HOME/.config/hypr" "$HOME/.config/foot" "$HOME/.config/btop/themes" "$HOME/.config/bash"
  echo 'hl.exec_cmd("qs -p /usr/share/tenrin/shell")' >"$data/defaults/hypr/autostart.lua"
  echo 'bind("SUPER + SPACE", "Tenrin menu", hl.dsp.exec_cmd("qs"))' >"$data/defaults/hypr/keybinds.lua"
  echo '# old' >"$data/defaults/foot/defaults.ini"
  echo '-- old colours' >"$data/current/theme/hyprland.lua"
  echo '# old colours' >"$data/current/theme/btop.theme"
  echo 'preload = old' >"$state/hyprpaper.conf"
  printf 'mode=dark\ntext_size=12\n' >"$state/appearance"
  echo '1797805314-layout-pointer-and-foot-copy.sh' >"$state/migrations.done"
  cat >"$HOME/.config/foot/foot.ini" <<'INI'
# my own note
include=~/.local/share/tenrin/defaults/foot/defaults.ini
include=~/.local/share/tenrin/current/theme/foot.ini
include=~/.config/foot/custom.ini
INI
  printf 'color_theme = "current"\ntheme_background = true\nupdate_ms = 500\n' >"$HOME/.config/btop/btop.conf"
  ln -s "$data/current/theme/btop.theme" "$HOME/.config/btop/themes/current.theme"
  echo 'hl.config({ input = { kb_layout = "gb" } })' >"$HOME/.config/hypr/custom.lua"
  printf '[main]\npad=20x20\n' >"$HOME/.config/foot/custom.ini"
  echo 'alias ll="ls -l"' >"$HOME/.config/bash/custom.bash"
}
own_files() { (cd "$HOME/.config" && sha256sum hypr/custom.lua foot/custom.ini bash/custom.bash); }

# moved: the checks for a finished move, whichever way it got there.
moved() {
  local data="$HOME/.local/share/tenrin" kept="$HOME/.local/state/tenrin/before-noctalia"
  local file
  for file in hypr/autostart.lua hypr/keybinds.lua foot/defaults.ini noctalia/00-tenrin.toml; do
    cmp -s "$data/defaults/$file" "$repo/config/$file" || fail "layer 2's $file isn't today's"
  done
  grep -qF 'e68e0d' "$data/current/theme/hyprland.lua" || fail "Hyprland still has the old colours"
  [[ -L "$HOME/.config/noctalia/00-tenrin.toml" ]] || fail "Noctalia's settings weren't linked"
  grep -q 'usr/share/tenrin/shell' "$kept/defaults/hypr/autostart.lua" || fail "the old layer 2 wasn't kept"
  grep -q 'old colours' "$kept/current/theme/hyprland.lua" || fail "the old colours weren't kept"
  [[ -e "$kept/hyprpaper.conf" && ! -e "$HOME/.local/state/tenrin/hyprpaper.conf" ]] || fail "the old wallpaper settings weren't set aside"
  grep -qx 'color_theme = "current"' "$kept/btop.conf" || fail "btop's old settings weren't kept"
  grep -q 'current/theme/foot.ini' "$kept/foot.ini" || fail "foot's old settings weren't kept"

  # Each include, in the order later ones win.
  diff - <(grep '^include=' "$HOME/.config/foot/foot.ini") <<'INI' || fail "foot.ini loads the wrong files"
include=~/.local/share/tenrin/defaults/foot/defaults.ini
include=~/.config/foot/themes/noctalia
include=~/.local/share/tenrin/current/foot-text-size.ini
include=~/.config/foot/custom.ini
INI
  grep -qx '# my own note' "$HOME/.config/foot/foot.ini" || fail "an edit to foot.ini was lost"
  grep -qx 'color_theme = "noctalia"' "$HOME/.config/btop/btop.conf" || fail "btop still has the old colours"
  grep -qx 'update_ms = 500' "$HOME/.config/btop/btop.conf" || fail "btop's own settings were lost"
  [[ ! -L "$HOME/.config/btop/themes/current.theme" ]] || fail "btop's old link is still there"
  grep -qx 'font=JetBrains Mono:size=9' "$data/current/foot-text-size.ini" || fail "the text size wasn't kept"
}

phase_1_home "$work/home"
own_before="$(own_files)"
tenrin-setup-user >/dev/null # as at a login, before the migration has run
grep -q 1797944283 <<<"$(tenrin update --dry-run --skip-packages --no-restore-point 2>&1)" ||
  fail "the Noctalia migration isn't pending for a Phase 1 user"
tenrin update --skip-packages --no-restore-point >/dev/null 2>&1 || fail "tenrin update failed"
moved
[[ "$(own_files)" == "$own_before" ]] || fail "the user's own files were changed"
pass "a Phase 1 user moves to Noctalia, with their own files, edits and text size kept"

migration="$repo/migrations/1797944283-noctalia-desktop.sh"
before="$(fingerprint)"
[[ -z "$(bash "$migration")" ]] || fail "a second run of the Noctalia migration did something"
[[ "$(fingerprint)" == "$before" ]] || fail "a second run of the Noctalia migration changed something"
pass "a second run changes nothing"

# Cut off after the old layer 2 went, before anything new was written.
phase_1_home "$work/cut-off"
printf '#!/bin/sh\nexit 1\n' >"$work/broken"
chmod +x "$work/broken"
mkdir "$work/broken-bin"
ln -s "$work/broken" "$work/broken-bin/tenrin-setup-user"
! PATH="$work/broken-bin:$PATH" bash "$migration" >/dev/null || fail "a failed set-up was reported as fine"
bash "$migration" >/dev/null
moved
pass "a move that was cut off is finished by the next run"

export HOME="$work/new"
mkdir -p "$HOME"
tenrin-setup-user >/dev/null
before="$(fingerprint)"
[[ -z "$(bash "$migration")" ]] || fail "the migration did something to someone already on Noctalia"
[[ "$(fingerprint)" == "$before" ]] || fail "the migration changed someone already on Noctalia"
pass "someone already on Noctalia is left alone"

# Someone on the first Noctalia desktop, with its shorter defaults.
wallpapers="$repo/migrations/1797960310-wallpapers-and-sign-in.sh"
export HOME="$work/first-noctalia"
mkdir -p "$HOME"
tenrin-setup-user >/dev/null
layer="$HOME/.local/share/tenrin/defaults"
four=(hypr/keybinds.lua hypr/windowrules.lua noctalia/00-tenrin.toml noctalia/templates/about-mark.svg)
for file in "${four[@]}"; do echo 'the first one' >"$layer/$file"; done
echo '# mine' >>"$HOME/.config/hypr/custom.lua"
echo '# mine' >>"$HOME/.config/noctalia/99-custom.toml"
rm -r "$HOME/Pictures/Wallpapers"
sed -i '/wallpapers-and-sign-in/d' "$HOME/.local/state/tenrin/migrations.done"
own_before="$(cd "$HOME/.config" && sha256sum hypr/custom.lua noctalia/99-custom.toml)"
tenrin update --skip-packages --no-restore-point >/dev/null 2>&1 || fail "tenrin update failed on the first Noctalia desktop"
for file in "${four[@]}"; do
  cmp -s "$layer/$file" "$repo/config/$file" || fail "$file isn't today's"
  grep -qx 'the first one' "$HOME/.local/state/tenrin/before-wallhaven/$file" || fail "the old $file wasn't kept"
done
[[ -d "$HOME/Pictures/Wallpapers" ]] || fail "the wallpaper folder is missing"
[[ "$(cd "$HOME/.config" && sha256sum hypr/custom.lua noctalia/99-custom.toml)" == "$own_before" ]] || fail "the user's own files were changed"
before="$(fingerprint)"
[[ -z "$(bash "$wallpapers")" ]] || fail "a second run of the wallpaper migration did something"
[[ "$(fingerprint)" == "$before" ]] || fail "a second run of the wallpaper migration changed something"
pass "the first Noctalia desktop gets the wallpaper shortcuts and the rest, once"

# Someone on the Astronaut theme, which has gone. Two of them: one left the
# defaults alone, and one picked Nord and has settings of their own.
matte="$(echo "$repo"/migrations/*-matte-black.sh)"
for who in astronaut nord; do
  export HOME="$work/$who"
  mkdir -p "$HOME"
  tenrin-setup-user >/dev/null
  layer="$HOME/.local/share/tenrin/defaults"
  echo 'the first one' >"$layer/noctalia/00-tenrin.toml"
  echo '{}' >"$layer/noctalia/palettes/Astronaut.json"
  ln -s "$layer/noctalia/palettes/Astronaut.json" "$HOME/.config/noctalia/palettes/Astronaut.json"
  rm "$layer/noctalia/palettes/Matte-Black.json" "$HOME/.config/noctalia/palettes/Matte-Black.json" "$HOME/Pictures/Wallpapers/"*
  ln -s "$TENRIN_SHARE_DIR/wallpapers/astronaut.jpg" "$HOME/Pictures/Wallpapers/astronaut.jpg"
  echo '# mine' >>"$HOME/.config/noctalia/99-custom.toml"
  mkdir -p "$HOME/.local/state/noctalia"
  settings="$HOME/.local/state/noctalia/settings.toml"
  if [[ $who == nord ]]; then
    printf '[theme]\nsource = "builtin"\nbuiltin = "Nord"\n' >"$settings"
  else
    printf '[theme]\nsource = "custom"\ncustom_palette = "Astronaut"\n[wallpaper.default]\npath = "%s/wallpapers/astronaut.jpg"\n' "$TENRIN_SHARE_DIR" >"$settings"
  fi
  sed -i '/matte-black/d' "$HOME/.local/state/tenrin/migrations.done"
  own_before="$(sha256sum "$HOME/.config/noctalia/99-custom.toml")"
  settings_before="$(sha256sum "$settings")"
  tenrin update --skip-packages --no-restore-point >/dev/null 2>&1 || fail "tenrin update failed for $who"
  cmp -s "$layer/noctalia/00-tenrin.toml" "$repo/config/noctalia/00-tenrin.toml" || fail "Noctalia's settings aren't today's"
  grep -qx 'the first one' "$HOME/.local/state/tenrin/before-matte-black/noctalia/00-tenrin.toml" || fail "the old settings weren't kept"
  cmp -s "$HOME/.config/noctalia/palettes/Matte-Black.json" "$repo/config/noctalia/palettes/Matte-Black.json" || fail "the Matte Black theme is missing"
  [[ ! -L "$HOME/.config/noctalia/palettes/Astronaut.json" ]] || fail "the Astronaut theme is still there"
  [[ -L "$HOME/Pictures/Wallpapers/dark-waters.webp" && ! -L "$HOME/Pictures/Wallpapers/astronaut.jpg" ]] || fail "the wallpapers weren't changed"
  [[ "$(sha256sum "$HOME/.config/noctalia/99-custom.toml")" == "$own_before" ]] || fail "the user's own file was changed"
  if [[ $who == nord ]]; then
    [[ "$(sha256sum "$settings")" == "$settings_before" ]] || fail "a chosen theme was changed"
  else
    grep -qx 'custom_palette = "Matte-Black"' "$settings" || fail "someone who picked Astronaut wasn't moved"
    grep -q 'dark-waters.webp"' "$settings" || fail "someone who picked Astronaut's wallpaper wasn't moved"
  fi
  before="$(fingerprint)"
  [[ -z "$(bash "$matte")" && "$(fingerprint)" == "$before" ]] || fail "a second run of the Matte Black migration changed something"
done
pass "someone on Astronaut moves to Matte Black, once, and a chosen theme is kept"

# Someone on Noctalia's lock screen, from before Tenrin had its own.
lock="$(echo "$repo"/migrations/*-lock-screen.sh)"
export HOME="$work/old-lock"
mkdir -p "$HOME"
tenrin-setup-user >/dev/null
layer="$HOME/.local/share/tenrin/defaults"
changed=(noctalia/00-tenrin.toml hypr/keybinds.lua hypr/autostart.lua)
new=(hypr/hypridle.conf noctalia/templates/lock.conf noctalia/templates/lock-finger.svg)
for file in "${changed[@]}"; do echo 'the first one' >"$layer/$file"; done
for file in "${new[@]}"; do rm "$layer/$file"; done
rm "$HOME/.local/share/tenrin/current/theme/"lock*
echo '-- mine' >>"$HOME/.config/hypr/custom.lua"
sed -i '/lock-screen/d' "$HOME/.local/state/tenrin/migrations.done"
own_before="$(sha256sum "$HOME/.config/hypr/custom.lua")"
tenrin update --skip-packages --no-restore-point >/dev/null 2>&1 || fail "tenrin update failed on the old lock screen"
for file in "${changed[@]}" "${new[@]}"; do
  cmp -s "$layer/$file" "$repo/config/$file" || fail "$file isn't today's"
done
for file in "${changed[@]}"; do
  grep -qx 'the first one' "$HOME/.local/state/tenrin/before-lock-screen/$file" || fail "the old $file wasn't kept"
done
[[ -s "$HOME/.local/share/tenrin/current/theme/lock.conf" ]] || fail "the lock screen has no colours"
[[ "$(sha256sum "$HOME/.config/hypr/custom.lua")" == "$own_before" ]] || fail "the user's own settings were changed"
before="$(fingerprint)"
[[ -z "$(bash "$lock")" && "$(fingerprint)" == "$before" ]] || fail "a second run of the lock screen migration changed something"
pass "someone on the old lock screen gets the new one, once, and keeps their own settings"

# Someone from before Tenrin's drives symbol.
drives="$(echo "$repo"/migrations/*-drives.sh)"
export HOME="$work/old-bar"
mkdir -p "$HOME"
tenrin-setup-user >/dev/null
layer="$HOME/.local/share/tenrin/defaults"
echo 'the first one' >"$layer/noctalia/00-tenrin.toml"
printf '[bar.default]\nend = [ "clock" ]\n' >"$HOME/.config/noctalia/99-custom.toml"
sed -i '/-drives/d' "$HOME/.local/state/tenrin/migrations.done"
own_before="$(sha256sum "$HOME/.config/noctalia/99-custom.toml")"
tenrin update --skip-packages --no-restore-point >/dev/null 2>&1 || fail "tenrin update failed on the old bar"
cmp -s "$layer/noctalia/00-tenrin.toml" "$repo/config/noctalia/00-tenrin.toml" || fail "the bar isn't today's"
grep -qx 'the first one' "$HOME/.local/state/tenrin/before-drives/noctalia/00-tenrin.toml" || fail "the old bar wasn't kept"
[[ "$(sha256sum "$HOME/.config/noctalia/99-custom.toml")" == "$own_before" ]] || fail "the user's own bar was changed"
before="$(fingerprint)"
[[ -z "$(bash "$drives")" && "$(fingerprint)" == "$before" ]] || fail "a second run of the drives migration changed something"
pass "someone on the old bar gets the drives symbol, once, and keeps their own settings"

# Someone from before Tenrin's own calendar, controls and power menu.
menus="$(echo "$repo"/migrations/*-menus.sh)"
export HOME="$work/old-menus"
mkdir -p "$HOME"
tenrin-setup-user >/dev/null
layer="$HOME/.local/share/tenrin/defaults"
for file in noctalia/00-tenrin.toml hypr/keybinds.lua; do echo 'the first one' >"$layer/$file"; done
echo '-- mine' >>"$HOME/.config/hypr/custom.lua"
own_before="$(sha256sum "$HOME/.config/hypr/custom.lua")"
bash "$menus" >/dev/null || fail "the menus migration failed"
for file in noctalia/00-tenrin.toml hypr/keybinds.lua; do
  cmp -s "$layer/$file" "$repo/config/$file" || fail "$file isn't today's"
  grep -qx 'the first one' "$HOME/.local/state/tenrin/before-menus/$file" || fail "the old $file wasn't kept"
done
[[ "$(sha256sum "$HOME/.config/hypr/custom.lua")" == "$own_before" ]] || fail "the user's own settings were changed"
before="$(fingerprint)"
[[ -z "$(bash "$menus")" && "$(fingerprint)" == "$before" ]] || fail "a second run of the menus migration changed something"
pass "someone on the old menus gets the new ones, once, and keeps their own settings"

# --- the sign-in screen: the old one no longer gets the theme ------------------
signin="$(echo "$repo"/migrations/*-sign-in-screen.sh)"
export HOME="$work/old-signin"
mkdir -p "$HOME"
tenrin-setup-user >/dev/null
layer="$HOME/.local/share/tenrin/defaults"
file=noctalia/00-tenrin.toml
printf '\n[shell.greeter_sync]\nauto_sync = true\n' >>"$layer/$file"
echo '# mine' >>"$HOME/.config/noctalia/99-custom.toml"
sed -i '/sign-in-screen/d' "$HOME/.local/state/tenrin/migrations.done"
own_before="$(sha256sum "$HOME/.config/noctalia/99-custom.toml")"
tenrin update --skip-packages --no-restore-point >/dev/null 2>&1 || fail "tenrin update failed on the old sign-in screen"
cmp -s "$layer/$file" "$repo/config/$file" || fail "$file isn't today's"
grep -q greeter_sync "$HOME/.local/state/tenrin/before-sign-in-screen/$file" || fail "the old $file wasn't kept"
[[ "$(sha256sum "$HOME/.config/noctalia/99-custom.toml")" == "$own_before" ]] || fail "the user's own settings were changed"
before="$(fingerprint)"
[[ -z "$(bash "$signin")" && "$(fingerprint)" == "$before" ]] || fail "a second run of the sign-in migration changed something"
pass "someone with the old sign-in screen stops sending it the theme, and keeps their own settings"

# --- dragging windows: lifted where you hold them ------------------------------
drag="$(echo "$repo"/migrations/*-drag-windows.sh)"
export HOME="$work/old-drag"
mkdir -p "$HOME"
tenrin-setup-user >/dev/null
layer="$HOME/.local/share/tenrin/defaults"
file=hypr/input.lua
echo 'the first one' >"$layer/$file"
sed -i '/drag-windows/d' "$HOME/.local/state/tenrin/migrations.done"
tenrin update --skip-packages --no-restore-point >/dev/null 2>&1 || fail "tenrin update failed on the old window dragging"
cmp -s "$layer/$file" "$repo/config/$file" || fail "$file isn't today's"
grep -qx 'the first one' "$HOME/.local/state/tenrin/before-drag-windows/$file" || fail "the old $file wasn't kept"
before="$(fingerprint)"
[[ -z "$(bash "$drag")" && "$(fingerprint)" == "$before" ]] || fail "a second run of the window dragging migration changed something"
pass "someone on the old window dragging gets the new one, once"

# --- the pointer stays where you left it -----------------------------------------
pointer="$(echo "$repo"/migrations/*-pointer-stays.sh)"
export HOME="$work/old-pointer"
mkdir -p "$HOME"
tenrin-setup-user >/dev/null
layer="$HOME/.local/share/tenrin/defaults"
file=hypr/input.lua
echo 'the first one' >"$layer/$file"
echo 'hl.config({ cursor = { no_warps = false } })' >>"$HOME/.config/hypr/custom.lua"
sed -i '/pointer-stays/d' "$HOME/.local/state/tenrin/migrations.done"
own_before="$(sha256sum "$HOME/.config/hypr/custom.lua")"
tenrin update --skip-packages --no-restore-point >/dev/null 2>&1 || fail "tenrin update failed on the old pointer settings"
cmp -s "$layer/$file" "$repo/config/$file" || fail "$file isn't today's"
grep -qx 'the first one' "$HOME/.local/state/tenrin/before-pointer-stays/$file" || fail "the old $file wasn't kept"
[[ "$(sha256sum "$HOME/.config/hypr/custom.lua")" == "$own_before" ]] || fail "the user's own settings were changed"
before="$(fingerprint)"
[[ -z "$(bash "$pointer")" && "$(fingerprint)" == "$before" ]] || fail "a second run of the pointer migration changed something"
pass "someone whose pointer jumped gets the new default, once, and keeps their own settings"

# --- a readable network menu ---------------------------------------------------
nmtui="$(echo "$repo"/migrations/*-readable-nmtui.sh)"
export HOME="$work/old-nmtui"
mkdir -p "$HOME"
tenrin-setup-user >/dev/null
layer="$HOME/.local/share/tenrin/defaults"
file=hypr/env.lua
echo 'the first one' >"$layer/$file"
echo 'hl.env("NEWT_COLORS", "")' >>"$HOME/.config/hypr/custom.lua"
sed -i '/readable-nmtui/d' "$HOME/.local/state/tenrin/migrations.done"
own_before="$(sha256sum "$HOME/.config/hypr/custom.lua")"
tenrin update --skip-packages --no-restore-point >/dev/null 2>&1 || fail "tenrin update failed on the old network menu colours"
cmp -s "$layer/$file" "$repo/config/$file" || fail "$file isn't today's"
grep -qx 'the first one' "$HOME/.local/state/tenrin/before-readable-nmtui/$file" || fail "the old $file wasn't kept"
[[ "$(sha256sum "$HOME/.config/hypr/custom.lua")" == "$own_before" ]] || fail "the user's own settings were changed"
before="$(fingerprint)"
[[ -z "$(bash "$nmtui")" && "$(fingerprint)" == "$before" ]] || fail "a second run of the network menu migration changed something"
pass "someone with the old network menu colours gets the new ones, once, and keeps their own settings"

# --- starting up, and signing out, restarting and shutting down -----------------
leaving="$(echo "$repo"/migrations/*-start-up-and-leaving.sh)"
export HOME="$work/old-leaving"
mkdir -p "$HOME"
tenrin-setup-user >/dev/null
layer="$HOME/.local/share/tenrin/defaults"
files=(hypr/{autostart,keybinds,looknfeel,windowrules}.lua hypr/hypridle.conf noctalia/00-tenrin.toml
  noctalia/templates/tenrin-ui.json fastfetch/config.jsonc)
for file in "${files[@]}"; do echo 'the first one' >"$layer/$file"; done
echo '-- mine' >>"$HOME/.config/hypr/custom.lua"
echo '# mine' >>"$HOME/.config/noctalia/99-custom.toml"
sed -i '/start-up-and-leaving/d' "$HOME/.local/state/tenrin/migrations.done"
own_before="$(sha256sum "$HOME/.config/hypr/custom.lua" "$HOME/.config/noctalia/99-custom.toml")"
tenrin update --skip-packages --no-restore-point >/dev/null 2>&1 || fail "tenrin update failed on the old start-up settings"
for file in "${files[@]}"; do
  cmp -s "$layer/$file" "$repo/config/$file" || fail "$file isn't today's"
  grep -qx 'the first one' "$HOME/.local/state/tenrin/before-start-up-and-leaving/$file" || fail "the old $file wasn't kept"
done
[[ "$(sha256sum "$HOME/.config/hypr/custom.lua" "$HOME/.config/noctalia/99-custom.toml")" == "$own_before" ]] ||
  fail "the user's own settings were changed"
before="$(fingerprint)"
[[ -z "$(bash "$leaving")" && "$(fingerprint)" == "$before" ]] || fail "a second run of the start-up migration changed something"
pass "someone on the old start-up and power button gets the new ones, once, and keeps their own settings"

# --- lock when the lid closes: update hypridle.conf and restart Hypridle ------
lid="$(echo "$repo"/migrations/*-lock-on-lid-close.sh)"
export HOME="$work/old-lid"
mkdir -p "$HOME"
tenrin-setup-user >/dev/null
layer="$HOME/.local/share/tenrin/defaults"
file=hypr/hypridle.conf
printf 'general {\n    lock_cmd = noctalia msg session lock\n    before_sleep_cmd = noctalia msg session lock\n}\n' >"$layer/$file"
echo '-- mine' >>"$HOME/.config/hypr/custom.lua"
sed -i '/lock-on-lid-close/d' "$HOME/.local/state/tenrin/migrations.done"
own_before="$(sha256sum "$HOME/.config/hypr/custom.lua")"
tenrin update --skip-packages --no-restore-point >/dev/null 2>&1 || fail "tenrin update failed on the old hypridle.conf"
cmp -s "$layer/$file" "$repo/config/$file" || fail "$file isn't today's"
grep -q 'noctalia msg session lock' "$HOME/.local/state/tenrin/before-lock-on-lid-close/$file" || fail "the old $file wasn't kept"
[[ "$(sha256sum "$HOME/.config/hypr/custom.lua")" == "$own_before" ]] || fail "the user's own settings were changed"
before="$(fingerprint)"
[[ -z "$(bash "$lid")" && "$(fingerprint)" == "$before" ]] || fail "a second run of the lid-close migration changed something"
pass "someone with an old hypridle.conf gets the new one, once, and keeps their own settings"

# Live-session restart check (only when no real hypridle is running for this user,
# so running migration-test.sh on a real desktop never kills the desktop's hypridle).
live_hypridle_pid() {
  local pid state
  for pid in $(pgrep -u "$(id -u)" -x hypridle 2>/dev/null || true); do
    state="$(awk '/^State:/ { print $2; exit }' "/proc/$pid/status" 2>/dev/null || true)"
    if [[ -n "$state" && "$state" != Z ]]; then
      printf '%s\n' "$pid"
      return 0
    fi
  done
}
if [[ -z "$(live_hypridle_pid)" ]]; then
  mkdir -p "$work/mock-bin"
  cat >"$work/mock-bin/hypridle" <<'MOCK'
#!/usr/bin/bash
printf '%s %s\n' "$$" "$*" >>"${MOCK_HYPRIDLE_LOG:?}"
child=""
trap '[[ -n "$child" ]] && kill "$child" 2>/dev/null || true; exit 0' TERM INT
sleep 60 &
child=$!
wait "$child"
MOCK
  chmod +x "$work/mock-bin/hypridle"
  trap 'pkill -u "$(id -u)" -x hypridle 2>/dev/null || true; rm -rf "$work"' EXIT

  export HOME="$work/live-lid"
  mkdir -p "$HOME"
  tenrin-setup-user >/dev/null
  layer="$HOME/.local/share/tenrin/defaults"
  printf 'general {\n    lock_cmd = noctalia msg session lock\n}\n' >"$layer/$file"
  export MOCK_HYPRIDLE_LOG="$work/mock-hypridle.log"
  : >"$MOCK_HYPRIDLE_LOG"

  # Start a mock hypridle as if the desktop started before the update.
  PATH="$work/mock-bin:$PATH" setsid -f hypridle --quiet --config "$layer/$file" </dev/null >/dev/null 2>&1
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    [[ -n "$(live_hypridle_pid)" ]] && break
    sleep 0.05
  done
  old_pid="$(live_hypridle_pid)"
  [[ -n "$old_pid" ]] || fail "mock hypridle failed to start"

  # 1. Outdated hypridle.conf: replaces it and restarts hypridle.
  PATH="$work/mock-bin:$PATH" HYPRLAND_INSTANCE_SIGNATURE=test bash "$lid" >/dev/null
  cmp -s "$layer/$file" "$repo/config/$file" || fail "live lid migration didn't update $file"
  new_pid="$(live_hypridle_pid)"
  [[ -n "$new_pid" && "$new_pid" != "$old_pid" ]] || fail "live lid migration didn't restart hypridle"

  # 2. Second run while already current: prints nothing and keeps the same PID.
  out="$(PATH="$work/mock-bin:$PATH" HYPRLAND_INSTANCE_SIGNATURE=test bash "$lid")"
  [[ -z "$out" ]] || fail "second live lid migration run printed: $out"
  [[ "$(live_hypridle_pid)" == "$new_pid" ]] || fail "second live lid migration run restarted hypridle"

  # 3. File already replaced on disk by an earlier migration, but hypridle is older:
  #    must still restart hypridle.
  sleep 0.05
  cp "$repo/config/$file" "$layer/$file.new"
  mv "$layer/$file.new" "$layer/$file"
  PATH="$work/mock-bin:$PATH" HYPRLAND_INSTANCE_SIGNATURE=test bash "$lid" >/dev/null
  newest_pid="$(live_hypridle_pid)"
  [[ -n "$newest_pid" && "$newest_pid" != "$new_pid" ]] || fail "live lid migration didn't restart stale hypridle"

  pkill -u "$(id -u)" -x hypridle 2>/dev/null || true
  pass "on a running desktop, the lid-close migration restarts outdated or stale hypridle, once"
fi

echo "ALL PASSED"
