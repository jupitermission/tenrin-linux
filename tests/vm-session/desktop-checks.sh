#!/usr/bin/env bash
# The VM session's desktop checks, as the test user, started by desktop.sh
# just before Hyprland. Waits for Hyprland and Noctalia, verifies the Matte Black theme
# defaults and live theme propagation (Nord -> the Matte Black theme), Flea file manager
# + XDG portal picker, Command Bar, Capture/Satty, Tenrin Radio, Tenrin Write,
# GPU env loading and the Noctalia lock screen, taking screenshots with grim
# for the maintainer to inspect. Never sends a key from the laptop.
# Last, it switches the VM off.
set -uo pipefail

# shellcheck source=tests/vm-session/lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
set -x
export XDG_RUNTIME_DIR="/run/user/$UID"

# The watchdog (system.sh) keeps the VM's log once "finished" is there, then
# this switches the VM off; with --hands-on (session.conf) it stays on for the
# maintainer, with the screen kept from locking, until the QEMU window closes.
finish() {
  touch "$out/finished"
  sleep 10
  sync
  if [[ $(conf hands_on) == yes ]]; then
    echo 'hl.monitor({ output = "", mode = "1920x1080", position = "auto", scale = 1 })' >> ~/.config/hypr/custom.lua
    hyprctl reload > /dev/null; sleep 1
    setsid -f systemd-inhibit --what=idle --who="VM session" --why="hands-on" sleep infinity
    notify-send "The checks are done" "The VM is yours. Close its window to end it." || true
    exit 0
  fi
  systemctl poweroff || sudo -n systemctl poweroff
}

# Hyprland's socket, and the Wayland display, within a minute.
# (ls -t for the newest: the names are Hyprland's own, plain letters and digits.)
# shellcheck disable=SC2012
for _ in $(seq 60); do
  sig="$(ls -t "$XDG_RUNTIME_DIR/hypr" 2>/dev/null | head -1)"
  [[ -n $sig && -S "$XDG_RUNTIME_DIR/hypr/$sig/.socket.sock" ]] && break
  sleep 1
done
if [[ -z ${sig:-} ]]; then
  result hyprland-starts FAIL "no Hyprland socket after a minute"
  finish
  exit 1
fi
export HYPRLAND_INSTANCE_SIGNATURE="$sig"
# shellcheck disable=SC2012
WAYLAND_DISPLAY="$(basename "$(ls "$XDG_RUNTIME_DIR"/wayland-? | head -1)")"
export WAYLAND_DISPLAY
result hyprland-starts PASS
sleep 5 # autostart settles

dsp() { hyprctl dispatch "$1" >/dev/null; }
clients() { hyprctl clients -j; }
count_class() { clients | jq --arg c "$1" '[.[] | select(.class == $c)] | length'; }
# wait_class <class> <how many>: up to 10 seconds.
wait_class() {
  for _ in $(seq 20); do
    (($(count_class "$1") >= $2)) && return 0
    sleep 0.5
  done
  return 1
}
# The focused screen's size as Hyprland has it, e.g. 1920x1080: every
# screenshot's line names it, so a picture is judged at the size it was taken.
screen() { hyprctl monitors -j | jq -r '.[] | select(.focused) | "\(.width)x\(.height)"'; }
shot() { grim "$out/$1.png" && result "screenshot-$1" LOOK "$1.png, $(screen)${2:+: $2}"; }
# point <class> <from the right> <from the top>: moves the pointer onto a spot
# in a window, twice, from the top bar. Hyprland's cursor.move doesn't finish a
# movement within one window (no wl_pointer.frame), so the app never hears of
# it; coming in from outside does.
point() {
  local x y step
  read -r x y < <(clients | jq -r --arg c "$1" --argjson r "$2" --argjson t "$3" \
    '[.[] | select(.class == $c)][0] | "\(.at[0] + .size[0] - $r) \(.at[1] + $t)"') || return 1
  for step in 5 0; do
    dsp "hl.dsp.cursor.move({ x = 600, y = 10 })" || return 1
    sleep 0.1
    dsp "hl.dsp.cursor.move({ x = $((x + step)), y = $((y + step)) })" || return 1
    sleep 0.1
  done
}
# one_highlight <class> <shot> <from the right> <from the top>: the pointer
# picks a row, then the keys move on while it stays put. Each picture should
# have one lit row.
one_highlight() {
  if point "$1" "$3" "$4"; then
    sleep 0.3
    shot "$2-pointer" "one lit row, the one under the pointer"
    wtype -k Down -k Down || true
    sleep 0.3
    shot "$2-keys" "one lit row, two below the pointer's"
  else
    result "$2" FAIL "couldn't move the pointer"
  fi
}
# set_mode <WxH>: the VM's screen at that size (tools/vm.sh turns the
# screen's EDID off, so the standard sizes are there to choose from).
set_mode() {
  hyprctl eval "hl.monitor({ output = \"\", mode = \"$1\", position = \"auto\", scale = 1 })" || true
  sleep 2
}

set_mode 1920x1080
if [[ $(screen) == 1920x1080 ]]; then
  result screen-1920x1080 PASS
else
  result screen-1920x1080 FAIL "the screen is $(screen)"
fi
hyprctl version > "$out/hyprland-version.txt" 2>&1

# 1. Hyprland config health, Noctalia startup & GPU env loading.
hyprctl configerrors > "$out/hypr-configerrors.txt" 2>&1 || true
check hypr-no-config-errors bash -c "[[ -z \$(tr -d '[:space:]' < '$out/hypr-configerrors.txt') ]]"

