#!/usr/bin/env bash
# Run the prebuilt rehearsal integration test in a throwaway VM. Build it in
# packages/tenrin-installer/installer with exactly this, which prints its path:
#   cargo test --release --offline --locked --features rehearsal-hooks --test rehearsal --no-run
# --release builds it the way the package is built. Without it, reading the whole
# disk to see that it is blank takes minutes for each case. The feature adds the test's way in to the disk step; no package build has it.
# INSTALLER_VM_BASE is a folder holding this test's own arch.qcow2 (with its
# vm-session snapshot) and arch-vars.fd. INSTALLER_VM_MEM is the guest's memory.
# The system case also needs INSTALLER_STORE, the saved Arch packages (packages/
# and sync/), and INSTALLER_TENRIN_REPO, Tenrin's signed packages and list. It
# installs Tenrin, then starts the new disk alone, eight times.
# The newest three results folders are kept (tools/installer-vm-tidy.sh).
#
#   tools/installer-vm.sh live [blank|nvme|used|text|all]
# is the whole thing from a built ISO (INSTALLER_ISO) instead, with the real
# installer: see tools/installer-vm-live.sh.
set -euo pipefail
if [[ ${1:-} == live ]]; then
  shift
  exec "$(dirname "$0")/installer-vm-live.sh" "$@"
