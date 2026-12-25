#!/usr/bin/env bash
# Tests the cd in config/bash/rc that goes to a folder you've visited when
# the one you name isn't here. A stand-in zoxide answers the "best match"
# question from a fixed list, so the test needs no zoxide and no history.
#
#   tests/bash-cd-test.sh
#
# Needs only Bash and coreutils; runs on the laptop and in the container.
# Exits 1 on the first failure.
set -euo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

fail() { echo "FAIL $*" >&2; exit 1; }
pass() { echo "PASS $*"; }

mkdir -p "$work/bin" "$work/home/here" "$work/home/with space" "$work/far/away/projects"

# The stand-in: `init bash` prints nothing; `query` prints the one folder it
# knows when asked for "proj", and fails (as zoxide does) for anything else.
cat >"$work/bin/zoxide" <<EOF
#!/usr/bin/env bash
case "\$1" in
  init) exit 0 ;;
  query) for word in "\$@"; do [[ \$word == proj ]] && { echo "$work/far/away/projects"; exit 0; }; done; exit 1 ;;
esac
exit 2
EOF
chmod +x "$work/bin/zoxide"

# run <commands>: a clean bash with the rc loaded, in the home folder.
run() {
  env -i PATH="$work/bin:/usr/bin:/bin" HOME="$work/home" \
    bash --norc --noprofile -c "cd \"\$HOME\" && . '$repo/config/bash/rc' && $1" 2>&1
}

out="$(run 'cd here && pwd')"
[[ $out == "$work/home/here" ]] || fail "cd into a folder that's here: $out"
pass "cd goes into a folder that's here, quietly"

out="$(run 'cd "with space" && pwd')"
[[ $out == "$work/home/with space" ]] || fail "a folder with a space: $out"
pass "cd handles a folder name with a space"

out="$(run 'cd here && cd && pwd')"
[[ $out == "$work/home" ]] || fail "cd alone: $out"
pass "cd on its own goes home"

out="$(run 'cd here && cd - >/dev/null && pwd')"
[[ $out == "$work/home" ]] || fail "cd -: $out"
pass "cd - goes back"

out="$(run 'cd proj && pwd')"
[[ $out == "cd: went to $work/far/away/projects"$'\n'"$work/far/away/projects" ]] ||
  fail "jumping to a visited folder: $out"
pass "cd goes to a visited folder when the name isn't here, and says where"

if out="$(run 'cd nowhere')"; then
  fail "cd to an unknown folder succeeded: $out"
fi
[[ $out == "cd: nowhere: not here, and not a folder you have visited" ]] ||
  fail "the message for an unknown folder: $out"
pass "cd to an unknown folder fails with a plain message"

# Without zoxide, cd is bash's own.
out="$(env -i PATH="$work/none" HOME="$work/home" \
  "$BASH" --norc --noprofile -c ". '$repo/config/bash/rc' && type -t cd")"
[[ $out == builtin ]] || fail "without zoxide, cd is $out"
pass "without zoxide, cd is left as bash's own"