rm -f "$out/gpu-child.env"
dsp "hl.dsp.exec_cmd(\"env > $out/gpu-child.env\")"
for _ in $(seq 20); do [[ -s $out/gpu-child.env ]] && break; sleep 0.5; done
tenrin-gpu-detect --env > "$out/gpu-printed.txt" 2>&1 || true
gpu_env_loaded() {
  grep -q 'tenrin-gpu-detect --env' ~/.local/share/tenrin/defaults/hypr/env.lua || return 1
  [[ $(tail -1 "$out/gpu-printed.txt") == "# ok" && -s $out/gpu-child.env ]] || return 1
  local line
  while IFS= read -r line; do
    [[ $line == *=* ]] || continue
    grep -qxF "$line" "$out/gpu-child.env" || return 1
  done < "$out/gpu-printed.txt"
}
check gpu-env-in-session gpu_env_loaded
cp ~/.local/state/tenrin/gpu.env "$out/gpu-session.env" 2>/dev/null || true

# Wait up to 15 s for Noctalia IPC to respond after autostart.
noctalia_ok=no
for _ in $(seq 30); do
  if noctalia msg status > "$out/noctalia-status.json" 2>&1; then
    noctalia_ok=yes
    break
  fi
  sleep 0.5
done
if [[ $noctalia_ok == yes ]]; then
  result noctalia-running PASS
else
  result noctalia-running FAIL "noctalia msg status did not answer"
fi
check noctalia-status-json jq -e '.' "$out/noctalia-status.json"
check noctalia-ready-markers bash -c '[[ -e "$XDG_RUNTIME_DIR/tenrin-bar-ready" && -e "$XDG_RUNTIME_DIR/tenrin-wallpaper-ready" ]]'
check noctalia-config-valid noctalia config validate "$HOME/.config/noctalia"

# 2. the Matte Black theme default + native template propagation + live switch.
noctalia msg color-scheme-get > "$out/noctalia-scheme.txt" 2>&1 || true
check noctalia-default-theme grep -qx 'custom Matte-Black' "$out/noctalia-scheme.txt"
check noctalia-templates-apply noctalia msg templates-apply
sleep 1
for f in \
  "$HOME/.config/foot/themes/noctalia" \
  "$HOME/.config/btop/themes/noctalia.theme" \
  "$HOME/.config/gtk-3.0/noctalia.css" \
  "$HOME/.config/gtk-4.0/noctalia.css" \
  "$HOME/.config/qt6ct/colors/noctalia.conf" \
  "$HOME/.config/flea/colors.toml" \
  "$HOME/.local/share/tenrin/current/theme/hyprland.lua" \
  "$HOME/.local/share/tenrin/current/theme/nvim/colors/tenrin.lua" \
  "$HOME/.local/share/tenrin/current/theme/tenrin-ui.json" \
  "$HOME/.local/share/tenrin/current/theme/about-mark.svg" \
  "$HOME/.local/share/tenrin/current/theme/capture.env" \
  "$HOME/.local/share/tenrin/current/theme/satty.toml" \
  "$HOME/.local/share/tenrin/current/theme/satty.css" \
  "$HOME/.config/satty/overrides.css"; do
  check "template-$(basename "$f")" test -s "$f"
done
check no-unrendered-placeholders bash -c '! grep -rq "{{colors\." \
  "$HOME/.config/foot/themes/noctalia" \
  "$HOME/.config/btop/themes/noctalia.theme" \
  "$HOME/.config/gtk-3.0/noctalia.css" \
  "$HOME/.config/gtk-4.0/noctalia.css" \
  "$HOME/.config/qt6ct/colors/noctalia.conf" \
  "$HOME/.config/flea/colors.toml" \
  "$HOME/.local/share/tenrin/current/theme/hyprland.lua" \
  "$HOME/.local/share/tenrin/current/theme/nvim/colors/tenrin.lua" \
  "$HOME/.local/share/tenrin/current/theme/tenrin-ui.json" \
  "$HOME/.local/share/tenrin/current/theme/about-mark.svg" \
  "$HOME/.local/share/tenrin/current/theme/capture.env" \
  "$HOME/.local/share/tenrin/current/theme/satty.toml" \
  "$HOME/.local/share/tenrin/current/theme/satty.css"'

# Tenrin's own engine makes the same files from its Matte Black, to the letter.
check theme-list bash -c 'tenrin theme list | grep -qx "Matte Black"'
check theme-check tenrin theme check matte-black
engine="$(mktemp -d)"
check theme-preview tenrin theme preview matte-black "$engine"
engine_same() { # engine_same <its folder> <where the real ones are>
  local f same=0
  while IFS= read -r f; do
    cmp "$1/$f" "$2/$f" || return 1
    same=$((same + 1))
  done < <(cd "$1" && find . -type f)
  ((same > 0))
}
check theme-engine-config engine_same "$engine/config" "$HOME/.config"
check theme-engine-data engine_same "$engine/data" "$HOME/.local/share"

# Live theme switch: the Matte Black theme -> Nord -> the Matte Black theme propagates to all templates.
tenrin_foot="$(sha256sum "$HOME/.config/foot/themes/noctalia" | awk '{print $1}')"
tenrin_ui="$(sha256sum "$HOME/.local/share/tenrin/current/theme/tenrin-ui.json" | awk '{print $1}')"
tenrin_hypr="$(sha256sum "$HOME/.local/share/tenrin/current/theme/hyprland.lua" | awk '{print $1}')"
tenrin_flea="$(sha256sum "$HOME/.config/flea/colors.toml" | awk '{print $1}')"
tenrin_cap="$(sha256sum "$HOME/.local/share/tenrin/current/theme/capture.env" | awk '{print $1}')"
tenrin_satty="$(sha256sum "$HOME/.local/share/tenrin/current/theme/satty.toml" | awk '{print $1}')"
check switch-to-nord noctalia msg color-scheme-set builtin Nord
sleep 2
set_mode 1920x1080
nord_foot="$(sha256sum "$HOME/.config/foot/themes/noctalia" | awk '{print $1}')"
nord_ui="$(sha256sum "$HOME/.local/share/tenrin/current/theme/tenrin-ui.json" | awk '{print $1}')"
nord_hypr="$(sha256sum "$HOME/.local/share/tenrin/current/theme/hyprland.lua" | awk '{print $1}')"
nord_flea="$(sha256sum "$HOME/.config/flea/colors.toml" | awk '{print $1}')"
nord_cap="$(sha256sum "$HOME/.local/share/tenrin/current/theme/capture.env" | awk '{print $1}')"
nord_satty="$(sha256sum "$HOME/.local/share/tenrin/current/theme/satty.toml" | awk '{print $1}')"
check theme-switch-propagated bash -c "[[ '$tenrin_foot' != '$nord_foot' && '$tenrin_ui' != '$nord_ui' && '$tenrin_hypr' != '$nord_hypr' && '$tenrin_flea' != '$nord_flea' && '$tenrin_cap' != '$nord_cap' && '$tenrin_satty' != '$nord_satty' ]]"

