#!/usr/bin/env bash
# The live stick, as a person would use it: starts a built ISO as a USB stick in
# a throwaway VM with no network and no window, answers the installer's five
# questions on the keyboard, takes the stick out, and checks the system it made.
# tools/installer-vm.sh live runs it.
#
#   INSTALLER_ISO=/absolute/path/to/tenrin.iso \
#   INSTALLER_TENRIN_REPO=<the signed packages the ISO was built from> \
#     tools/installer-vm.sh live [blank|nvme|used|text|recovery|all]
#
#   blank    a new disk: closes the installer, opens it again from the menu,
#            installs, then runs every check on the installed system
#   nvme     a new NVMe disk: installs onto /dev/nvme0n1 beside a SCSI bystander,
#            then runs every check on the installed NVMe system
#   used     a USB disk with partitions and files on it, beside an older one with
#            an MBR, plugged in later, and one with an encrypted partition. None
#            may be mounted, all must be offered. Installs, and starts it
#   text     the safe graphics entry: the installer opens as text, closing it
#            leaves a shell, and the second screen has one too. Its root half
#            refuses a short password. Installs nothing
#   recovery boots the live ISO beside an encrypted Tenrin disk and a bystander,
#            enrols and rotates a recovery key, resets the user password via
#            tenrin-reset-password (unlocked and locked, with recovery key and
#            passphrase), rotates the LUKS2 passphrase, boots the recovered disk
#            when a full install image is available, and checks zero secret leaks
#   all      one after the other (the default)
#
# INSTALLER_STORE is the saved Arch packages (as for the system case), and
# INSTALLER_VM_MEM the VM's memory (4G). Nothing is installed or downloaded on
# the laptop. Pictures and logs go to the results folder it names.
# The newest three are kept (tools/installer-vm-tidy.sh).
set -euo pipefail
umask 077

# ---------------------------------------------------------------------------
# THE INSTALLER'S WORDS AND KEYS. packages/tenrin-installer writes the screens:
# when its words change, change them here, and only here.
# Words are patterns (grep -Ei) that must be on the screen; keys are QEMU's.
words_keyboard='Which keyboard do you have'
# The row below the chosen one: tesseract misreads the highlighted row. That
# English (UK) really was chosen shows later, as the password only opens the
# disk if it was typed on that layout.
words_keyboard_chosen='English \(US\)'
words_disk='Which disk should Tenrin go on'
words_name='What.?s your name'
words_password='Choose a password'
words_erase='Type erase'
# The target is 40 GiB, which the installer calls 43 GB, and the bystander
# 34 GB. The last screen names the disk again, with its exact serial and byte
# size, so this is what stops the test from erasing the wrong one.
words_target_size='\b43 ?GB'
words_target_serial='tenrin-blank-02'
words_exact_bytes='bytes'
words_other_sizes=('\b34 ?GB' '\b52 ?GB' '\b64 ?GB') # the used case's other disks
words_disk_refused='Can.?t be used'
words_progress='Installing Tenrin on'
words_done='Take out the USB stick'
words_failed='wasn.?t installed|stopped before it was done|Another install is still running'

keys_close=(esc)
keys_keyboard=(ret)          # English (UK) is already chosen
keys_next_disk=(down)        # the first disk listed is chosen already
keys_disk=(ret)
keys_after_full_name=(tab)   # from the full name to the username
keys_clear_username=(ctrl-u) # the suggestion made from the full name
keys_after_username=(ret)
keys_after_password=(ret)    # to typing it again
keys_after_second_password=(ret)
keys_erase=(e r a s e)
keys_confirm=(ret)
keys_restart=(ret)

full_name_keys=(shift-a d a spc shift-l o v e l a c e) # Ada Lovelace
username_keys=(a d a)                                  # run_installed signs in as ada
# ---------------------------------------------------------------------------

