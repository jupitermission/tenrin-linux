#!/usr/bin/env bash
# Runs inside the system the installer made, in the test VM only.
# tests/installer-guest.sh puts it there; tools/installer-vm.sh signs in and
# waits for the TENRIN- lines it writes to the serial port. Most checks are in the
# first start; each later one has a few of its own, and leaves a note of which
# comes next. A failed check doesn't stop the rest.
set -uo pipefail
export PATH=/usr/bin LC_ALL=C.UTF-8 HOME=/root
exec >/dev/ttyS0 2>&1
[[ $(cat /sys/class/dmi/id/product_name) == tenrin-disk-test ]] || exit 1
user=ada
failed=0
stage=SYSTEM

finish() {
  if (( failed == 0 )) && [[ ${done:-} == yes ]]; then
    echo "TENRIN-$stage-PASS"
  else
    echo "TENRIN-$stage-FAIL ($failed)"
  fi
  sync
  systemctl --no-block poweroff
}
trap finish EXIT

check() { # check <what> <command...>
  local what=$1
  shift
  if "$@"; then
    echo "ok: $what"
  else
    echo "FAILED: $what"
    failed=$((failed + 1))
  fi
}
refuse() { ! "$@"; }
same() { [[ $1 == "$2" ]] || { echo "  found '$1', expected '$2'"; return 1; }; }
nothing() { [[ -z $1 ]] || { printf '%s\n' "$1" | head -40; return 1; }; }
wait_for() { # wait_for <seconds> <command...>
  local end=$((SECONDS + $1))
  shift
  until "$@"; do
    (( SECONDS < end )) || return 1
    sleep 1
  done
}
failed_units() { systemctl --failed --no-legend --plain; }
share() { # share <name>
  mount --mkdir -t 9p -o trans=virtio,version=9p2000.L,ro,msize=524288 "$1" "/mnt/$1"
}
# The password may be in none of these. It's read from its file, so it is in no
# command's arguments, and only the names of files are ever shown.
has_password() { grep -rlaF -f /mnt/tenrin/password "$@"; }
no_password() {
  local answer=0
  has_password "$@" || answer=$?
  (( answer == 1 )) # 0 is found, 2 is a search that went wrong
}
# The journal's own files are packed, so it is written out to be searched.
journal_without_password() {
  journalctl --no-pager -o export > /run/journal && no_password /run/journal
}

problem=/var/lib/tenrin/start-up-problem
worked=/var/lib/tenrin/worked
newest() { find /.snapshots -mindepth 1 -maxdepth 1 -printf '%f\n' | sort -n | tail -1; }
in_menu() { grep -qF "subvol=/@snapshots/$1/snapshot" /boot/limine.conf; }
important() { [[ $(grep -A1 '<key>important</key>' "/.snapshots/$1/info.xml") == *'<value>yes</value>'* ]]; }
says() { grep -q "$1" "$problem"; }
asks() { grep -aqF "$1" /run/restore; } # the restore program, in PUTBACK

# The next start has another keyboard layout, and its own password beside the
# first one: the disk opens only if the keys mean what they do on that keyboard.
next_layout() { # next_layout <desktop's name> <text screen's name>
  local disk
  disk=$(cryptsetup status tenrin | sed -n 's/^ *device: *//p')
  check "a password for $1" cryptsetup luksAddKey --batch-mode --pbkdf-force-iterations 4 \
    --pbkdf-memory 65536 --key-file /mnt/tenrin/password "$disk" "/mnt/tenrin/password-$1"
  printf 'KEYMAP=%s\nXKBLAYOUT=%s\n' "$2" "$1" > /etc/vconsole.conf
  check "start-up files for $1" limine-mkinitcpio
  check "they are whole" tenrin start-up check
  echo "$1" > /var/lib/tenrin-layout
}

