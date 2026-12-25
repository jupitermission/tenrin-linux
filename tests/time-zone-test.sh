#!/usr/bin/env bash
# Tests tenrin-time-zone with made-up answers: no network, and this computer's
# own time zone is never touched. Small stand-ins take the place of curl and
# timedatectl.
#
#   tests/time-zone-test.sh
#
# Needs Bash, coreutils, grep and jq. Exits 1 on the first failure.
set -euo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd)"
script="$repo/packages/tenrin-desktop/tenrin-time-zone"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir "$work/bin"
export WORK="$work" TENRIN_TIME_ZONE_MARKER="$work/marker"

cat > "$work/bin/curl" <<'STUB'
#!/usr/bin/env bash
echo "$*" >> "$WORK/asked"
[[ ! -e $WORK/choose-during ]] || echo Asia/Tokyo > "$WORK/zone"
[[ ! -e $WORK/offline ]] || exit 6
cat "$WORK/answer"
STUB
cat > "$work/bin/timedatectl" <<'STUB'
#!/usr/bin/env bash
case $1 in
  show) cat "$WORK/zone" ;;
  list-timezones) printf '%s\n' Asia/Tokyo Europe/Berlin Europe/London UTC ;;
  set-timezone) [[ ! -e $WORK/refuse ]] || exit 1; echo "$2" > "$WORK/zone" ;;
  *) exit 2 ;;
esac
STUB
chmod +x "$work/bin/"*

# fresh <zone now> <answer>
fresh() {
  rm -f "$work"/{asked,offline,refuse,choose-during}
  echo "$1" > "$work/zone"
  printf '%s' "$2" > "$work/answer"
  touch "$work/marker"
}
run() { PATH="$work/bin:$PATH" "$script" > "$work/said" 2>&1; }
# expect <what> <zone> <marker: kept|gone> <asked: yes|no>
expect() {
  local marker=gone asked=no
  [[ ! -e $work/marker ]] || marker=kept
  [[ ! -e $work/asked ]] || asked=yes
  if [[ "$(cat "$work/zone") $marker $asked" != "$2 $3 $4" ]]; then
    echo "FAIL $1: $(cat "$work/zone") $marker $asked, expected $2 $3 $4" >&2
    cat "$work/said" >&2
    exit 1
  fi
  echo "PASS $1"
}
good='{"time_zone":"Europe/Berlin"}'

fresh UTC "$good"; run
expect "a good answer is used" Europe/Berlin gone yes
grep -q -- '--proto =https' "$work/asked" || { echo "FAIL it must ask over HTTPS only" >&2; exit 1; }
rm "$work/asked"; run
expect "it never asks again" Europe/Berlin gone no

fresh Europe/London "$good"; run
expect "a chosen zone stays, and nothing is asked" Europe/London gone no
fresh UTC "$good"; touch "$work/choose-during"; run
expect "a zone chosen during the lookup stays" Asia/Tokyo gone yes

fresh UTC "$good"; touch "$work/offline"; run
expect "no answer: the next connection tries again" UTC kept yes
rm "$work/offline"; run
expect "and then it works" Europe/Berlin gone yes

for bad in '' '<html>Sign in to Wi-Fi</html>' '{}' '[]' '{"time_zone":null}' '{"time_zone":5}' \
  '{"time_zone":""}' '{"time_zone":"Mars/Base"}' '{"time_zone":"../../etc/passwd"}' \
  '{"time_zone":"--help"}' '{"time_zone":"Europe/Berlin\nUTC"}' '{"time_zone":"Europe/.*"}'; do
  fresh UTC "$bad"; run
  expect "a bad answer changes nothing: ${bad:-(empty)}" UTC kept yes
done

fresh UTC "$good"; touch "$work/refuse"
if run; then echo "FAIL a zone that can't be set must be an error" >&2; exit 1; fi
expect "a zone that can't be set keeps the marker" UTC kept yes
