# shellcheck shell=sh
# The live user is signed in by itself on every screen. On the first one that
# starts the desktop (or the installer as text); the others (Ctrl + Alt + F2)
# are a plain shell. Not exec: when the session ends, a shell is left here.
if [ "$(id -un)" = live ] && [ "$(tty)" = /dev/tty1 ] && [ -z "${WAYLAND_DISPLAY:-}" ]; then
  /usr/lib/tenrin-live/session.sh || true
fi