as_user() {
  local run
  run=/run/user/$(id -u "$user")
  # Noctalia's and Hyprland's commands need to know which screen they are for.
  runuser -u "$user" -- env "XDG_RUNTIME_DIR=$run" \
    "WAYLAND_DISPLAY=$(find "$run" -maxdepth 1 -type s -name 'wayland-*' -printf '%f\n' 2>/dev/null | head -1)" \
    "HYPRLAND_INSTANCE_SIGNATURE=$(find "$run/hypr" -mindepth 1 -maxdepth 1 -printf '%f\n' 2>/dev/null | head -1)" "$@"
}
layer_up() { grep -q "\"namespace\": \"$1" <<<"$(as_user hyprctl -j layers 2>/dev/null)"; }
shell_up() { as_user noctalia msg status >/dev/null 2>&1; }
# notify-send waits for as long as its question is on the screen.
asking() { pgrep -u "$user" -x notify-send >/dev/null; }
restore_prompt() { pgrep -u "$user" -f '^notify-send .*Keep this one[?]' >/dev/null; }
restore_window() {
  as_user hyprctl -j clients | jq -e 'any(.[]; .class == "tenrin.menu" and (.title | startswith("Keep restore point ")))' >/dev/null
}

timeout 180 systemctl is-system-running --wait

if [[ -e /etc/tenrin-before && $(findmnt -no FSTYPE /) == overlay ]]; then
  # The restore point made at the end of the start before, put back for good as
  # a person would from inside it: "restore", then no name for the old system.
  stage=PUTBACK
  check "this is the system as it was" test ! -e /etc/tenrin-after
  check "the desktop asks about keeping this restore point" wait_for 120 restore_prompt
  sleep 5 # nobody answers in the instant it appears, with the desktop still settling
  check "the question is still there" restore_prompt
  check "open the restore confirmation" as_user noctalia msg notification-invoke-latest
  check "the restore tool has a terminal" wait_for 30 restore_window
  restore_window || {
    echo "What was open instead:"
    as_user hyprctl -j clients | jq -c '.[] | [.class, .title]'
    pgrep -u "$user" -a 'notify-send|foot|tenrin' | cut -c1-200
  }
  # Drive the same command on a pipe to check each question and the next boot.
  mkfifo /run/answers
  exec 9<> /run/answers
  # Each answer waits for its question, as the program drops what comes early.
  tenrin restore keep < /run/answers > /run/restore 2>&1 &
  restoring=$!
  check "it asks whether to go back" wait_for 60 asks '[r/l/c]'
  echo r >&9
  check "it asks what to call the old system" wait_for 60 asks 'escription'
  sleep 2
  echo >&9
  check "it is put back" wait_for 300 asks 'Restore complete'
  sleep 2
  echo n >&9
  check "without a complaint" wait "$restoring"
  tr '\r' '\n' < /run/restore
  echo # its last question doesn't end its line, and the host reads whole ones
  sync
  done=yes
  exit
fi

if [[ -e /var/lib/tenrin-layout ]]; then
  stage=LAYOUT
  now=$(< /var/lib/tenrin-layout)
  echo "TENRIN-LAYOUT-OPENED $now"
  check "the system has this layout" grep -qx "XKBLAYOUT=$now" /etc/vconsole.conf
  check "the tenrin share" share tenrin
  case $now in
    us) next_layout de de-latin1 ;;
    de) next_layout fr fr-latin1 ;;
  esac
  done=yes
  exit
fi

if [[ -e /etc/tenrin-before ]]; then
  stage=RESTORED
  check "this is the system itself" same "$(findmnt -no FSROOT /)" /@
  check "it can be written to" touch /etc/tenrin-written
  check "what came after is gone" test ! -e /etc/tenrin-after
  check "the removed package is back" pacman -Qk tenrin-test-stand-in
  check "the person's own files are untouched" same "$(cat "/home/$user/letter.txt")" "written after"
  check "no service failed while starting" nothing "$(failed_units)"
  check "it reached the desktop" wait_for 300 test -e "$worked"
  check "it is ready to start" tenrin start-up check
  check "the system it replaced is a restore point" test -e "/.snapshots/$(newest)/snapshot/etc/tenrin-after"
  before=$(newest)
  check "a new restore point can be made" tenrin restore create --description "after going back"
  check "it is a new one" test "$(newest)" -gt "$before"
  check "it is in the menu" wait_for 120 in_menu "$(newest)"
  check "the tenrin share" share tenrin
  check "the store share" share store
  check "the kernel updates here too" pacman -U --noconfirm /mnt/store/packages/linux-[0-9]*.pkg.tar.zst
  check "and leaves nothing wrong" test ! -e "$problem"
  next_layout us us
  done=yes
  exit
