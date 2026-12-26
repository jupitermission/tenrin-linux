#!/usr/bin/env bash
# Looks inside a built tenrin-desktop package: what must be there is there,
# and nothing lands in a home folder or carries the repo's notes.
#
#   tests/desktop-package-test.sh packages/tenrin-desktop/tenrin-desktop-*.pkg.tar.zst
set -euo pipefail

pkg="${1:?usage: desktop-package-test.sh <package file>}"
list="$(tar -tvf "$pkg")"   # with modes and link targets
names="$(tar -tf "$pkg")"  # paths only
fail=0

must=(
  usr/bin/tenrin-setup-user
  usr/bin/tenrin-gpu-detect
  usr/bin/tenrin-about
  usr/bin/tenrin-lock
  usr/bin/tenrin-sudoless
  usr/bin/tenrin-screenshot
  usr/bin/tenrin-record
  usr/bin/tenrin-drives
  usr/bin/tenrin-controls
  usr/bin/tenrin-signin-config
  usr/lib/tenrin/tenrin-wait-display
  usr/lib/tenrin/tenrin-signin
  usr/lib/tenrin/tenrin-start-desktop
  usr/lib/tenrin/tenrin-desktop-drawn
  usr/bin/tenrin-leave
  usr/lib/tenrin/tenrin-power-button
  usr/lib/systemd/system.conf.d/10-tenrin-shutdown.conf
  etc/systemd/system/systemd-user-sessions.service
  usr/share/libalpm/hooks/zz-tenrin-update-done.hook
  usr/lib/systemd/user.conf.d/10-tenrin-shutdown.conf
  usr/lib/systemd/system/user@.service.d/10-tenrin-shutdown.conf
  usr/lib/sysusers.d/tenrin-signin.conf
  usr/lib/systemd/system/greetd.service.d/10-tenrin.conf
  usr/lib/tenrin/tenrin-sudoless-apply
  usr/share/polkit-1/actions/org.tenrinlinux.sudoless.policy
  usr/share/tenrin/noctalia-plugins/bar-toggles/plugin.toml
  usr/share/tenrin/noctalia-plugins/bar-toggles/caffeine.luau
  usr/share/tenrin/noctalia-plugins/bar-toggles/dnd.luau
  usr/share/tenrin/noctalia-plugins/bar-toggles/sudoless.luau
  usr/share/tenrin/noctalia-plugins/drives/plugin.toml
  usr/share/tenrin/noctalia-plugins/drives/watch.luau
  usr/share/tenrin/noctalia-plugins/drives/bar.luau
  usr/share/tenrin/noctalia-plugins/drives/panel.luau
  usr/share/tenrin/noctalia-plugins/shared/list.luau
  usr/share/tenrin/noctalia-plugins/menus/plugin.toml
  usr/share/tenrin/noctalia-plugins/menus/calendar.luau
  usr/share/tenrin/noctalia-plugins/menus/controls.luau
  usr/share/tenrin/noctalia-plugins/menus/power.luau
  usr/share/tenrin/noctalia-plugins/menus/ask.luau
  usr/share/tenrin/noctalia-plugins/menus/wifi.luau
  usr/share/tenrin/noctalia-plugins/menus/bluetooth.luau
  usr/share/tenrin/noctalia-plugins/menus/sound.luau
  usr/share/tenrin/noctalia-plugins/wallhaven/plugin.toml
  usr/share/tenrin/noctalia-plugins/wallhaven/panel.luau
  usr/share/tenrin/noctalia-plugins/wallhaven/crop_stream.py
  usr/share/tenrin/noctalia-plugins/wallhaven/LICENSE
  usr/lib/tenrin/os-release
  usr/lib/tmpfiles.d/00-tenrin-release.conf
  usr/lib/systemd/zram-generator.conf.d/10-tenrin.conf
  usr/lib/sysctl.d/50-tenrin-memory.conf
  usr/lib/udev/rules.d/60-tenrin-iosched.rules
  usr/lib/systemd/user/tenrin-setup-user.service
  "usr/lib/systemd/user/default.target.wants/tenrin-setup-user.service -> ../tenrin-setup-user.service"
  usr/share/tenrin/defaults/hypr/hyprland.lua
  usr/share/tenrin/defaults/noctalia/00-tenrin.toml
  usr/share/tenrin/defaults/noctalia/templates/hyprland.lua
  usr/share/tenrin/defaults/noctalia/templates/neovim.lua
  usr/share/tenrin/defaults/noctalia/templates/tenrin-ui.json
  usr/share/tenrin/defaults/noctalia/templates/flea.toml
  usr/share/tenrin/defaults/noctalia/templates/foot-live.env
  usr/share/tenrin/defaults/noctalia/templates/about-mark.svg
  usr/share/tenrin/defaults/noctalia/templates/capture.env
  usr/share/tenrin/defaults/noctalia/templates/satty.toml
  usr/share/tenrin/defaults/noctalia/templates/satty.css
  usr/share/tenrin/defaults/noctalia/palettes/Matte-Black.json
  usr/share/tenrin/defaults/noctalia/templates/foot.ini
  usr/share/tenrin/defaults/noctalia/templates/btop.theme
  usr/share/tenrin/defaults/noctalia/templates/gtk3.css
  usr/share/tenrin/defaults/noctalia/templates/gtk4.css
  usr/share/tenrin/defaults/noctalia/templates/qtct.conf
  usr/share/tenrin/themes/matte-black/theme.toml
  usr/share/tenrin/wallpapers/dark-waters.webp
  usr/share/tenrin/wallpapers/ship-at-sea.jpg
  usr/share/tenrin/wallpapers/dot-hands.webp
  usr/share/licenses/tenrin-desktop/LICENSE.omarchy
  usr/share/tenrin/identity/core-ivory.svg
  usr/share/tenrin/identity/core-ink.svg
  usr/share/tenrin/identity/orbital-contours-reduced.svg
  usr/share/tenrin/identity/orbit-ivory.svg
  usr/share/tenrin/defaults/starship/starship.toml
  usr/share/tenrin/defaults/gtk-3.0/settings.ini
  usr/share/tenrin/defaults/gtk-4.0/settings.ini
  usr/share/tenrin/defaults/foot/foot.ini
  usr/share/tenrin/defaults/nvim/init.lua
  usr/share/tenrin/defaults/btop/btop.conf
  usr/lib/tenrin/tenrin-recolour-foot
  usr/lib/tenrin/tenrin-restore-prompt
  usr/lib/tenrin/tenrin-menu-job
  usr/lib/tenrin/tenrin-time-zone
  usr/lib/systemd/system/tenrin-time-zone.service
  usr/lib/NetworkManager/dispatcher.d/50-tenrin-time-zone
  usr/share/tenrin/defaults/bat/themes/tenrin.tmTheme
  usr/share/libalpm/hooks/tenrin-bat.hook
  usr/share/applications/mimeapps.list
  usr/share/fontconfig/conf.avail/50-tenrin-fonts.conf
  "usr/share/fontconfig/conf.default/50-tenrin-fonts.conf -> ../conf.avail/50-tenrin-fonts.conf"
  "etc/xdg/fastfetch/config.jsonc -> /usr/share/tenrin/defaults/fastfetch/config.jsonc"
  usr/share/licenses/tenrin-desktop/NOTICE
)
for f in "${must[@]}"; do
  if ! grep -qF " $f" <<<"$list"; then
    echo "missing: $f"
    fail=1
  fi
