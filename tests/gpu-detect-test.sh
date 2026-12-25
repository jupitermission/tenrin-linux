#!/usr/bin/env bash
# Tests tenrin-gpu-detect on fake computers: folders laid out like the
# kernel's /sys/bus/pci/devices, one per computer. Checks, for each, exactly
# which settings it writes to gpu.env; then that a second run changes
# nothing, that the file follows a hardware change, and that no GPU variable
# is set anywhere else in Tenrin's configs.
#
#   tests/gpu-detect-test.sh
#
# Needs only Bash and coreutils; runs on the laptop and in the container.
# Exits 1 on the first failure.
set -euo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd)"
detect="$repo/packages/tenrin-desktop/tenrin-gpu-detect"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

fail() { echo "FAIL $*" >&2; exit 1; }
pass() { echo "PASS $*"; }

# device <computer> <slot> <class> <vendor> <device id> [boot_vga]
device() {
  local dir="$work/$1/pci/$2"
  mkdir -p "$dir"
  echo "$3" > "$dir/class"
  echo "$4" > "$dir/vendor"
  echo "$5" > "$dir/device"
  [[ -n ${6:-} ]] && echo "$6" > "$dir/boot_vga"
  return 0
}

# run <computer>: runs the script for that computer; prints its settings,
# sorted, one NAME=value per line.
run() {
  mkdir -p "$work/$1/pci"
  TENRIN_PCI_DEVICES="$work/$1/pci" XDG_STATE_HOME="$work/$1/state" HOME="$work/$1" \
    "$detect" > "$work/$1/summary"
  grep -v '^#' "$work/$1/state/tenrin/gpu.env" | grep . | sort || true
}

# expect <computer> <description> [NAME=value ...]
expect() {
  local computer="$1" what="$2"; shift 2
  local got want
  got="$(run "$computer")"
  want="$(printf '%s\n' "$@" | grep . | sort || true)"
  [[ $got == "$want" ]] || fail "$what: expected [${want//$'\n'/ }], got [${got//$'\n'/ }]"
  pass "$what"
}

all_four=(GSK_RENDERER=gl NVD_BACKEND=direct LIBVA_DRIVER_NAME=nvidia __GLX_VENDOR_LIBRARY_NAME=nvidia)

# 1. NVIDIA only, Turing or newer (an RTX 4090, 0x2684).
device nvidia-new 0000:01:00.0 0x030000 0x10de 0x2684 1
expect nvidia-new "NVIDIA only, Turing or newer: all four" "${all_four[@]}"

# 2. NVIDIA only, Pascal (a GTX 1070, 0x1b81).
device nvidia-old 0000:01:00.0 0x030000 0x10de 0x1b81 1
expect nvidia-old "NVIDIA only, Pascal: the older values" \
  GSK_RENDERER=gl NVD_BACKEND=egl __GLX_VENDOR_LIBRARY_NAME=nvidia

# 3. AMD only.
device amd 0000:03:00.0 0x030000 0x1002 0x73bf 1
expect amd "AMD only: nothing"

# 4. Intel only (the ThinkPad T490s's own chip).
device intel 0000:00:02.0 0x030000 0x8086 0x3ea0 1
expect intel "Intel only: nothing"

# 5. Intel + NVIDIA, the screen on Intel (a typical hybrid laptop). NVIDIA's
# video settings would break video in Chromium, so they're left out.
device intel-nvidia 0000:00:02.0 0x030000 0x8086 0xa7a0 1
device intel-nvidia 0000:01:00.0 0x030200 0x10de 0x28e0 0
expect intel-nvidia "Intel + NVIDIA, screen on Intel: no video settings" \
  GSK_RENDERER=gl NVD_BACKEND=direct

# 6. AMD + NVIDIA, the screen on AMD.
device amd-nvidia 0000:06:00.0 0x030000 0x1002 0x15bf 1
device amd-nvidia 0000:01:00.0 0x030000 0x10de 0x2860 0
expect amd-nvidia "AMD + NVIDIA, screen on AMD: no video settings" \
  GSK_RENDERER=gl NVD_BACKEND=direct

# 7. A hybrid that doesn't say which chip drives the screen: treated as
# NVIDIA driving it.
device unsure 0000:00:02.0 0x030000 0x8086 0x9a49
device unsure 0000:01:00.0 0x030200 0x10de 0x25a2
expect unsure "hybrid, screen unknown: treated as NVIDIA" "${all_four[@]}"

# 8. A virtual machine (QEMU's virtio graphics).
device vm 0000:00:01.0 0x030000 0x1af4 0x1050 1
expect vm "virtual machine: nothing"

# 9. No graphics chip at all (only a network card).
device none 0000:02:00.0 0x020000 0x8086 0x15bb
expect none "no graphics chip: nothing"
grep -q "no graphics chip" "$work/none/summary" || fail "no graphics chip: summary says $(<"$work/none/summary")"

