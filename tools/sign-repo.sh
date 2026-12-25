#!/usr/bin/env bash
# Signs Tenrin's local repository with the maintainer's key, on the laptop.
#
#   tools/sign-repo.sh [folder]      (default out/repo)
#
# Run after tools/build-repo.sh. The packages are built in a throwaway VM, but
# the private key never goes there: this signs each package here (a .sig
# beside it), remakes the index with repo-add and
# signs it too. gpg asks for the key's passphrase in its own box.
#
# The key is the one tenrin-keyring trusts (its tenrin-trusted file), so the
# signatures and the keyring can't drift apart. Last, every signature is
# checked against tenrin-keyring's public key alone, as a Tenrin computer
# would check it. Exits 1 if any check fails.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
top="$(cd "$here/.." && pwd)"
repo="${1:-$top/out/repo}"
keyring="$top/packages/tenrin-keyring"

fpr="$(grep -m1 -o '^[0-9A-F]\{40\}' "$keyring/tenrin-trusted" 2>/dev/null || true)"
if [[ -z "$fpr" || ! -s "$keyring/tenrin.gpg" ]]; then
  echo "no key in $keyring yet: make one, then run tools/export-key.sh" >&2
  exit 2
fi
gpg --list-secret-keys "$fpr" >/dev/null 2>&1 || {
  echo "the private key $fpr isn't in your gpg keyring" >&2
  exit 2
}

cd "$repo"
shopt -s nullglob
pkgs=(*.pkg.tar.zst)
((${#pkgs[@]})) || { echo "no packages in $repo" >&2; exit 2; }

# repo-add has no "re-sign": start the index again from the signed packages.
# Since pacman 7 the index doesn't carry the packages' signatures: pacman
# downloads each package's .sig beside it, so both are published together.
rm -f -- *.sig tenrin.db* tenrin.files*
for p in "${pkgs[@]}"; do
  gpg --quiet --yes --local-user "$fpr" --detach-sign --no-armor --output "$p.sig" "$p"
done
repo-add --quiet --sign --key "$fpr" tenrin.db.tar.gz "${pkgs[@]}"

# Check as a Tenrin computer would: only tenrin-keyring's public key.
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
gpg --dearmor <"$keyring/tenrin.gpg" >"$tmp/tenrin.kbx"
bad=0
for f in "${pkgs[@]}" tenrin.db.tar.gz tenrin.files.tar.gz; do
  if ! gpgv --quiet --keyring "$tmp/tenrin.kbx" "$f.sig" "$f" 2>/dev/null; then
    echo "BAD signature: $f"
    bad=1
  fi
done
((bad)) && exit 1
echo "Signed and checked: ${#pkgs[@]} packages and the index, key $fpr"
