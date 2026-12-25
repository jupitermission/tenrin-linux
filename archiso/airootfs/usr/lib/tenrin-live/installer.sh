#!/usr/bin/env bash
# Opens the installer on the live stick, never two at once.
#
#   installer.sh          full screen, in a terminal window of its own ("Install
#                         Tenrin" in the menu, and when the desktop starts)
#   installer.sh --here   in this terminal (session.sh, without a desktop)
set -euo pipefail

app=tenrin.installer

# pacman's keys are made afresh at every start, and the packages can't be
# checked without them, so they must be ready before anyone gets to the last
# question. Usually they are by now, and this returns at once.
run() {
  if ! sudo -n systemctl start tenrin-live-keyring.service; then
    echo "The keys that check Tenrin's packages couldn't be made, so nothing can be installed."
    echo "Restart from the stick to try again."
    wait_for_key
    return 1
  fi
  local rc=0
  tenrin-installer || rc=$?
  if ((rc)); then
    echo
    echo "The installer stopped before it was done. Any reason it gave is above."
    wait_for_key
  fi
  return "$rc"
}
wait_for_key() {
  echo "Press any key to close."
  read -rsn1 || true
}

# Held by this script for as long as the installer is open.
alone() {
  exec 9>"${XDG_RUNTIME_DIR:-/run/user/$UID}/tenrin-installer.lock"
  flock --timeout "$1" 9
}

case "${1:-}" in
"")
  if ! alone 0; then
    hyprctl dispatch "hl.dsp.focus({ window = \"class:^$app\$\" })" >/dev/null
    exit 0
  fi
  foot --app-id="$app" --title="Install Tenrin" --fullscreen "$0" --inside 9>&-
  ;;
--inside) run ;;
--here)
  # A desktop that has just closed takes its installer window with it, but
  # not always at once.
  if ! alone 15; then
    echo "The installer is already open on another screen."
    exit 0
  fi
  run 9>&-
  ;;
*)
  echo "usage: installer.sh [--here]" >&2
  exit 2
  ;;
esac
