#!/usr/bin/env bash
# Tests the live session's text-fallback paths (archiso/.../session.sh)
# without needing a VM or graphics hardware:
#   1. safe graphics (nomodeset) opens the text installer without Hyprland
#   2. missing /dev/dri/card* falls back to the text installer
#   3. failed desktop start falls back cleanly to the text installer
#   4. re-entering after desktop-tried never loops the desktop
#
#   tests/text-fallback-test.sh
set -euo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd)"
session="$repo/archiso/airootfs/usr/lib/tenrin-live/session.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

fail() { echo "FAIL $*" >&2; exit 1; }
pass() { echo "PASS $*"; }

setup_case() {
  local name="$1"
  local dir="$work/$name"
  mkdir -p "$dir/live" "$dir/state" "$dir/dri" "$dir/bin"
  printf 'quiet splash\n' >"$dir/cmdline"
  cat >"$dir/live/installer.sh" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "$*" >"${TENRIN_TEST_LOG:?}"
echo "FAKE-TEXT-INSTALLER $*"
EOF
  chmod 755 "$dir/live/installer.sh"
  cat >"$dir/bin/start-hyprland" <<'EOF'
#!/usr/bin/env bash
echo "started" >"${TENRIN_TEST_HYPR_LOG:?}"
exit 1
EOF
  chmod 755 "$dir/bin/start-hyprland"
  cat >"$dir/bin/clear" <<'EOF'
#!/usr/bin/env bash
exit 0
EOF
  chmod 755 "$dir/bin/clear"
}

run_case() {
  local name="$1"
  local dir="$work/$name"
  PATH="$dir/bin:/usr/bin:/bin" \
    TENRIN_LIVE_DIR="$dir/live" \
    TENRIN_LIVE_STATE="$dir/state" \
    TENRIN_LIVE_CMDLINE="$dir/cmdline" \
    TENRIN_LIVE_DRI="$dir/dri" \
    TENRIN_LIVE_LIMIT=2 \
    TENRIN_LIVE_GRAPHICS_WAIT=0 \
    TENRIN_TEST_LOG="$dir/installer.log" \
    TENRIN_TEST_HYPR_LOG="$dir/hypr.log" \
    bash "$session" >"$dir/stdout.log" 2>&1
}

# 1. Safe graphics (nomodeset)
setup_case nomodeset
printf 'quiet nomodeset\n' >"$work/nomodeset/cmdline"
touch "$work/nomodeset/dri/card0"
run_case nomodeset
grep -q "Safe graphics: the installer opens here, as text." "$work/nomodeset/stdout.log" || fail "nomodeset message missing"
grep -qx -- "--here" "$work/nomodeset/installer.log" || fail "nomodeset did not run installer.sh --here"
[[ ! -e "$work/nomodeset/hypr.log" ]] || fail "nomodeset tried to start Hyprland"
grep -q "To open the installer again, type: tenrin-installer" "$work/nomodeset/stdout.log" || fail "nomodeset shell hint missing"
pass "safe graphics (nomodeset) opens text installer without desktop"

# 2. Missing graphics devices (/dev/dri/card*)
setup_case no-dri
run_case no-dri
grep -q "No graphics Tenrin can use were found, so the installer opens here, as text." "$work/no-dri/stdout.log" || fail "no-dri message missing"
grep -qx -- "--here" "$work/no-dri/installer.log" || fail "no-dri did not run installer.sh --here"
[[ ! -e "$work/no-dri/hypr.log" ]] || fail "no-dri tried to start Hyprland"
pass "missing /dev/dri/card* falls back to text installer"

# 3. Desktop fails to start
setup_case desktop-fail
touch "$work/desktop-fail/dri/card0"
run_case desktop-fail
grep -q "The desktop couldn't start on this computer, so the installer opens here, as text." "$work/desktop-fail/stdout.log" || fail "desktop-fail message missing"
[[ -e "$work/desktop-fail/hypr.log" ]] || fail "desktop-fail never tried start-hyprland"
[[ -e "$work/desktop-fail/state/desktop-tried" ]] || fail "desktop-fail did not mark desktop-tried"
grep -qx -- "--here" "$work/desktop-fail/installer.log" || fail "desktop-fail did not run installer.sh --here"
pass "failed desktop start falls back cleanly to text installer"

# 4. Second run after desktop-tried never restarts desktop
rm -f "$work/desktop-fail/hypr.log" "$work/desktop-fail/installer.log"
run_case desktop-fail
grep -q "The desktop has closed." "$work/desktop-fail/stdout.log" || fail "second run message missing"
[[ ! -e "$work/desktop-fail/hypr.log" ]] || fail "second run restarted Hyprland"
grep -qx -- "--here" "$work/desktop-fail/installer.log" || fail "second run did not run installer.sh --here"
pass "subsequent session falls straight to text installer without looping"
