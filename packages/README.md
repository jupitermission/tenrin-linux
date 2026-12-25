# packages

One folder per package, each with a `PKGBUILD` and `.SRCINFO`. Build in a clean chroot with `extra-x86_64-build`, then check with `namcap`.

The build order is `build-order`. Packages are built locally: `tools/build-local.sh` runs `tools/build-ci.sh` with rootless Podman, each package in a fresh Arch container, and signs them with the key in `tenrin-keyring`; `tools/vm-local.sh` builds what changed and tests it in the VM. GitHub's `build` workflow does the same on GitHub's machines, only when asked.
