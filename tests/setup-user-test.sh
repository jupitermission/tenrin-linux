#!/usr/bin/env bash
# Tests tenrin-setup-user and the default configs in a throwaway home folder.
#
#   tests/setup-user-test.sh
#
# Needs `tenrin` on PATH. Uses this repo's config/ as the package
# data, so nothing is installed. Checks that:
#   - the first run sets everything up (leaving out the repo's .gitkeep files
#     and config/README.md), and a second run changes nothing;
#   - a new user has every shipped migration recorded as done, so their
#     first tenrin update runs none;
#   - a line in the user's own custom.lua survives a switch of mode and a rerun;
#   - a chosen mode isn't reset by a rerun;
#   - ~/.bashrc is replaced only when missing or Arch's untouched default, and
#     starts Starship where it's installed;
#   - a swapped About logo (~/.config/tenrin/branding/about.txt) survives a rerun,
#     and a deleted one comes back (the rerun at the next login), so About
#     never falls back to the logo fastfetch would detect;
#   - btop's own settings survive a rerun, and btop draws both modes in its
#     own colours, where btop is installed;
#   - Hyprland, foot, Neovim and fastfetch accept the configs, where they're
#     installed, About shows foot's real font, and tenrin-about sizes About
#     to fit.
#   - nothing of the old screensaver's is set up.
#   - a new user gets a keyring that opens by itself, and one that's already
#     there is left alone.
# Exits 1 on the first failure.
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"

