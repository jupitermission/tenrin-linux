#!/usr/bin/env bash
# Run once in the VM, as root, by tools/vm-session.sh --prepare: sets the VM
# up to run a VM session by itself at start-up, then switches it off for the
# laptop to save it as save point vm-session. Does nothing to how the VM
# starts without the session's shares (tools/build-repo.sh, look.sh): the
# start-up service finds no shares and stops there.
#
# Three pieces, all outside the test user's home:
# - tenrin-vm-session.service mounts the shares and runs system.sh from the
#   repo share (packages, migrations, the checks that need no desktop);
# - the test user logs in by itself on the first console, only after that
#   service has finished;
# - /etc/profile.d/tenrin-vm-session.sh starts desktop.sh at that login, only
#   when system.sh has said the desktop checks are next.
# The checks themselves stay in the repo, so changing them never needs a new
# save point.
set -euo pipefail

user="${VM_USER:-tester}"
id "$user" >/dev/null 2>&1 || { echo "no user $user in this VM (set VM_USER)" >&2; exit 2; }

cat > /etc/systemd/system/tenrin-vm-session.service <<UNIT
# Tenrin's VM session (tools/vm-session.sh): runs only when the laptop shares
# the repo; otherwise it stops at once.
[Unit]
Description=Tenrin VM session: packages and checks
After=network-online.target
Wants=network-online.target

[Service]
Type=oneshot
# pacman -Syu after a long gap can take a while.
TimeoutStartSec=infinity
ExecStart=/bin/sh -c 'mountpoint -q /mnt/tenrin || mount --mkdir -t 9p -o trans=virtio,version=9p2000.L,ro tenrin /mnt/tenrin 2>/dev/null || exit 0; exec /mnt/tenrin/tests/vm-session/system.sh'

[Install]
WantedBy=multi-user.target
UNIT

mkdir -p /etc/systemd/system/getty@tty1.service.d
cat > /etc/systemd/system/getty@tty1.service.d/tenrin-vm-session.conf <<UNIT
# Tenrin's VM session: the test user logs in by itself, after the session's
# packages and first checks are done.
[Unit]
After=tenrin-vm-session.service

[Service]
ExecStart=
ExecStart=-/sbin/agetty -o '-p -f -- \\\\u' --noclear --autologin $user %I \$TERM
UNIT

cat > /etc/profile.d/tenrin-vm-session.sh <<PROFILE
# Tenrin's VM session: on the first console, when system.sh has left the
# go-ahead, the test user's login starts the desktop and its checks.
if [ "\$(id -un)" = "$user" ] && [ "\$(tty)" = /dev/tty1 ] && [ -e /run/tenrin-vm-session/desktop ]; then
  exec /mnt/tenrin/tests/vm-session/desktop.sh
fi
PROFILE

systemctl daemon-reload
systemctl enable tenrin-vm-session.service

mount --mkdir -t 9p -o trans=virtio,version=9p2000.L out /mnt/out
touch /mnt/out/prepared
sync
echo "Prepared; switching off."
systemctl poweroff