top=$(cd "$(dirname "$0")/.." && pwd)
vm="$HOME/VMs/tenrin"
mem=${INSTALLER_VM_MEM:-4G}
if (($# == 0)); then
  cases=(text blank nvme used recovery)
else
  cases=()
  for arg in "$@"; do
    case $arg in
      all) cases+=(text blank nvme used recovery) ;;
      blank | nvme | used | text | recovery) cases+=("$arg") ;;
      *)
        echo "usage: INSTALLER_ISO=/path/to/tenrin.iso tools/installer-vm.sh live [blank|nvme|used|text|recovery|all]..." >&2
        exit 2
        ;;
    esac
  done
fi
[[ $mem =~ ^[1-9][0-9]*[MG]$ ]] || { echo "INSTALLER_VM_MEM must look like 4G or 3072M" >&2; exit 2; }
iso=$(realpath -e "${INSTALLER_ISO:?set this to the ISO that tools/build-iso.sh made}")
store=$(realpath -e "${INSTALLER_STORE:-$vm/installer-store}")
repo=$(realpath -e "${INSTALLER_TENRIN_REPO:-$top/out/repo}")
for tool in socat magick tesseract sfdisk mkfs.fat mkfs.ext4 mkfs.btrfs mkswap cryptsetup; do
  command -v "$tool" > /dev/null || { echo "This test needs $tool" >&2; exit 2; }
done

results=$(mktemp -d "$vm/installer-test.live.XXXXXXXX")
echo "Results: $results"
# shellcheck source=tools/installer-vm-tidy.sh
source "$top/tools/installer-vm-tidy.sh"
keep_newest_runs "$vm" installer-test.live "$results"

serial_in=""
line_pid=""
step_number=0
ended() {
  if declare -F stop_installed > /dev/null; then stop_installed; fi
  hang_up
}
hang_up() {
  [[ -z $line_pid ]] || kill "$line_pid" 2>/dev/null || true
  line_pid=""
  [[ -z $serial_in ]] || exec {serial_in}>&-
  serial_in=""
}
trap ended EXIT

# place <megabytes in>: what is in $part, into the disk $raw.
place() {
  dd if="$part" of="$raw" bs=1M seek="$1" conv=notrunc,sparse status=none
  rm "$part"
}
# A 40 GB disk with someone's old system on it: a start-up partition, ext4 and
# Btrfs, each with a file in it. Made as a file, as an ordinary user.
make_used_disk() {
  local raw="$out/used.raw" part="$out/part.img" files="$out/old-files"
  mkdir -p "$files"
  echo "an old letter" > "$files/letter.txt"
  truncate -s 40G "$raw"
  sfdisk --quiet "$raw" <<'TABLE'
label: gpt
start=1MiB, size=512MiB, type=U
start=513MiB, size=8GiB, type=L
start=8705MiB, size=20GiB, type=L
TABLE
  truncate -s 512M "$part" && mkfs.fat -F 32 -n OLDBOOT "$part" > /dev/null && place 1
  truncate -s 8G "$part" && mkfs.ext4 -q -L old-system -d "$files" "$part" && place 513
  truncate -s 20G "$part" && mkfs.btrfs -q -L old-home --rootdir "$files" "$part" && place 8705
  qemu-img convert -f raw -O qcow2 "$raw" "$1"
  rm -r "$raw" "$files"
}

# Two more disks that must stay as they are: an older one with an MBR and swap
# on it, and one with an encrypted partition.
make_other_disks() {
  local raw="$out/mbr.raw" part="$out/part.img" files="$out/old-files"
  mkdir -p "$files"
  echo "an old letter" > "$files/letter.txt"
  truncate -s 60G "$raw"
  sfdisk --quiet "$raw" <<'TABLE'
label: dos
start=1MiB, size=512MiB, type=c
start=513MiB, size=1GiB, type=82
start=1537MiB, size=8GiB, type=83
TABLE
  truncate -s 512M "$part" && mkfs.fat -F 32 -n OLDFAT "$part" > /dev/null && place 1
  truncate -s 1G "$part" && mkswap -q "$part" && place 513
  truncate -s 8G "$part" && mkfs.ext4 -q -L old-files -d "$files" "$part" && place 1537
  rm -r "$files"

  raw="$out/luks.raw"
  truncate -s 48G "$raw"
  echo 'start=1MiB, type=L' | sfdisk --quiet --label gpt "$raw"
  # Only its first part is ever written, so the rest needn't be made.
  truncate -s 64M "$part"
  printf 'an old passphrase' | cryptsetup luksFormat --batch-mode --type luks2 \
    --pbkdf pbkdf2 --pbkdf-force-iterations 1000 --key-file - "$part"
  place 1
  for raw in mbr luks; do cp --reflink=auto "$out/$raw.raw" "$out/$raw-original.raw"; done
}