# Neovim's tree-sitter downloads and builds parsers in processes of its own,
# which can outlive `nvim --headless ... qa!` and keep writing under
# ~/.cache/nvim while the folder is being deleted ("Directory not empty").
# So stop anything still running with the throwaway home, then retry the
# delete for a few seconds. Read from /proc, as procps may not be installed.
# A folder that still won't go fails the run: something was left behind.
cleanup() {
  local proc pid environ
  if [[ -n ${editor_pid:-} ]]; then
    kill -TERM -- "-$editor_pid" 2>/dev/null || true
    wait "$editor_pid" 2>/dev/null || true
  fi
  for proc in /proc/[0-9]*; do
    pid="${proc#/proc/}"
    [[ "$pid" == "$$" || "$pid" == "$BASHPID" ]] && continue
    # Other users' processes, and ones that have just ended, can't be read.
    environ="$({ tr '\0' '\n' <"$proc/environ"; } 2>/dev/null)" || continue
    if grep -qxF "HOME=$work/home" <<<"$environ"; then
      kill "$pid" 2>/dev/null || true
    fi
  done
  for _ in 1 2 3 4 5; do
    rm -rf "$work" 2>/dev/null && return 0
    sleep 1
  done
  rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP

# Bash can interrupt wait immediately. Give Neovim its own process group
# so stopping this test also stops its helpers. Bound a stalled plugin run.
run_editor() {
  local status=0
  timeout -k 5s 10m nvim --headless "$@" >"$work/editor.log" 2>&1 &
  editor_pid=$!
  wait "$editor_pid" || status=$?
  editor_pid=
  editor_output="$(<"$work/editor.log")"
  return "$status"
}

mkdir -p "$work/share" "$work/home"
ln -s "$repo/config" "$work/share/defaults"
ln -s "$repo/assets/wallpapers" "$work/share/wallpapers"
ln -s "$repo/migrations" "$work/share/migrations"

printf '# Arch default\n[[ $- != *i* ]] && return\n' >"$work/skel-bashrc"
export HOME="$work/home" TENRIN_SHARE_DIR="$work/share" TENRIN_SKEL_BASHRC="$work/skel-bashrc"
unset XDG_DATA_HOME XDG_CONFIG_HOME XDG_STATE_HOME XDG_CACHE_HOME HYPRLAND_INSTANCE_SIGNATURE
setup="$repo/packages/tenrin-desktop/tenrin-setup-user"

fail() {
  echo "FAIL: $*" >&2
  exit 1
}
pass() { echo "ok: $*"; }

# A fingerprint of every file in the home folder: path and contents.
fingerprint() {
  (cd "$HOME" && find . -type f -print0 | sort -z | xargs -0 sha256sum)
}

"$setup" >/dev/null
for f in .config/hypr/hyprland.lua .config/foot/foot.ini .config/nvim/init.lua \
  .config/hypr/custom.lua .config/foot/custom.ini .config/nvim/lua/custom.lua \
  .config/bash/custom.bash .config/noctalia/00-tenrin.toml .config/noctalia/99-custom.toml \
  .config/tenrin/commandbar/commands \
  .config/gtk-3.0/settings.ini .config/gtk-4.0/settings.ini \
  .config/qt6ct/qt6ct.conf .config/foot/themes/noctalia \
  .config/btop/btop.conf .config/btop/themes/noctalia.theme .config/flea/colors.toml \
  .bashrc .local/share/tenrin/defaults/hypr/keybinds.lua \
  .local/share/tenrin/defaults/noctalia/00-tenrin.toml \
  .local/share/tenrin/defaults/starship/starship.toml \
  .local/share/tenrin/current/foot-text-size.ini \
  .local/share/tenrin/current/theme/hyprland.lua \
  .local/share/tenrin/current/theme/nvim/colors/tenrin.lua \
  .local/share/tenrin/current/theme/tenrin-ui.json \
  .local/share/tenrin/current/theme/about-mark.svg \
  .local/share/tenrin/current/theme/lock.conf \
  .local/share/tenrin/current/theme/lock-finger.svg \
  .local/share/tenrin/current/theme/capture.env \
  .local/share/tenrin/current/theme/satty.toml \
  .local/share/tenrin/current/theme/satty.css \
  .config/satty/overrides.css \
  .config/tenrin/branding/about.txt; do
  [[ -e "$HOME/$f" ]] || fail "first run didn't create $f"
done
[[ -z "$(find "$HOME" -name 'screensaver*')" ]] || fail "first run set up the old screensaver"
grep -qF 'custom_palette = "Matte-Black"' "$HOME/.config/noctalia/00-tenrin.toml" || fail "Noctalia default isn't the Matte Black theme"
grep -qF 'thickness = 30' "$HOME/.config/noctalia/00-tenrin.toml" || fail "Noctalia bar isn't slim 30 px"
grep -qF 'corner_radius_scale = 0.0' "$HOME/.config/noctalia/00-tenrin.toml" || fail "Noctalia corners aren't sharp square"
[[ -d "$HOME/Pictures/Wallpapers" ]] || fail "no folder for wallpapers"
cmp -s "$repo/config/noctalia/palettes/Matte-Black.json" "$HOME/.config/noctalia/palettes/Matte-Black.json" || fail "Noctalia can't find the Matte Black theme"
[[ -e "$HOME/Pictures/Wallpapers/dark-waters.webp" ]] || fail "Tenrin's wallpaper isn't in the picker"
grep -qF 'noctalia/wallhaven' "$HOME/.config/noctalia/00-tenrin.toml" || fail "Noctalia Wallhaven plugin isn't enabled"
grep -qF 'tenrin/bar-toggles' "$HOME/.config/noctalia/00-tenrin.toml" || fail "Noctalia bar-toggles plugin isn't enabled"
grep -qF 'tenrin/drives:bar' "$HOME/.config/noctalia/00-tenrin.toml" || fail "the drives symbol isn't on the bar"
grep -qF 'panel-toggle tenrin/menus:calendar' "$HOME/.config/noctalia/00-tenrin.toml" || fail "the clock doesn't open Tenrin's calendar"
grep -qF 'exec tenrin-commandbar toggle' "$HOME/.config/noctalia/00-tenrin.toml" || fail "the emblem isn't wired to tenrin-commandbar toggle"
grep -qF 'background=121212' "$HOME/.config/foot/themes/noctalia" || fail "foot seed isn't the Matte Black theme"
grep -qF '"window": "#121212"' "$HOME/.local/share/tenrin/current/theme/tenrin-ui.json" || fail "tenrin-ui seed isn't the Matte Black theme"
grep -qF '"surfaceLow": "#181818"' "$HOME/.local/share/tenrin/current/theme/tenrin-ui.json" || fail "tenrin-ui seed missing surfaceLow"
grep -qF 'SLURP_BORDER="#e68e0dff"' "$HOME/.local/share/tenrin/current/theme/capture.env" || fail "capture.env seed isn't the Matte Black theme"
grep -qF 'corner-radius = 0' "$HOME/.local/share/tenrin/current/theme/satty.toml" || fail "satty.toml seed missing square corners"
grep -qF 'satty.css' "$HOME/.config/satty/overrides.css" || fail "satty overrides.css missing theme import"
for flea_key in 'background = "#121212"' 'dark_background = "#181818"' 'accent = "#e68e0d"' 'selection = "#513710"' 'red = "#d35f5f"' 'orange = "#ffd54f"' 'green = "#8fae6b"'; do
  grep -qF "$flea_key" "$HOME/.config/flea/colors.toml" || fail "flea colors.toml seed missing: $flea_key"
done
[[ ! -s "$HOME/.config/hypr/custom.lua" ]] || fail "custom.lua isn't empty"
[[ ! -s "$HOME/.config/noctalia/99-custom.toml" ]] || fail "noctalia/99-custom.toml isn't empty"
[[ -L "$HOME/.config/noctalia/00-tenrin.toml" ]] || fail "noctalia/00-tenrin.toml isn't a link"
leftovers="$(find "$HOME/.local/share/tenrin/defaults" -name .gitkeep -o -name README.md)"
[[ -z "$leftovers" ]] || fail "repo notes copied to layer 2: $leftovers"
pass "first run sets everything up"

# A new user's keyring opens without a password, and only they can read it.
# A keyring that's already there, or a user set up before, is left alone.
rings="$HOME/.local/share/keyrings"
[[ "$(cat "$rings/default")" == Default_keyring ]] || fail "the new keyring isn't the default one"
grep -qx '\[keyring\]' "$rings/Default_keyring.keyring" || fail "a new user has no keyring"
[[ "$(stat -c %a "$rings" "$rings/default" "$rings/Default_keyring.keyring" | tr '\n' ' ')" == "700 600 600 " ]] ||
  fail "other people can read the new keyring"
own="$work/own-keyring"
mkdir -p "$own/.local/share/keyrings"
echo mine >"$own/.local/share/keyrings/login.keyring"
HOME="$own" "$setup" >/dev/null
[[ "$(ls "$own/.local/share/keyrings")" == login.keyring && "$(cat "$own/.local/share/keyrings/login.keyring")" == mine ]] ||
  fail "a keyring that was already there changed"
rm -rf "$own/.local/share/keyrings"
HOME="$own" "$setup" >/dev/null
[[ ! -e "$own/.local/share/keyrings" ]] || fail "someone set up before was given a keyring"
pass "a new user gets a keyring that opens by itself, and nobody else's changes"

# A new user's copy is already up to date: every shipped migration is
# recorded as done, and tenrin update would run none of them.
diff <(find "$repo/migrations" -maxdepth 1 -type f -name '*.sh' -printf '%f\n' | sort) "$HOME/.local/state/tenrin/migrations.done" >/dev/null ||
  fail "the new user's migrations.done doesn't list every shipped migration"
pending="$(tenrin update --dry-run --skip-packages --no-restore-point 2>&1)"
! grep -q '\.sh' <<<"$pending" || fail "a new user would run old migrations: $pending"
pass "a new user has every shipped migration recorded as done"

before="$(fingerprint)"
"$setup" >/dev/null
[[ "$(fingerprint)" == "$before" ]] || fail "second run changed files"
[[ -z "$("$setup")" ]] || fail "second run reported changes"
pass "second run changes nothing"

line='hl.config({ general = { gaps_out = 20 } }) -- mine'
echo "$line" >>"$HOME/.config/hypr/custom.lua"
noctalia_line='[weather]'$'\n''enabled = true'
printf '%s\n' "$noctalia_line" >>"$HOME/.config/noctalia/99-custom.toml"
tenrin text-size 14 --no-reload >/dev/null
"$setup" >/dev/null
grep -qxF "$line" "$HOME/.config/hypr/custom.lua" || fail "custom.lua lost the user's line"
grep -qxF "enabled = true" "$HOME/.config/noctalia/99-custom.toml" || fail "noctalia/99-custom.toml lost the user's line"
[[ "$(tenrin text-size)" == 14 ]] || fail "a rerun reset the chosen text size"
pass "custom.lua, noctalia/99-custom.toml and text size survive a rerun"
tenrin text-size 16 --no-reload >/dev/null

# The brand files are the user's once written: a swapped logo survives a rerun.
# Noctalia's key: private, the right shape, kept by a rerun, and never given to
# someone whose history is already locked with the keyring's.
key="$HOME/.local/state/noctalia/storage.key"
storage="$HOME/.config/noctalia/10-tenrin-storage.toml"
[[ "$(stat -c %a "$key")" == 600 ]] || fail "Noctalia's key isn't private"
grep -qxE '[0-9a-f]{64}' "$key" || fail "Noctalia's key isn't 64 hexadecimal characters"
grep -qxF "key_file = \"$key\"" "$storage" || fail "Noctalia isn't told where its key is"
before="$(sha256sum "$key" "$storage")"
"$setup" >/dev/null
[[ "$(sha256sum "$key" "$storage")" == "$before" ]] || fail "a rerun changed Noctalia's key"
mv "$storage" "$key" "$work/"
: >"$HOME/.local/state/noctalia/clipboard_history.enc"
"$setup" >/dev/null
[[ ! -e "$storage" && ! -e "$key" ]] || fail "a history locked with the keyring's key was given another"
rm "$HOME/.local/state/noctalia/clipboard_history.enc"
mv "$work/10-tenrin-storage.toml" "$storage"
mv "$work/storage.key" "$key"
pass "a new user's Noctalia has a private key of its own, and an old one keeps the keyring's"

echo "my logo" >"$HOME/.config/tenrin/branding/about.txt"
"$setup" >/dev/null
[[ "$(cat "$HOME/.config/tenrin/branding/about.txt")" == "my logo" ]] ||
  fail "a rerun replaced the user's own about.txt"
cp "$repo/config/branding/about.txt" "$HOME/.config/tenrin/branding/about.txt"
pass "a swapped About logo survives a rerun"

# A deleted logo comes back on the next run (tenrin-setup-user.service runs it
# at every login), the brand's own copy, not fastfetch's detected logo.
rm "$HOME/.config/tenrin/branding/about.txt"
"$setup" >/dev/null
cmp -s "$repo/config/branding/about.txt" "$HOME/.config/tenrin/branding/about.txt" ||
  fail "a rerun didn't bring back a deleted about.txt"
pass "a deleted About logo comes back on the next run"

# btop rewrites its own settings, so they're the user's once written.
echo 'color_theme = "mine"' >"$HOME/.config/btop/btop.conf"
"$setup" >/dev/null
[[ "$(cat "$HOME/.config/btop/btop.conf")" == 'color_theme = "mine"' ]] ||
  fail "a rerun replaced the user's own btop.conf"
cp "$repo/config/btop/btop.conf" "$HOME/.config/btop/btop.conf"
pass "btop's own settings survive a rerun"

# btop has no config check, so run it for a moment in a pretend terminal and
# look for the theme's background colour in what it draws.
if command -v btop >/dev/null && command -v script >/dev/null; then
  bg="$(sed -n 's/^theme\[main_bg\]="#\(.*\)"$/\1/p' \
    "$HOME/.config/btop/themes/noctalia.theme")"
  rgb="$((16#${bg:0:2}));$((16#${bg:2:2}));$((16#${bg:4:2}))"
  timeout 3 script -qfec "stty cols 120 rows 40; btop" /dev/null \
    >"$work/btop.out" 2>&1 </dev/null || true
  grep -q "48;2;$rgb" "$work/btop.out" || fail "btop didn't draw the Matte Black theme's colours"
  pass "btop draws the Matte Black theme in Noctalia's colours"