fi

if [[ $(cat /proc/cmdline) =~ rootflags=subvol=/@snapshots/([0-9]+)/snapshot ]]; then
  stage=RESTORE
  number=${BASH_REMATCH[1]}
  echo "TENRIN-RESTORED-FROM $number"
  check "Tenrin recognises this restore point" same "$(tenrin restore current)" "$number"
  check "the desktop offers to keep it" wait_for 120 restore_prompt
  echo TENRIN-RESTORE-ASKING
  # The host looks for it on the screen now. It can't say when it has: this
  # restore point lacks the drivers for the share. So this is also how long the
  # question must stay by itself.
  sleep 60
  check "the question is still there" restore_prompt
  check "dismiss the question" as_user noctalia msg notification-clear-active
  check "the question closes" wait_for 10 refuse restore_prompt
  check "the restore point is kept read-only, under memory" same "$(findmnt -no FSTYPE /)" overlay
  check "the home folder is there" test -d "/home/$user/.config"
  check "this restore point lacks the kernel's drivers" test ! -e "/usr/lib/modules/$(uname -r)"
  check "/boot opens without them" same "$(findmnt -no FSTYPE /boot)" vfat
  echo "Services that failed in the restore point (shown, not judged): $(failed_units)"
  done=yes
  exit
fi

if [[ -e /var/lib/tenrin-checked ]]; then
  stage=AGAIN
  check "this is the system itself" same "$(findmnt -no FSROOT /)" /@
  check "it can be written to" touch /var/lib/tenrin-checked
  check "/boot is open" same "$(findmnt -no FSTYPE /boot)" vfat
  check "no service failed while starting" nothing "$(failed_units)"
  # Last, so that every start before this one has left its logs.
  check "the tenrin share" share tenrin
  check "a search finds the password where it is" has_password /mnt/tenrin/password
  check "the password is in no log, setting or start-up file" no_password /var/log /etc /boot
  check "the password is not in the journal" journal_without_password
  # For the two starts after this: a restore point to go back to for good, then
  # changes to the system, which going back undoes, and to a file, which it keeps.
  check "this start reached the desktop" wait_for 300 test -e "$worked"
  touch /etc/tenrin-before
  check "a restore point to go back to" tenrin restore create --description "to go back to"
  check "it is marked as one that worked" important "$(newest)"
  check "it is in the menu" wait_for 120 in_menu "$(newest)"
  touch /etc/tenrin-after
  echo "written after" > "/home/$user/letter.txt"
  check "remove a package" pacman -R --noconfirm tenrin-test-stand-in
  check "a change to packages ends that" test ! -e "$worked"
  echo "TENRIN-NEWEST $(newest)"
  done=yes
  exit
fi

# Before any package changes: two restore points of a system that worked.
check "there are no restore points yet" same "$(newest)" ""
for name in tenrin store repo; do
  check "the $name share" share "$name"
done
check "no service failed while starting" nothing "$(failed_units)"