# Open foot and capture Nord, then switch back to the Matte Black theme live.
dsp 'hl.dsp.exec_cmd("foot --app-id=vm.demo sh -c '\''tenrin doctor; echo; echo \"Theme propagation check\"; sleep 600'\''")'
wait_class vm.demo 1 && sleep 1.5
shot noctalia-nord "Nord theme live across Noctalia bar, Hyprland borders and foot"

check switch-back-tenrin noctalia msg color-scheme-set custom Matte-Black
sleep 2
set_mode 1920x1080
back_foot="$(sha256sum "$HOME/.config/foot/themes/noctalia" | awk '{print $1}')"
back_ui="$(sha256sum "$HOME/.local/share/tenrin/current/theme/tenrin-ui.json" | awk '{print $1}')"
back_flea="$(sha256sum "$HOME/.config/flea/colors.toml" | awk '{print $1}')"
check theme-switch-back bash -c "[[ '$tenrin_foot' == '$back_foot' && '$tenrin_ui' == '$back_ui' && '$tenrin_flea' == '$back_flea' ]]"
shot noctalia-tenrin "the Matte Black theme active across Noctalia bar, Hyprland borders and foot (recoloured live)"

# 3. Keybinds, capture defaults & desktop look (1 px border, blur, scrolling-only).
tenrin keybinds > "$out/keybinds.txt" 2>&1
check commandbar-keybind grep -qE 'Super \+ Space +Command Bar' "$out/keybinds.txt"
check noctalia-keybinds-lock grep -qE 'Super \+ Ctrl \+ L +Lock now' "$out/keybinds.txt"
check noctalia-keybinds-session grep -qE 'Super \+ Escape +Session menu' "$out/keybinds.txt"
check flea-keybind-files grep -qE 'Super \+ Shift \+ F +Files' "$out/keybinds.txt"
check capture-keybind-area grep -qE '^Print +Screenshot area' "$out/keybinds.txt"
check capture-keybind-window grep -qE 'Shift \+ Print +Screenshot window' "$out/keybinds.txt"
check capture-keybind-screen grep -qE 'Ctrl \+ Print +Screenshot screen' "$out/keybinds.txt"
check capture-keybind-quick grep -qE 'Super \+ Print +Quick screenshot to clipboard' "$out/keybinds.txt"
check capture-keybind-record grep -qE 'Alt \+ Print +Screen recording' "$out/keybinds.txt"
check capture-keybind-color grep -qE 'Super \+ Shift \+ C +Colour picker' "$out/keybinds.txt"
check capture-record-status bash -c '[[ "$(tenrin-record status)" == "idle" ]]'
check capture-screenshot-help bash -c 'tenrin-screenshot --help | grep -q "Usage: tenrin-screenshot"'

check hypr-border-1px bash -c 'hyprctl getoption general:border_size -j | jq -e ".int == 1" >/dev/null'
check hypr-blur-enabled bash -c 'hyprctl getoption decoration:blur:enabled -j | jq -e "(.bool == true) or (.int == 1)" >/dev/null'
check hypr-scrolling-only bash -c 'hyprctl getoption general:layout -j | jq -e ".str == \"scrolling\"" >/dev/null && ! grep -qE "Super \\+ L +Next layout" "'"$out/keybinds.txt"'"'
check hypr-workspaces-1-4-persistent bash -c 'hyprctl workspaces -j | jq -e "([.[] | .id] | contains([1,2,3,4]))" >/dev/null'
check noctalia-wallhaven-plugin bash -c 'noctalia msg plugins list | grep -q "noctalia/wallhaven"'
check noctalia-bar-toggles-plugin bash -c 'noctalia msg plugins list | grep -q "tenrin/bar-toggles"'
check noctalia-drives-plugin bash -c 'noctalia msg plugins list | grep -q "tenrin/drives"'
check drives-watching pgrep -u "$(id -u)" -f 'tenrin-drives watch'
check drives-leaves-system-out bash -c 'tenrin-drives list | jq -e ".drives | all(.path != \"/dev/vda\")"'

# Tenrin's own calendar, controls and power menu. Nothing in the power menu is
# chosen: it is only opened, and closed with Esc.
check noctalia-menus-plugin bash -c 'noctalia msg plugins list | grep -q "tenrin/menus"'
panel_id() { noctalia msg status | jq -r '.activePanelId // empty'; }
for panel in calendar controls power; do
  noctalia msg panel-open "tenrin/menus:$panel" || true
  sleep 2
  open_panel="$(panel_id)"
  check "menus-$panel-opens" test "$open_panel" = "tenrin/menus:$panel"
  shot "menus-$panel" "Tenrin's own $panel, drawn like Files"
  wtype -k Escape || true
  sleep 1
  open_panel="$(panel_id)"
  check "menus-$panel-closes-with-esc" test -z "$open_panel"
done
# A row that switches something does, and the arrows turn the sound.
quiet_before="$(noctalia msg notification-dnd-status)"
noctalia msg panel-open tenrin/menus:controls quiet || true
sleep 2
wtype -k Return || true
sleep 1
quiet_after="$(noctalia msg notification-dnd-status)"
check menus-controls-switch test "$quiet_before" != "$quiet_after"
wtype -k Return || true
sleep 1
wtype -k Escape || true