else
  echo "skipped: btop or script not installed"
fi

# ~/.bashrc: replaced when it's Arch's default, left alone when it's the user's.
mkdir -p "$work/home-skel" "$work/home-own"
cp "$work/skel-bashrc" "$work/home-skel/.bashrc"
HOME="$work/home-skel" "$setup" >/dev/null
cmp -s "$work/home-skel/.bashrc" "$repo/config/bash/bashrc" ||
  fail "Arch's default ~/.bashrc wasn't replaced"
own='alias ll="ls -l" # mine'
echo "$own" >"$work/home-own/.bashrc"
note="$(HOME="$work/home-own" "$setup" 2>&1 >/dev/null)"
[[ "$(cat "$work/home-own/.bashrc")" == "$own" ]] || fail "the user's own ~/.bashrc was changed"
grep -q "left .*bashrc alone" <<<"$note" || fail "no note for a ~/.bashrc left alone: $note"
pass "only Arch's default ~/.bashrc is replaced"

if command -v starship >/dev/null; then
  shell="$(bash -ic 'echo "$STARSHIP_SHELL"' 2>/dev/null)"
  [[ "$shell" == bash ]] || fail "Tenrin's ~/.bashrc didn't start Starship"
  pass "Tenrin's ~/.bashrc starts Starship"
