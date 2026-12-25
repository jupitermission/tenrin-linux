#!/usr/bin/env bash
# Puts the public half of Tenrin's signing key into packages/tenrin-keyring/.
#
#   tools/export-key.sh [key]
#
# key: a fingerprint or name in the maintainer's gpg keyring (default
# "Tenrin Linux Package Signing"). Writes tenrin.gpg (the public key) and
# tenrin-trusted (its fingerprint), and pins their sums in the PKGBUILD.
# Only ever the public key: gpg --export never includes a private one.
# Bump the PKGBUILD's pkgver (the date) yourself when the key changes.
set -euo pipefail

key="${1:-Tenrin Linux Package Signing}"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
dir="$here/../packages/tenrin-keyring"

# Exactly one key, and one that can sign.
mapfile -t fprs < <(gpg --list-secret-keys --with-colons -- "$key" | awk -F: '$1=="fpr"{print $10; exit}')
count="$(gpg --list-secret-keys --with-colons -- "$key" | grep -c '^sec:' || true)"
if [[ "$count" != 1 || ${#fprs[@]} != 1 ]]; then
  echo "need exactly one private key matching '$key' in your keyring (found $count)" >&2
  exit 1
fi
fpr="${fprs[0]}"

gpg --armor --export-options export-minimal --export "$fpr" >"$dir/tenrin.gpg"
echo "$fpr:4:" >"$dir/tenrin-trusted"
touch "$dir/tenrin-revoked"
if grep -q 'PRIVATE KEY' "$dir/tenrin.gpg"; then
  echo "refusing: the export holds a private key" >&2
  rm -f "$dir/tenrin.gpg"
  exit 1
fi

# Pin the three files' sums (makepkg -g prints the sums line).
sums="$(cd "$dir" && makepkg -g 2>/dev/null)"
python3 - "$dir/PKGBUILD" "$sums" <<'PY'
import re, sys
path, sums = sys.argv[1], sys.argv[2].strip()
text = open(path).read()
text = re.sub(r"sha256sums=\([^)]*\)", lambda _: sums, text, count=1)
open(path, "w").write(text)
PY
echo "tenrin-keyring now trusts $fpr"