# No sign-in: the disk's password was enough. This waits for the bar.
echo TENRIN-SYSTEM-WAITING
check "the desktop starts by itself" wait_for 300 layer_up noctalia-bar
check "a normal start is recognised" same "$(tenrin restore current --json | jq -r .restore_point)" null
check "a normal start refuses to restore" refuse tenrin restore keep
check "Noctalia answers" wait_for 20 shell_up
check "the normal desktop has no restore question" refuse restore_prompt
check "the wallpaper is up" wait_for 60 layer_up noctalia-wallpaper
# A new person should meet the desktop, not a question about a keyring.
sleep 5
check "no window opens by itself" same "$(as_user hyprctl -j clients | jq length)" 0
echo TENRIN-SYSTEM-DESKTOP
check "the host took its picture" wait_for 120 test -e /mnt/tenrin/desktop-seen
layout() { grep -Fxq 'English (UK)' <<<"$(as_user hyprctl -j devices | jq -r '.keyboards[].active_keymap')"; }
check "the desktop has the chosen layout" layout
# The host photographs the cover after unlock. The desktop must uncover itself.
cover_gone() { ! layer_up tenrin.cover; }
check "the start-up cover has gone" wait_for 15 cover_gone
check "the sign-in screen is ready for signing out" same "$(systemctl is-enabled greetd.service)" enabled
check "the sign-in screen is installed" test -x "$(sed -n '/default_session/,/user/s/^command = "\(.*\)"/\1/p' /etc/greetd/config.toml)"
check "the first screen has no text sign-in too" refuse systemctl is-enabled --quiet getty@tty1.service
check "other sign-ins stay as text" same "$(runuser -l "$user" -c 'echo text' </dev/null)" text

check "a start that reached the desktop is noted" wait_for 60 test -e "$worked"
good=""
for number in 1 2; do
  check "make restore point $number of it" tenrin restore create --description "worked $number"
  check "it is marked as one that worked" important "$(newest)"
  check "it is in the menu" wait_for 120 in_menu "$(newest)"
  good+=" $(newest)"
done
# A package of the test's own, to be removed and to come back later.
check "install the test's package" pacman -U --noconfirm /mnt/tenrin/stand-in.pkg.tar
check "a change to packages ends that" test ! -e "$worked"
check "and leaves nothing wrong" test ! -e "$problem"

# People and permissions.
check "the person is in wheel" grep -qw wheel <<<"$(id -nG "$user")"
check "their home is theirs" same "$(stat -c '%U:%G %a' "/home/$user")" "$user:$user 700"
check "nothing of theirs belongs to root" nothing "$(find "/home/$user" ! -user "$user")"
check "they have a password" same "$(passwd -S "$user" | cut -d' ' -f2)" P
check "root is locked" same "$(passwd -S root | cut -d' ' -f2)" L
check "sudo asks for a password" refuse runuser -u "$user" -- sudo -k -n true
sudo_works() { runuser -u "$user" -- sudo -k -S -p '' true < /mnt/tenrin/password; }
check "sudo takes the disk's password" sudo_works

# The disk.
for pair in /:/@ /home:/@home /.snapshots:/@snapshots /var/log:/@var_log \
  /var/cache/pacman/pkg:/@pkg; do
  place=${pair%%:*}
  check "$place is its own subvolume" same "$(findmnt -no FSROOT "$place")" "${pair#*:}"
  options=$(findmnt -no OPTIONS "$place")
  check "$place is compressed, without read times" \
    test "$(grep -oE 'noatime|compress=zstd' <<<"$options" | sort -u | wc -l)" = 2
done
check "/boot is the start-up partition" same "$(findmnt -no FSTYPE /boot)" vfat
check "fstab has no subvolume numbers" refuse grep -q subvolid /etc/fstab
check "only root sees into restore points" same "$(stat -c '%U %a' /.snapshots)" "root 750"

# Settings and services.
rules=$(nft list table inet tenrin)
check "the firewall is loaded" grep -q 'policy drop' <<<"$rules"
local_only='^[[:space:]]*ip6? saddr \{ [^}]+ \} meta l4proto \{ tcp, udp \} th dport 53317 accept$'
check "LocalSend is let in from local addresses" same "$(grep -cE "$local_only" <<<"$rules")" 2
check "LocalSend is let in from nowhere else" \
  nothing "$(grep 53317 <<<"$rules" | grep -vE "$local_only")"
