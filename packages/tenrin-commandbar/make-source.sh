#!/usr/bin/env bash
# Makes tenrin-commandbar-<pkgver>.tar.gz, the source the PKGBUILD builds from:
# Command Bar, tenrin-ui, Lucide icons, and the repository LICENSE at HEAD.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(git -C "$here" rev-parse --show-toplevel)"
pkgver="$(sed -n 's/^pkgver=//p' "$here/PKGBUILD")"
name="tenrin-commandbar-${pkgver}"

git -C "$repo" archive --format=tar.gz --prefix="${name}/" \
  --output="${here}/${name}.tar.gz" HEAD LICENSE \
  packages/tenrin-commandbar packages/tenrin-ui assets/icons/lucide

echo "Made ${here}/${name}.tar.gz from $(git -C "$repo" rev-parse --short HEAD)"
