#!/usr/bin/env bash
# Makes tenrin-radio-<pkgver>.tar.gz, the source the PKGBUILD builds from:
# Radio, the design kit (tenrin-ui), the Chromatic Language file and Lucide's
# icons, with the repo's LICENSE, at HEAD. Uncommitted changes are left out,
# so a package always matches a commit. Run from anywhere inside the
# repository, then run makepkg in this folder.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(git -C "$here" rev-parse --show-toplevel)"
pkgver="$(sed -n 's/^pkgver=//p' "$here/PKGBUILD")"
name="tenrin-radio-${pkgver}"

git -C "$repo" archive --format=tar.gz --prefix="${name}/" \
  --output="${here}/${name}.tar.gz" HEAD LICENSE \
  packages/tenrin-radio packages/tenrin-ui assets/icons/lucide

echo "Made ${here}/${name}.tar.gz from $(git -C "$repo" rev-parse --short HEAD)"