# A standalone older-style encrypted disk (GPT + EFI + LUKS2 with passphrase
# only, no recovery key) used when the recovery case runs without an existing
# installed Tenrin disk.
make_older_encrypted_disk() {
  local raw="$out/older.raw" part="$out/part.img"
  truncate -s 2G "$raw"
  sfdisk --quiet "$raw" <<'TABLE'
label: gpt
start=1MiB, size=256MiB, type=U
start=257MiB, size=1536MiB, type=L
TABLE
  truncate -s 256M "$part" && mkfs.fat -F 32 -n EFI "$part" > /dev/null && place 1
  truncate -s 1536M "$part"
  printf %s "$password" | cryptsetup luksFormat --batch-mode --type luks2 \
    --pbkdf pbkdf2 --pbkdf-force-iterations 1000 --key-file - "$part"
  place 257
  qemu-img convert -f raw -O qcow2 "$raw" "$1"
  rm "$raw"
}

# The stick, the target and the bystander, with an ordinary PC around them. The
# stick can be written to, so finding it unchanged means something.
start_live() {
  local fifo="$out/line.in" line="$out/line.sock"
  local target='scsi-hd,bus=scsi.0,scsi-id=0,drive=target,product=QEMU HARDDISK,serial=tenrin-blank-02'
  local others=()
  if [[ $kind == used ]]; then
    target='usb-storage,id=target-usb,bus=usb.0,drive=target,serial=tenrin-blank-02'
    others=(
      -drive "if=none,id=luks,format=raw,file=$out/luks.raw"
      -device 'scsi-hd,bus=scsi.0,scsi-id=2,drive=luks,product=QEMU HARDDISK,serial=tenrin-luks-05'
      # Plugged in later.
      -drive "if=none,id=mbr,format=raw,file=$out/mbr.raw"
    )
  elif [[ $kind == nvme ]]; then
    target='nvme,drive=target,serial=tenrin-blank-02'
  fi
  serial="$out/live.log"
  : > "$serial"
  rm -f "$monitor" "$keys" "$line" "$fifo"
  mkfifo "$fifo"
  exec {serial_in}<> "$fifo"
  qemu-system-x86_64 \
    -nodefaults -machine q35 -enable-kvm -cpu host -smp 4 -m "$mem" -display none -nic none -no-reboot \
    -device virtio-vga \
    -smbios type=1,product=tenrin-disk-test \
    -drive if=pflash,format=raw,readonly=on,file=/usr/share/edk2/x64/OVMF_CODE.4m.fd \
    -drive "if=pflash,format=raw,file=$out/live-vars.fd" \
    -device qemu-xhci,id=usb \
    -drive "if=none,id=stick,format=raw,file=$out/stick.raw" \
    -device usb-storage,id=stick-usb,bus=usb.0,drive=stick,serial=tenrin-stick-01,removable=on,bootindex=0 \
    -device virtio-scsi-pci,id=scsi \
    -drive "if=none,id=target,format=qcow2,file=$out/system.qcow2" \
    -device "$target" \
    -drive "if=none,id=keep,format=raw,file=$out/keep.raw" \
    -device 'scsi-hd,bus=scsi.0,scsi-id=1,drive=keep,product=QEMU HARDDISK,serial=tenrin-keep-03' \
    "${others[@]}" \
    -virtfs "local,path=$share,mount_tag=tenrin,security_model=none,readonly=on" \
    -monitor "unix:$monitor,server=on,wait=off" \
    -chardev "socket,id=keys,path=$keys,server=on,wait=off" -mon chardev=keys,mode=readline \
    -chardev "socket,id=line,path=$line,server=on,wait=on" -serial chardev:line \
    2> "$out/live-qemu.log" &
  vm_pid=$!
  # QEMU waits for this before it starts, so no line is missed.
  socat - "UNIX-CONNECT:$line,retry=100,interval=0.1" < "$fifo" >> "$serial" 2> "$out/line.err" &
  line_pid=$!
  local end=$((SECONDS + 20))
  until [[ -S $monitor && -S $keys ]]; do
    alive "its monitor"
    (( SECONDS < end )) || give_up "the VM's monitor did not open"
    sleep 0.2
  done
}

