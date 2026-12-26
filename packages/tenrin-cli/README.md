# tenrin-cli

The `tenrin` command, in Rust. Installs `/usr/bin/tenrin`.

The Rust crate lives in `cli/`, so it never collides with makepkg's own `src/` and `pkg/` build folders next to the PKGBUILD.

| Command | What it does |
|---|---|
| `tenrin text-size` | The text size in use; with 9, 10, 11, 12, 14, 16 or 20, or `bigger` or `smaller`, changes it everywhere. `--no-reload` records it only |
| `tenrin theme list` / `check` / `preview` | Lists the themes (Tenrin's, and yours in `~/.config/tenrin/themes`), checks one has every colour, or writes the files it makes into a new folder. None of them changes the theme in use |
| `tenrin reminder 30 minutes "Check the oven"` | A reminder in some minutes, hours, days or weeks; `tenrin reminder` lists them, numbered; `tenrin reminder cancel 1` (or `all`) |
| `tenrin clipboard` | What you've copied, newest first (the last 500 texts and pictures); `copy`, `delete`, `clear`, `on`, `off` |
| `tenrin radio` | Opens Radio; `play`, `pause`, `next`, `volume`, `status`, `list`, `add`, `remove` work its stations from the terminal |
| `tenrin files` | Opens Flea, the default file manager; extra arguments are passed straight to `flea` (such as a folder path, `--select <path>`, or `--tui`) |
| `tenrin agent` | Opens the default AI agent in a terminal; `status`, `refresh`, `account`, `auto-switch`, `launch`, `resume`, `make`, `focus` and `dismiss-undo` manage accounts, usage meters and sessions |
| `tenrin layout` | Reports the workspace's scrolling layout (`--workspace 3` names another); `tenrin layout stack` stacks or unstacks the focused window |
| `tenrin update` | A restore point (a Btrfs snapshot) → the signing keyrings (`archlinux-keyring`, `tenrin-keyring`, whichever are installed, only if newer) → the full upgrade → pending migrations. `--dry-run`, `--skip-packages`, `--no-restore-point` |
| `tenrin restore list` / `create` | Lists or makes restore points: wrappers round snapper's root config |
| `tenrin restore current` / `keep` | Shows which restore point you started, or opens the tool to keep it |
| `tenrin recovery-key status` / `add` / `replace` | Checks, adds or replaces a LUKS2 disk recovery key via `systemd-cryptenroll` (`add`/`replace` never print keys as JSON) |
| `tenrin start-up check` / `repair` | Checks that the boot files match the installed kernel, or rebuilds and re-checks them |
| `tenrin doctor` | Checks Noctalia theme templates, migrations, Btrfs, required tools and GPUs; exits 1 on any failure |
| `tenrin keybinds` | Every shortcut bound now, from `hyprctl binds -j`, the user's own included, in plain words ("Super + Shift + B  Web browser"); a binding made without a description shows "(no description)". Needs Hyprland running |
| `tenrin completions bash` / `zsh` / `fish` | Prints the Tab-completion script for that shell. The package installs all three (bash's loads through `bash-completion`), so this is only needed by hand for another setup |

Every command takes `--json`. Exit codes: 0 ok, 1 error, 2 usage.

The theme and wallpaper in use are set by Noctalia (`config/noctalia/00-tenrin.toml`, the Matte Black theme by default). Tenrin's own theme engine is in `crates/tenrin-theme`, with its themes in `assets/themes`; it isn't switched on yet.

## Where files go

- Text size override for `foot`: `~/.local/share/tenrin/current/foot-text-size.ini`.
- State: `~/.local/state/tenrin/appearance` (`text_size`, `reduce_motion`) and `~/.local/state/tenrin/migrations.done`.

For development, point it at a sandbox with `TENRIN_SHARE_DIR`, `XDG_DATA_HOME` and `XDG_STATE_HOME`.

## Checks

```sh
cd cli
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
cd ..
./make-source.sh # tarball of the committed source
makepkg --printsrcinfo > .SRCINFO # on Arch
extra-x86_64-build && namcap PKGBUILD *.pkg.tar.zst
```
