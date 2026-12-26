#!/usr/bin/env bash
# Makes tenrin-cli-<pkgver>.tar.gz, the source the PKGBUILD builds from:
# the committed Rust workspace (Cargo needs every member there, even to build
# one), this package's own files, and the repo's LICENSE, at HEAD.
# Uncommitted changes are left out, so a package always matches a commit.
# Run from anywhere inside the repository, then run makepkg in this folder.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(git -C "$here" rev-parse --show-toplevel)"
pkgver="$(sed -n 's/^pkgver=//p' "$here/PKGBUILD")"
name="tenrin-cli-${pkgver}"

git -C "$repo" archive --format=tar.gz --prefix="${name}/" \
  --output="${here}/${name}.tar.gz" HEAD LICENSE \
  Cargo.toml Cargo.lock crates \
  packages/tenrin-cli/cli packages/tenrin-installer/installer \
  packages/tenrin-cli/hooks packages/tenrin-cli/tenrin-worked.service

echo "Made ${here}/${name}.tar.gz from $(git -C "$repo" rev-parse --short HEAD)"