else
  echo "skipped: Starship not installed"
fi

if command -v zoxide >/dev/null; then
  [[ "$(bash -ic 'type -t z; type -t cd' 2>/dev/null)" == $'function\nfunction' ]] ||
    fail "Tenrin's ~/.bashrc didn't set up zoxide and its cd"
  pass "Tenrin's ~/.bashrc sets up zoxide and its cd"
else
  echo "skipped: zoxide not installed"
fi

if command -v Hyprland >/dev/null; then
  # Hyprland won't start without a runtime folder, which a real login always
  # has and a bare container doesn't: give it a private one.
  if [[ -z "${XDG_RUNTIME_DIR:-}" ]]; then
    export XDG_RUNTIME_DIR="$work/runtime"
    mkdir -m 700 "$XDG_RUNTIME_DIR"
  fi
  out="$(Hyprland --verify-config -c "$HOME/.config/hypr/hyprland.lua" 2>&1)" || true
  grep -q '^config ok' <<<"$out" || fail "Hyprland rejects the config: $out"
  pass "Hyprland accepts the config"
else
  echo "skipped: Hyprland not installed"
fi

if command -v foot >/dev/null; then
  # The colours' foot.ini comes in through an include, so this checks it too.
  out="$(foot --check-config --config="$HOME/.config/foot/foot.ini" 2>&1)" ||
    fail "foot rejects the config: $out"
  [[ -z "$out" ]] || fail "foot warns about the config: $out"
  pass "foot accepts the config and the colours"