# What the VM's monitor answers.
ask() { printf '%s\n' "$1" | socat -t 3 - "UNIX-CONNECT:$monitor" | tr -d '\r'; }

# QEMU counts every write it is given, so this can't miss one. Its table has a
# line for each disk, then one for its reads and one for its writes.
writes_to() { # writes_to <disk>: how many, from the table on standard input
  awk -v disk="$1" '
    $1 == disk || $1 == disk ":" { here = 1; next }
    here && $1 == "Write:" { if ($3 ~ /^[0-9]+$/) print $3; exit }'
}
no_writes() { # no_writes <disk> <when>
  local count
  count=$(ask "info blockstats" | writes_to "$1")
  [[ -n $count ]] || give_up "QEMU gave no count of writes to the $1 disk"
  [[ $count == 0 ]] || give_up "the $1 disk was written to $2: $count times"
  echo "ok: nothing written to the $1 disk $2"
}

say() { printf '%s\n' "$1" >&"$serial_in"; }
# The shell on the serial line. Asked again until it answers, as it drops what
# is typed while it starts.
wait_shell() {
  local end=$((SECONDS + 120)) next=0
  until grep -q 'TENRIN-LIVE-READY' "$serial"; do
    alive "the live system's shell"
    (( SECONDS < end )) || give_up "the serial line gave no shell"
    if (( SECONDS >= next )); then
      # In two pieces, so that seeing it typed isn't taken for the answer.
      say 'echo TENRIN-LIVE""-READY'
      next=$((SECONDS + 5))
    fi
    sleep 0.5
  done
  # Waited for: sudo would swallow anything typed while it is still running.
  say 'sudo -n mount --mkdir -t 9p -o trans=virtio,version=9p2000.L,ro tenrin /mnt/tenrin </dev/null && echo TENRIN-LIVE""-SHARE'
  end=$((SECONDS + 60))
  until grep -q 'TENRIN-LIVE-SHARE' "$serial"; do
    alive "the test's folder"
    (( SECONDS < end )) || give_up "the test's folder could not be opened in the live system"
    sleep 0.5
  done
}
# live_step <step> <seconds>: one of the steps in tests/live-guest.sh.
live_step() {
  local end=$((SECONDS + $2))
  step_number=$((step_number + 1))
  echo "checking inside the live system: $1"
  say "bash /mnt/tenrin/tests/live-guest.sh $1 $step_number"
  until grep -q "TENRIN-LIVE-$step_number-PASS" "$serial"; do
    if grep -q "TENRIN-LIVE-$step_number-FAIL" "$serial"; then give_up "the live system's check '$1' failed"; fi
    alive "the check '$1'"
    (( SECONDS < end )) || give_up "the check '$1' never ended"
    sleep 0.5
  done
}

# As a person does when the last screen asks. It must be known to be out, so an
# answer that can't be read doesn't count.
take_stick_out() {
  local end=$((SECONDS + 20)) devices
  [[ $(ask "info qtree") == *stick-usb* ]] || give_up "QEMU doesn't list the stick"
  tell "device_del stick-usb"
  while :; do
    devices=$(ask "info qtree" || true)
    # The whole list: the USB controller is in it, and the next prompt after.
    [[ $devices != *qemu-xhci*"(qemu)"* || $devices == *stick-usb* ]] || break
    (( SECONDS < end )) || give_up "the stick would not come out"
    sleep 0.5
  done
  echo "ok: the stick is out"
}

