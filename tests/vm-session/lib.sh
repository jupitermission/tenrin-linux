# shellcheck shell=bash
# Shared by the VM session's scripts (sourced): where things are, and how a
# check's result is written. Results go to /mnt/out/results.txt, one line
# each, which tools/vm-session.sh prints on the laptop.

out=/mnt/out
# shellcheck disable=SC2034 # used by the scripts that source this
repo=/mnt/tenrin

# result <check> <PASS|FAIL|SKIP|LOOK> [detail]
result() {
  local line="RESULT $1: $2${3:+ ($3)}"
  echo "$line"
  echo "$line" >> "$out/results.txt"
}

# check <check> <command...>: PASS if the command succeeds, FAIL if not.
check() {
  local name="$1"
  shift
  if "$@"; then result "$name" PASS; else result "$name" FAIL; fi
}

# A value from session.conf (written by tools/vm-session.sh), read without
# running the file.
conf() { sed -n "s/^$1=//p" "$out/session.conf" | head -1; }
