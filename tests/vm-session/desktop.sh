#!/usr/bin/env bash
# The VM session's second part, as the test user at the automatic login on
# the first console (/etc/profile.d/tenrin-vm-session.sh, made by
# prepare-vm.sh): starts the desktop checks in the background, then Hyprland.
set -euo pipefail
# Anything that goes wrong before Hyprland starts lands in the results.
exec 2>> /mnt/out/desktop.log
rm -f /run/tenrin-vm-session/desktop # once only, even if Hyprland stops early
setsid -f "$(dirname "${BASH_SOURCE[0]}")/desktop-checks.sh" >> /mnt/out/desktop.log 2>&1 < /dev/null
exec start-hyprland
