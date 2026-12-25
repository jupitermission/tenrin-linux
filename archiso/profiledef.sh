#!/usr/bin/env bash
# shellcheck disable=SC2034 # mkarchiso reads these variables
# The Tenrin live ISO: what it's called and how it starts. Read by mkarchiso
# (tools/build-iso.sh runs it); the settings are in archiso's docs,
# docs/README.profile.rst in its source.

iso_name="tenrin"
# The label is how the stick's start-up finds its own files (archisosearchuuid
# in the boot entries uses the build time, the label is shown by file managers).
iso_label="TENRIN_$(date --date="@${SOURCE_DATE_EPOCH:-$(date +%s)}" +%Y%m)"
iso_publisher="Tenrin Linux <https://github.com/jupitermission/tenrin-linux>"
iso_application="Tenrin Linux live"
iso_version="$(date --date="@${SOURCE_DATE_EPOCH:-$(date +%s)}" +%Y.%m.%d)"
# The folder on the stick that holds the kernel and the system image.
install_dir="tenrin"
buildmodes=('iso')
# UEFI only: computers from about 2012 on. systemd-boot, not Limine: archiso
# can't make a stick that starts with Limine, and a stick has no restore
# points for Limine's menu to offer (decisions, 2026-12-09).
bootmodes=('uefi.systemd-boot')
arch="x86_64"
pacman_conf="pacman.conf"
# The system image: squashfs, zstd at a high level (smaller download, still
# quick to read from a USB stick); 1 MiB blocks compress best. The packages to
# install aren't in it: they are already compressed, so tools/build-iso.sh puts
# them beside it on the stick, and the live system links to them.
airootfs_image_type="squashfs"
airootfs_image_tool_options=('-comp' 'zstd' '-Xcompression-level' '15' '-b' '1M')
# Messages go to the serial line too (ttyS0), so tests/boot-qemu.sh can watch
# the start without a screen; a real PC has nothing listening there. The last
# console named (tty1) is the one people see. systemd.firstboot=off: a live
# stick has a "first start" every time, and systemd would stop to ask for a
# time zone, keyboard and root password.
kernel_params_x86_64="console=ttyS0,115200 console=tty0 systemd.firstboot=off"
# Who may read and run what (everything else is root's, 644). sudo refuses a
# rules file that others can write to.
file_permissions=(
  ["/etc/sudoers.d"]="0:0:750"
  ["/etc/sudoers.d/10-tenrin-live"]="0:0:440"
  ["/usr/lib/tenrin-live/installer.sh"]="0:0:755"
  ["/usr/lib/tenrin-live/session.sh"]="0:0:755"
)