else
  echo "skipped: foot not installed"
fi

if command -v noctalia >/dev/null; then
  out="$(noctalia config validate "$HOME/.config/noctalia" 2>&1)" ||
    fail "noctalia rejects the config: $out"
  pass "noctalia accepts the config"
else
  echo "skipped: noctalia not installed"
fi

if command -v nvim >/dev/null; then
  # LazyVim: the first start downloads the plugins (needs internet), at the
  # versions in lazy-lock.json. A plugin file of the user's own is picked up.
  # NVIM_PLUGIN_CACHE=<dir>: plugins kept from an earlier run. Each is still
  # checked against its pinned version below.
  plugins="$HOME/.local/share/nvim/lazy"
  if [[ -n "${NVIM_PLUGIN_CACHE:-}" ]]; then
    mkdir -p "$plugins"
    cp -a "$NVIM_PLUGIN_CACHE/." "$plugins/"
  fi
  mkdir -p "$HOME/.config/nvim/lua/plugins" "$HOME/mine"
  printf 'return { { dir = vim.env.HOME .. "/mine", name = "mine", config = function() vim.g.mine = 1 end } }\n' \
    >"$HOME/.config/nvim/lua/plugins/mine.lua"
  run_editor '+Lazy! restore' -c 'qa!' ||
    fail "Neovim's first start failed: $editor_output"
  lock="$HOME/.local/share/tenrin/defaults/nvim/lazy-lock.json"
  while IFS=$'\t' read -r name commit; do
    got="$(git -C "$HOME/.local/share/nvim/lazy/$name" rev-parse HEAD 2>/dev/null)" ||
      fail "Neovim plugin $name wasn't installed"
    [[ "$got" == "$commit" ]] || fail "Neovim plugin $name is at $got, not the pinned $commit"
  done < <(jq -r 'to_entries[] | "\(.key)\t\(.value.commit)"' "$lock")
  pass "Neovim installs LazyVim's plugins at the pinned versions"
  if [[ -n "${NVIM_PLUGIN_CACHE:-}" ]]; then
    # Only now that every version was right.
    find "$NVIM_PLUGIN_CACHE" -mindepth 1 -delete
    cp -a "$plugins/." "$NVIM_PLUGIN_CACHE/"
  fi

  run_editor -c 'lua io.stdout:write((vim.g.colors_name or "none") .. " " .. tostring(vim.g.mine))' -c 'qa!'
  [[ "$editor_output" == "tenrin 1" ]] || fail "Neovim didn't load the tenrin colours and the user's plugin: $editor_output"
  pass "Neovim loads the tenrin colours and the user's own plugins"

  # Live: rewrite tenrin.lua as Noctalia's template engine does; Neovim's
  # background must follow live.
  live="$work/live.lua"
  nvim_theme="$HOME/.local/share/tenrin/current/theme/nvim/colors/tenrin.lua"
  cp "$nvim_theme" "$work/tenrin.lua.orig"
  cat >"$live" <<'LUA'
