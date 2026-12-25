#!/usr/bin/env bash
# Makes tenrin-plymouth-<pkgver>.tar.gz, the source the PKGBUILD builds from:
# the committed unlock program, the emblem and name, the Lucide icons it draws,
# and the repo's LICENSE, at HEAD.
# Uncommitted changes are left out, so a package always matches a commit.
# Run from anywhere inside the repository, then run makepkg in this folder.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(git -C "$here" rev-parse --show-toplevel)"
pkgver="$(sed -n 's/^pkgver=//p' "$here/PKGBUILD")"
name="tenrin-plymouth-${pkgver}"

git -C "$repo" archive --format=tar.gz --prefix="${name}/" \
  --output="${here}/${name}.tar.gz" HEAD LICENSE \
  packages/tenrin-plymouth \
  assets/icons/lucide/LICENSE \
  assets/icons/lucide/lock.svg \
  assets/icons/lucide/circle-exclamation-point.svg \
  assets/identity/orbital-contours-reduced.svg \
  assets/identity/tenrin-name-tagline-orange.svg

echo "Made ${here}/${name}.tar.gz from $(git -C "$repo" rev-parse --short HEAD)"
