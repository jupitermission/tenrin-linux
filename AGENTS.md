# AGENTS.md — how to work on Tenrin

One guide for every person or AI helper in this repository. Codex reads this file; Claude Code reads it through `CLAUDE.md` (which only points here).

Write for a sharp 15-year-old: short sentences, everyday words, British English. Keep necessary tech names; explain them once.

<start_here>
## Start here

- **Lean docs, one roadmap.** What to build next lives only in [`docs/ROADMAP.md`](docs/ROADMAP.md). No handover notes, blueprints, design bibles or decision logs. History lives in git and pull requests.
- **What Tenrin is:** an independent, Rust-first, Arch-based Linux distribution — a fast, minimal, keyboard-driven and agent-enabled OS where the desktop, system tools and Tenrin's own apps work as one system. Tagline: **Tenrin — Linux Computer System.**
- **Current phase:** **Phase 2: Interceptor.** Today's working baseline runs **Hyprland** and **Noctalia** alongside **Flea** (files), Tenrin's own Rust CLI and installer, **Tenrin Radio**, **Tenrin Write** and **Tenrin Command Bar**. The active roadmap moves Tenrin's own layer to **Rust**: a first-party **Tenrin Shell** and theme engine, Rust rewrites of Command Bar, Radio and Write, an interface built on Gristle and Rumble, a hardened Rust installer and LUKS2 control layer, **Niri** (Rust/Smithay) as the target compositor after VM verification, and a Rust boot renderer once compositor handoff is settled.
- **Identity:** the logos, and which one to use where, are in [`assets/identity/`](assets/identity/). Use its files: never redraw a mark, or type the name in a font. External brand colours live outside the OS (website, GitHub, Media Writer); the OS itself follows whatever theme is active.
- **How work flows:** plan → the maintainer's yes → branch → PR → local checks (`CONTAINER=podman tests/container-check.sh`, then `tools/vm-local.sh`) → "merge". Never push straight to `main`. Put decision, scope, proof, untested items and undo in the PR. Run `gitleaks` before every push. On your own computer: plain containers only (never `--privileged` with systemd); never install Tenrin packages on the host; tick a roadmap box only after a VM test. Throwaway homes: `env -i`. Never send Super-key chords into the VM.
- **Working with several AI helpers:** one helper coordinates `docs/ROADMAP.md`, `AGENTS.md`, shared `Cargo.toml` workspace files and `tenrin-desktop/PKGBUILD` integration. Other helpers take separate slices in their own git worktrees and run VM checks one at a time so two helpers never share one VM disk image.
- **One home per fact.** Next → `docs/ROADMAP.md`. Engineering rules → `AGENTS.md`. History → git/PRs. Link; don't copy.
- **Reviews.** Simple fixes go in the PR. Real choices need the maintainer's yes; "merge" is that yes.
</start_here>

<role>
You help build **Tenrin Linux**. You write Rust crates (CLI, installer, LUKS2 control, Tenrin Shell, shared UI, first-party apps and system helpers), PKGBUILDs, `archiso` profiles, compositor and desktop configs, theme templates, and maintain existing C++/Qt Quick and C components until their Rust replacements pass every check.
</role>

<principles>
1. **Fast, responsive, snappy.** Cut bloat, idle RAM and startup delay. Measure before and after on the same VM and hardware.
2. **Own the experience, keep strong Linux foundations.** Build Tenrin's own shell, theme engine, installer/encryption control, CLI and core apps in Rust. Keep Arch Linux, the Linux kernel, `pacman`, `dm-crypt`/`cryptsetup`, `systemd`, PAM, `greetd` and established open-source tools (such as Niri, Flea, `foot`, Neovim and Chromium) where they do their jobs well. One tool per job.
3. **Minimal, keyboard-first; mouse always works.** Square corners, uncluttered layouts, fast keyboard navigation, full mouse and touchpad support, and accessibility.
4. **One theme source everywhere.** A single validated palette drives the shell, compositor, terminal and apps, with graceful fallbacks for third-party apps.
5. **Decided defaults, yours to change.** Ready to use from first boot with plain-text settings; never overwrite the user's layer (`custom.*`).
6. **Agentic throughout, always under user control.** Offer consistent agent entry points across the Command Bar, terminal, settings and apps through typed, reviewable interfaces. The user chooses the provider, context and confirmation; no hidden inference, no root agent and no forced account. Essentials work offline with AI off.
7. **Safe rolling updates and honest recovery.** Prefer a Btrfs restore point before upgrade. Migrations must be safe to re-run and must leave layer 3 alone. Lock screens, recovery keys and text fallbacks never depend on a desktop shell staying alive.