done

# Check the packaged defaults as well as the live association in the VM.
tar -xOf "$pkg" usr/share/applications/mimeapps.list | grep -Fx "inode/directory=com.thisisgm.flea.desktop"
tar -xOf "$pkg" usr/share/applications/mimeapps.list | grep -Fx "text/markdown=tenrin-write.desktop"
tar -xOf "$pkg" etc/xdg/xdg-desktop-portal/hyprland-portals.conf | grep -Fx "org.freedesktop.impl.portal.FileChooser=flea;gtk"
tar -xOf "$pkg" .PKGINFO | grep -Fx "depend = noctalia"
tar -xOf "$pkg" .PKGINFO | grep -Fx "depend = greetd-agreety"
tar -xOf "$pkg" .PKGINFO | grep -Fx "depend = tenrin-flea"
tar -xOf "$pkg" .PKGINFO | grep -Fx "depend = papirus-icon-theme"
tar -xOf "$pkg" .PKGINFO | grep -Fx "depend = adw-gtk-theme"
tar -xOf "$pkg" .PKGINFO | grep -Fx "depend = qt6ct"
tar -xOf "$pkg" .PKGINFO | grep -Fx "depend = tenrin-write"
tar -xOf "$pkg" .PKGINFO | grep -Fx "depend = tenrin-commandbar"
tar -xOf "$pkg" .PKGINFO | grep -Fx "depend = zram-generator"
tar -xOf "$pkg" .PKGINFO | grep -Fx "conflict = tenrin-shell"
tar -xOf "$pkg" .PKGINFO | grep -Fx "replaces = tenrin-shell"
tar -xOf "$pkg" .PKGINFO | grep -Fx "conflict = tenrin-files"
tar -xOf "$pkg" .PKGINFO | grep -Fx "replaces = tenrin-files"
tar -xOf "$pkg" .PKGINFO | grep -Fx "conflict = tenrin-screenshot"
tar -xOf "$pkg" .PKGINFO | grep -Fx "replaces = tenrin-screenshot"
# Flea took over from Nautilus, Sushi, tenrin-files and the GNOME file picker.
if tar -xOf "$pkg" .PKGINFO | grep -E "^depend = (nautilus|sushi|tenrin-files|xdg-desktop-portal-gnome)$"; then
  echo "the desktop still brings Nautilus, Sushi, tenrin-files or the GNOME file picker (above)"
  fail=1
fi

# A package never writes to a home folder (layer 3 is the user's), and the
# repo's notes for people working on Tenrin stay behind.
if grep -E '^(home|root|etc/skel)/|\.gitkeep|defaults/README\.md|migrations/README\.md' <<<"$names"; then
  echo "found files that shouldn't be in the package (above)"
  fail=1
fi

# The scripts are runnable, and so are the few that nobody types.
# Nothing else is.
if grep -E '^-rwxr' <<<"$list" | grep -vE ' usr/(bin/|lib/tenrin/tenrin-(time-zone|recolour-foot|restore-prompt|menu-job|sudoless-apply|wait-display|signin|start-desktop|desktop-drawn|power-button)$|lib/NetworkManager/dispatcher\.d/50-tenrin-time-zone$)'; then
  echo "found runnable files that shouldn't be (above)"
  fail=1
fi

# os-release names Tenrin, without Arch's branding.
os_release="$(tar -xOf "$pkg" usr/lib/tenrin/os-release 2>/dev/null || true)"
for line in 'NAME="Tenrin Linux"' 'ID=tenrin' 'ID_LIKE=arch'; do
  grep -qxF "$line" <<<"$os_release" || {
    echo "os-release lacks: $line"
    fail=1
  }
done
if grep -qi 'archlinux\|arch linux' <<<"$os_release"; then
  echo "os-release mentions Arch Linux"
  fail=1
fi

if ((fail)); then
  echo "FAIL"
  exit 1
fi
echo "PASS: $(wc -l <<<"$names") entries checked"
