#!/usr/bin/env bash
# Signing out and in again, as root, once the desktop checks are over (started
# by system.sh, asked for by desktop-checks.sh). greetd takes the first screen
# from the automatic login, goes straight to the desktop, and after signing out
# Tenrin's sign-in screen should ask for the password. The laptop presses the
# keys and takes the pictures (signin_watch in tools/vm-session.sh), so this is
# the real screen and a real keyboard. It ends the session.
set -uo pipefail
here="$(dirname "${BASH_SOURCE[0]}")"
# shellcheck source=tests/vm-session/lib.sh
source "$here/lib.sh"
user="${USER_NAME:?}"

within() { # within <seconds> <command...>
  local tries=$(($1 * 2)) try
  shift
  for ((try = 0; try < tries; try++)); do
    "$@" && return 0
    sleep 0.5
  done
  return 1
}
desktop_up() { pgrep -u "$user" -x Hyprland >/dev/null; }
# shellcheck disable=SC2329 # called through within
desktop_down() { ! desktop_up; }
# shellcheck disable=SC2329 # called through within
greeter_up() { pgrep -u greeter -f '^/usr/lib/tenrin/tenrin-signin-screen ' >/dev/null; }
end() {
  { cat /etc/greetd/config.toml; journalctl -b --no-pager | grep -i -E "greet|tenrin-signin|pam_"; } >"$out/signin.log" 2>&1
  touch "$out/finished"
  sync
  systemctl poweroff
  exit 0
}

systemctl stop getty@tty1.service
within 30 desktop_down || { result signin-old-desktop-ended FAIL; end; }
check signin-config tenrin-signin-config "$user" --enable
check signin-may-read-keyboards bash -c 'id -nG greeter | grep -qw input'
check signin-old-one-gone bash -c '! grep -q noctalia /etc/greetd/config.toml'
systemctl start greetd.service
if ! within 60 desktop_up; then
  result signin-straight-to-desktop FAIL "greetd didn't start the desktop"
  end
fi
result signin-straight-to-desktop PASS
sleep 8

in_desktop() {
  local run display
  run="/run/user/$(id -u "$user")"
  display="$(find "$run" -maxdepth 1 -name 'wayland-*' ! -name '*.lock' -printf '%T@ %f\n' | sort -n | tail -n 1 | cut -d' ' -f2)"
  runuser -u "$user" -- env XDG_RUNTIME_DIR="$run" WAYLAND_DISPLAY="$display" "$@"
}
in_desktop hyprctl -i 0 dispatch 'hl.dsp.exit()' >/dev/null 2>&1
if within 30 desktop_down && within 30 greeter_up; then
  result signin-after-signing-out PASS
else
  result signin-after-signing-out FAIL "no sign-in screen"
  end
fi
sleep 4
touch "$out/signin-wrong-please"
if within 60 test -e "$out/signin-wrong-done"; then
  if desktop_up; then result signin-refuses-wrong FAIL; else result signin-refuses-wrong PASS; fi
fi
touch "$out/signin-right-please"
if within 90 desktop_up; then
  result signin-lets-you-in PASS
  check signin-says-no-password bash -c '! journalctl -b --no-pager | grep -q "vm-lock-test"'
  sleep 15 # for the picture
else
  result signin-lets-you-in FAIL "the right password didn't start the desktop"
  end
fi

# If the screen can't be drawn, or stops, the question comes in plain text.
pictures=/usr/share/tenrin/unlock
mv "$pictures/name.png" "$pictures/name.away"
in_desktop hyprctl -i 0 dispatch 'hl.dsp.exit()' >/dev/null 2>&1
# shellcheck disable=SC2329 # called through within
text_up() { pgrep -u greeter -x agreety >/dev/null; }
if within 30 desktop_down && within 30 text_up; then
  result signin-falls-back-to-text PASS
else
  result signin-falls-back-to-text FAIL "no plain-text sign-in"
fi
mv "$pictures/name.away" "$pictures/name.png"
end