# The VM has no network card, so not even NetworkManager's request for an address
# (UDP 68 and 546) is there to allow: only this computer may be listened to.
listening() { ss -Htulpn > /run/listening; }
check "what listens can be read" listening
check "nothing listens to the network" \
  nothing "$(awk '$5 !~ /^(127\.|\[::1\]:)/' /run/listening)"
check "the name" same "$(cat /proc/sys/kernel/hostname)" tenrin
# No network here, so the zone is still to be set, and nothing has failed.
check "the clock waits on UTC" same "$(timedatectl show -p Timezone --value)" UTC
check "the time zone will be set at the first connection" test -e /var/lib/tenrin/time-zone-pending
check "the language" grep -q 'LANG=en_GB.UTF-8' <<<"$(localectl status)"
check "the language is made" grep -qix 'en_GB.utf8' <<<"$(locale -a)"
for unit in NetworkManager.service bluetooth.service systemd-timesyncd.service \
  power-profiles-daemon.service cups.socket nftables.service snapper-cleanup.timer \
  limine-snapper-sync.service; do
  check "$unit is on" same "$(systemctl is-enabled "$unit")" enabled
done
for unit in NetworkManager.service cups.socket snapper-cleanup.timer; do
  check "$unit is running" systemctl is-active --quiet "$unit"
done
for unit in snapper-timeline.timer snapper-boot.timer; do
  check "$unit is off" refuse systemctl is-enabled --quiet "$unit"
done

# Packages.
check "every file of every package is there" \
  nothing "$(pacman -Qk 2>&1 | grep -v ', 0 missing files$')"
# A helper that left with an old package would break a button without a word.
helpers_there() {
  local path found=0
  while read -r path; do
    found=$((found + 1))
    [[ -e $path ]] || { echo "  $path is called, but isn't there"; return 1; }
  done < <(grep -rhoE '/usr/lib/tenrin/tenrin-[a-z-]+' /usr/lib/tenrin /usr/bin/tenrin-* \
    /usr/share/tenrin/defaults --binary-files=text | sort -u)
  (( found > 5 ))
}
check "every helper Tenrin calls is there" helpers_there
mapfile -t names < <(grep -v '^#' /mnt/tenrin/packages.txt)
asked_for() { pacman -Qq "${names[@]}" >/dev/null; }
check "every package asked for is installed" asked_for
check "nothing is installed that nothing needs" nothing "$(pacman -Qqdt)"
check "no NVIDIA driver without the card" refuse pacman -Qq nvidia-utils
check "Arch's keys work" pacman-key --verify /mnt/store/packages/limine-[0-9]*.sig
check "Tenrin's key works" pacman-key --verify /mnt/repo/tenrin-cli-[0-9]*.sig
# A repository with no rule of its own shows none, and follows the main one.
signed() {
  local rule
  rule=$(pacman-conf --repo "$1" SigLevel) || return 1
  [[ ${rule:-$(pacman-conf SigLevel)} == *PackageRequired* ]]
}
for repo in core extra tenrin; do
  check "$repo must be signed" signed "$repo"
done
# Tenrin's packages are not published yet: the stick's are kept on the disk.
kept=file:///var/lib/tenrin/repo
check "Tenrin's packages come first from the disk" \
  same "$(pacman-conf --repo tenrin Server | head -n1)" "$kept"
check "every other repository is on the internet" \
  refuse grep -v '^https://' <<<"$(for r in core extra tenrin; do pacman-conf --repo "$r" Server; done | grep -vxF "$kept")"
