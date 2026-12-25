#!/usr/bin/env bash
# Sourced by tools/installer-vm.sh: starts the installed disk by itself, reads
# its screen and types on its keyboard. Everything is waited for, with a limit.
# Uses $out, $mem, $share, $store and $repo. The VM has no window, so no key
# can reach the laptop's own desktop.
# shellcheck shell=bash disable=SC2154

vm_pid=""
presser=""
watcher=""
monitor="$out/monitor.sock"
keys="$out/keys.sock"
vars="$out/system-vars.fd"

stop_installed() {
  stop_pressing
  stop_watching
  [[ -n $vm_pid ]] || return 0
  kill "$vm_pid" 2>/dev/null || true
  wait "$vm_pid" 2>/dev/null || true
  vm_pid=""
}
give_up() {
  echo "FAILED: $1" >&2
  save_screen gave-up
  tail -n 40 "$serial" >&2 || true
  exit 1
}
alive() { kill -0 "$vm_pid" 2>/dev/null || give_up "the VM stopped while waiting for $1"; }

# start_installed <name>: the target disk alone, with the same firmware
# settings each time, blank at first. No network and no other disk.
# Set installed_disk=nvme to boot the target as an NVMe drive instead of SCSI.
start_installed() {
  local scsi_args=(-device 'virtio-scsi-pci,id=scsi')
  local target_device='scsi-hd,bus=scsi.0,drive=target,bootindex=0,product=QEMU HARDDISK,serial=tenrin-blank-02'
  if [[ ${installed_disk:-scsi} == nvme ]]; then
    scsi_args=()
    target_device='nvme,drive=target,bootindex=0,serial=tenrin-blank-02'
  fi
  serial="$out/$1.log"
  : > "$serial"
  rm -f "$monitor" "$keys"
  qemu-system-x86_64 \
    -nodefaults -machine q35 -enable-kvm -cpu host -smp 4 -m "$mem" -display none -nic none -no-reboot \
    -device virtio-vga \
    -smbios type=1,product=tenrin-disk-test \
    -drive if=pflash,format=raw,readonly=on,file=/usr/share/edk2/x64/OVMF_CODE.4m.fd \
    -drive "if=pflash,format=raw,file=$vars" \
    "${scsi_args[@]}" \
    -drive "if=none,id=target,format=qcow2,file=$out/system.qcow2" \
    -device "$target_device" \
    -virtfs "local,path=$share,mount_tag=tenrin,security_model=none,readonly=on" \
    -virtfs "local,path=$store,mount_tag=store,security_model=none,readonly=on" \
    -virtfs "local,path=$repo,mount_tag=repo,security_model=none,readonly=on" \
    -monitor "unix:$monitor,server=on,wait=off" \
    -chardev "socket,id=keys,path=$keys,server=on,wait=off" -mon chardev=keys,mode=readline \
    -serial "file:$serial" 2> "$out/$1-qemu.log" &
  vm_pid=$!
  local end=$((SECONDS + 20))
  until [[ -S $monitor && -S $keys ]]; do
    alive "its monitor"
    (( SECONDS < end )) || give_up "the VM's monitor did not open"
    sleep 0.2
  done
}

tell() { printf '%s\n' "$@" | socat - "UNIX-CONNECT:$monitor" > /dev/null; }
press() { tell "${@/#/sendkey }"; }

# Presses a key again and again until stopped, over a monitor of its own as each
# takes one caller at a time. Looking at the screen is too slow to catch a menu
# that waits one second.
keep_pressing() {
  while printf 'sendkey %s\n' "$1"; do sleep 0.3; done 2>/dev/null |
    socat - "UNIX-CONNECT:$keys" > /dev/null 2>&1 &
  presser=$!
}
stop_pressing() {
  [[ -n $presser ]] || return 0
  kill "$presser" 2>/dev/null || true
  wait "$presser" 2>/dev/null || true
  presser=""
}