# The five questions, in the order the plan gives them. $row is the target's
# place in the list of disks.
answer_questions() {
  wait_screen "$words_keyboard_chosen" 60 question-keyboard
  press "${keys_keyboard[@]}"
  wait_screen "$words_disk" 60 question-disk
  wait_screen "$words_target_size" 30 question-disk-target
  if [[ $kind == nvme ]]; then
    wait_screen '\bNVMe\b' 10 question-disk-nvme
  fi
  if [[ $kind == used ]]; then
    local size
    for size in "${words_other_sizes[@]}"; do wait_screen "$size" 10 question-disk-others; done
    if grep -Eiq "$words_disk_refused" "$out/read.txt"; then give_up "a disk was refused"; fi
  fi
  local i
  for ((i = 0; i < row; i++)); do press_and_see "${keys_next_disk[@]}"; done
  wait_still
  save_screen question-disk-chosen
  press "${keys_disk[@]}"
  wait_screen "$words_name" 60 question-name
  press "${full_name_keys[@]}" "${keys_after_full_name[@]}" \
    "${keys_clear_username[@]}" "${username_keys[@]}"
  wait_still
  save_screen question-name-answered
  press "${keys_after_username[@]}"
  wait_screen "$words_password" 60 question-password
  press "${password_keys[@]}" "${keys_after_password[@]}"
  wait_still
  press "${password_keys[@]}" "${keys_after_second_password[@]}"
  wait_screen "$words_erase" 60 question-erase
  wait_screen "$words_target_size" 10 question-erase-disk
  wait_screen "$words_target_serial" 10 question-erase-serial
  wait_screen "$words_exact_bytes" 10 question-erase-bytes
  press "${keys_erase[@]}"
  wait_still
  save_screen question-erase-answered
  no_writes target "before the last answer"
  press "${keys_confirm[@]}"
}