# Sound: the page turns the real level. Wi-Fi: a wrong password is refused, the
# right one joins, and the password is left nowhere.
noctalia msg panel-open tenrin/menus:controls volume || true
sleep 2
shot menus-sound "Tenrin's own sound page"
level() { tenrin-controls sound | jq -r '[.outputs[] | select(.used)][0].level // empty'; }
level_before="$(level)"
if [[ -n $level_before ]]; then
  if ((level_before > 50)); then wtype -k Left || true; else wtype -k Right || true; fi
  sleep 1
  level_after="$(level)"
  check menus-sound-turns test "$level_before" != "$level_after"
else
  result menus-sound-turns SKIP "no sound card in this VM"
fi
wtype -k Escape || true
sleep 1
noctalia msg panel-open tenrin/menus:controls bluetooth || true
sleep 2
shot menus-bluetooth "Tenrin's own Bluetooth page, without Bluetooth"
wtype -k Escape || true
sleep 1

joined() { tenrin-controls wifi | jq -e '.networks | any(.name == "Test Kitchen" and .used and .saved)' >/dev/null; }
for _ in $(seq 20); do
  tenrin-controls wifi scan | jq -e '.networks | any(.name == "Test Kitchen")' >/dev/null && break
  sleep 1
done
noctalia msg panel-open tenrin/menus:controls network || true
sleep 5
shot menus-wifi "Tenrin's own Wi-Fi page"
wtype -k Down -s 200 -k Return -s 800 "not the password" -s 300 -k Return || true
sleep 3
for _ in $(seq 45); do pgrep -f 'tenrin-controls wifi-join' >/dev/null || break; sleep 1; done
sleep 2
shot menus-wifi-wrong "The wrong Wi-Fi password"
check menus-wifi-refuses-wrong-password bash -c '! nmcli -t -f NAME connection show --active | grep -qx "Test Kitchen"'
wtype "vm-wifi-test" -s 300 -k Return || true
for _ in $(seq 30); do joined && break; sleep 1; done
check menus-wifi-joins joined
shot menus-wifi-joined "Joined from Tenrin's Wi-Fi page"
check menus-wifi-password-left-nowhere test ! -e "$XDG_RUNTIME_DIR/tenrin-wifi-password"
wtype -k Escape || true
sleep 1

# A USB stick, plugged in by the laptop (tools/vm-session.sh) when this asks: it
# mounts by itself, shows on the bar, and is ejected with the keys.
stick() { tenrin-drives list | jq -c '[.drives[].volumes[] | select(.name == "TENRINUSB")][0] // {}'; }
touch "$out/request-usb"
for _ in $(seq 60); do
  [[ -n "$(stick | jq -r '.mount // empty')" ]] && break
  sleep 1
done
stick_mount="$(stick | jq -r '.mount // empty')"
check drives-mounts-by-itself test -n "$stick_mount"
if [[ -n $stick_mount ]]; then
  check drives-can-write bash -c 'echo hello > "$1/hello.txt"' _ "$stick_mount"
  sleep 1
  noctalia msg panel-toggle tenrin/drives:drives || true
  sleep 2
  shot drives-panel "The drive list, drawn like Files"
  # Something still using it: it stays, and says why.
  exec 9< "$stick_mount/hello.txt"
  wtype -k Down -s 200 -k Return || true
  sleep 3
  check drives-refuses-while-in-use mountpoint -q "$stick_mount"
  shot drives-in-use "Ejecting a drive that is still in use"
  exec 9<&-
  wtype -k Down -s 200 -k Return || true
  sleep 5
  check drives-ejects bash -c '! mountpoint -q "$1" && [[ "$(tenrin-drives list | jq -c .drives)" != *TENRINUSB* ]]' _ "$stick_mount"
  shot drives-ejected "The drive ejected: safe to unplug"
  noctalia msg panel-close >/dev/null 2>&1 || true
fi

# 4. Frosted Foot + Flea side-by-side, live theme switch & XDG portal picker.
pkill -f 'app-id=vm\.demo' || true
sleep 0.5
dsp 'hl.dsp.exec_cmd("foot --app-id=vm.demo sh -c '\''tenrin doctor; sleep 600'\''")'
dsp 'hl.dsp.exec_cmd("flea --gui")'
if wait_class vm.demo 1 && wait_class com.thisisgm.flea 1; then
  sleep 2
  shot noctalia-tenrin-desktop "New slim Noctalia bar with frosted Foot + Flea side-by-side (1 px accent border)"
fi
pkill -f 'app-id=vm\.demo' || true
sleep 0.5

if wait_class com.thisisgm.flea 1; then
  result flea-opens PASS
  sleep 2
  shot flea-tenrin "Flea file manager in the Matte Black theme"
  noctalia msg color-scheme-set builtin Nord >/dev/null 2>&1 || true
  sleep 2
  set_mode 1920x1080
  shot flea-nord "Flea file manager live-recoloured to Nord"
  noctalia msg color-scheme-set custom Matte-Black >/dev/null 2>&1 || true
  sleep 2
  set_mode 1920x1080
  dsp 'hl.dsp.window.close({ window = "class:com.thisisgm.flea" })' || true
  sleep 1
else
  result flea-opens FAIL "com.thisisgm.flea window did not appear"
fi

# XDG desktop portal FileChooser routed to Flea.
systemctl --user restart xdg-desktop-portal.service >/dev/null 2>&1 || true
sleep 1
python3 "$repo/tests/vm-session/open-file.py" > "$out/flea-picker.out" 2> "$out/flea-picker.err" &
picker_pid=$!
if wait_class com.thisisgm.flea.picker 1; then
  result flea-portal-picker PASS "com.thisisgm.flea.picker answered FileChooser"
  check flea-picker-floating bash -c 'hyprctl clients -j | jq -e ".[] | select(.class == \"com.thisisgm.flea.picker\") | .floating == true" >/dev/null'
  sleep 1.5
  shot flea-picker "Flea XDG desktop portal file picker in the Matte Black theme"
  dsp 'hl.dsp.window.close({ window = "class:com.thisisgm.flea.picker" })' || true
  sleep 1
else
  clients > "$out/flea-picker-clients.json" 2>&1 || true
  result flea-portal-picker FAIL "com.thisisgm.flea.picker did not open (see flea-picker.err)"
