#!/usr/bin/env bash
# Makes tenrin-desktop-<pkgver>.tar.gz, the source the PKGBUILD builds from:
# the committed defaults (config/), themes, wallpapers, migrations and this package's
# files, with the repo's LICENSE and NOTICE, at HEAD.
# Uncommitted changes are left out, so a package always matches a commit.
# Run from anywhere inside the repository, then run makepkg in this folder.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(git -C "$here" rev-parse --show-toplevel)"
pkgver="$(sed -n 's/^pkgver=//p' "$here/PKGBUILD")"
name="tenrin-desktop-${pkgver}"

git -C "$repo" archive --format=tar.gz --prefix="${name}/" \
  --output="${here}/${name}.tar.gz" HEAD LICENSE NOTICE assets/identity assets/themes assets/wallpapers config migrations packages/tenrin-desktop

echo "Made ${here}/${name}.tar.gz from $(git -C "$repo" rev-parse --short HEAD)"
