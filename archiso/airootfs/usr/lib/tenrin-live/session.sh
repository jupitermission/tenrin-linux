#!/usr/bin/env bash
# The live session, on the first screen: the desktop, which opens the
# installer (custom.lua); or, if it can't start, the installer as text.
#
# The desktop is tried once. If it fails, or once it has been closed, this
# goes on to the text installer, and when that closes a shell is left. So
# nothing here starts again by itself.
set -euo pipefail

here=${TENRIN_LIVE_DIR:-/usr/lib/tenrin-live}
state=${TENRIN_LIVE_STATE:-/run/tenrin-live}
cmdline=${TENRIN_LIVE_CMDLINE:-/proc/cmdline}
dri_dir=${TENRIN_LIVE_DRI:-/dev/dri}
limit=${TENRIN_LIVE_LIMIT:-120} # seconds for the desktop to appear; a slow USB stick takes a while
graphics_wait=${TENRIN_LIVE_GRAPHICS_WAIT:-15}
desktop=""

# start-hyprland first: it starts Hyprland again whenever it stops.
stop_desktop() {
  local children
  children=$(pgrep -P "$desktop" || true)
  kill "$desktop" 2>/dev/null || true
  # shellcheck disable=SC2086 # one number each
  [[ -z $children ]] || kill $children 2>/dev/null || true
  sleep 3
  # shellcheck disable=SC2086
  kill -KILL "$desktop" $children 2>/dev/null || true
  wait "$desktop" 2>/dev/null || true
}

graphics() { compgen -G "$dri_dir/card*" >/dev/null; }

# Returns once the desktop has gone, having said why.
try_desktop() {
  local end first="" now
  if [[ -e $state/desktop-tried ]]; then
    echo "The desktop has closed."
    return
  fi
  if grep -qw nomodeset "$cmdline"; then
    echo "Safe graphics: the installer opens here, as text."
    return
  fi
  end=$((SECONDS + graphics_wait))
  until graphics; do
    if ((SECONDS >= end)); then
      echo "No graphics Tenrin can use were found, so the installer opens here, as text."
      return
    fi
    sleep 0.5
  done

  : >"$state/desktop-tried"
  # <&0: without it, a program in the background has no keyboard.
  start-hyprland <&0 >"$state/desktop.log" 2>&1 &
  desktop=$!
  end=$((SECONDS + limit))
  # custom.lua makes desktop-ready when Hyprland is up. A second Hyprland
  # before that means the first one failed. Only the real ones are looked at:
  # start-hyprland first runs another, for a moment, to ask its version.
  until [[ -e $state/desktop-ready ]]; do
    now=$(pgrep -o -P "$desktop" -f -- '--watchdog-fd' || true)
    first=${first:-$now}
    if ! kill -0 "$desktop" 2>/dev/null || ((SECONDS >= end)) ||
      [[ -n $now && $now != "$first" ]]; then
      stop_desktop
      clear || true
      echo "The desktop couldn't start on this computer, so the installer opens here, as text."
      echo "What went wrong is in $state/desktop.log."
      return
    fi
    sleep 0.5
  done
  wait "$desktop" || true
  clear || true
  echo "The desktop has closed."
}

try_desktop
"$here/installer.sh" --here || true
echo
echo "This is a shell. To open the installer again, type: tenrin-installer"
echo "To restart, type: reboot"