fi
kill "$picker_pid" 2>/dev/null || true
wait "$picker_pid" 2>/dev/null || true

# 5. btop in the Matte Black theme.
dsp 'hl.dsp.exec_cmd("foot --app-id=vm.btop btop")'
if wait_class vm.btop 1; then
  sleep 2
  shot noctalia-btop "the Matte Black theme across Noctalia, foot and btop"
  pkill -f 'app-id=vm\.btop' || true
fi

# nmtui, the text Wi-Fi menu, has to be easy to read in Tenrin's terminal.
dsp 'hl.dsp.exec_cmd("foot --app-id=vm.nmtui nmtui")'
if wait_class vm.nmtui 1; then
  result nmtui-opens PASS
  sleep 2
  shot nmtui "the text network menu: easy to read, with the chosen line clear"
  pkill -f 'app-id=vm\.nmtui' || true
else
  result nmtui-opens FAIL "no nmtui window"
fi

# Chromium's first start, with a profile of its own. keyring_prompt <name>
# succeeds if a password box for the keyring comes up within 20 seconds.
keyring_prompt() {
  local profile asked=1
  profile="$(mktemp -d)"
  # Started by Hyprland, as the shortcut does, so it has the desktop's settings.
  dsp "hl.dsp.exec_cmd(\"chromium --user-data-dir=$profile --no-first-run about:blank >$out/chromium-$1.log 2>&1\")"
  for _ in $(seq 40); do
    if pgrep -f gcr-prompter >/dev/null || clients | jq -e 'any(.[]; .class | test("gcr|keyring"; "i"))' >/dev/null; then
      asked=0
      break
    fi
    sleep 0.5
  done
  sleep 1
  clients >"$out/chromium-$1-clients.json"
  shot "chromium-$1" "Chromium's first start ($1)"
  if pgrep -f -- "--user-data-dir=$profile" >/dev/null; then result "chromium-$1-opens" PASS; else result "chromium-$1-opens" FAIL; fi
  pkill -f -- "--user-data-dir=$profile" || true
  pkill -f gcr-prompter || true
  sleep 1
  rm -rf "$profile"
  return "$asked"
}
keyrings="$HOME/.local/share/keyrings"
keyrings_kept="$(mktemp -d)"
[[ ! -e $keyrings ]] || mv "$keyrings" "$keyrings_kept/keyrings"
systemctl --user restart gnome-keyring-daemon.service || true
check keyring-service-there bash -c 'busctl --user list --activatable | grep -q org.freedesktop.secrets || busctl --user list | grep -q org.freedesktop.secrets'
if keyring_prompt no-keyring; then
  result chromium-no-keyring LOOK "asks for a keyring password when there is no keyring"
else
  result chromium-no-keyring LOOK "asks for nothing when there is no keyring"
fi
find "$keyrings" -type f -printf '%m %s %f\n' >"$out/keyrings-after-chromium.txt" 2>&1 || true
rm -rf "$keyrings"
# Now with the keyring a new user gets: no question, and passwords are kept.
new_home="$(mktemp -d)"
check keyring-new-user env -i HOME="$new_home" PATH="$PATH" tenrin-setup-user
cp -a "$new_home/.local/share/keyrings" "$keyrings"
systemctl --user restart gnome-keyring-daemon.service || true
if keyring_prompt new-user; then
  result chromium-new-user-not-asked FAIL "a keyring password box came up"
else
  result chromium-new-user-not-asked PASS
fi
check keyring-keeps bash -c 'printf vm-secret | timeout 10 secret-tool store --label=test tenrin vm-test'
systemctl --user restart gnome-keyring-daemon.service || true
check keyring-gives-back bash -c '[[ $(timeout 10 secret-tool lookup tenrin vm-test) == vm-secret ]]'
check keyring-private bash -c '[[ $(stat -c %a "$1") == 700 && -z $(find "$1" -type f -perm /077) ]]' _ "$keyrings"
rm -rf "$keyrings" "$new_home"
[[ ! -e $keyrings_kept/keyrings ]] || mv "$keyrings_kept/keyrings" "$keyrings"
systemctl --user restart gnome-keyring-daemon.service || true

# 6. Tenrin Command Bar (replaces traditional menu; floating square, 95% frosted blur, live themes).
check commandbar-daemon-socket test -S "$XDG_RUNTIME_DIR/tenrin-commandbar.sock"
check commandbar-query-calc bash -c 'tenrin-commandbar query --json "12*8 + 15%" | jq -e ".[0].title == \"110.4\"" >/dev/null'
check commandbar-query-units bash -c 'tenrin-commandbar query --json "32 f to c" | jq -e ".[0].title == \"0 °C\"" >/dev/null'
check commandbar-query-currency-bare bash -c 'tenrin-commandbar query --json "\$50" | jq -e ".[0].category == \"Currency\"" >/dev/null'
check commandbar-query-web-keyword bash -c 'tenrin-commandbar query --json "ddg tenrin linux" | jq -e ".[0].actionKind == \"url\" and (.[0].actionPayload | startswith(\"https://duckduckgo.com/?q=\"))" >/dev/null'
check commandbar-query-emoji bash -c 'tenrin-commandbar query --json ":fire" | jq -e ".[0].category == \"Symbol\" and .[0].actionKind == \"type\"" >/dev/null'
check commandbar-query-ai-web bash -c 'tenrin-commandbar query --json "ai explain btrfs" | jq -e "any(.[]; .id == \"ai:web:claude\" and .actionKind == \"url\")" >/dev/null'
check commandbar-query-uuid bash -c 'tenrin-commandbar query --json "uuid" | jq -e ".[0].title | length == 36" >/dev/null'
check commandbar-query-themes bash -c 'tenrin-commandbar query --json "theme tokyo" | jq -e ".[0].title == \"Tokyo Night\"" >/dev/null'
check commandbar-query-wallpaper bash -c 'tenrin-commandbar query --json "wallpaper" | jq -e ".[0].id == \"sys:wallpaper\"" >/dev/null'
check commandbar-query-wallhaven bash -c 'tenrin-commandbar query --json "wallhaven" | jq -e ".[0].id == \"sys:wallhaven\"" >/dev/null'
check commandbar-query-capture bash -c 'tenrin-commandbar query --json "screenshot" | jq -e ".[0].category == \"Capture\"" >/dev/null'

