#!/usr/bin/env bash
# The VM session's first part, as root at start-up (tenrin-vm-session.service,
# made by prepare-vm.sh): mounts the packages and results shares, installs
# the packages, runs the migrations as the test user and the checks that
# need no desktop, then leaves the go-ahead for desktop.sh, which the test
# user's automatic login starts. Stops quietly if this isn't a session.
set -euo pipefail

mountpoint -q /mnt/out || mount --mkdir -t 9p -o trans=virtio,version=9p2000.L out /mnt/out 2>/dev/null || exit 0
[[ -e /mnt/out/session.conf ]] || exit 0
mountpoint -q /mnt/repo || mount --mkdir -t 9p -o trans=virtio,version=9p2000.L,ro repo /mnt/repo

# shellcheck source=tests/vm-session/lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
exec >> "$out/system.log" 2>&1
set -x
user="${VM_USER:-tester}"
as_user() { runuser -l "$user" -c "$1"; }

# If a step stops this script early (set -e), say where, keep this start-up's
# log and switch the VM off, rather than leave it waiting for the 90 minutes.
stopped_early() {
  trap - ERR EXIT
  result system-checks FAIL "stopped at system.sh line $2 (exit $1); see journal.txt"
  journalctl -b --no-pager > "$out/journal.txt" 2>&1 || true
  sync; systemctl poweroff
  exit "$1"
}
stopped_early_unless_done() { [[ $1 == 0 ]] || stopped_early "$@"; }
trap 'stopped_early $? $LINENO' ERR
# A step that fails inside a function ends the script without setting off ERR.
trap 'stopped_early_unless_done $? $LINENO' EXIT

echo "Session for commit $(conf commit), GitHub build $(conf run), update=$(conf update)"

# 0. The package store: Arch's packages are kept on the laptop between
# sessions (share "pkgcache", tools/vm-session.sh), so a session downloads
# only what's new since the last one, not everything since the save point.
# pacman downloads as root here (DownloadUser off): on the share, files are
# owned by the laptop's user, which the alpm user couldn't write as. Tenrin's
# own packages never stay in the store: a new build can reuse a version
# number, and a stale copy with that name would be taken instead.
drop_tenrin_from_store() {
  local f
  for f in "$repo_pkgs"/*.pkg.tar.zst "$repo_pkgs"/from/*.pkg.tar.zst; do
    [[ -e $f ]] && rm -f "/mnt/pkgcache/${f##*/}" "/mnt/pkgcache/${f##*/}.sig"
  done
  return 0
}
repo_pkgs=/mnt/repo
if mount --mkdir -t 9p -o trans=virtio,version=9p2000.L pkgcache /mnt/pkgcache 2>/dev/null; then
  sed -i -e 's|^#\{0,1\}CacheDir.*|CacheDir = /mnt/pkgcache/|' -e 's|^DownloadUser|#DownloadUser|' /etc/pacman.conf
  grep -q '^CacheDir' /etc/pacman.conf || sed -i '/^\[options\]/a CacheDir = /mnt/pkgcache/' /etc/pacman.conf
  drop_tenrin_from_store
  echo "package store: $(find /mnt/pkgcache -maxdepth 1 -name '*.pkg.tar.*' ! -name '*.sig' | wc -l) packages kept from earlier sessions"
else
  echo "package store: not shared, everything is downloaded"
fi

# The save point's test user goes back to early December 2026: settings no
# update since expects, and an old emblem in About. Without them, Tenrin sets
# the user up as it would today.
clear_user() {
  rm -rf "/home/$user/.local/share/tenrin/defaults" \
    "/home/$user/.local/share/tenrin/current" \
    "/home/$user/.config/noctalia" \
    "/home/$user/.config/foot/foot.ini" \
    "/home/$user/.config/foot/themes" \
    "/home/$user/.config/btop/btop.conf" \
    "/home/$user/.config/btop/themes" \
    "/home/$user/.config/hypr/hyprland.lua" \
    "/home/$user/.config/gtk-3.0" \
    "/home/$user/.config/gtk-4.0" \
    "/home/$user/.config/qt6ct" \
    "/home/$user/.config/flea" \
    "/home/$user/.config/tenrin/branding/about.txt"
}