check "the kept list is Tenrin's" pacman-key --verify /var/lib/tenrin/repo/tenrin.db.sig
# What pacman -Syu does for Tenrin, without the network Arch's half needs: its
# own copy of the package records, and Tenrin's repository alone.
kept_update() {
  local dir=/run/kept-update
  rm -rf "$dir" && mkdir -p "$dir/db" "$dir/cache" || return 1
  cp -a /var/lib/pacman/local "$dir/db/" || return 1
  printf '%s\n' '[options]' "DBPath = $dir/db/" "CacheDir = $dir/cache/" \
    'Architecture = auto' 'SigLevel = Required' \
    '[tenrin]' 'Include = /etc/pacman.d/tenrin-mirrorlist' >"$dir/pacman.conf"
  local p=(pacman --config "$dir/pacman.conf" --noconfirm --disable-sandbox)
  "${p[@]}" -Sy >/dev/null || return 1
  # Everything installed is as new as the list, and a package comes down signed.
  [[ -z $("${p[@]}" -Qqu) ]] || return 1
  "${p[@]}" -Sddw tenrin-cli >/dev/null || return 1
  compgen -G "$dir/cache/tenrin-cli-*.pkg.tar.zst" >/dev/null
}
check "Tenrin's packages update from the disk" kept_update
check "nothing points at the stick" nothing "$(grep -rIlE \
  '/mnt/(tenrin|store|repo)|/run/tenrin-' /etc /boot/limine.conf /var/lib/pacman/local 2>/dev/null)"

# Limine and the kernel. No computer's own start-up list may change, now or at an
# upgrade. An unreadable list is empty here, and must not pass as unchanged.
boot_list() {
  local list
  list=$(efibootmgr) && echo "$list"
}
menu_settings() { sed '/^\//,$d' /boot/limine.conf | grep -E '^[a-z_]+: '; }
settings=$(menu_settings)
check "the menu keeps its settings" same \
  "$(grep -cxE 'timeout: 1|quiet: yes|default_entry: 2|term_background: 000B0B0D' <<<"$settings")" 4
list=$(boot_list)
check "the boot list can be read" test -n "$list"
reinstalled=$(pacman -U --noconfirm /mnt/store/packages/limine-[0-9]*.pkg.tar.zst 2>&1)
check "reinstalling Limine runs its hook" grep -q 'Skipping UEFI registration' <<<"$reinstalled"
check "reinstalling Limine leaves the boot list alone" same "$(boot_list)" "$list"
check "Limine isn't in the boot list" refuse grep -qi limine <<<"$list"

menu() { grep -E '^ */|^ *cmdline:' /boot/limine.conf; }
before=$(menu)
# The file this computer starts from, not only the copy it doesn't.
limine_file=/boot/EFI/BOOT/BOOTX64.EFI
echo old >> "$limine_file"
rm -f /boot/EFI/limine/limine_x64.bak
check "an old Limine is replaced" limine-install
check "whole, where this computer starts" cmp /usr/share/limine/BOOTX64.EFI "$limine_file"
check "with nothing left beside it" nothing "$(find /boot/EFI -name '*.partial')"

# Start-up files that don't match. First a kernel that moved on alone, as when
# making them failed.
modules=/usr/lib/modules/$(uname -r)
check "all is well before" tenrin start-up check
printf x >> "$modules/vmlinuz"
check "a kernel without its start-up files is noticed" refuse tenrin start-up check
check "and said plainly" says "match the installed kernel"
# Restart must ask, not restart: the desktop's own message, and still here after.
as_user /usr/lib/tenrin/tenrin-cover leave reboot &
leaving=$!
check "Restart asks first" wait_for 20 asking
sleep 3
check "and does not restart" same "$(systemctl list-jobs --no-legend | grep -c reboot.target)" 0
echo TENRIN-SYSTEM-ASKING
check "the host took its picture of that" wait_for 60 test -e /mnt/tenrin/asking-seen
kill "$leaving" 2>/dev/null; pkill -x notify-send; pkill -f 'title=Repair start-up'
check "it can be repaired" tenrin start-up repair
check "and then nothing is wrong" test ! -e "$problem"