# Open windows surface in plain search (cached on open).
dsp 'hl.dsp.exec_cmd("foot --app-id=vm.cbwin --title=\"Tenrin Parity Window\" sleep 60")'
if wait_class vm.cbwin 1; then
  check commandbar-query-plain-window bash -c 'tenrin-commandbar query --json "Parity Window" | jq -e "any(.[]; .category == \"Window\" and .actionKind == \"window\")" >/dev/null'
  pkill -f 'app-id=vm\.cbwin' || true
  sleep 0.5
else
  result commandbar-query-plain-window FAIL "vm.cbwin did not open"
fi

# The pointer stays put when the Command Bar opens and closes, and custom.lua can
# turn that off: then it jumps, which shows this check would notice.
# pointer_trip: where the pointer is before, with the Command Bar open, and after
# it closes. It waits in a corner, well away from the bar in the middle.
pointer_trip() {
  dsp "hl.dsp.cursor.move({ x = 300, y = 900 })" || return 1
  sleep 0.3
  pointer_before="$(hyprctl cursorpos)"
  tenrin-commandbar show >/dev/null 2>&1 || true
  wait_class tenrin-commandbar 1 || return 1
  sleep 0.5
  pointer_open="$(hyprctl cursorpos)"
  tenrin-commandbar hide >/dev/null 2>&1 || true
  sleep 0.5
  pointer_after="$(hyprctl cursorpos)"
}
check pointer-no-warps bash -c 'hyprctl getoption cursor:no_warps -j | jq -e "(.bool == true) or (.int == 1)" >/dev/null'
if ! pointer_trip; then
  result pointer-stays-commandbar FAIL "couldn't move the pointer or open the Command Bar"
elif [[ -n $pointer_before && $pointer_open == "$pointer_before" && $pointer_after == "$pointer_before" ]]; then
  result pointer-stays-commandbar PASS "$pointer_before"
else
  result pointer-stays-commandbar FAIL "before $pointer_before, open $pointer_open, closed $pointer_after"
fi
own_hypr="$HOME/.config/hypr/custom.lua"
cp -p "$own_hypr" "$own_hypr.vm-kept"
echo 'hl.config({ cursor = { no_warps = false } })' >>"$own_hypr"
hyprctl reload >/dev/null || true
sleep 0.5
set_mode 1920x1080
if pointer_trip && [[ $pointer_open != "$pointer_before" ]]; then
  result pointer-custom-wins PASS "$pointer_before to $pointer_open"
else
  result pointer-custom-wins FAIL "before ${pointer_before:-?}, open ${pointer_open:-?}"
fi
mv "$own_hypr.vm-kept" "$own_hypr"
hyprctl reload >/dev/null || true
sleep 0.5
set_mode 1920x1080

# Show Command Bar in the Matte Black theme, verify floating square window, capture menu + live calc + live Nord switch.
tenrin-commandbar show >/dev/null 2>&1 || true
if wait_class tenrin-commandbar 1; then
  result commandbar-opens PASS
  check commandbar-floating bash -c 'hyprctl clients -j | jq -e ".[] | select(.class == \"tenrin-commandbar\") | .floating == true" >/dev/null'
  check commandbar-keeps-keyboard bash -c '[[ "$(hyprctl getprop class:tenrin-commandbar stay_focused)" == true ]]'
  sleep 1
  shot commandbar-tenrin "Tenrin Command Bar (menu replacement) in the Matte Black theme with monochrome Lucide icons"
  # While it keeps the keyboard it never sees the pointer come in from outside,
  # which is the only movement cursor.move finishes (point), so not for this.
  stay() { hyprctl eval "hl.window_rule({ name = \"vm-stay\", match = { class = \"^tenrin-commandbar\$\" }, stay_focused = $1 })" >/dev/null || true; }
  stay false
  one_highlight tenrin-commandbar commandbar-one-highlight 200 200
  hyprctl reload >/dev/null || true
  sleep 0.5
  tenrin-commandbar show "12*8 + 15%" >/dev/null 2>&1 || true
  sleep 0.8
  shot commandbar-calc-tenrin "Tenrin Command Bar live calculator query in the Matte Black theme"
  noctalia msg color-scheme-set builtin Nord >/dev/null 2>&1 || true
  sleep 2
  set_mode 1920x1080
  tenrin-commandbar hide >/dev/null 2>&1 || true
  sleep 0.3
  tenrin-commandbar show "theme " >/dev/null 2>&1 || true
  sleep 0.8
  shot commandbar-nord "Tenrin Command Bar live-recoloured to Nord (theme switcher mode)"
  noctalia msg color-scheme-set custom Matte-Black >/dev/null 2>&1 || true
  sleep 2
  set_mode 1920x1080
  tenrin-commandbar hide >/dev/null 2>&1 || true
  sleep 0.5
  check commandbar-hides bash -c '[ "$(hyprctl clients -j | jq "[.[] | select(.class == \"tenrin-commandbar\")] | length")" -eq 0 ]'
else
  result commandbar-opens FAIL "tenrin-commandbar window did not appear"
fi

# 7. Noctalia panels, notifications & About.
check noctalia-calendar noctalia msg panel-open control-center calendar
sleep 1.5
shot noctalia-calendar "Noctalia Calendar popover"
noctalia msg panel-close control-center || true
sleep 0.8

check noctalia-wallpaper-picker noctalia msg panel-open wallpaper
sleep 1.5
shot noctalia-wallpaper-picker "Noctalia wallpaper picker on Pictures/Wallpapers"
noctalia msg panel-close wallpaper || true
sleep 0.8

check noctalia-wallhaven-opens noctalia msg panel-open noctalia/wallhaven:browser
sleep 4
shot noctalia-wallhaven "Wallhaven browser with results"
noctalia msg panel-close noctalia/wallhaven:browser || true
sleep 0.8

