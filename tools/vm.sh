#!/usr/bin/env bash
# The VM part shared by tools/build-repo.sh and tools/build-iso.sh: check the
# Arch VM is there and free, put it back to a save point, and start it with a
# folder shared read-only (the repo, as "tenrin") and one writable ("out").
# Sourced, not run. Why a VM at all: see build-repo.sh.
#
#   VM_DIR    folder with arch.qcow2 and arch-vars.fd (default ~/VMs/tenrin)
#   VM_SNAP   save point to start from (default clean-install)
#   VM_MEM    the VM's memory (default 8G)
#   VM_DISPLAY     gtk (a window, the default) or none
#   VM_PKG_CACHE   a package store to share, writable, as "pkgcache"
#   VM_STORE       saved packages and lists to share, read-only, as "store"
#   VM_NIC         the network card for vm_start; none for no network

vm_dir="${VM_DIR:-$HOME/VMs/tenrin}"
vm_snap="${VM_SNAP:-clean-install}"
vm_ovmf=/usr/share/edk2/x64/OVMF_CODE.4m.fd

# Exits 2 if a file is missing, or the save point isn't there (which is also
# what qemu-img sees while a VM is using the disk).
vm_check() {
  local f
  for f in "$vm_dir/arch.qcow2" "$vm_dir/arch-vars.fd" "$vm_ovmf"; do
    [[ -e "$f" ]] || { echo "missing: $f" >&2; exit 2; }
  done
  if ! grep -qx "$vm_snap" < <(qemu-img snapshot -l "$vm_dir/arch.qcow2" | awk '{print $2}'); then
    echo "no save point '$vm_snap' in $vm_dir/arch.qcow2 (or the VM is running)" >&2
    exit 2
  fi
}

vm_restore() {
  qemu-img snapshot -a "$vm_snap" "$vm_dir/arch.qcow2"
  echo "VM back at save point '$vm_snap'."
}

# vm_start <read-only folder> <writable folder>: runs until the VM switches
# off. The disk needs bootindex=0 once shared folders are added, or the
# firmware tries a network start.
vm_start() {
  local pkg_share=()
  [[ -n ${VM_PKG_CACHE:-} ]] && pkg_share=(-virtfs "local,path=$VM_PKG_CACHE,mount_tag=pkgcache,security_model=none")
  [[ -n ${VM_STORE:-} ]] && pkg_share+=(-virtfs "local,path=$VM_STORE,mount_tag=store,security_model=none,readonly=on")
  qemu-system-x86_64 \
    -enable-kvm -cpu host -smp 4 -m "${VM_MEM:-8G}" \
    -drive if=pflash,format=raw,readonly=on,file="$vm_ovmf" \
    -drive if=pflash,format=raw,file="$vm_dir/arch-vars.fd" \
    -drive file="$vm_dir/arch.qcow2",if=none,id=disk0 \
    -device virtio-blk-pci,drive=disk0,bootindex=0 \
    -nic "${VM_NIC:-user,model=virtio-net-pci}" \
    -virtfs local,path="$1",mount_tag=tenrin,security_model=none,readonly=on \
    -virtfs local,path="$2",mount_tag=out,security_model=none \
    "${pkg_share[@]}" \
    -monitor unix:"$vm_dir/monitor.sock",server,nowait \
    -device virtio-vga -display "${VM_DISPLAY:-gtk}"
}

# vm_start_session <repo folder> <packages folder> <results folder> [--keep]:
# the VM with the desktop, for tools/vm-session.sh. Three shares: the repo
# (read-only, "tenrin"), the packages (read-only, "repo", which the VM's
# pacman.conf reads as file:///mnt/repo) and the results (writable, "out").
# A 3D screen at 1920x1080, because Hyprland needs a working GPU. edid=off:
# with it on, the screen offers only the size of the QEMU window on the
# laptop (604x636 on 2026-12-14), so asking for 1920x1080 did nothing; off,
# the VM offers the standard sizes and the checks choose one. -snapshot
# makes it a throwaway (nothing written back to the disk) unless --keep is
# given, which --prepare uses to make a save point. VM_PKG_CACHE, if set,
# is a fourth share (writable, "pkgcache"): the package store that
# tests/vm-session/system.sh gives pacman. A sound card (Intel HDA, the
# one Linux knows best) played through the laptop's PipeWire, so Radio and
# the volume display can be heard. Starts in the background; vm_pid is
# QEMU's process.
vm_start_session() {
  local throwaway=(-snapshot) pkg_share=()
  [[ "${4:-}" == --keep ]] && throwaway=()
  [[ -n ${VM_PKG_CACHE:-} ]] && pkg_share=(-virtfs "local,path=$VM_PKG_CACHE,mount_tag=pkgcache,security_model=none")
  qemu-system-x86_64 "${throwaway[@]}" \
    -enable-kvm -cpu host -smp 4 -m "${VM_MEM:-8G}" \
    -drive if=pflash,format=raw,readonly=on,file="$vm_ovmf" \
    -drive if=pflash,format=raw,file="$vm_dir/arch-vars.fd" \
    -drive file="$vm_dir/arch.qcow2",if=none,id=disk0 \
    -device virtio-blk-pci,drive=disk0,bootindex=0 \
    -nic user,model=virtio-net-pci \
    -virtfs local,path="$1",mount_tag=tenrin,security_model=none,readonly=on \
    -virtfs local,path="$2",mount_tag=repo,security_model=none,readonly=on \
    -virtfs local,path="$3",mount_tag=out,security_model=none \
    "${pkg_share[@]}" \
    -audiodev pipewire,id=snd0 -device intel-hda -device hda-duplex,audiodev=snd0 \
    -monitor unix:"$vm_dir/monitor.sock",server,nowait \
    -device qemu-xhci,id=xhci \
    -device virtio-vga-gl,xres=1920,yres=1080,edid=off -display gtk,gl=on,zoom-to-fit=on &
  # shellcheck disable=SC2034 # read by tools/vm-session.sh
  # qemu-xhci is on the line above from boot: hot-adding it mid-session left
  # the guest with no /dev/sd* even though QEMU listed the MSD (2346).
  vm_pid=$!
}
