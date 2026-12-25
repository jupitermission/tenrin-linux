#!/usr/bin/env bash
# Builds Tenrin's packages, each in its own fresh Arch container, and makes a
# local repository. Made for GitHub's machines (.github/workflows/build.yml),
# so the big downloads (Flutter, GraalVM, Go) never use the maintainer's own
# connection; it runs the same anywhere with docker, but downloads well over
# 1 GB.
#
#   tools/build-ci.sh
#
# On the host it clones the committed state of this repository into a
# temporary folder (uncommitted changes are left out: commit first), then for
# each package in packages/build-order starts a new archlinux:latest
# container that runs this script again with --inside <package>. There, an
# ordinary user builds the package with makepkg --syncdeps on an Arch with
# only base-devel installed, so a missing dependency fails the build instead
# of hiding. The packages built before it are offered through out/repo/, a
# local repository called tenrin, so tenrin-desktop finds tenrin-cli and the
# rest. namcap checks each package, and repo-add adds it to the index.
#
# Not tools/build-repo.sh's extra-x86_64-build: its chroots need a
# --privileged container, which reached the host once (decisions,
# 2026-12-07). A fresh container per package gives the same clean start
# without it. Set CONTAINER=podman to use podman.
#
# On the laptop, tools/build-local.sh runs this with podman and these
# settings (decisions, 2026-12-15: everything built on the laptop):
#   BUILD_ONLY="a b"   build only these packages ...
#   BUILD_FROM=<dir>   ... taking every other one from this signed set
#   BUILD_CACHE=<dir>  keep the pacman cache, the downloaded sources and what
#                      Cargo and Gradle fetch here, so the next build
#                      downloads only what's new
#
# Out: out/repo/ in this repository: the packages and tenrin.db, unsigned
# (tools/sign-repo.sh signs them on the host, where the key is).
# Prints "RESULT <check>: PASS|FAIL" for each step; exits 1 if any failed.
set -euo pipefail

failed=0
result() { # result <exit code> <name>
  if [[ "$1" -eq 0 ]]; then
    echo "RESULT $2: PASS"
  else
    echo "RESULT $2: FAIL ($1)"
    failed=1
  fi
}

