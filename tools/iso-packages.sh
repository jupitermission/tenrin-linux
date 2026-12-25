#!/usr/bin/env bash
# Works out which packages the live stick needs, checks they are all here, and
# lays out the ones an install takes from the stick. tools/build-iso.sh runs
# it; it also runs alone, as you, changing nothing but the --out folder.
#
#   tools/iso-packages.sh --store <folder> --tenrin <folder>
#                         [--cache <folder>]… [--out <folder>] [--offline]
#
#   --store    Arch's saved packages (packages/, each with its .sig) and the
#              lists they were saved with (sync/core.db and extra.db)
#   --tenrin   Tenrin's signed packages and list (tools/build-local.sh)
#   --cache    another folder of saved Arch packages, for the live system
#   --out      put the packages to install here: arch/, lists/ and tenrin/.
#              Without it, nothing is written
#   --offline  fail if the build would have to download anything
#
# One pair of lists decides every version, for the live system and for the
# installed one, so the two always agree. Three sets are worked out by pacman
# itself from empty databases, as it will when the packages go in:
#   install    packages/tenrin-installer/installer/packages.txt, with and
#              without the NVIDIA driver. Everything must be here already, with
#              its signature, and match the list's checksum
#   live       archiso/packages.x86_64
#   build      archiso, which makes the image
# What the last two lack is what the build would download.
set -euo pipefail

top="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# The installer adds these for a matching card (its src/packages.rs).
nvidia=(nvidia-open nvidia-utils)

die() {
  echo "iso-packages: $1" >&2
  exit 1
}
usage() {
  echo "usage: tools/iso-packages.sh --store <folder> --tenrin <folder> [--cache <folder>]… [--out <folder>] [--offline]" >&2
  exit 2
}

store="" tenrin="" out="" offline=no caches=()
while (($#)); do
  case "$1" in
  --offline) offline=yes; shift; continue ;;
  --store | --tenrin | --cache | --out) (($# >= 2)) || usage ;;
  *) usage ;;
  esac
  case "$1" in
  --store) store=$2 ;;
  --tenrin) tenrin=$2 ;;
  --cache) caches+=("$2") ;;
  --out) out=$2 ;;
  esac
  shift 2
done
[[ -n $store && -n $tenrin ]] || usage
for file in "$store"/sync/{core,extra}.db "$tenrin"/tenrin.db "$tenrin"/tenrin.db.sig; do
  [[ -s $file ]] || die "there is no $file"
done

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/db/sync" "$tmp/db/local" "$tmp/empty"
cp -L "$store"/sync/{core,extra}.db "$tenrin/tenrin.db" "$tmp/db/sync/"
cat >"$tmp/pacman.conf" <<'CONF'
[options]
Architecture = x86_64
# Nothing is installed or downloaded here; only the lists are read.
SigLevel = Never
[core]
Server = file:///nowhere
[extra]
Server = file:///nowhere
[tenrin]
Server = file:///nowhere
CONF

# resolve <set> <name>…: "repository name version size file" for each package.
resolve() {
  local set=$1
  shift
  pacman --config "$tmp/pacman.conf" --root "$tmp/empty" --dbpath "$tmp/db" \
    --cachedir "$tmp/empty" --noconfirm --sync --print \
    --print-format '%r %n %v %s %f' "$@" >"$tmp/$set" 2>"$tmp/$set.err" ||
    die "pacman can't put together the $set packages from these lists:
$(cat "$tmp/$set.err")"
}
names() { sed -e 's/#.*//' -e 's/[[:space:]]//g' "$1" | grep .; }

mapfile -t wanted < <(names "$top/packages/tenrin-installer/installer/packages.txt")
mapfile -t live < <(names "$top/archiso/packages.x86_64")
resolve install-plain "${wanted[@]}"
resolve install-nvidia "${wanted[@]}" "${nvidia[@]}"
sort -u "$tmp/install-plain" "$tmp/install-nvidia" >"$tmp/install"
resolve live "${live[@]}"
resolve build archiso
if grep -q '^[^ ]* tenrin-installer ' "$tmp/install"; then
  die "the new system would get tenrin-installer, which belongs to the stick alone"
fi

# The checksum each list gives for each file.
for list in core extra tenrin; do
  tar -xOf "$tmp/db/sync/$list.db"
