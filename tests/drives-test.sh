#!/usr/bin/env bash
# What tenrin-drives makes of the drives lsblk reports, without a real drive.
#
#   tests/drives-test.sh
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# A stick that shows the same files twice, on the drive and on the part inside
# it (Linux installer sticks can do this), with only the part mounted, an
# ordinary drive with its files straight on it, and an empty floppy drive.
cat >"$work/drives.json" <<'JSON'
{"blockdevices": [
  {"path": "/dev/fd0", "type": "disk", "tran": null, "rm": true, "hotplug": true, "label": null,
   "parttype": null, "fstype": null, "mountpoints": [null], "size": 4096, "fsavail": null, "fssize": null},
  {"path": "/dev/sda", "type": "disk", "tran": "usb", "rm": true, "hotplug": true, "label": "STICK",
   "parttype": null, "fstype": "vfat", "mountpoints": [null], "size": 67108864, "fsavail": null, "fssize": null,
   "children": [
     {"path": "/dev/sda1", "type": "part", "tran": null, "rm": true, "hotplug": true, "label": "STICK",
      "parttype": "0xc", "fstype": "vfat", "mountpoints": ["/run/media/me/STICK"], "size": 67108864,
      "fsavail": 60000000, "fssize": 66000000}]},
  {"path": "/dev/sdb", "type": "disk", "tran": "usb", "rm": false, "hotplug": true, "label": "Plain",
   "parttype": null, "fstype": "ext4", "mountpoints": [null], "size": 5000000000000, "fsavail": null, "fssize": null}
]}
JSON
printf '#!/bin/sh\ncat "%s"\n' "$work/drives.json" >"$work/lsblk"
chmod +x "$work/lsblk"

got="$(PATH="$work:$PATH" bash "$root/packages/tenrin-desktop/tenrin-drives" list |
  jq -c '[.drives[] | [.name, [.volumes[] | [.path, .mount]]]]')"
want='[["STICK",[["/dev/sda1","/run/media/me/STICK"]]],["Plain",[["/dev/sdb",""]]]]'
if [[ $got != "$want" ]]; then
  echo "FAIL: wanted $want"
  echo "      got    $got"
  exit 1
fi
echo "PASS: each drive's files are listed once"