local before = vim.api.nvim_get_hl(0, { name = "Normal" }).bg
local path = (vim.env.XDG_DATA_HOME or (vim.env.HOME .. "/.local/share"))
  .. "/tenrin/current/theme/nvim/colors/tenrin.lua"
local f = assert(io.open(path, "r"))
local text = f:read("*a")
f:close()
text = text:gsub('vim%.o%.background = "dark"', 'vim.o.background = "light"')
text = text:gsub('#121212', '#f5f5f5')
local tmp = path .. ".tmp"
local out = assert(io.open(tmp, "w"))
out:write(text)
out:close()
assert(os.rename(tmp, path))
vim.defer_fn(function()
  local after = vim.api.nvim_get_hl(0, { name = "Normal" }).bg
  io.stdout:write(before ~= after and vim.o.background == "light" and "followed" or "stayed")
  vim.cmd("qa!")
end, 1500)
LUA
  run_editor -c "luafile $live"
  mv "$work/tenrin.lua.orig" "$nvim_theme"
  [[ "$editor_output" == followed ]] || fail "Neovim didn't follow a theme update: $editor_output"
  pass "Neovim follows a Noctalia theme update live"
  rm -rf "$HOME/.config/nvim/lua/plugins/mine.lua" "$HOME/mine"
else
  echo "skipped: Neovim not installed"
fi

if command -v fastfetch >/dev/null; then
  # Not --pipe: piped, fastfetch leaves the logo out. Colour codes stripped.
  out="$(PATH="$repo/packages/tenrin-desktop:$PATH" \
    fastfetch -c "$repo/config/fastfetch/config.jsonc" --pipe false 2>&1 |
    sed 's/\x1b\[[0-9;]*[A-Za-z]//g')"
  top="$(head -n 1 "$repo/config/branding/about.txt" | sed 's/\$[0-9]//g')"
  grep -qF "$top" <<<"$out" || fail "fastfetch didn't show the user's about.txt: $out"
  grep -q "THIS COMPUTER" <<<"$out" || fail "fastfetch didn't show About's groups: $out"
  ! grep -qi "error" <<<"$out" || fail "fastfetch reported an error: $out"
  grep -qF "JetBrains Mono, 12 pt" <<<"$out" ||
    fail "About didn't show foot's font from the included defaults: $out"
  pass "fastfetch shows the name, About's groups and foot's font"
  # tenrin-about sizes its window to fit: at least the mark's 36 columns, its
  # padding and a label column with a value beside it, and the mark's 16 rows
  # plus a spare. fastfetch finds Tenrin's config as it will on Tenrin.
  mkdir -p "$work/xdg/fastfetch"
  ln -s "$repo/config/fastfetch/config.jsonc" "$work/xdg/fastfetch/config.jsonc"
  read -r width height < <(XDG_CONFIG_DIRS="$work/xdg" "$repo/packages/tenrin-desktop/tenrin-about" --size)
  ((width >= 36 + 6 + 15 + 10 && height >= 16 + 2)) ||
    fail "tenrin-about would open too small: $width x $height"
  pass "tenrin-about sizes About to fit ($width x $height)"

  # --colours is six dots, each in its own colour, and nothing else.
  said="$("$repo/packages/tenrin-desktop/tenrin-about" --colours)"
  [[ "$(printf '%s' "$said" | sed 's/\x1b\[[0-9;]*m//g')" == "● ● ● ● ● ●" ]] || fail "tenrin-about --colours said '$said'"
  [[ "$(grep -oE '\[3[1-6]m' <<<"$said" | sort -u | wc -l)" == 6 ]] || fail "tenrin-about --colours repeats a colour"
  pass "tenrin-about --colours shows the theme's colours"

  # --font follows foot's include= lines in order, and a later font wins,
  # as in foot: here the user's custom.ini changes the size.
  cp "$HOME/.config/foot/custom.ini" "$work/custom.ini.saved"
  printf '[main]\nfont=JetBrains Mono:size=13\n' >>"$HOME/.config/foot/custom.ini"
  font="$("$repo/packages/tenrin-desktop/tenrin-about" --font)"
  [[ $font == "JetBrains Mono, 13 pt" ]] ||
    fail "tenrin-about --font didn't follow foot's includes: $font"
  mv "$work/custom.ini.saved" "$HOME/.config/foot/custom.ini"
  pass "tenrin-about --font reads the font foot will use"
else
  echo "skipped: fastfetch not installed"
fi

echo "ALL PASSED"