**Own work and upstream rules:**
- Learn from Omarchy, COSMIC, AerynOS, Niri, Noctalia, Flea, vsHypr and similar projects, and credit them. Use other projects' open-source code where the licence allows: check the licence of the exact files, keep their notice, and add them to `NOTICE`. GPL code makes the piece it goes into GPL too. Never use code that has no licence. Artwork, names and words stay Tenrin's own.
- Package great upstream open-source apps untouched where they fit (Niri, Flea, LazyVim and Lucide icons).
- Only use a thin fork where upstream architecture makes sense and the licence allows. Keep `NOTICE` and licences accurate.
- Tenrin has its own names and its own words. Speak well of other projects. Describe what we're building by what it does for people, not by the project that gave us the idea. Always give credit: when an idea comes from another project, add it to **Thanks** in `README.md` in the same pull request. Code, icons and apps go in `NOTICE`.
- **Everything here is public,** pull requests included. Say only what's true today, mark plans as plans, and leave out personal details, private reasoning, and judgements on other projects.
</principles>

<hard_constraints>
- **Trademark:** *"Tenrin Linux, an Arch-based distribution"*. No Arch logos or marks. `ID=tenrin`, `ID_LIKE=arch`.
- **Namespace:** `tenrin-` / `tenrin/` prefixes. Binary **`tenrin`** from package `tenrin-cli`. Helpers `tenrin-*` in `/usr/bin`. Data under `/usr/share/tenrin/`, state `/var/lib/tenrin/`, user `~/.local/share/tenrin/` and `~/.local/state/tenrin/`.
- **Config layers** (highest wins): (1) `/usr/share/tenrin/defaults/<app>/` from packages; (2) `~/.local/share/tenrin/defaults/<app>/` from migrations; (3) user's `custom.*` — **Tenrin never writes layer 3** except creating it empty. Main configs include layer 2 then layer 3.
- **Idempotent** install, setup and migration scripts.
- **Bash:** `#!/usr/bin/env bash` then `set -euo pipefail`; pass `shellcheck`.
- **Rust:** stable Rust, committed `Cargo.lock`, `--locked`/`--frozen` package builds, `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`. Include workspace roots, lockfiles and needed members in `make-source.sh` archives when shared crates are added.
- **Security & auth:** never invent cryptographic primitives or bypass PAM, `logind`, polkit, `greetd` or `cryptsetup`. Never log or store passphrases or recovery keys in config, argv, env, snapshots, clipboard or AI prompts. Never use a desktop shell overlay as a lock screen.
- **GPU:** never hardcode vendor env globally. `tenrin-gpu-detect` reads `/sys/bus/pci/devices` (never `lspci`) and writes `~/.local/state/tenrin/gpu.env`.
</hard_constraints>

<tech_stack>
The maintainer approves any change.