# Then an update that lost its power, at its two worst moments: while the old
# kernel is being taken away, and while the new one is being unpacked, when
# pacman's record of it is half-written and pacman refuses to do anything.
# A real update has saved the package first.
cp /mnt/store/packages/linux-[0-9]*.pkg.tar.zst /var/cache/pacman/pkg/
record=$(echo /var/lib/pacman/local/linux-[0-9]*)
taking_away() { [[ ! -e $modules/vmlinuz || ! -e $modules/pkgbase ]]; }
unpacking() { [[ -d $record && ! -e $record/desc ]]; }
for moment in taking_away unpacking; do
  pacman -U --noconfirm /mnt/store/packages/linux-[0-9]*.pkg.tar.zst > /run/cut-off 2>&1 &
  installing=$!
  caught=no
  while kill -0 "$installing" 2>/dev/null; do
    if "$moment"; then caught=yes; break; fi
    sleep 0.02
  done
  kill -KILL "$installing" 2>/dev/null
  wait "$installing" 2>/dev/null
  check "the power went while $moment" same "$caught" yes
  check "the note outlives it" says "cut off"
  points_before=$(newest)
  check "an update won't start on top of it" refuse tenrin update
  check "nor make a restore point of it" same "$(newest)" "$points_before"
  check "it can be repaired" tenrin start-up repair
  check "and then nothing is wrong" test ! -e "$problem"
  check "the kernel is whole again" pacman -Qk linux
done

# pacman carries on when a hook fails, so what the hook says is read too.
kernel() { pacman -U --noconfirm /mnt/store/packages/linux-[0-9]*.pkg.tar.zst > /run/kernel 2>&1; }
check "the kernel reinstalls" kernel
check "its start-up files are made again" grep -q 'image generation successful' /run/kernel
check "nothing went wrong making them" nothing "$(grep -E 'ERROR|failed' /run/kernel)"
check "the menu has the same entry" same "$(menu)" "$before"
files_match() {
  # The system's own two; the restore points' come after them.
  sed -nE '/Snapshots/q; s|^ *(module_)?path: boot\(\):/([^#]+)#([0-9a-f]+)$|\3  /boot/\2|p' \
    /boot/limine.conf > /run/start-up-files
  same "$(wc -l < /run/start-up-files)" 2 && b2sum --quiet -c /run/start-up-files
}
check "the menu's checksums match the start-up files" files_match
check "reinstalling the kernel leaves the boot list alone" same "$(boot_list)" "$list"
check "nothing is wrong with the start-up files" test ! -e "$problem"

# Restore points. The last is made without the kernel's drivers, as they are when
# an update replaced them but could not make the start-up files. The third start
# uses it.
drivers=/usr/lib/modules/$(uname -r)
points() { find /.snapshots -mindepth 1 -maxdepth 1 -printf '%f\n' | sort -n; }
count() { points | wc -l; }
menu_count() { grep -oE 'subvol=/@snapshots/[0-9]+/' /boot/limine.conf | sort -u | wc -l; }
# Seven more than the two from before anything changed. The clean-up keeps the
# newest five, and those two, since they are the ones that worked.
seven_left() { [[ $(count) == 7 && $(menu_count) == 7 ]]; }
for number in 1 2 3 4 5 6 7; do
  if (( number == 7 )); then
    check "put the drivers aside" mv "$drivers" /usr/lib/tenrin-drivers-aside
  fi
  check "make restore point $number" tenrin restore create --description "test $number"
  check "it is in the menu" wait_for 120 in_menu "$(newest)"
done
check "put the drivers back" mv /usr/lib/tenrin-drivers-aside "$drivers"
check "each new one made room first" same "$(count)" 8
check "the clean-up starts" systemctl start snapper-cleanup.service
check "seven are kept, and the menu agrees" wait_for 180 seven_left
for number in $good; do
  check "restore point $number, which worked, is kept" test -d "/.snapshots/$number/snapshot"
done
echo "restore points: $(points | xargs)"
echo "TENRIN-NEWEST $(newest)"
check "the menu still keeps its settings and colours" same "$(menu_settings)" "$settings"
check "still no failed service" nothing "$(failed_units)"
df -h / /boot
check "the next start can tell" touch /var/lib/tenrin-checked
done=yes