check noctalia-control-center noctalia msg panel-open control-center
sleep 1.5
shot noctalia-control-center "Noctalia control centre"
noctalia msg panel-close control-center || true
sleep 0.8

check noctalia-session-panel noctalia msg panel-open session
sleep 1.5
shot noctalia-session "Noctalia session menu"
noctalia msg panel-close session || true
sleep 0.8

notify-send "Tenrin Linux" "Noctalia shell active with JetBrains Mono 12 pt and Papirus icons." || true
sleep 1.5
shot noctalia-notification "Noctalia notification toast"
noctalia msg notification-clear-active || true
sleep 0.5

pkill -f 'app-id=vm\.demo' || true
# Today's emblem, not a text picture left from an older set-up.
check about-has-todays-emblem cmp /usr/share/tenrin/defaults/branding/about.txt "$HOME/.config/tenrin/branding/about.txt"
check about-shows-the-colours bash -c 'fastfetch --logo none --pipe | sed "s/\x1b\[[0-9;]*m//g" | grep -qE "^Colours +● ● ● ● ● ● *$"'
tenrin-about &
if wait_class tenrin.about 1; then
  sleep 2
  shot noctalia-about "Tenrin About with Noctalia bar"
  pkill -f 'app-id=tenrin\.about' || true
fi

# 8. Tenrin Radio (full, half, quarter layouts) & Tenrin Write (98% opacity, live themes).
mkdir -p "$HOME/.config/tenrin/radio"
cat >"$HOME/.config/tenrin/radio/stations" <<'EOF'
# Your radio stations
BBC Radio 3 = https://example.org/r3.m3u8
RTÉ lyric fm = https://example.org/lyric
NTS 1 = https://example.org/nts1
FIP = https://example.org/fip
KEXP = https://example.org/kexp
SomaFM Groove Salad = https://example.org/groove
EOF
cat >"$out/sample-note.md" <<'EOF'
# Jupiter Mission Notes

Tenrin Write sits at **98% opacity** with calm Flea-aligned chrome and live Noctalia theme tokens.

- Crisp square surfaces and 1 px hairlines
- Inter for prose, JetBrains Mono for chrome and key hints
- Live theme updates without restarting the window
EOF

dsp 'hl.dsp.exec_cmd("tenrin-radio")'
if wait_class tenrin-radio 1; then
  result radio-opens PASS
  sleep 1.5
  shot radio-full-tenrin "Tenrin Radio full window (two-pane Flea-style split, the Matte Black theme)"
  one_highlight tenrin-radio radio-one-highlight 1700 200 # the stations are on the left

  dsp "hl.dsp.exec_cmd(\"tenrin-write $out/sample-note.md\")"
  if wait_class tenrin-write 1; then
    result write-opens PASS
    sleep 1.5
    shot radio-write-half-tenrin "Tenrin Radio (half) + Tenrin Write (98% opacity) side-by-side in the Matte Black theme"
    dsp 'hl.dsp.focus({ window = "class:tenrin-write" })' || true
    # Held for a moment: Qt misses a first key that's quicker than a hand's.
    wtype -M ctrl -s 60 -k slash -s 60 -m ctrl || true
    sleep 0.5
    one_highlight tenrin-write write-one-highlight 470 312 # on Open
    point tenrin-write 470 514 || true
    sleep 0.3
    shot write-dimmed-row "the pointer on a dimmed row: the lit row stays where the keys left it"
    wtype -k Escape || true
    # Its save question, by the arrow keys: from Cancel up to Discard changes.
    wtype x || true
    sleep 0.3
    wtype -M ctrl -k n -m ctrl || true
    sleep 0.5
    wtype -k Up || true
    sleep 0.3
    shot write-save-question "Discard changes lit, by the arrow keys"
    wtype -k Return || true
    sleep 0.3

    noctalia msg color-scheme-set builtin Nord >/dev/null 2>&1 || true
    sleep 2
    set_mode 1920x1080
    shot radio-write-half-nord "Tenrin Radio + Tenrin Write live-recoloured to Nord"
    noctalia msg color-scheme-set custom Matte-Black >/dev/null 2>&1 || true
    sleep 2
    set_mode 1920x1080
    dsp 'hl.dsp.window.close({ window = "class:tenrin-write" })' || true
    sleep 0.8
  else
    result write-opens FAIL "tenrin-write window did not appear"
  fi

  dsp 'hl.dsp.window.float({ action = "enable", window = "class:tenrin-radio" })' || true
  dsp 'hl.dsp.window.resize({ x = 940, y = 500, exact = true, window = "class:tenrin-radio" })' || true
  dsp 'hl.dsp.window.center({ window = "class:tenrin-radio" })' || true
  sleep 1
  shot radio-quarter-wide "Tenrin Radio quarter window (940x500 compact two-pane, the Matte Black theme)"

  dsp 'hl.dsp.window.resize({ x = 470, y = 500, exact = true, window = "class:tenrin-radio" })' || true
  dsp 'hl.dsp.window.center({ window = "class:tenrin-radio" })' || true
  sleep 1
  shot radio-quarter-compact "Tenrin Radio quarter window (470x500 mini-player, the Matte Black theme)"

  dsp 'hl.dsp.window.close({ window = "class:tenrin-radio" })' || true
  sleep 0.8
else
  result radio-opens FAIL "tenrin-radio window did not appear"
fi

# 9. Satty screenshot annotator themed with live Noctalia config + CSS.
if [[ -s "$out/radio-full-tokyo-night.png" ]]; then
  dsp "hl.dsp.exec_cmd(\"satty --config $HOME/.local/share/tenrin/current/theme/satty.toml -f $out/radio-full-tokyo-night.png\")"
  if wait_class com.gabm.satty 1; then
    result satty-opens PASS
    check satty-floating bash -c 'hyprctl clients -j | jq -e ".[] | select(.class == \"com.gabm.satty\") | .floating == true" >/dev/null'
    sleep 1.5
    shot satty-tenrin "Satty screenshot annotator themed in the Matte Black theme"
    dsp 'hl.dsp.window.close({ window = "class:com.gabm.satty" })' || true
    sleep 0.8
  else
    result satty-opens FAIL "com.gabm.satty window did not appear"
  fi