# 1. Packages: everything up to date, Tenrin's from the shared repository.
# One download at a time keeps slow links (such as a phone's hotspot) steady;
# --disable-download-timeout below stops pacman giving up on brief stalls.
sed -i '/^#\{0,1\}ParallelDownloads/d' /etc/pacman.conf
sed -i '/^\[options\]/a ParallelDownloads = 1' /etc/pacman.conf
# With --upgrade-from: the VM becomes a computer on the older packages, its user
# set up by them. Once only: this script starts again if the kernel changes.
if [[ $(conf upgrade_from) == yes && ! -e $out/older-set-up ]]; then
  cp /etc/pacman.conf /root/pacman.conf.new
  sed -i 's|/mnt/repo$|/mnt/repo/from|' /etc/pacman.conf
  check older-repo-chosen grep -q '/mnt/repo/from$' /etc/pacman.conf
  check older-packages-install pacman -Syu --noconfirm --disable-download-timeout --overwrite /usr/bin/voxtype
  # The old test image's own leftovers, which no install since has.
  for old in ghostwriter typora xdg-desktop-portal-gnome nautilus; do
    if pacman -Q "$old" > /dev/null 2>&1; then pacman -Rs --noconfirm "$old" || true; fi
  done
  # Signing in sets the user up, so wait for that: a call of our own as well
  # would run two at once.
  # Cleared first, with the list of migrations done, so the older packages set
  # up someone new, not the save point's user.
  systemctl stop "user@$(id -u "$user").service"
  clear_user
  rm -rf "/home/$user/.local/state/tenrin" "/home/$user/.local/state/noctalia"
  systemctl daemon-reload
  systemctl restart "user@$(id -u "$user").service"
  systemctl --user -M "$user@" start tenrin-setup-user.service
  check older-migrations as_user 'tenrin update --skip-packages --no-restore-point'
  as_user 'echo "-- mine" > ~/.config/hypr/custom.lua'
  pacman -Q | grep '^tenrin' > "$out/older-packages.txt"
  cp /root/pacman.conf.new /etc/pacman.conf
  mountpoint -q /mnt/pkgcache && drop_tenrin_from_store
  touch "$out/older-set-up"
fi

if [[ $(conf upgrade_from) == yes && ! -e $out/upgraded ]]; then
  # tenrin update itself, as the user, with Enter for every question: what
  # someone gets who accepts what pacman suggests. sudo needs no password here:
  # the last rule that matches wins, so the file's name puts it last.
  echo "$user ALL=(ALL) NOPASSWD: ALL" > /etc/sudoers.d/zz-vm-upgrade
  chmod 0440 /etc/sudoers.d/zz-vm-upgrade
  ls -l /etc/sudoers.d
  check upgrade-sudo-ready as_user 'sudo -n true'
  point=--no-restore-point
  if as_user 'tenrin restore list' > /dev/null 2>&1; then point=""; fi
  upgrade() { yes '' | as_user "tenrin update $point"; }
  set +o pipefail # `yes` is always cut off
  check upgrade-with-tenrin-update upgrade
  set -o pipefail
  rm /etc/sudoers.d/zz-vm-upgrade
  touch "$out/upgraded"
  check upgrade-old-shell-gone bash -c '! pacman -Q tenrin-shell && ! pacman -Q tenrin-files && ! pacman -Q tenrin-screenshot'
  check upgrade-layer-2-moved as_user 'cmp /usr/share/tenrin/defaults/hypr/autostart.lua ~/.local/share/tenrin/defaults/hypr/autostart.lua'
  # shellcheck disable=SC2016 # the older user's own $HOME
  check upgrade-old-settings-kept as_user 'compgen -G "$HOME/.local/state/tenrin/before-*/*" >/dev/null'
  check upgrade-custom-kept as_user 'grep -qx -- "-- mine" ~/.config/hypr/custom.lua'
fi

