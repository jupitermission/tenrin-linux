#!/usr/bin/env bash
# Guest only. The host provides a new scratch image for every invocation.
set -euo pipefail
export PATH=/usr/bin LC_ALL=C
[[ $EUID == 0 && $(cat /sys/class/dmi/id/product_name) == tenrin-disk-test ]]
case ${1:-blank} in
  blank|failure|fail-partition|fail-esp|fail-luks|fail-recovery|duplicate|missing) test=disk_rehearsal ;;
  system) test=system_install ;;
  *) exit 2 ;;
esac
export TENRIN_REHEARSAL=${1:-blank}
ulimit -c 0
udevadm settle --timeout=20

if [[ $test == system_install ]]; then
  for share in store repo; do
    mount --mkdir -t 9p -o trans=virtio,version=9p2000.L,ro,msize=524288 "$share" "/mnt/$share"
  done
  # The live system's part: trust Arch's and Tenrin's keys, by the keys
  # themselves. Packages with a signature beside them have it checked here too.
  pacman-key --init
  pacman-key --populate archlinux
  pacman -U --noconfirm --needed /mnt/store/packages/{archlinux-keyring,efivar,efibootmgr}-[0-9]*.pkg.tar.zst
  install -m644 -t /usr/share/pacman/keyrings/ /mnt/tenrin/keyring/tenrin{.gpg,-trusted,-revoked}
  pacman-key --populate archlinux tenrin
  boot_list=$(efibootmgr)
  [[ -n $boot_list ]]
fi

# The start-up disk must come through untouched. Looking in /boot first mounts
# it if that is left until needed. Read-only, nothing else in the guest can
# change it either (the remount's own write is done before the first reading).
ls /boot >/dev/null
esp=$(findmnt -nro SOURCE -t vfat --mountpoint /boot)
boot=/dev/$(lsblk -ndo PKNAME "$esp")
[[ $(lsblk -ndo SERIAL "$boot") == tenrin-boot-01 ]]
mount -o remount,ro /boot
sectors=$(blockdev --getsz "$boot")
# Both copies of the partition table and all of the start-up partition. Read
# straight from the disk: cached reads could miss a write made another way.
boot_state() {
  sync && {
    dd if="$boot" iflag=direct bs=512 count=34 status=none &&
      dd if="$boot" iflag=direct bs=512 skip=$((sectors - 33)) count=33 status=none &&
      dd if="$esp" iflag=direct bs=1M status=none
  } | sha256sum
}
before=$(boot_state)
if [[ $TENRIN_REHEARSAL == blank ]]; then
  # With Secure Boot on (in an isolated mount namespace), the disk step must
  # refuse and leave the blank disk untouched for the real run right after.
  sb_out=$(unshare --mount bash -euo pipefail -c '
    mount -t tmpfs -o mode=755 tmpfs /sys/firmware/efi/efivars
    printf "\x06\x00\x00\x00\x01" > /sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c
    chmod 644 /sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c
    /mnt/tenrin/rehearsal --ignored --exact disk_rehearsal --nocapture --test-threads=1
  ' 2>&1) && { echo "Secure Boot on was not refused"; exit 1; }
  echo "$sb_out"
  grep -q "Secure Boot is on" <<<"$sb_out" || { echo "Expected Secure Boot refusal"; exit 1; }
  echo "ok: disk step refuses when Secure Boot is on"
fi
rc=0
/mnt/tenrin/rehearsal --ignored --exact "$test" --nocapture --test-threads=1 || rc=$?
after=$(boot_state)
echo "start-up disk before: $before"
echo "start-up disk after:  $after"
[[ $before == "$after" ]] || { echo "The start-up disk changed"; exit 1; }
if [[ -f /run/rehearsal-journal.jsonl ]]; then
  if grep -Eq 'tenrin-secret-|[a-z]{8}(-[a-z]{8}){7}' /run/rehearsal-journal.jsonl; then
    echo "A secret or recovery key appeared in /run/rehearsal-journal.jsonl"
    exit 1
  fi
fi
(( rc == 0 )) || exit "$rc"

if [[ $test == system_install ]]; then
  diff <(echo "$boot_list") <(efibootmgr) || { echo "The firmware's boot list changed"; exit 1; }
  echo "boot list unchanged: $boot_list"
  # The checks for the disk's own first start. The test puts them there, never
  # the installer, and they are the only thing it adds.
  new=/run/installed
  cryptsetup open --key-file /mnt/tenrin/password \
    "/dev/disk/by-partuuid/$(cat /run/installed-partition)" installed
  mount --mkdir -o subvol=/@ /dev/mapper/installed "$new"
  [[ $(cat "$new/etc/machine-id") =~ ^[0-9a-f]{32}$ ]]
  if cmp -s "$new/etc/machine-id" /etc/machine-id; then
    echo "The new system has this one's machine ID"
    exit 1
  fi
  install -Dm755 /mnt/tenrin/tests/installed-check.sh "$new/usr/local/bin/tenrin-installed-check"
  cat > "$new/etc/systemd/system/tenrin-installed-check.service" <<'UNIT'
[Unit]
Description=Tenrin test: check the installed system
[Service]
ExecStart=/usr/local/bin/tenrin-installed-check
UNIT
  ln -s ../tenrin-installed-check.service "$new/etc/systemd/system/multi-user.target.wants/"
  umount "$new"
  cryptsetup close installed
fi
echo "PASS tenrin disk $TENRIN_REHEARSAL"