fi

# 10. The lock screen (near the end, so it never gets in the way of a picture).
check lock-settings-follow-theme bash -c 'tenrin-lock --print | grep -qx "\$accent = rgb(.*)"'
check lock-before-sleep-ready pgrep -x hypridle
check lock-hypridle-config bash -c 'f="$HOME/.local/share/tenrin/defaults/hypr/hypridle.conf"; grep -q "lock_cmd = tenrin-lock" "$f" && grep -q "before_sleep_cmd = loginctl lock-session" "$f" && grep -q "inhibit_sleep = 3" "$f" && ! grep -q "noctalia" "$f"'
check lock-sleep-inhibitor bash -c 'systemd-inhibit --list --no-legend | grep -qiE "hypridle.*sleep.*delay"'
(tenrin-lock > "$out/tenrin-lock.log" 2>&1 &)
sleep 3
check lock-is-up pgrep -x hyprlock
# Asked again while it's locked: still one lock, and no error.
check lock-only-once bash -c 'tenrin-lock && [[ $(pgrep -xc hyprlock) == 1 ]]'
grim "$out/lock.png" 2>/dev/null && result screenshot-lock LOOK "lock.png, $(screen): Tenrin's lock screen" || true
wtype -s 300 notthepassword -s 300 -k Return -s 300
sleep 3
check lock-refuses-wrong pgrep -x hyprlock
grim "$out/lock-wrong.png" 2>/dev/null && result screenshot-lock-wrong LOOK "lock-wrong.png: a wrong password on the lock screen" || true
# If the locker crashes, the screen stays locked and the box comes back.
before="$(pgrep -x hyprlock)"
pkill -SEGV -x hyprlock
sleep 4
check lock-comes-back bash -c "now=\$(pgrep -x hyprlock) && [[ \$now != $before ]]"
grim "$out/lock-after-crash.png" 2>/dev/null && result screenshot-lock-after-crash LOOK "lock-after-crash.png: the lock screen after its program crashed" || true
# The right password: system.sh made it up for this machine alone.
wtype -s 300 vm-lock-test -s 300 -k Return -s 300
sleep 3
check lock-lets-you-in bash -c '! pgrep -x hyprlock && ! pgrep -x tenrin-lock'
# What locks before sleep, asked for the way sleep does.
check lock-session-asks loginctl lock-session
sleep 3
check lock-session-locks pgrep -x hyprlock
pkill -USR1 -x hyprlock
sleep 1

# Simulate an older install whose hypridle.conf still asked Noctalia to lock,
# then run the lid-close migration live: it must replace hypridle.conf, restart
# hypridle, keep the sleep delay inhibitor registered, and lock on demand.
lid_mig="$(echo /usr/share/tenrin/migrations/*-lock-on-lid-close.sh)"
if [[ -r "$lid_mig" ]]; then
  hypridle_conf="$HOME/.local/share/tenrin/defaults/hypr/hypridle.conf"
  kept_lid="$HOME/.local/state/tenrin/before-lock-on-lid-close"
  kept_lid_saved=""
  if [[ -e "$kept_lid" ]]; then
    kept_lid_saved="$(mktemp -d)"
    cp -a "$kept_lid" "$kept_lid_saved/saved"
    rm -rf "$kept_lid"
  fi
  hypridle_before="$(pgrep -u "$(id -u)" -x hypridle | head -n 1)"
  printf 'general {\n    lock_cmd = noctalia msg session lock\n    before_sleep_cmd = noctalia msg session lock\n}\n' >"$hypridle_conf"
  check lock-lid-migration-runs bash "$lid_mig"
  check lock-lid-migration-updated cmp -s /usr/share/tenrin/defaults/hypr/hypridle.conf "$hypridle_conf"
  check lock-lid-migration-kept grep -q 'noctalia msg session lock' "$kept_lid/hypr/hypridle.conf"
  hypridle_after="$(pgrep -u "$(id -u)" -x hypridle | head -n 1)"
  check lock-lid-migration-restarted bash -c "[[ -n '$hypridle_after' && '$hypridle_after' != '$hypridle_before' ]]"
  check lock-lid-migration-idempotent bash -c "out=\$(bash '$lid_mig'); [[ -z \"\$out\" && \$(pgrep -u \$(id -u) -x hypridle | head -n 1) == '$hypridle_after' ]]"
  check lock-lid-inhibitor-after-restart bash -c 'for _ in $(seq 1 10); do systemd-inhibit --list --no-legend | grep -qiE "hypridle.*sleep.*delay" && exit 0; sleep 0.5; done; exit 1'
  check lock-lid-locks-after-restart bash -c 'loginctl lock-session && for _ in $(seq 1 10); do pgrep -x hyprlock >/dev/null && exit 0; sleep 0.5; done; exit 1'
  # Unlock with the password (not USR1, whose cancelled PAM conversation counts
  # as a failed try toward pam_faillock before signin-prove.sh runs).
  wtype -s 300 vm-lock-test -s 300 -k Return -s 300
  check lock-lid-unlocks-after-restart bash -c 'for _ in $(seq 1 10); do ! pgrep -x hyprlock >/dev/null && exit 0; sleep 0.5; done; exit 1'
  pkill -USR1 -x hyprlock 2>/dev/null || true
  sleep 1
  rm -rf "$kept_lid"
  if [[ -n "$kept_lid_saved" ]]; then
    mv "$kept_lid_saved/saved" "$kept_lid"
    rmdir "$kept_lid_saved"
  fi
fi

# 11. Signing out and in again ends this desktop, so it's last, and
# signin-prove.sh (root) finishes the session. Hands-on keeps the desktop.
[[ $(conf hands_on) != yes ]] || finish
touch /run/tenrin-vm-session/signin