if [[ $(conf update) == yes ]]; then
  # --overwrite: tenrin-voxtype 1.3.2-1 made /usr/bin/voxtype in an install
  # script, so pacman never owned it, and 1.3.2-2 ships it as a file. Only the
  # vm-session save point has 1.3.2-1 (nothing released had it).
  # --ask=4: the save point has Arch's hyprland and aquamarine, and [tenrin]
  # sits below [extra], so pacman asks "Remove hyprland? [y/N]" instead of
  # replacing it automatically.
  check packages-install pacman -Syu --noconfirm --ask=4 --disable-download-timeout \
    --overwrite /usr/bin/voxtype
  mountpoint -q /mnt/pkgcache && drop_tenrin_from_store
  mapfile -t names < <(grep -v '^#' "$repo/packages/build-order" | grep .)
  for name in "${names[@]}"; do
    want="$(pacman -Sl tenrin | awk -v n="$name" '$2 == n {print $3}')"
    # || true: pacman -Q fails for a package that isn't installed.
    have="$(pacman -Q "$name" 2>/dev/null | awk '{print $2}' || true)"
    if [[ -z $have ]]; then
      result "installed-$name" SKIP "not installed: nothing in the VM needs it"
    elif [[ -n $want && $want == "$have" ]]; then
      result "installed-$name" PASS "$have"
    else
      result "installed-$name" FAIL "have ${have:-none}, the build has ${want:-none}"
    fi
  done
  # The old test image still has Ghostwriter. Keep the test desktop in
  # line with new installs without removing a person's own choice on upgrade.
  installed=$(pacman -Qq)
  for editor in ghostwriter typora; do
    if grep -Fxq "$editor" <<<"$installed"; then
      check "remove-$editor" pacman -R --noconfirm "$editor"
    fi
  done
  installed=$(pacman -Qq)
  for editor in ghostwriter typora; do
    if grep -Fxq "$editor" <<<"$installed"; then
      result "$editor-gone" FAIL
    else
      result "$editor-gone" PASS
    fi
  done
  check cliamp-gone bash -c '! pacman -Q tenrin-cliamp'
  # Flea took over from Nautilus and the GNOME file picker.
  for old in xdg-desktop-portal-gnome nautilus; do
    if pacman -Q "$old" > /dev/null 2>&1; then
      check "remove-$old" pacman -Rs --noconfirm "$old"
    fi
    check "$old-gone" bash -c "! pacman -Q $old"
  done
  check files-portal-chosen grep -Fxq 'org.freedesktop.impl.portal.FileChooser=flea;gtk' /etc/xdg/xdg-desktop-portal/hyprland-portals.conf
else
  result packages-install SKIP "--no-update: the save point's packages"
fi
# pacman -Syu can replace linux and drop the running kernel's modules tree
# (2026-12-18: uname 7.3.7, modules only for 7.3.9 -> usb_storage missing).
# Reboot once onto the installed kernel before any desktop/USB checks.
running="$(uname -r)"
if [[ ! -e /lib/modules/$running/modules.dep ]]; then
  if [[ -e $out/kernel-rebooted ]]; then
    result kernel-modules FAIL "still no /lib/modules/$running after reboot ($(pacman -Q linux 2>/dev/null || true))"
  else
    result kernel-reboot PASS "no modules for $running after upgrade ($(pacman -Q linux 2>/dev/null || true)); rebooting once"
    : >"$out/kernel-rebooted"
    sync
    trap - ERR EXIT
    systemctl reboot
    sleep 3600
    exit 0
  fi
else
  result kernel-modules PASS "$running"
fi
check kernel-usb-storage bash -c 'modinfo -n usb_storage >/dev/null'
pacman -Q | grep '^tenrin' > "$out/packages.txt" || true
# wtype is part of tenrin-desktop (used by Command Bar emoji auto-typing);
# keep a check here so --no-update sessions on older save points still have it.
# Every install has gnome-keyring (tenrin-installer's list), but the save point
# doesn't. Without it Chromium has no keyring to ask about.
check keyring-installed bash -c 'pacman -S --needed --noconfirm --disable-download-timeout gnome-keyring libsecret'
# Two pretend Wi-Fi cards: one sends out a network with a password, for the
# desktop checks to join with the other from the controls on the bar.
check test-wifi-ready bash -c '
  pacman -S --needed --noconfirm dnsmasq &&
  modprobe mac80211_hwsim radios=2 && sleep 3 &&
  card=$(nmcli -t -f DEVICE,TYPE device | sed -n "s/:wifi$//p" | sort | tail -1) &&
  nmcli device wifi hotspot ifname "$card" con-name vm-hotspot ssid "Test Kitchen" password "vm-wifi-test"'
check test-tool-wtype bash -c 'pacman -S --needed --noconfirm wtype || pacman -Sy --needed --noconfirm wtype'

