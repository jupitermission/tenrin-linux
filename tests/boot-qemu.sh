#!/usr/bin/env bash
# Starts the Tenrin live ISO in QEMU with UEFI firmware and no window, and
# passes when the live system has signed in by itself on the serial line and
# shown its welcome. (tools/installer-vm.sh live goes on to the desktop and the
# installer.)
#
#   tests/boot-qemu.sh [iso]     (default: the newest out/iso/tenrin-*.iso)
#
# Runs as you, no root: QEMU and the UEFI firmware (edk2-ovmf) only. The
# stick's boot entries send messages to the serial line too (console=ttyS0),
# and QEMU records it to a file, which this reads. The serial line signs in
# only in a virtual machine, as the ordinary user "live". Fails after TIMEOUT seconds
# (default 180), on a kernel panic or emergency mode, or if the start shows
# "Arch Linux" anywhere (the live system calls itself Tenrin Linux only).
# Keeps the recording in out/iso/boot-qemu.log.
# Prints "RESULT boot-qemu: PASS|FAIL"; exits 1 on failure.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
out="$here/../out/iso"
iso="${1:-$(find "$out" -maxdepth 1 -name 'tenrin-*-x86_64.iso' 2>/dev/null | sort | tail -n1)}"
timeout="${TIMEOUT:-180}"
code=/usr/share/edk2/x64/OVMF_CODE.4m.fd
vars=/usr/share/edk2/x64/OVMF_VARS.4m.fd

fail() {
  echo "$1" >&2
  echo "RESULT boot-qemu: FAIL"
  exit 1
}
[[ -n "$iso" && -f "$iso" ]] || fail "no ISO found (build one with tools/build-iso.sh)"
[[ -f "$code" && -f "$vars" ]] || fail "UEFI firmware missing: install edk2-ovmf"

tmp="$(mktemp -d)"
log="$tmp/serial.log"
cp "$vars" "$tmp/vars.fd" # the firmware writes its settings here
: >"$log"
# KVM when the laptop allows it; plain emulation (much slower) when not.
accel=(-machine q35)
[[ -w /dev/kvm ]] && accel=(-machine "q35,accel=kvm" -cpu host)

echo "Starting ${iso##*/} (up to ${timeout}s)"
qemu-system-x86_64 "${accel[@]}" -smp 2 -m 4G \
  -drive if=pflash,format=raw,readonly=on,file="$code" \
  -drive if=pflash,format=raw,file="$tmp/vars.fd" \
  -cdrom "$iso" -boot d \
  -nic user,model=virtio-net-pci \
  -display none -monitor none -serial file:"$log" &
qemu=$!
trap 'kill "$qemu" 2>/dev/null || true; wait "$qemu" 2>/dev/null || true; mkdir -p "$out"; cp "$log" "$out/boot-qemu.log" 2>/dev/null || true; rm -rf "$tmp"' EXIT

result=""
for ((s = 0; s < timeout; s++)); do
  sleep 1
  if ! kill -0 "$qemu" 2>/dev/null; then
    result="QEMU stopped after ${s}s"
    break
  fi
  if grep -q 'Kernel panic' "$log"; then
    result="kernel panic"
    break
  fi
  if grep -q 'emergency mode' "$log"; then
    result="the start dropped to emergency mode"
    break
  fi
  # The welcome's own words, shown only after signing in.
  if grep -q 'Tenrin is running from this stick' "$log"; then
    echo "Ready after ${s}s."
    result=ok
    break
  fi
done

echo "--- the last lines it printed:"
tr -d '\r' <"$log" | sed 's/\x1b\[[0-9;?]*[a-zA-Z]//g' | grep -v '^\s*$' | tail -n 15
echo "---"
if grep -q 'Arch Linux' "$log"; then
  grep -n 'Arch Linux' "$log" | head -n 5 >&2
  fail "the start shows \"Arch Linux\""
fi
[[ "$result" == ok ]] || fail "${result:-no welcome after ${timeout}s}"
echo "RESULT boot-qemu: PASS"