host() {
  local here repo out runtime pkg rc
  here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  repo="$(git -C "$here" rev-parse --show-toplevel)"
  out="$repo/out"
  runtime="${CONTAINER:-docker}"
  local packages
  mapfile -t packages < <(grep -v '^#' "$repo/packages/build-order" | grep .)
  local all_packages=("${packages[@]}")
  if [[ -n ${BUILD_ONLY:-} ]]; then
    local wanted=() p
    for p in "${packages[@]}"; do
      [[ " $BUILD_ONLY " == *" $p "* ]] && wanted+=("$p")
    done
    for p in $BUILD_ONLY; do
      [[ " ${packages[*]} " == *" $p "* ]] || { echo "No package called $p in packages/build-order." >&2; exit 2; }
    done
    packages=("${wanted[@]}")
  fi

  tmp="$(mktemp -d)" # global, so the EXIT trap still sees it
  trap 'rm -rf "$tmp"' EXIT
  # --no-local copies the objects, so nothing in a container can reach the
  # real repository.
  git clone --quiet --no-local "$repo" "$tmp/repo"
  echo "Building commit $(git -C "$tmp/repo" rev-parse --short HEAD)"
  rm -rf "$out/repo"
  local cache="${BUILD_CACHE:-$tmp}"
  mkdir -p "$out/repo" "$cache/cache" "$cache/sources" "$cache/cargo" "$cache/gradle"
  # The packages not being built, from the signed set: the ones being built
  # depend on them, and the repository needs them all.
  if [[ -n ${BUILD_FROM:-} ]]; then
    local f name
    for f in "$BUILD_FROM"/*.pkg.tar.zst; do
      name="$(basename "$f")"
      name="${name%-*-*-*.pkg.tar.zst}"
      # A previous signed set can still contain retired packages.
      [[ " ${all_packages[*]} " == *" $name "* ]] || continue
      [[ " ${packages[*]} " == *" $name "* ]] && continue
      cp "$f" "$out/repo/"
    done
    if compgen -G "$out/repo/*.pkg.tar.zst" >/dev/null; then
      (cd "$out/repo" && repo-add --quiet tenrin.db.tar.gz ./*.pkg.tar.zst)
    fi
    echo "Taking the other packages from $BUILD_FROM"
  fi

  # Rootless podman: root in the container is this user, so hand files back
  # to root there.
  local owner
  owner="$(id -u)"
  [[ $runtime == podman ]] && owner=0
  local sudo=()
  if [[ "$runtime" == docker && "$(id -u)" -ne 0 ]] && ! docker info >/dev/null 2>&1; then
    sudo=(sudo)
  fi
  "${sudo[@]}" "$runtime" pull --quiet archlinux:latest

  # The pacman cache is shared between the containers only to save
  # downloading the same files again; each container still installs only
  # what its package asks for.
  for pkg in "${packages[@]}"; do
    rc=0
    "${sudo[@]}" "$runtime" run --rm \
      -e HOST_UID="$owner" \
      -v "$tmp/repo:/work:ro" \
      -v "$out/repo:/out" \
      -v "$cache/cache:/var/cache/pacman/pkg" \
      -v "$cache/sources:/sources" \
      -v "$cache/cargo:/cargo" \
      -v "$cache/gradle:/gradle" \
      archlinux:latest bash /work/tools/build-ci.sh --inside "$pkg" || rc=$?
    # Each container prints its own RESULT lines; this one says whether the
    # package made it into the repository.
    result "$rc" "$pkg"
  done

  echo
  if ((failed)); then
    echo "SOME STEPS FAILED"
    exit 1
  fi
  echo "ALL PASSED"
}

# step <name> <command…>: runs the command as the builder user, keeps its
# output in /tmp/<name>.log, shows the end of it and records the result.
step() {
  local name="$1" rc=0
  shift
  echo
  echo "=== $name"
  su builder -c "$*" >"/tmp/$name.log" 2>&1 || rc=$?
  tail -n 15 "/tmp/$name.log"
  result "$rc" "$name"
  return "$rc"
}

# In a fresh container, as root: build one package into /out.
inside() {
  local pkg="$1"
  # Hand the repository and the shared cache back to the host user at the end.
  # pacman leaves an empty download folder behind each time.
  trap 'rmdir /var/cache/pacman/pkg/download-* 2>/dev/null || true; chown -R "${HOST_UID:-0}" /out /var/cache/pacman/pkg /sources /cargo /gradle' EXIT
  echo
  echo "##### $pkg"

  # Phone hotspot and other slow links: one download at a time and don't give
  # up after pacman's short stall (about 10 seconds of near-zero progress).
  # Both must sit under [options], never after a [repository] block — namcap's
  # pacman.conf parser treats a trailing key as a repo setting and crashes.
  # The shared BUILD_CACHE still keeps package bodies; makepkg --syncdeps
  # reads this too.
  sed -i -e '/^#\{0,1\}ParallelDownloads/d' -e '/^DisableDownloadTimeout/d' /etc/pacman.conf
  sed -i -e '/^\[options\]/a ParallelDownloads = 1' -e '/^\[options\]/a DisableDownloadTimeout' /etc/pacman.conf
  # The packages built so far, as a repository pacman can install from.
  # Unsigned until tools/sign-repo.sh, so trusted here only.
  if [[ -e /out/tenrin.db ]]; then
    printf '\n[tenrin]\nSigLevel = Optional TrustAll\nServer = file:///out\n' >>/etc/pacman.conf
  fi
  if ! pacman -Syu --noconfirm --needed --disable-download-timeout \
    base-devel git namcap >/tmp/pacman.log 2>&1; then
    tail -n 25 /tmp/pacman.log
    result 1 "$pkg-tools"
    return 1
  fi
  useradd -m builder
  # makepkg --syncdeps asks sudo to install the dependencies.
  echo 'builder ALL=(ALL) NOPASSWD: ALL' >/etc/sudoers.d/builder
  # makepkg writes next to the PKGBUILD, and make-source.sh needs a git
  # repository it owns: a copy of the whole clone.
  cp -a /work /home/builder/work
  # What Cargo and Gradle fetch is kept too, one download at a time. Both check
  # what they kept: Cargo against Cargo.lock's sums, and Gradle by its own.
  printf 'org.gradle.workers.max=1\n' >/gradle/gradle.properties
  export CARGO_HOME=/cargo CARGO_HTTP_MULTIPLEXING=false TENRIN_GRADLE_HOME=/gradle
  chown -R builder:builder /home/builder/work /sources /cargo /gradle
  # Upstream's source downloads, kept between builds (BUILD_CACHE).
  echo 'SRCDEST=/sources' >>/etc/makepkg.conf

  local dir=/home/builder/work/packages/$pkg
  # Tenrin's own packages build from a tarball of this commit; the others
  # download upstream's source, checked against the PKGBUILD's sums.
  local make_source=""
  [[ -x "$dir/make-source.sh" ]] && make_source="./make-source.sh && "
  # Signed sources: makepkg checks them against the builder's keyring, so
  # trust the upstream keys the package keeps in keys/pgp/ (only those).
  if compgen -G "$dir/keys/pgp/*.asc" >/dev/null; then
    step "$pkg-keys" "gpg --batch --import $dir/keys/pgp/*.asc" || return 1
  fi
  step "$pkg-source" "cd $dir && ${make_source}makepkg --printsrcinfo > .SRCINFO" || return 1
  step "$pkg-build" "cd $dir && makepkg --syncdeps --noconfirm --noprogressbar" || return 1

  local file
  file="$(find "$dir" -maxdepth 1 -name "$pkg-[0-9]*.pkg.tar.zst" | head -n1)"
  # namcap exits 0 even when it reports errors, so fail on any "E:" line.
  # Errors are printed last, so the log's tail always shows them.
  local namcap_rc=0
  step "$pkg-namcap" "set -o pipefail; cd $dir && namcap PKGBUILD $file >/tmp/namcap-$pkg.out || exit 1; grep -v ' E: ' /tmp/namcap-$pkg.out; ! grep ' E: ' /tmp/namcap-$pkg.out" || namcap_rc=1

  cp "$file" /out/
  echo
  echo "=== $pkg-repo-add"
  local rc=0
  (cd /out && repo-add --quiet tenrin.db.tar.gz "$(basename "$file")") || rc=$?
  result "$rc" "$pkg-repo-add"
  ((rc == 0 && namcap_rc == 0))
}

case "${1:-}" in
--inside) inside "${2:?usage: tools/build-ci.sh --inside <package>}" ;;
"") host ;;
*)
  echo "usage: tools/build-ci.sh" >&2
  exit 2
  ;;
esac