# The test user's password, for lock-screen checks. Made up, and only in this
# throwaway VM.
echo "$user:vm-lock-test" | chpasswd

check noctalia-installed bash -c 'pacman -Q noctalia && pacman -Q tenrin-flea && pacman -Q tenrin-commandbar && pacman -Q papirus-icon-theme && pacman -Q adw-gtk-theme && pacman -Q qt6ct && ! pacman -Q tenrin-shell && ! pacman -Q tenrin-files'
check flea-version as_user 'flea --version'
check flea-portal-registered test -f /usr/share/xdg-desktop-portal/portals/flea.portal
check flea-default-mime as_user 'xdg-mime query default inode/directory | grep -qx com.thisisgm.flea.desktop'
check sudoless-toggle bash -c "
  ! runuser -l '$user' -c 'tenrin-sudoless status' &&
  /usr/lib/tenrin/tenrin-sudoless-apply on '$user' &&
  test -f /etc/sudoers.d/90-tenrin-sudoless &&
  runuser -l '$user' -c 'tenrin-sudoless status' | grep -qx on &&
  /usr/lib/tenrin/tenrin-sudoless-apply off '$user' &&
  test ! -e /etc/sudoers.d/90-tenrin-sudoless &&
  ! runuser -l '$user' -c 'tenrin-sudoless status'
"
# Refresh the VM save point's layer-2 defaults and thin main configs so the
# test user gets a clean Phase 2 setup (Noctalia Tokyo Night, Hyprland, foot,
# btop, GTK, Qt6, Flea). Start user@.service so tenrin-setup-user.service runs
# to completion once with no race against a manual call.
# With --upgrade-from the migration has done this, and must stand on its own.
[[ $(conf upgrade_from) == yes ]] || clear_user
systemctl start "user@$(id -u "$user").service"
systemctl --user -M "$user@" start tenrin-setup-user.service
check noctalia-config-valid as_user 'noctalia config validate ~/.config/noctalia'
check old-commands-gone as_user '! tenrin mode >/dev/null 2>&1 && ! tenrin wallpaper >/dev/null 2>&1'

# The save point's test user has a gap of their own (40 px) from an earlier
# trial: cleared, so what's measured is Tenrin's. custom.lua stays, empty.
as_user ': > ~/.config/hypr/custom.lua'

# 2. Migrations, as tenrin update runs them, then every shipped one recorded.
check migrations as_user 'tenrin update --skip-packages --no-restore-point'
missing=""
for m in "$repo"/migrations/[0-9]*.sh; do
  [[ -e "$m" ]] || continue
  as_user "grep -qx '$(basename "$m" .sh)' ~/.local/state/tenrin/migrations.done || grep -qx '$(basename "$m")' ~/.local/state/tenrin/migrations.done" ||
    missing+=" $(basename "$m")"
done
if [[ -z $missing ]]; then result migrations-recorded PASS; else result migrations-recorded FAIL "not done:$missing"; fi
check migrations-twice as_user 'tenrin update --skip-packages --no-restore-point'
# Calmer update message: non-interactive or declined updates say nothing
# changed instead of pointing to the boot menu; part-way failures keep it.
# shellcheck disable=SC2016 # expanded by the test user's shell, not here
check update-non-interactive-calm as_user '
  out=$(tenrin update --no-restore-point </dev/null 2>&1)
  rc=$?
  (( rc != 0 )) &&
    grep -qi "nothing.*changed" <<<"$out" &&
    ! grep -qiE "boot menu|restore point" <<<"$out"
'
# shellcheck disable=SC2016 # expanded by the test user's shell, not here
check update-declined-and-partway as_user '
  tmp=$(mktemp -d)
  trap "rm -rf \"$tmp\"" EXIT
  mkdir -p "$tmp/bin" "$tmp/local/bash-5.3-1"
  printf "name=bash\n" > "$tmp/local/bash-5.3-1/desc"
  printf "usr/bin/bash\n" > "$tmp/local/bash-5.3-1/files"
  printf "#!/usr/bin/env bash\n[ \"\$1\" = pacman ] && exec \"\$@\"\nexit 0\n" > "$tmp/bin/sudo"
  cat > "$tmp/bin/pacman" <<EOF
