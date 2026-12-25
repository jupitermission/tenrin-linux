#!/usr/bin/env bash
set -euo pipefail

dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(git -C "$dir" rev-parse --show-toplevel)"
version="$(sed -n 's/^pkgver=//p' "$dir/PKGBUILD")"
archive="tenrin-write-$version"
git -C "$root" archive --format=tar.gz --prefix="$archive/" \
  --output="$dir/$archive.tar.gz" HEAD \
  LICENSE packages/tenrin-write packages/tenrin-ui assets/icons/lucide \
  assets/icons/apps/tenrin-write.svg
printf 'Made %s from %s\n' "$archive.tar.gz" "$(git -C "$root" rev-parse --short HEAD)"