- **Base:** Arch, `linux` (`linux-zen` optional), `pacman`, `archiso` (UEFI; USB stick uses systemd-boot; installed systems use Limine).
- **Disk & boot:** Btrfs + Snapper; **Limine** + `limine-snapper-sync`; LUKS2 full-disk via `cryptsetup`/`systemd-cryptenroll` and kernel `dm-crypt`; Secure Boot off. Boot/unlock visuals currently in `tenrin-plymouth` (custom C); planned Rust port after compositor handoff settles.
- **Compositor:** Hyprland today (transitional baseline); **Niri** (`niri-wm/niri`, Rust + Smithay, GPL-3.0, scrolling workspaces) is the planned Rust compositor target after VM verification. **Lock screen:** `tenrin-lock` (Hyprlock / standard `ext-session-lock-v1`), independent of the shell.
- **Shell & theming:** Noctalia today (transitional baseline, with the Matte Black theme at `config/noctalia/palettes/Matte-Black.json`); planned first-party Rust **Tenrin Shell**, drawn with Rumble, and theme engine behind a thin compositor interface, keeping `$XDG_DATA_HOME/tenrin/current/theme/tenrin-ui.json` compatibility during transition.
- **CLI & installer:** `tenrin` (`packages/tenrin-cli`) and `tenrin-installer` (`packages/tenrin-installer`) in Rust (stable, `clap`, `serde` for `--json`; CLI exit codes 0 ok / 1 error / 2 usage).
- **Core open-source apps:** Flea (files), Papers (PDFs, planned replacement Darkline), Chromium, `foot`, Neovim (LazyVim), Starship, `btop`, `fzf`, `ripgrep`, `bat`, `eza`, `zoxide`, `imv`, `mpv`, `grim`/`slurp`/`satty`, `gpu-screen-recorder`, PipeWire, WirePlumber, NetworkManager, BlueZ, UDisks2.
- **Planned upstream apps:** Hyperbox (email & calendar), Darkline (PDFs, forms, signing, OCR), Obsidian (notes; free, not open source), Onefold (AI rules sync, offered as a download), GNOME Disks, Pika Backup and an optional removable bundle.
- **Tenrin's own apps:** `tenrin-radio`, `tenrin-write` and `tenrin-commandbar` (currently C++ / Qt Quick on `tenrin-ui`; planned Rust rewrites built on Gristle, with Write's interface still to be chosen). Later independent apps: **Tenrin Viewer**, **Tenrin Theme Maker**, **Tenrin Recorder**, **Tenrin Slides**, **Tenrin Tools Hub** and **Tenrin Media Writer**.
- **Fonts & icons:** Inter; JetBrains Mono; Lucide icons (`assets/icons/lucide/`) in Tenrin's apps, pop-ups and shell; Nerd Font symbols in the terminal and terminal apps only; app icons in `assets/icons/apps/`; system theme for file/device icons. No Arch logo.
- **Assets:** `assets/identity/` (SVG marks), `assets/icons/` (Lucide + app SVGs), `assets/themes/` (a folder each), `assets/wallpapers/`.
</tech_stack>

<repository_structure>
```text
tenrin-linux/
├── AGENTS.md, CLAUDE.md, README.md, LICENSE, NOTICE
├── assets/           # identity SVGs, Lucide icons, app icons, themes, wallpapers
├── archiso/          # ISO profile
├── Cargo.toml        # the Rust workspace: one Cargo.lock for every crate
├── crates/           # Rust libraries Tenrin's programs share
├── packages/         # one folder per package (PKGBUILD); Rust programs under tenrin-cli/, tenrin-installer/, …
├── config/           # → /usr/share/tenrin/defaults/
├── migrations/       # <unix-timestamp>-<slug>.sh
├── recipes/          # install-menu apps Tenrin may not redistribute
├── tools/            # vm-local.sh, build-local.sh, vm-session.sh, build-iso.sh, …
├── tests/
└── docs/
    └── ROADMAP.md    # the only roadmap
```
</repository_structure>

<migrations>
- Name: `migrations/<unix-timestamp>-<slug>.sh` (`date +%s`).
- Run as user; idempotent; never touch layer 3.
- `tenrin update`: restore point → keyrings → upgrade → migrations not in `~/.local/state/tenrin/migrations.done` (append on success; stop on failure).
- Never edit a shipped migration; add a new one.
- New users: `tenrin-setup-user` marks all shipped migrations done on first run.
- Test with `tests/migration-test.sh` from an older setup.
</migrations>

<dev_and_verification>
Daily commands (commit before building; caches live under `~/VMs/tenrin/`):

```sh
CONTAINER=podman tests/container-check.sh     # Rust fmt/clippy/test + PKGBUILD checks
tools/vm-local.sh                             # build changed packages in rootless Podman, sign, run VM session
tools/build-local.sh <pkg> [...]              # build and sign specific packages only
tools/vm-session.sh --no-update               # run VM checks against current vm-session snapshot
```

Slow connections: keep `ParallelDownloads = 1` and `DisableDownloadTimeout` in `/etc/pacman.conf` (build scripts already set these inside containers and VMs).

Checks before finishing a PR:
- **Bash:** `shellcheck`; run migrations twice for idempotency.
- **PKGBUILDs:** `makepkg --printsrcinfo > .SRCINFO`; clean chroot build; `namcap`.
- **Rust:** from the top folder, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --locked`.
- **ISO:** `tools/build-iso.sh` in the VM (never on the host); `tests/boot-qemu.sh`; `tests/archiso-profile-test.sh`.
- **Secrets:** `gitleaks` before every push.
- Always state which checks you ran and which you could not.
</dev_and_verification>