same_bytes() { # same_bytes <before> <after> <what>
  qemu-img compare -f raw -F raw "$1" "$2" || { echo "$3 changed, or could not be compared" >&2; exit 1; }
}
bystander_checksum() {
  {
    dd if="$1" bs=1M count=16 status=none
    dd if="$1" bs=1M skip=16384 count=16 status=none
    dd if="$1" bs=1M skip=32752 count=16 status=none
  } | sha256sum | awk '{print $1}'
}
check_no_log_secrets() {
  if grep -laF -f "$share/password" "$out"/*.log; then
    echo "The password is in a log" >&2
    exit 1
  fi
  if [[ -f $share/rotated-password ]] && grep -laF -f "$share/rotated-password" "$out"/*.log; then
    echo "The rotated password is in a log" >&2
    exit 1
  fi
  if grep -laE 'ResetPass-(One-42|Two-99|Three-77)!|[a-z]{8}(-[a-z]{8}){7}' "$out"/*.log; then
    echo "A reset password or recovery key is in a log" >&2
    exit 1
  fi
}

rotated_password='TenrinRotate42'
rotated_password_keys=(shift-t e n r i n shift-r o t a t e 4 2)

# Boots the live ISO beside an encrypted Tenrin disk and an untouched bystander
# disk, exercises recovery-key enrolment/replacement, tenrin-reset-password
# (unlocked + locked with recovery key and passphrase), LUKS2 passphrase
# rotation, and boots the recovered encrypted disk when a full install image is
# provided (or carried over from the used case).
run_recovery() {
  local recovery_mode=fixture
  printf %s "$rotated_password" > "$share/rotated-password"
  if [[ -n ${INSTALLER_RECOVERY_DISK:-} ]]; then
    cp --reflink=auto "$(realpath -e "$INSTALLER_RECOVERY_DISK")" "$out/system.qcow2"
    recovery_mode=installed
  elif [[ -f $results/used/system.qcow2 ]]; then
    cp --reflink=auto "$results/used/system.qcow2" "$out/system.qcow2"
    recovery_mode=installed
  else
    make_older_encrypted_disk "$out/system.qcow2"
  fi
  printf %s "$recovery_mode" > "$share/recovery-mode"

  echo "Recovery start ($recovery_mode disk): live ISO beside encrypted Tenrin disk and bystander"
  start_live
  wait_shell
  live_step recovery 300
  no_writes keep "during recovery"
  say 'sudo -n systemctl poweroff'
  wait_off
  hang_up

  same_bytes "$out/stick-original.raw" "$out/stick.raw" "The stick"
  same_bytes "$out/keep-original.raw" "$out/keep.raw" "The bystander disk"
  [[ $(bystander_checksum "$out/keep.raw") == "$keep_sha" ]] || {
    echo "The bystander disk checksum changed after recovery" >&2
    exit 1
  }

  if [[ $recovery_mode == installed ]]; then
    cp /usr/share/edk2/x64/OVMF_VARS.4m.fd "$vars"
    echo "Second start: recovered encrypted disk unlocked with rotated passphrase"
    start_installed recovery-second
    wait_screen 'passphrase|password' 180 disk-prompt-rotated
    press "${rotated_password_keys[@]}" ret
    wait_screen '[0-9]:[0-5][0-9]' 300 desktop-recovered
    stop_installed
  fi
  check_no_log_secrets
  echo "PASS tenrin live recovery ($recovery_mode)"
}

# The stick's menu waits three seconds, so a key is pressed until it is there.
# Then the second entry: to the top of the list first, and down one.
try_text() {
  echo "The stick, with safe graphics"
  start_live
  keep_pressing down
  wait_screen 'safe graphics' 60 stick-menu
  stop_pressing
  wait_still
  press home down ret
  wait_screen "$words_keyboard" 300 installer-text
  wait_shell
  live_step text 120
  live_step short 60
  no_writes target "by a refused password"
  live_step secure_boot 60
  no_writes target "by a Secure Boot refusal"
  press "${keys_close[@]}"
  wait_screen 'To open the installer again' 30 shell-after-installer
  press ctrl-alt-f2
  # The console number and login line are clearer than the welcome text.
  wait_screen '\(tty2\)' 30 second-screen
  wait_screen 'tenrin-live login: live \(automatic login\)' 30 second-screen
  no_writes target "by looking round"
  stop_installed
  hang_up
  same_bytes "$out/stick-original.raw" "$out/stick.raw" "The stick"
  echo "PASS tenrin live text"
}

run_case() {
  local kind=$1 row=0
  # shellcheck disable=SC2034 # used by start_installed in tools/installer-vm-screen.sh
  installed_disk=scsi
  [[ $kind != nvme ]] || installed_disk=nvme
  out="$results/$kind"
  share="$out/share"
  mkdir -p "$share/tests"
  # shellcheck source=tools/installer-vm-screen.sh
  source "$top/tools/installer-vm-screen.sh"
  printf %s "$password" > "$share/password"
  install -m755 "$top"/tests/{live-guest,installed-check}.sh "$share/tests/"
  install -m644 "$top/packages/tenrin-installer/installer/packages.txt" "$share/packages.txt"

  # A real stick is bigger than the image on it. On Btrfs these copies are free.
  cp --reflink=auto "$iso" "$out/stick.raw"
  chmod 600 "$out/stick.raw"
  truncate -s 8G "$out/stick.raw"
  cp --reflink=auto "$out/stick.raw" "$out/stick-original.raw"
  yes 'tenrin bystander: keep this' | head -c 16M > "$out/pattern" || true
  truncate -s 32G "$out/keep.raw"
  for offset in 0 $((16 << 30)) $(((32 << 30) - (16 << 20))); do
    dd if="$out/pattern" of="$out/keep.raw" bs=1M seek="$offset" oflag=seek_bytes conv=notrunc status=none
  done
  cp --reflink=auto "$out/keep.raw" "$out/keep-original.raw"
  keep_sha=$(bystander_checksum "$out/keep.raw")
  echo "bystander sha256 ($kind): $keep_sha"
  if [[ $kind == recovery ]]; then
    cp /usr/share/edk2/x64/OVMF_VARS.4m.fd "$out/live-vars.fd"
    run_recovery
    return
  fi
  if [[ $kind == used ]]; then
    make_used_disk "$out/system.qcow2"
    make_other_disks
  else
    qemu-img create -q -f qcow2 "$out/system.qcow2" 40G
  fi
  cp /usr/share/edk2/x64/OVMF_VARS.4m.fd "$out/live-vars.fd"

  if [[ $kind == text ]]; then
    try_text
    [[ $(bystander_checksum "$out/keep.raw") == "$keep_sha" ]] || {
      echo "The bystander disk checksum changed after text" >&2
      exit 1
    }
    check_no_log_secrets
    return
  fi
  echo "First start ($kind disk): the stick"
  start_live
  wait_screen "$words_keyboard" 300 installer
  wait_shell
  live_step start 240

  if [[ $kind == blank ]]; then
    press "${keys_close[@]}"
    live_step closed 60
    wait_still
    save_screen live-desktop-menu
    press i n s t a l l spc t e n r i n
    wait_screen 'Install Tenrin' 30 menu-install-tenrin
    press ret
    wait_screen "$words_keyboard" 60 installer-again
    live_step reopened 60
  fi

  if [[ $kind == nvme ]]; then
    live_step nvme 60
    row=$(tr -d '\r' < "$serial" | sed -nE 's/^TENRIN-TARGET-ROW ([0-9])$/\1/p')
    [[ $row == [0-9] ]] || give_up "the target's place in the list isn't known"
  fi

  if [[ $kind == used ]]; then
    tell "device_add usb-storage,id=mbr-usb,bus=usb.0,drive=mbr,serial=tenrin-mbr-04"
    live_step disks 120
    row=$(tr -d '\r' < "$serial" | sed -nE 's/^TENRIN-TARGET-ROW ([0-9])$/\1/p')
    [[ $row == [0-9] ]] || give_up "the target's place in the list isn't known"
  fi

  answer_questions
  wait_screen "$words_progress|$words_done|$words_failed" 120 progress
  local started=$SECONDS
  wait_screen "$words_done|$words_failed" 3600 "done"
  if ! grep -Eiq "$words_done" "$out/read.txt"; then
    live_step log 30
    give_up "the installer didn't finish; the screen says: $(cat "$out/read.txt")"
  fi
  echo "Installed in about $((SECONDS - started)) seconds"
  no_writes keep "while installing"
  live_step installed 60
  [[ $kind == used ]] || live_step plant 120

  # As the screen asks: the stick out first, then Enter. With -no-reboot any
  # restart ends QEMU, whether systemd or the installer itself asked for it.
  take_stick_out
  press "${keys_restart[@]}"
  wait_off
  hang_up
  same_bytes "$out/stick-original.raw" "$out/stick.raw" "The stick"
  same_bytes "$out/keep-original.raw" "$out/keep.raw" "The bystander disk"
  [[ $(bystander_checksum "$out/keep.raw") == "$keep_sha" ]] || {
    echo "The bystander disk checksum changed after $kind" >&2
    exit 1
  }
  if [[ $kind == used ]]; then
    same_bytes "$out/mbr-original.raw" "$out/mbr.raw" "The disk with an MBR"
    same_bytes "$out/luks-original.raw" "$out/luks.raw" "The disk with an encrypted partition"
  fi

  if [[ $kind == blank || $kind == nvme ]]; then
    run_installed
  else
    cp /usr/share/edk2/x64/OVMF_VARS.4m.fd "$vars"
    echo "Second start: the new disk alone"
    start_installed used-second
    unlock disk-prompt
    # The bar's clock: the disk's password leads straight to the desktop.
    wait_screen '[0-9]:[0-5][0-9]' 300 desktop
    stop_installed
  fi
  check_no_log_secrets
  echo "PASS tenrin live $kind"
}

for kind in "${cases[@]}"; do run_case "$kind"; done
