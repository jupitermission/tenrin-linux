#!/usr/bin/env bash
# Keeps the installer tests' results from filling the disk: a full run leaves
# about 4 GB behind. Sourced by tools/installer-vm.sh and installer-vm-live.sh.

# keep_newest_runs <folder> <name> <this run>: of the runs called
# <name>.XXXXXXXX in the folder, keeps the newest three, this one among them,
# and deletes the older ones. A run is also kept while its test is still going,
# or if it has a file called "keep" in it (touch <run>/keep): do that when
# another disk is built on one of its disks.
keep_newest_runs() {
  local folder=$1 name=$2 this=$3 run lock
  # Held until this test ends, and by the VMs it starts.
  exec {run_lock}< "$this"
  flock --shared "$run_lock"
  while IFS= read -r run; do
    [[ ! -e $run/keep ]] || continue
    exec {lock}< "$run" || continue
    if flock --exclusive --nonblock "$lock"; then
      echo "Deleting an old run: $run"
      rm -rf -- "$run" || echo "Could not delete all of $run" >&2
    fi
    exec {lock}<&-
  done < <(find "$folder" -mindepth 1 -maxdepth 1 -type d -name "$name.????????" \
    ! -path "$this" -printf '%T@ %p\n' | sort -rn | tail -n +3 | cut -d' ' -f2-)
}
