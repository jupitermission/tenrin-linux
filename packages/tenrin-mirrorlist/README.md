# tenrin-mirrorlist

`/etc/pacman.d/tenrin-mirrorlist`: where pacman downloads Tenrin's packages, read by the `[tenrin]` section of `pacman.conf` (see `../tenrin-keyring/README.md`). A user's own edits are kept on update.

Installed systems get a different file for now: the installer writes one that lists `/var/lib/tenrin/repo` first, the stick's own packages kept on the disk, and this server second (`files::TENRIN_MIRRORS` in the installer). pacman keeps that file on update.

This package's one server: GitHub Releases, in a `jupitermission/tenrin-packages` repository with a release tagged `stable-x86_64`, its files the repository. It isn't published yet. When it is, the release holds:

- every `.pkg.tar.zst` and its `.sig`
- `tenrin.db` and `tenrin.files` and their `.sig` files, uploaded under those names as real files: GitHub can't hold the links `repo-add` makes, so upload the `.tar.gz` file each link points to

GitHub renames a file with a `:` in its name, so a package can't have an epoch while it's served from GitHub.

To add a mirror, add a `Server =` line and release the package with the next date as `pkgver`.
