# recipes

Install-menu apps that Tenrin may not hand out: paid, closed or branded apps. Each folder holds only a `PKGBUILD` (and `.SRCINFO`) that downloads the app from its maker, checks the download against a SHA-512 sum, and makes a pacman package on the user's own machine. Tenrin's repository never holds a copy, so these are not in `tools/build-repo.sh`.

Nothing installs them yet: the planned Command Bar install menu (`docs/ROADMAP.md`) will ship these recipes in `tenrin-desktop` and build the one picked. Until then, build one by hand with `makepkg -si` in its folder.

None of these apps updates itself on Linux. When the maker releases a new version, change `pkgver` and the sum, then run `makepkg --printsrcinfo > .SRCINFO`:

| Recipe | Where the sum comes from |
|---|---|
| `tenrin-proton-mail` | Proton's release list, `https://proton.me/download/mail/linux/version.json` |