#!/usr/bin/env bash
case "\$1" in
  -Q) exit 1 ;;
  -Syu)
    if [[ "\${TENRIN_TEST_PARTWAY:-0}" == 1 ]]; then
      mkdir -p "$tmp/local/linux-7.0-1"
      printf "name=linux\n" > "$tmp/local/linux-7.0-1/desc"
    fi
    exit 1
    ;;
esac
EOF
  chmod +x "$tmp/bin/sudo" "$tmp/bin/pacman"
  declined=$(PATH="$tmp/bin:$PATH" TENRIN_PACMAN_LOCAL="$tmp/local" tenrin update --no-restore-point </dev/null 2>&1)
  drc=$?
  partway=$(PATH="$tmp/bin:$PATH" TENRIN_PACMAN_LOCAL="$tmp/local" TENRIN_TEST_PARTWAY=1 tenrin update --no-restore-point </dev/null 2>&1)
  prc=$?
  (( drc != 0 )) &&
    grep -q "Nothing was changed" <<<"$declined" &&
    ! grep -qiE "boot menu|restore point" <<<"$declined" &&
    (( prc != 0 )) &&
    grep -q "stopped part-way" <<<"$partway" &&
    grep -qi "restore point" <<<"$partway"
'

# 3. The checks that need no desktop.
check doctor as_user 'tenrin doctor'
# The restore rename: tenrin restore is there; the old word is gone.
check restore-command as_user 'tenrin restore --help >/dev/null && ! tenrin snapshot --help >/dev/null 2>&1'
as_user 'tenrin restore list' > "$out/restore-list.txt" 2> "$out/restore-list.err" || true
# Animation removed: the switch is gone, and so is its flag file.
check no-animations-command as_user '! tenrin animations status >/dev/null 2>&1 && [ ! -e ~/.local/state/tenrin/animations-off ]'
# Fonts: one job each.
as_user 'fc-match sans-serif; fc-match monospace; fc-match "JetBrains Mono"; fc-list : family | sort -u' > "$out/fonts.txt" 2>/dev/null || true
check font-sans-is-inter as_user 'fc-match sans-serif | grep -q Inter'
check font-mono-is-jetbrains as_user 'fc-match monospace | grep -q "JetBrains Mono"'
check font-no-departure as_user '! fc-list | grep -qi departure'
check themes-gone bash -c '! pacman -Q tenrin-themes && ! pacman -Q tenrin-departure-mono && [[ ! -e /usr/share/tenrin/themes ]]'
check font-symbols as_user 'fc-list | grep -qi "Symbols Nerd Font"'
# GPU detection: settings that end in "# ok" (env.lua needs it).
as_user 'tenrin-gpu-detect --env' > "$out/gpu-env.txt" 2> "$out/gpu-env.err" || true
check gpu-detect-ok bash -c "tail -1 '$out/gpu-env.txt' | grep -qx '# ok'"
# Memory (zram + sysctls) and per-drive I/O scheduler defaults.
# If tenrin-desktop just brought zram-generator on this boot without rebooting,
# ask systemd, sysctl and udev to apply the new /usr/lib defaults now.
if ! grep -qx '/dev/zram0' < <(swapon --noheadings --show=NAME); then
  systemctl daemon-reload
  systemctl start systemd-zram-setup@zram0.service || true
fi
/usr/lib/systemd/systemd-sysctl /usr/lib/sysctl.d/50-tenrin-memory.conf || true
udevadm control --reload
udevadm trigger --subsystem-match=block --action=change
udevadm settle --timeout=15
check zram-active bash -c "swapon --noheadings --show=NAME,PRIO | awk '\$1 == \"/dev/zram0\" && \$2 == 100 { found=1 } END { exit !found }'"
check zram-algorithm bash -c "zramctl --noheadings --output ALGORITHM /dev/zram0 | grep -qx 'lzo-rle'"
# shellcheck disable=SC2016 # expanded by the subshell, not here
check sysctl-memory bash -c '
  [[ $(sysctl -n vm.swappiness) == 1 ]] &&
  [[ $(sysctl -n vm.page-cluster) == 0 ]] &&
  [[ $(sysctl -n vm.watermark_boost_factor) == 0 ]] &&
  [[ $(sysctl -n vm.watermark_scale_factor) == 125 ]] &&
  [[ $(sysctl -n vm.dirty_background_bytes) == 67108864 ]] &&
  [[ $(sysctl -n vm.dirty_bytes) == 268435456 ]] &&
  [[ $(sysctl -n vm.dirty_writeback_centisecs) == 1500 ]]