fi
umask 077
top=$(cd "$(dirname "$0")/.." && pwd)
vm="${VM_DIR:-$HOME/VMs/tenrin}"
base=${INSTALLER_VM_BASE:-$vm/installer-base}
mem=${INSTALLER_VM_MEM:-4G}
[[ ${1:-} == /* && -f $1 && $# -le 2 ]] || {
  echo "usage: $0 /absolute/path/to/rehearsal [all|blank|failure|interruptions|fail-partition|fail-esp|fail-luks|fail-recovery|missing|duplicate|system|everything]" >&2
  echo "       INSTALLER_ISO=/absolute/path/to/tenrin.iso $0 live [blank|nvme|used|text|recovery|all]" >&2
  exit 2
}
case ${2:-all} in
  all) cases=(missing duplicate fail-partition fail-esp fail-luks fail-recovery failure blank) ;;
  interruptions) cases=(fail-partition fail-esp fail-luks fail-recovery failure) ;;
  everything) cases=(missing duplicate fail-partition fail-esp fail-luks fail-recovery failure blank system) ;;
  missing|duplicate|fail-partition|fail-esp|fail-luks|fail-recovery|failure|blank|system) cases=("$2") ;;
  *) exit 2 ;;
esac
[[ $mem =~ ^[1-9][0-9]*[MG]$ ]] || { echo "INSTALLER_VM_MEM must look like 4G or 3072M" >&2; exit 2; }
for file in arch.qcow2 arch-vars.fd; do
  [[ -f $base/$file ]] || { echo "No $file in the VM base folder, $base" >&2; exit 2; }
done
base=$(cd "$base" && pwd -P)
if [[ ${cases[*]} == *system* ]]; then
  store=$(realpath -e "${INSTALLER_STORE:-$vm/installer-store}")
  repo=$(realpath -e "${INSTALLER_TENRIN_REPO:?set this to the folder of signed Tenrin packages}")
  for tool in socat magick tesseract; do
    command -v "$tool" > /dev/null || { echo "The system case needs $tool" >&2; exit 2; }
  done
  # The installer looks too, but this says so before a VM starts.
  names="$top/packages/tenrin-installer/installer/packages.txt"
  lacking=$(comm -23 <(grep -v '^#' "$names" | sort) \
    <(find "$store/packages" "$repo" -name '*.pkg.tar.zst' -printf '%f\n' |
      sed -E 's/-[^-]+-[^-]+-[^-]+$//' | sort -u))
  [[ -z $lacking ]] || { printf 'The folders lack:\n%s\n' "$lacking" >&2; exit 2; }
fi
out=$(mktemp -d "$vm/installer-test.XXXXXXXX")
echo "Results: $out"
# shellcheck source=tools/installer-vm-tidy.sh
source "$top/tools/installer-vm-tidy.sh"
keep_newest_runs "$vm" installer-test "$out"
share="$out/share"
mkdir -p "$share/tests/vm-session"
install -m755 "$1" "$share/rehearsal"
install -m755 "$top/tests/installer-guest.sh" "$share/tests/"
if [[ ${cases[*]} == *system* ]]; then
  # shellcheck source=tools/installer-vm-screen.sh
  source "$top/tools/installer-vm-screen.sh"
  printf %s "$password" > "$share/password"
  install -m755 "$top/tests/installed-check.sh" "$share/tests/"
  install -m644 "$names" "$share/packages.txt"
  install -Dm644 -t "$share/keyring/" "$top"/packages/tenrin-keyring/tenrin{.gpg,-trusted,-revoked}
fi
# Tools the throwaway guest image lacks, checked against Arch's sums on the host.
mkdir -p "$share/pkgs"
cp "$vm"/guest-pkgs/*.pkg.tar.zst "$share/pkgs/"
cat > "$share/tests/vm-session/system.sh" <<'GUEST'
#!/usr/bin/env bash
set -euo pipefail
exec >/dev/ttyS0 2>&1
mode=$(cat /mnt/tenrin/mode)
finish() {
  if [[ $? == 0 ]]; then
    echo "TENRIN-VM-$mode-PASS"
  else
    echo "TENRIN-VM-$mode-FAIL"
  fi
  systemctl --no-block poweroff
}
trap finish EXIT
[[ $(cat /sys/class/dmi/id/product_name) == tenrin-disk-test ]]
ulimit -c 0
# Disable the guest's piped dump handler too.
echo core > /proc/sys/kernel/core_pattern
# The boot disk is a snapshot=on copy, so installing here changes nothing kept.
pacman -U --noconfirm --needed /mnt/tenrin/pkgs/*.pkg.tar.zst
for tool in sfdisk blkid blockdev lsblk udevadm mount umount findmnt mkfs.fat mkfs.btrfs btrfs cryptsetup systemd-cryptenroll; do
  command -v "$tool" >/dev/null || { echo "missing tool: $tool"; exit 1; }
done
udevadm settle --timeout=30
lsblk -b -o PATH,TYPE,SERIAL,MODEL,WWN,SIZE,MOUNTPOINTS
bash /mnt/tenrin/tests/installer-guest.sh "$mode"
GUEST
chmod 755 "$share/tests/vm-session/system.sh"
# Repeated runs may refer to a previous original.sha256 for this same VM.
if [[ -n ${VM_BASELINE:-} ]]; then
  [[ -f $VM_BASELINE ]]
  read -r digest image < "$VM_BASELINE"
  [[ $digest =~ ^[0-9a-f]{64}$ && $image == "$base/arch.qcow2" ]]
  printf '%s  %s\n' "$digest" "$image" > "$out/original.sha256"
else
  sha256sum "$base/arch.qcow2" > "$out/original.sha256"
fi
# This proves only that the base copy was not touched. QEMU never opens it, so it
# says nothing about the disk step: the bystander disk below and the start-up
# disk check in tests/installer-guest.sh do that.
verify_original() {
  sha256sum --check "$out/original.sha256" || exit 1
}
ended() {
  if declare -F stop_installed > /dev/null; then stop_installed; fi
  verify_original
}
trap ended EXIT
cp --reflink=auto "$base/arch.qcow2" "$out/boot.qcow2"
cp "$base/arch-vars.fd" "$out/vars.fd"
qemu-img snapshot -a vm-session "$out/boot.qcow2"
# The bystander: a writable disk of data that no case may change. It has the
# target's size and model, so only its serial sets it apart.
yes 'tenrin bystander: keep this' | head -c 16M > "$out/pattern" || true
[[ $(stat -c %s "$out/pattern") == $((16 << 20)) ]]
truncate -s 32G "$out/keep.raw"
for offset in 0 $((16 << 30)) $(((32 << 30) - (16 << 20))); do
  dd if="$out/pattern" of="$out/keep.raw" bs=1M seek="$offset" oflag=seek_bytes conv=notrunc status=none
done
cp --reflink=auto "$out/keep.raw" "$out/keep-original.raw"
bystander_checksum() {
  {
    dd if="$out/keep.raw" bs=1M count=16 status=none
    dd if="$out/keep.raw" bs=1M skip=16384 count=16 status=none
    dd if="$out/keep.raw" bs=1M skip=32752 count=16 status=none
  } | sha256sum | awk '{print $1}'
}
bystander_sha=$(bystander_checksum)
echo "bystander sha256: $bystander_sha"
# Compares every byte of both disks AND re-verifies the explicit SHA-256
# checksum of the bystander disk's data regions before and after each case.
check_bystander() {
  qemu-img compare -f raw -F raw "$out/keep-original.raw" "$out/keep.raw" || {
    echo "The bystander disk changed or could not be compared ($1)" >&2
    exit 1
  }
  local now_sha
  now_sha=$(bystander_checksum)
  [[ $now_sha == "$bystander_sha" ]] || {
    echo "The bystander disk checksum changed ($1): expected $bystander_sha, got $now_sha" >&2
    exit 1
  }
}
# The duplicate is the start-up disk's twin in size as well as serial.
boot_size=$(qemu-img info -f qcow2 "$out/boot.qcow2" | sed -n 's/^virtual size:.*(\([0-9]*\) bytes)$/\1/p')
[[ $boot_size =~ ^[0-9]+$ ]]
for mode in "${cases[@]}"; do
  echo "$mode" > "$share/mode"
  case $mode in
    missing) target='virtio-blk-pci,drive=target' ;;
    duplicate) target='virtio-blk-pci,drive=target,serial=tenrin-boot-01' ;;
    blank|failure|fail-partition|fail-esp|fail-luks|fail-recovery|system) target='scsi-hd,bus=scsi.0,drive=target,product=QEMU HARDDISK,serial=tenrin-blank-02' ;;
  esac
  log="$out/$mode.log"
  size=32G
  limit=600s
  folders=()
  [[ $mode != duplicate ]] || size=$boot_size
  if [[ $mode == system ]]; then
    size=40G
    limit=3600s
    folders=(
      -virtfs "local,path=$store,mount_tag=store,security_model=none,readonly=on"
      -virtfs "local,path=$repo,mount_tag=repo,security_model=none,readonly=on"
    )
  fi
  qemu-img create -f qcow2 "$out/$mode.qcow2" "$size"
  check_bystander "before $mode"
  # No network or physical devices. The target and bystander images keep writes.
  rc=0
  timeout -k 10s "$limit" qemu-system-x86_64 \
    -nodefaults -machine q35 -vga std -enable-kvm -cpu host -smp 4 -m "$mem" -display none -nic none -no-reboot \
    -smbios type=1,product=tenrin-disk-test \
    -drive if=pflash,format=raw,readonly=on,file=/usr/share/edk2/x64/OVMF_CODE.4m.fd \
    -drive "if=pflash,format=raw,snapshot=on,file=$out/vars.fd" \
    -drive "if=none,id=boot,format=qcow2,snapshot=on,file=$out/boot.qcow2" \
    -device virtio-blk-pci,drive=boot,bootindex=0,serial=tenrin-boot-01 \
    -device virtio-scsi-pci,id=scsi \
    -drive "if=none,id=target,format=qcow2,file=$out/$mode.qcow2" \
    -device "$target" \
    -drive "if=none,id=keep,format=raw,file=$out/keep.raw" \
    -device 'scsi-hd,bus=scsi.0,drive=keep,product=QEMU HARDDISK,serial=tenrin-keep-03' \
    -virtfs "local,path=$share,mount_tag=tenrin,security_model=none,readonly=on" \
    "${folders[@]}" \
    -serial "file:$log" || rc=$?
  cat "$log"
  check_bystander "after $mode"
  if grep -Eq 'tenrin-secret-|[a-z]{8}(-[a-z]{8}){7}' "$log"; then
    echo "A secret or recovery key appeared in $log" >&2
    exit 1
  fi
  (( rc == 0 )) || exit "$rc"
  grep -F "test result: ok. 1 passed; 0 failed;" "$log"
  tr -d '\r' < "$log" | grep -Fx "TENRIN-VM-$mode-PASS"
  if [[ $mode == system ]]; then run_installed; fi
done