# Keeps a picture of the screen about seven times a second until stopped, over
# the same spare monitor as keep_pressing: a menu shown for one second can't
# slip between two looks.
keep_watching() {
  rm -rf "$out/watched"
  mkdir "$out/watched"
  local n=0
  while printf 'screendump %s/%04d.ppm\n' "$out/watched" "$((n++))"; do sleep 0.15; done 2>/dev/null |
    socat - "UNIX-CONNECT:$keys" > /dev/null 2>&1 &
  watcher=$!
}
stop_watching() {
  [[ -n $watcher ]] || return 0
  kill "$watcher" 2>/dev/null || true
  wait "$watcher" 2>/dev/null || true
  watcher=""
}
# Reads each different picture once, and fails if the boot menu is in any.
menu_stayed_hidden() {
  local picture sum seen=" " looks=0 different=0
  for picture in "$out"/watched/*.ppm; do
    # The last one may be cut short.
    magick identify "$picture" > /dev/null 2>&1 || continue
    looks=$((looks + 1))
    sum=$(sha256sum < "$picture")
    [[ $seen != *" $sum "* ]] || continue
    seen+="$sum "
    different=$((different + 1))
    magick "$picture" -colorspace Gray -negate -resize 300% "$out/read.png"
    if tesseract "$out/read.png" - --psm 6 2>/dev/null | grep -Eiq 'ARROWS|Firmware Setup|Blank Entry'; then
      magick "$picture" "$out/boot-menu-not-hidden.png"
      give_up "the boot menu showed without a key"
    fi
  done
  (( looks >= 20 )) || give_up "only $looks pictures of the start were kept"
  rm -rf "$out/watched"
  echo "the boot menu stayed hidden: $looks looks, $different different"
}

# The screen now, in $out/screen.ppm.
look() {
  local end=$((SECONDS + 10))
  rm -f "$out/screen.ppm"
  tell "screendump $out/screen.ppm" || return 1
  until magick identify "$out/screen.ppm" > /dev/null 2>&1; do
    (( SECONDS < end )) || return 1
    sleep 0.1
  done
}
save_screen() {
  if [[ -S $monitor ]] && look; then magick "$out/screen.ppm" "$out/$1.png"; fi
  return 0
}
# Light text on a dark screen, turned over and enlarged for tesseract. Read
# twice: as it is, then its blue part alone. Orange has no blue in it, so
# Tenrin's name goes, which tesseract can't read past.
read_screen() {
  magick "$out/screen.ppm" -colorspace Gray -negate -resize 300% "$out/read.png"
  tesseract "$out/read.png" - --psm 6 2>/dev/null
  magick "$out/screen.ppm" -channel B -separate +channel -negate -resize 300% "$out/read.png"
  tesseract "$out/read.png" - --psm 6 2>/dev/null
}

# wait_screen <words> <seconds> <picture>: until the words are there.
wait_screen() {
  local end=$((SECONDS + $2))
  echo "waiting for the screen to say: $1"
  while :; do
    alive "the words $1"
    if look && read_screen > "$out/read.txt" && grep -Eiq "$1" "$out/read.txt"; then
      magick "$out/screen.ppm" "$out/$3.png"
      return 0
    fi
    (( SECONDS < end )) || give_up "the screen never said $1; it said: $(cat "$out/read.txt")"
    sleep 0.3
  done
}
# Until two looks in a row are the same.
wait_still() {
  local end=$((SECONDS + 30)) last="" now
  while :; do
    alive "a still screen"
    look || give_up "the screen could not be read"
    now=$(sha256sum < "$out/screen.ppm")
    [[ $now != "$last" ]] || return 0
    last=$now
    (( SECONDS < end )) || give_up "the screen kept changing"
    sleep 0.5
  done
}
# Presses a key and waits for the screen to answer.
press_and_see() {
  local before end=$((SECONDS + 10))
  look || give_up "the screen could not be read"
  before=$(sha256sum < "$out/screen.ppm")
  press "$1"
  until look && [[ $(sha256sum < "$out/screen.ppm") != "$before" ]]; do
    alive "an answer to the key $1"
    (( SECONDS < end )) || give_up "the key $1 did nothing"
    sleep 0.2
  done
}

# wait_serial <line> <seconds>: until the checks inside say so.
wait_serial() {
  local end=$((SECONDS + $2))
  echo "waiting for $1"
  until tr -d '\r' < "$serial" | grep -Eq "^$1"; do
    if grep -Eq '^TENRIN-[A-Z]+-FAIL' "$serial"; then give_up "a check inside the system failed"; fi
    alive "$1"
    (( SECONDS < end )) || give_up "$1 never came"
    sleep 1
  done
}
wait_off() {
  local end=$((SECONDS + 120))
  while kill -0 "$vm_pid" 2>/dev/null; do
    (( SECONDS < end )) || give_up "the VM did not switch itself off"
    sleep 1
  done
  wait "$vm_pid" || give_up "QEMU failed"
  vm_pid=""
}

# The password, and the keys that make it on a British keyboard. On an American
# one the same keys make other characters, so it opens nothing unless the
# layout is right: £ @ ~ " and # are all somewhere else there.
# shellcheck disable=SC2034 # tools/installer-vm.sh writes it to the share
password='Te#n£@~"rin9'
password_keys=(shift-t e backslash n shift-3 shift-apostrophe shift-backslash shift-2 r i n 9)

# The same for three more keyboards, each with characters that are somewhere
# else on the others. The keys are QEMU's: places on an American keyboard.
# shellcheck disable=SC2034 # written to the share below
declare -A layout_passwords=([us]='Az"@#\|yq;' [de]='Zy#+?q-"9&' [fr]='Azq?9!m(;"')
declare -A layout_keys=(
  [us]='shift-a z shift-apostrophe shift-2 shift-3 backslash shift-backslash y q semicolon'
  [de]='shift-y z backslash bracket_right shift-minus q slash shift-2 9 shift-6'
  [fr]='shift-q w a shift-m shift-9 slash semicolon 5 comma 3'
)

# unlock <picture> [layout]
unlock() {
  local typed=("${password_keys[@]}")
  [[ -z ${2:-} ]] || read -ra typed <<< "${layout_keys[$2]}"
  wait_screen 'passphrase|password' 180 "$1"
  press "${typed[@]}" ret
}

# A package with nothing but a file in it, for the test to remove and get back.
make_stand_in() {
  local folder="$out/stand-in"
  mkdir -p "$folder/usr/share/tenrin-test"
  echo "here" > "$folder/usr/share/tenrin-test/stand-in"
  printf '%s\n' 'pkgname = tenrin-test-stand-in' 'pkgbase = tenrin-test-stand-in' 'pkgver = 1-1' \
    'pkgdesc = For the installer test' 'arch = any' 'size = 5' 'builddate = 1' > "$folder/.PKGINFO"
  chmod -R u=rwX,go=rX "$folder"
  tar --owner=0 --group=0 -C "$folder" -cf "$share/stand-in.pkg.tar" .PKGINFO usr
}

# From the hidden menu to the newest restore point: a key the menu has no use for
# is pressed until it is there. Then, from the system's own line: down to
# Snapshots, open it, down to the newest, open that, down to its kernel, start it.
start_restore_point() { # start_restore_point <picture>
  keep_pressing z
  wait_screen 'Snapshots' 90 "$1"
  stop_pressing
  wait_still
  local key
  for key in down ret down ret down; do press_and_see "$key"; done
  save_screen "$1-restore-point"
  press_and_see ret
}
newest_said() {
  local newest
  newest=$(tr -d '\r' < "$serial" | sed -n 's/^TENRIN-NEWEST //p')
  [[ $newest =~ ^[0-9]+$ ]] || give_up "no newest restore point"
  echo "$newest"
}

# The cover starts on the console. A slow boot can hit the cover's 20-second
# deadline before Hyprland starts, so look for it straight after the password:
# the name where it was, and nothing where the box was. The places are those in
# packages/tenrin-plymouth/start-up.h, on a screen at least 448 wide.
wait_start_up_cover() {
  local width height size wide tall x y box name under end=$((SECONDS + 10))
  read -r width height < <(magick identify -format '%w %h\n' "$out/disk-prompt.png")
  size=$(( height > 1080 ? height : 1080 ))
  wide=$((400 * size / 1080)) tall=$((82 * size / 1080))
  x=$(((width - wide) / 2)) y=$(((height - tall) / 2))
  box=$((y + tall + 48 * size / 1080))
  name="${wide}x${tall}+$x+$y"
  under="${wide}x$((60 * size / 1080))+$x+$((box - 4))"
  # Light moves along the lines beside the letters, so only the solid letters are
  # compared: thinning the picture leaves them and loses the lines.
  magick "$out/disk-prompt.png" -crop "$name" +repage -colorspace gray -threshold 25% \
    -bordercolor black -border 4 -morphology Erode Square:2 -shave 4x4 +repage "$out/letters.png"
  magick "$out/disk-prompt.png" -crop "$name" +repage "$out/letters.png" \
    -compose multiply -composite "$out/unlock-name.png"
  while (( SECONDS < end )); do
    if look &&
      [[ $(magick "$out/screen.ppm" -crop "$under" -format '%[fx:maxima<0.1]' info:) == 1 ]] &&
      magick "$out/screen.ppm" -crop "$name" +repage "$out/letters.png" \
        -compose multiply -composite "$out/cover-name.png" &&
      magick compare -metric AE -fuzz 2% "$out/unlock-name.png" "$out/cover-name.png" null: 2>/dev/null; then
      magick "$out/screen.ppm" "$out/start-up-cover.png"
      return
    fi
    sleep 0.1
  done
  give_up "the start-up cover was never seen"
}

run_installed() {
  cp /usr/share/edk2/x64/OVMF_VARS.4m.fd "$vars"
  make_stand_in
  local layout
  for layout in us de fr; do
    printf %s "${layout_passwords[$layout]}" > "$share/password-$layout"
  done

  echo "Second start: the new disk alone"
  start_installed system-second
  keep_watching
  unlock disk-prompt
  stop_watching
  wait_start_up_cover
  wait_serial TENRIN-SYSTEM-WAITING 300
  wait_serial TENRIN-SYSTEM-DESKTOP 330
  wait_still
  magick "$out/screen.ppm" "$out/desktop.png"
  (( $(magick identify -format %k "$out/desktop.png") > 50 )) || give_up "the desktop is blank"
  touch "$share/desktop-seen"
  wait_serial TENRIN-SYSTEM-ASKING 1200
  save_screen restart-asks
  touch "$share/asking-seen"
  wait_serial TENRIN-SYSTEM-PASS 1800
  wait_off
  menu_stayed_hidden
  local newest
  newest=$(newest_said)

  echo "Third start: restore point $newest, from the menu"
  start_installed system-third
  start_restore_point boot-menu
  unlock disk-prompt-restore-point
  wait_serial "TENRIN-RESTORED-FROM $newest\$" 300
  wait_serial TENRIN-RESTORE-ASKING 180
  sleep 30 # it must not go by itself
  wait_screen 'Keep this one' 25 restore-point-question
  wait_serial TENRIN-RESTORE-PASS 180
  wait_off

  echo "Fourth start: the system itself, with the start-up files made again"
  start_installed system-fourth
  unlock disk-prompt-again
  wait_serial TENRIN-AGAIN-PASS 900
  wait_off
  newest=$(newest_said)

  echo "Fifth start: restore point $newest, put back for good"
  start_installed system-fifth
  start_restore_point boot-menu-put-back
  unlock disk-prompt-put-back
  wait_serial TENRIN-PUTBACK-PASS 600
  wait_off

  echo "Sixth start: the system that was put back, chosen by nobody"
  start_installed system-sixth
  unlock disk-prompt-put-back-after
  wait_serial TENRIN-RESTORED-PASS 900
  wait_off

  for layout in us de fr; do
    echo "Another keyboard: $layout"
    start_installed "system-$layout"
    unlock "disk-prompt-$layout" "$layout"
    wait_serial "TENRIN-LAYOUT-OPENED $layout" 300
    wait_serial TENRIN-LAYOUT-PASS 600
    wait_off
  done
  # The password must not have reached anything that was written down.
  if grep -laF -f "$share/password" "$out"/*.log; then
    echo "The password is in a log" >&2
    exit 1
  fi
  echo "PASS tenrin system"
}