'
# shellcheck disable=SC2016 # expanded by the subshell, not here
check iosched-per-drive bash -c '
  checked=0
  for s in /sys/block/*/queue/scheduler; do
    [[ -r $s ]] || continue
    dev="${s#/sys/block/}"
    dev="${dev%/queue/scheduler}"
    case "$dev" in
      nvme[0-9]*n[0-9]*)
        grep -q "\[none\]" "$s" || { echo "$dev: $(cat "$s")"; exit 1; }
        checked=$((checked + 1))
        ;;
      sd[a-z]*|mmcblk[0-9]*|vd[a-z]*)
        grep -q "\[kyber\]" "$s" || { echo "$dev: $(cat "$s")"; exit 1; }
        checked=$((checked + 1))
        ;;
    esac
  done
  ((checked > 0))
'
# zoxide's cd: a folder visited before is found by its name alone.
# shellcheck disable=SC2016 # expanded by the test user's shell, not here
check bash-cd as_user 'mkdir -p ~/vm-session-test/deep/folderx && cd ~/vm-session-test/deep/folderx && zoxide add "$PWD" && cd ~ &&
  bash -ic "cd folderx && pwd" 2>/dev/null | tail -1 | grep -q "/deep/folderx$"; rc=$?; rm -rf ~/vm-session-test; exit $rc'
# Neovim: starts cleanly in Tenrin's colours.
as_user 'timeout 120 nvim --headless "+lua io.write((vim.g.colors_name or \"none\") .. \"\\n\")" +qa' > "$out/nvim.txt" 2> "$out/nvim.err" || true
check nvim-colours grep -qx tenrin "$out/nvim.txt"
# btop: the theme file tenrin writes.
# shellcheck disable=SC2016 # expanded by the test user's shell, not here
check btop-theme as_user 'f=$(find ~/.config/btop ~/.local/share/tenrin -name "*.theme" 2>/dev/null | head -1); [ -n "$f" ] && grep -q "main_bg\|main_fg" "$f"'
# NOTICE: installed, and claims no copied code.
notice="$(grep -m1 '/NOTICE$' < <(pacman -Qlq tenrin-desktop) || true)"
if [[ -n $notice ]]; then
  cp "$notice" "$out/NOTICE.txt"
  check notice-no-copied-code bash -c "! grep -qiE 'adapted|copied' '$notice'"
else
  result notice-no-copied-code FAIL "tenrin-desktop installs no NOTICE"
fi

# 4. A watchdog, outside this service (whose processes end with it): if the
# desktop checks haven't finished in desktop_minutes (session.conf), it
# says so, keeps the VM's log and switches the VM off. Either way the log
# of this start-up is kept, for finding out what went wrong.
systemd-run --unit=tenrin-vm-session-watch /bin/sh -c "
  for i in \$(seq $(($(conf desktop_minutes) * 12))); do [ -e $out/finished ] && break; sleep 5; done
  journalctl -b --no-pager > $out/journal.txt 2>&1
  if [ ! -e $out/finished ]; then
    echo 'RESULT desktop-finished: FAIL (no end after $(conf desktop_minutes) minutes; see journal.txt)' >> $out/results.txt
    sync; systemctl poweroff
  fi"

# 5. Hand off to getty autologin on tty1 -> desktop.sh -> Hyprland + Noctalia.
mkdir -p /run/tenrin-vm-session
touch /run/tenrin-vm-session/desktop
# The folder too: desktop.sh, as the test user, deletes the go-ahead.
chown -R "$user" /run/tenrin-vm-session

# 6. Signing out and in needs root and outlives the desktop, so a unit waits
# here for desktop-checks.sh to ask for it. --no-block: this must end first.
# shellcheck disable=SC2016 # expanded by the unit's own shell
systemd-run --no-block --unit=tenrin-vm-signin --setenv=USER_NAME="$user" /bin/bash -c '
  until [[ -e /run/tenrin-vm-session/signin ]]; do
    [[ ! -e /mnt/out/finished ]] || exit 0
    sleep 1
  done
  exec /mnt/tenrin/tests/vm-session/signin-prove.sh'

echo "system.sh done"
