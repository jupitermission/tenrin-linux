#!/usr/bin/env bash
# What tenrin-controls makes of the Wi-Fi, without a real card: this computer's
# own hotspot is never shown as a network it has joined, or used to join one, and
# a wrong password is answered here and leaves nothing behind.
#
#   tests/controls-test.sh
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# Two cards: wlan1 shares a hotspot called Kitchen, and wlan0 is on Home.
cat >"$work/nmcli" <<'SH'
#!/bin/sh
case "$*" in
  "radio wifi") echo enabled ;;
  "-t -f TYPE device") printf 'wifi\nwifi\n' ;;
  "-t -f DEVICE,TYPE,STATE device") printf 'wlan1:wifi:connected\nwlan0:wifi:connected\nlo:loopback:connected\n' ;;
  "-t -f UUID,TYPE connection show")
    printf 'aa:802-11-wireless\nbb:802-11-wireless\ncc:802-3-ethernet\n'
    [ ! -e "$ASKED.new" ] || echo dd:802-11-wireless
    ;;
  "-g 802-11-wireless.mode connection show uuid dd") echo infrastructure ;;
  "-g 802-11-wireless.ssid connection show uuid dd") echo New ;;
  *"device wifi connect New "* | *"device wifi connect Home "*)
    # A wrong password: asked for three times, and the network left saved.
    for _ in 1 2 3; do read -r word && [ "$word" = "a password" ] || echo "no answer" >>"$ASKED"; done
    case "$*" in *" New "*) touch "$ASKED.new" ;; esac
    echo "Error: Connection activation failed: Secrets were required, but not provided." >&2
    exit 4
    ;;
  "-t -f UUID,TYPE,DEVICE connection show --active") printf 'aa:802-11-wireless:wlan1\nbb:802-11-wireless:wlan0\n' ;;
  "-g 802-11-wireless.mode connection show uuid aa") echo ap ;;
  "-g 802-11-wireless.mode connection show uuid bb") echo infrastructure ;;
  "-g 802-11-wireless.ssid connection show uuid aa") echo Kitchen ;;
  "-g 802-11-wireless.ssid connection show uuid bb") echo Home ;;
  *"device wifi list"*) printf '*:100:WPA2:wlan1:Kitchen\n :80:WPA2:wlan0:Kitchen\n*:60:WPA2:wlan0:Home\n :40::wlan0:Caf\\:e\n' ;;
  *) echo "$*" >>"$ASKED" ;;
esac
SH
chmod +x "$work/nmcli"
export ASKED="$work/asked" PATH="$work:$PATH"
controls() { bash "$root/packages/tenrin-desktop/tenrin-controls" "$@"; }

same() {
  [[ $2 == "$3" ]] || {
    printf 'FAIL: %s\n  wanted %s\n  got    %s\n' "$1" "$2" "$3"
    exit 1
  }
}

same "the networks" \
  '[["Home",true,true],["Kitchen",false,false],["Caf:e",false,false]]' \
  "$(controls wifi | jq -c '[.networks[] | [.name, .used, .saved]]')"
controls wifi-leave >/dev/null
same "leaving" "device disconnect wlan0" "$(tail -1 "$ASKED")"
echo "a password" >"$work/password"
controls wifi-join Kitchen "$work/password" >/dev/null
same "joining" "--ask --wait 30 device wifi connect Kitchen ifname wlan0" "$(tail -1 "$ASKED")"
[[ ! -e $work/password ]] || same "the password's file" "gone" "still there"
for network in New Home; do
  : >"$ASKED"
  echo "a password" >"$work/password"
  same "a wrong password for $network" "error password" "$(controls wifi-join "$network" "$work/password")"
  [[ $network == New ]] && wanted="connection delete uuid dd" || wanted="connection down uuid bb"
  same "after a wrong password for $network" "$wanted" "$(cat "$ASKED")"
  rm -f "$ASKED.new"
done
echo "PASS: the hotspot is left out, and a wrong password is cleaned up after"
