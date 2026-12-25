#!/usr/bin/env bash
set -euo pipefail

lock="$(dirname "$0")/../packages/tenrin-desktop/tenrin-lock"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cat >"$work/hyprctl" <<'SH'
#!/usr/bin/env bash
set -euo pipefail
echo "$OUTPUTS"
SH
cat >"$work/fprintd-list" <<'SH'
#!/usr/bin/env bash
set -euo pipefail
echo "$FINGERS"
SH
ln -s /usr/bin/false "$work/noctalia"
chmod +x "$work/hyprctl" "$work/fprintd-list"
settings() {
  env -i HOME="$work" XDG_RUNTIME_DIR="$work" PATH="$work:/usr/bin" \
    OUTPUTS="$1" FINGERS="${2:-}" "$lock" --print
}

for missing in '[]' ''; do
  plain="$(settings "$missing")"
  grep -qx 'input-field {' <<<"$plain"
  grep -q 'placeholder_text = Enter password' <<<"$plain"
done
screens='[{"name":"panel","height":1080,"scale":1,"transform":0},
          {"name":"external","width":2160,"height":1440,"scale":2,"transform":1}]'
config="$(settings "$screens")"
grep -qx '    enabled = false' <<<"$config"
[[ $(grep -cx 'input-field {' <<<"$config") == 2 ]]
[[ $(grep -cx '  blur_passes = 3' <<<"$config") == 2 ]]
grep -qx '  blur_size = 14' <<<"$config"
for name in panel external; do
  grep -A1 '^input-field {' <<<"$config" | grep -x "  monitor = $name"
done
enrolled="$(settings "$screens" ' - #0: right-index-finger')"
grep -qx '    enabled = true' <<<"$enrolled"