done | awk '/^%/ { field = $0; next }
  field == "%FILENAME%" && $0 { file = $0 }
  field == "%SHA256SUM%" && $0 { print file, $0 }' >"$tmp/sums"

# find_file <repository> <file>: where it is, or nothing.
find_file() {
  local folder folders=("$store/packages" "${caches[@]}")
  [[ $1 != tenrin ]] || folders=("$tenrin")
  for folder in "${folders[@]}"; do
    [[ -s $folder/$2 ]] && { echo "$folder/$2"; return; }
  done
  return 0
}
# Any other version here, to say so.
others() {
  find "$store/packages" "$tenrin" -maxdepth 1 -name "$1-*.pkg.tar.zst" -printf '%f\n' |
    sed -nE "s/^(.*)-([^-]+-[^-]+)-[^-]+\$/\1 \2/p" | awk -v n="$1" '$1 == n { print $2 }' | xargs
}

# The install: all of it here, signed, and exactly what the lists name.
problems=()
declare -A from=()
while read -r repository name version _ file; do
  path="$(find_file "$repository" "$file")"
  if [[ -z $path ]]; then
    other="$(others "$name")"
    problems+=("$name $version, which the list names, isn't here${other:+ (there is $other)}")
  elif [[ ! -s $path.sig ]]; then
    problems+=("$file has no signature beside it")
  else
    from[$file]=$path
  fi
done <"$tmp/install"
awk -v OFS='  ' 'NR == FNR { sum[$1] = $2; next } { print (sum[$5] ? sum[$5] : "none"), $5 }' \
  "$tmp/sums" "$tmp/install" >"$tmp/check"
while read -r sum file; do
  [[ -n ${from[$file]:-} ]] || continue
  if [[ $sum == none ]]; then
    problems+=("the list has no checksum for $file")
  else
    printf '%s  %s\n' "$sum" "${from[$file]}"
  fi
done <"$tmp/check" >"$tmp/sha256"
xargs -d '\n' -n 64 -P 4 sh -c 'printf "%s\n" "$@" | sha256sum --quiet --check -' sh \
  <"$tmp/sha256" >"$tmp/changed" 2>/dev/null || true
while read -r line; do
  [[ -z $line ]] || problems+=("not the file the list names: ${line%%: *}")
done <"$tmp/changed"
if ((${#problems[@]})); then
  printf 'iso-packages: an install could not work from these folders:\n' >&2
  printf '  %s\n' "${problems[@]}" >&2
  exit 1
fi

# The live system and the tools: what's missing would be downloaded, except
# Tenrin's own, which nothing can download.
: >"$tmp/downloads"
while read -r repository name version size file; do
  [[ -z $(find_file "$repository" "$file") ]] || continue
  [[ $repository != tenrin ]] || die "the live system needs $name $version, and $tenrin hasn't got it"
  echo "$size $file" >>"$tmp/downloads"
done < <(sort -u "$tmp/live" "$tmp/build")

total() { awk -v f="$1" '{ bytes += $f } END { printf "%d packages, %.0f MB", NR, bytes / 1e6 }'; }
echo "To install:    $(total 4 <"$tmp/install"), all here, signed and as the lists say"
echo "Live system:   $(total 4 <"$tmp/live")"
echo "To download:   $(total 1 <"$tmp/downloads")"
awk '{ printf "  %.1f MB  %s\n", $1 / 1e6, $2 }' "$tmp/downloads"
if [[ $offline == yes && -s $tmp/downloads ]]; then
  die "--offline: the packages above would have to be downloaded, so nothing was built"
fi

[[ -n $out ]] || exit 0
[[ ! -e $out ]] || die "$out is already there"
umask 022
mkdir -p "$out"/{arch,lists,tenrin}
while read -r repository _ _ _ file; do
  folder=arch
  [[ $repository != tenrin ]] || folder=tenrin
  # --reflink: on Btrfs the copy takes no room.
  cp -L --reflink=auto "${from[$file]}" "${from[$file]}.sig" "$out/$folder/"
done <"$tmp/install"
cp -L --reflink=auto "$store"/sync/{core,extra}.db "$out/lists/"
cp -L "$tenrin"/tenrin.db "$tenrin"/tenrin.db.sig "$out/tenrin/"
awk '{ print $2, $3 }' "$tmp/install" | sort -u >"$out/versions"
find "$out" -type f -exec chmod 0644 {} +
echo "Laid out in $out"