# 10. NVIDIA older than Maxwell (a Kepler GTX 780, 0x1004): only the GTK
# setting, which helps any NVIDIA card; no driver settings.
device kepler 0000:01:00.0 0x030000 0x10de 0x1004 1
expect kepler "NVIDIA older than Maxwell: only GSK_RENDERER" GSK_RENDERER=gl

# The edges between NVIDIA generations: the first Turing card (TITAN RTX,
# 0x1e02), the last Volta (Quadro GV100, 0x1dba) and the first Maxwell
# (0x1340), the last before it (0x133f).
device edge-turing 0000:01:00.0 0x030000 0x10de 0x1e02 1
expect edge-turing "edge: first Turing is new" "${all_four[@]}"
device edge-volta 0000:01:00.0 0x030000 0x10de 0x1dba 1
expect edge-volta "edge: last Volta is old" GSK_RENDERER=gl NVD_BACKEND=egl __GLX_VENDOR_LIBRARY_NAME=nvidia
device edge-maxwell 0000:01:00.0 0x030000 0x10de 0x1340 1
expect edge-maxwell "edge: first Maxwell is old, not unsupported" GSK_RENDERER=gl NVD_BACKEND=egl __GLX_VENDOR_LIBRARY_NAME=nvidia
device edge-kepler 0000:01:00.0 0x030000 0x10de 0x133f 1
expect edge-kepler "edge: just before Maxwell is unsupported" GSK_RENDERER=gl

# 11. An NVIDIA sound chip on its own (class 0x0403) isn't a graphics chip.
device nvidia-sound 0000:01:00.1 0x040300 0x10de 0x22bc
expect nvidia-sound "NVIDIA sound chip only: nothing"

# 12. Strange values (a missing class file, a non-number) don't stop it.
device odd 0000:00:02.0 0x030000 0x8086 0x3ea0 1
mkdir -p "$work/odd/pci/0000:09:00.0"
echo "garbage" > "$work/odd/pci/0000:09:00.0/vendor"
expect odd "a device with missing and strange files: ignored"

# A second run changes nothing: same contents, file not replaced.
file="$work/nvidia-new/state/tenrin/gpu.env"
before="$(stat -c '%i %Y' "$file")"
sleep 1
run nvidia-new > /dev/null
[[ $(stat -c '%i %Y' "$file") == "$before" ]] || fail "second run: gpu.env was rewritten"
[[ ! -e $file.new ]] || fail "second run: temporary file left behind"
pass "second run changes nothing"

# The file follows a hardware change (the NVIDIA card taken out).
rm -r "$work/nvidia-new/pci/0000:01:00.0"
device nvidia-new 0000:00:02.0 0x030000 0x8086 0x3ea0 1
expect nvidia-new "card swapped for Intel: settings removed"

# Every setting has its reason on the line above.
awk '/^[A-Za-z_]+=/ && prev !~ /^# / { bad = 1 } { prev = $0 } END { exit bad }' \
  "$work/nvidia-new/../nvidia-old/state/tenrin/gpu.env" || fail "a setting without its reason"
pass "every setting has its reason"

# No GPU variable is set anywhere else in Tenrin's configs or scripts.
others="$(grep -rlE 'GSK_RENDERER|LIBVA_DRIVER_NAME|__GLX_VENDOR_LIBRARY_NAME|NVD_BACKEND' \
  "$repo/config" "$repo/packages/tenrin-desktop" "$repo/themes" 2>/dev/null \
  | grep -v '/tenrin-gpu-detect$' || true)"
[[ -z $others ]] || fail "GPU variables set outside tenrin-gpu-detect: $others"
pass "no GPU variable set anywhere else"

# --env, as Hyprland runs it: the settings, then "# ok" as the last line.
env_out="$(TENRIN_PCI_DEVICES="$work/nvidia-old/pci" XDG_STATE_HOME="$work/nvidia-old/state" "$detect" --env)"
[[ "$(tail -n 1 <<<"$env_out")" == "# ok" ]] || fail "--env doesn't end with # ok: $env_out"
[[ "$(grep -v '^#' <<<"$env_out" | sort)" == "$(printf '%s\n' GSK_RENDERER=gl NVD_BACKEND=egl __GLX_VENDOR_LIBRARY_NAME=nvidia | sort)" ]] ||
  fail "--env printed other settings: $env_out"
env_out="$(TENRIN_PCI_DEVICES="$work/intel/pci" XDG_STATE_HOME="$work/intel/state" "$detect" --env)"
[[ "$env_out" == "# ok" ]] || fail "--env on Intel printed more than # ok: $env_out"
pass "--env prints the settings, then # ok"

# A file that can't be written: exit 1, and no "# ok" for Hyprland.
mkdir -p "$work/locked/pci"
touch "$work/locked/state"
if env_out="$(TENRIN_PCI_DEVICES="$work/nvidia-old/pci" XDG_STATE_HOME="$work/locked/state" "$detect" --env 2>/dev/null)"; then
  fail "it succeeded without being able to write gpu.env"
fi
[[ "$env_out" != *"# ok"* ]] || fail "it printed # ok after failing"
pass "can't write the file: fails, without # ok"

echo "All GPU detection tests passed."
