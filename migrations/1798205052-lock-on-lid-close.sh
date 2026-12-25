#!/usr/bin/env bash
# Closing the lid locks the screen on older installs too, without waiting for
# a restart. Replaces only Tenrin's own hypridle.conf (layer 2), keeps the old
# copy in ~/.local/state/tenrin/before-lock-on-lid-close, and restarts
# Hypridle if the desktop is running. Safe to run any number of times.
set -euo pipefail

share="${TENRIN_SHARE_DIR:-/usr/share/tenrin}"
defaults="${XDG_DATA_HOME:-$HOME/.local/share}/tenrin/defaults"
kept="${XDG_STATE_HOME:-$HOME/.local/state}/tenrin/before-lock-on-lid-close"
file=hypr/hypridle.conf
target="$defaults/$file"

changed=no
if [[ ! -e "$target" ]]; then
  tenrin-setup-user
  if [[ -e "$target" ]]; then
    changed=yes
  fi
fi

if [[ -e "$target" && -r "$share/defaults/$file" ]] && ! cmp -s "$share/defaults/$file" "$target"; then
  # The first copy is the one worth keeping.
  if [[ ! -e "$kept/$file" ]]; then
    mkdir -p "$(dirname "$kept/$file")"
    cp -p "$target" "$kept/$file"
  fi
  # Written beside it and moved, so nothing reads half a file.
  cp "$share/defaults/$file" "$target.new"
  mv "$target.new" "$target"
  echo "updated $file"
  changed=yes
fi

live_hypridle_pids() {
  local uid="$1" pid state
  for pid in $(pgrep -u "$uid" -x hypridle 2>/dev/null || true); do
    state="$(awk '/^State:/ { print $2; exit }' "/proc/$pid/status" 2>/dev/null || true)"
    if [[ -n "$state" && "$state" != Z ]]; then
      printf '%s\n' "$pid"
    fi
  done
}

# If the desktop is running, make sure Hypridle uses the current hypridle.conf
# right away (including when an earlier migration updated the file on disk
# without restarting Hypridle).
if [[ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" && -e "$target" ]] && command -v hypridle >/dev/null 2>&1; then
  uid="$(id -u)"
  need_restart=no
  pids=()
  mapfile -t pids < <(live_hypridle_pids "$uid")

  if [[ $changed == yes || ${#pids[@]} -eq 0 ]]; then
    need_restart=yes
  else
    for pid in "${pids[@]}"; do
      if [[ -d "/proc/$pid" && "$target" -nt "/proc/$pid" ]]; then
        need_restart=yes
        break
      fi
      if [[ -r "/proc/$pid/cmdline" ]] && ! grep -qxF "$target" < <(tr '\0' '\n' <"/proc/$pid/cmdline"); then
        need_restart=yes
        break
      fi
    done
  fi

  if [[ $need_restart == yes ]]; then
    was_running=no
    if ((${#pids[@]} > 0)); then
      was_running=yes
      kill "${pids[@]}" 2>/dev/null || true
      for _ in 1 2 3 4 5 6 7 8 9 10; do
        [[ -z "$(live_hypridle_pids "$uid")" ]] && break
        sleep 0.1
      done
    fi
    setsid -f hypridle --quiet --config "$target" </dev/null >/dev/null 2>&1 || true
    for _ in 1 2 3 4 5 6 7 8 9 10; do
      [[ -n "$(live_hypridle_pids "$uid")" ]] && break
      sleep 0.05
    done
    if [[ $was_running == yes ]]; then
      echo "restarted hypridle"
    else
      echo "started hypridle"
    fi
  fi
fi
