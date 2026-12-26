# Roadmap — Phase 2: Interceptor

**Tenrin — Linux Computer System.**

The only plan for Tenrin Linux: a Rust-first, Arch-based Linux distribution for a minimal, keyboard-driven and agent-enabled way of computing.

Tenrin builds its own Rust shell, theme engine, installer and encryption control, CLI and first-party apps on top of Arch Linux, the Linux kernel and proven open-source software — moving the desktop compositor to **Niri** (Rust + Smithay) once verified in the VM. **Gristle** and **Rumble**, two Jupiter Mission projects, provide the interface and are built alongside Tenrin.

These are plans, not promises. They can change, and there are no dates. Tick a box only after the relevant checks (including the VM where needed) pass. Done work stays in git and pull requests; engineering rules live in [`AGENTS.md`](../AGENTS.md). Earlier pre-public history is not in this repository.

---

## Stage 1 — Stabilise the baseline, fix safety gaps and go public

Land the current update cleanly, fix data-safety and lock bugs, capture the baseline measurements, and open the repository on GitHub. Freeze Noctalia-only cosmetic work once this stage lands so effort goes into the Rust stack.

### Finish and land the current update

- [x] **Matte Black default theme:** amber on black with Tenrin's own light greys for text, no bar outline, amber active-workspace marker, replacing Astronaut while keeping any theme or wallpaper a user chose
- [x] **One start-up program from password to desktop:** keep the name and tagline steady from disk unlock to desktop fade-in, with no black gap or text flash; credit any reused code in `NOTICE`
- [x] **Current desktop fixes:** Radio equaliser and window drag (plus dragging tiled windows without jumping), outline emblem in About, dim inactive Caffeine cup, safe 5-second app-close guard on shutdown/restart/power button, clean sign-out/sign-in, and upgrade migration for older Tenrin installs
- [x] **Full checks & benchmark baseline:** `tests/container-check.sh` and `tools/vm-local.sh` (193 passed, 0 failed) pass together on the initial public baseline; Stage 1 baseline recorded (VM: ~6.3 s kernel-to-desktop, 1009 MiB idle RAM, 0.65% idle CPU, Command Bar 26.6 ms warm / 152.6 ms cold; ThinkPad T490s: ~6.2 s unlock-to-desktop, ~461 MiB core desktop RSS; live ISO: 3.84 GB — 1.77 GB live system + 1.91 GB install packages)

### Safety fixes before the rewrite

- [x] **Forgotten disk passwords:** installer creates a LUKS2 recovery key (`systemd-cryptenroll --recovery-key`), shows it once and never saves or sends it; disk screen mentions the recovery key after repeated failures; USB stick can reset a sign-in password once the disk is unlocked; `tenrin` can add or replace a recovery key on an existing install. Test on a throwaway encrypted disk
- [x] **Calmer update message:** declining `tenrin update` or running it non-interactively says nothing changed; keep restore-point recovery advice for updates that actually stopped part-way
- [x] **Lock when the lid closes:** ship a migration updating `hypridle.conf` and restarting Hypridle on older installs; verify lid-close locking on both fresh and upgraded machines, and check other changed defaults for missed migrations
- [x] **Keyring and network menu:** Chromium starts without asking a new user for a keyring password, and `nmtui` is easy to read in the active theme
- [x] **Lock screen on real hardware:** test fingerprint opt-in with a reader, and check that the session stays locked through sleep and wake
- [x] **Pointer stability:** set Hyprland `cursor.no_warps` on by default (`custom.lua` can opt back in) so opening the Command Bar leaves the pointer where it was

### Going public on GitHub

- [x] Repository opened on GitHub (`tenrinlinux/tenrin-linux`, labelled clearly as the working baseline while the Rust tracks build in the open)
- [x] Link preview picture (`assets/identity/link-preview.svg`, rendered as PNG) uploaded in repository settings

**Gate:** Encrypted install, updates, cancelled updates, interrupted-update recovery, lock/suspend and baseline measurements all pass in the VM. Noctalia-only feature work stops here.

---

## Stage 2 — Hardened Rust installer and LUKS2 control

Build on the existing Rust `tenrin-installer` crate rather than throwing it away. Keep standard LUKS2, `cryptsetup`/`libcryptsetup`, `systemd-cryptenroll`, kernel `dm-crypt`, Btrfs, Snapper and Limine underneath.

- [x] **Typed installer state machine:** refactor `tenrin-installer` into clean `Discover → Answers → Plan (pure, no writes) → Validate → Confirm (exact disk model, serial and size) → Preflight Revalidate → Execute → Verify` phases with a durable non-secret install journal and mechanical fake-backend dry runs
- [x] **LUKS2 control module:** narrow Rust wrapper over `cryptsetup` and `systemd-cryptenroll` owning device inspection, LUKS2 provisioning, unlock/close, recovery-key enrolment, key rotation (verify new keyslot before removing old) and USB repair. Keep passphrases and recovery keys in non-logged, zeroed secret types
- [x] **Failure and safety rehearsals:** test on disposable encrypted VM disks alongside an untouched bystander disk (verified by checksum before and after), simulate interruption after each irreversible phase, verify wrong/cancelled passwords, text fallback and zero secrets in logs or process arguments
- [x] **Live ISO cutover:** switch the live ISO to the hardened installer only after fresh-install, older-install recovery and bystander-disk checks pass

**Gate:** Fresh install, old encrypted install recovery, recovery-key unlock, key rotation and bystander-disk integrity all pass in the VM with no secret leaks.

---

## Stage 3 — UI toolkit and Niri verification spikes

Short, measured prototypes before writing full shell or app code. Pick tools from evidence on the same VM, not reputation.

- [x] **Reference study:** record pinned commits, licences and practical lessons in PRs from Omarchy (day-one workflow, keyboard defaults, themes, agent workflow), COSMIC (Rust desktop/UI architecture, layer-shell, theming, installer safety), AerynOS (Rust system-state and rollback patterns) and Niri (scrolling layout, protocols, portals)
- [x] **Interface toolkit:** build on **Gristle** (terminal apps) and **Rumble** (bar, notifications and pop-ups), which share one set of controls and themes. Check scaling, screens coming and going, focus return, typing in any language, screen readers, idle CPU/RAM and clean Arch packaging (verified in the VM; screen-reader support stays tracked on Rumble's v0.2 roadmap)
- [x] **Throwaway-VM Niri check:** run upstream Arch **Niri** (`niri-wm/niri`, GPL-3.0) with Tenrin's scrolling-first layout, `tenrin-lock` (Hyprlock), `foot`, Flea, Chromium and screenshots/recording. Specifically verify:
  - switch workspaces while the bar listens for events, then reconnect and check that the bar shows the active workspace
  - `xwayland-satellite` with representative X11 apps
  - portal routing (Flea file picker + screencast/screenshot over PipeWire without pulling extra desktop dependencies)
  - square corners, 1 px active accent border, and transparency/blur behaviour on the current Arch Niri release
- [x] **Shared compositor interface:** define the small Rust `CompositorAdapter` trait (workspaces, windows, outputs, focus, shortcuts/events) that speaks to Hyprland first and Niri second

**Gate:** Maintainer approves Gristle and Rumble as the interface toolkit, the `CompositorAdapter` contract, and Niri as the target Rust compositor from measured VM evidence.

---

## Stage 4 — Rust core, theme engine and Tenrin Shell

Replace Noctalia with a first-party Rust **Tenrin Shell**, drawn with Rumble, running on Hyprland first (via `CompositorAdapter`), so the Rust shell ships and proves itself without waiting for the compositor cutover.

### Shared crates and theme engine

- [x] **Shared Rust core & packaging:** one Cargo workspace and `Cargo.lock` for the `tenrin` command, the installer and the compositor library; a shared `tenrin-core` library (`paths`, `appearance` and safe file saving) for the theme engine and Tenrin Shell to build on; `make-source.sh` archives the whole workspace, so clean package builds have every member. `tenrin --json` and exit codes `0/1/2` are unchanged
- [ ] **Tenrin Theme Engine:** one validated palette source with Matte Black as default, 33 px rows, the row in use shown by its tint alone, square corners, Lucide icons, Inter and JetBrains Mono. Atomic live updates across shell, compositor, `foot`, Flea, Neovim, `satty` and Qt apps (keeping `$XDG_DATA_HOME/tenrin/current/theme/tenrin-ui.json` compatibility during transition). The wallpaper changes with the theme: each theme remembers your last one, your own pictures go with every theme, each screen can have its own, and a setting keeps yours whatever the theme. Never overwrite Layer 3 (`custom.*`)
- [ ] **More themes & wallpapers:** dynamic theme discovery (active theme marked, wallpaper + colour preview), a full-screen carousel for choosing a theme (large previews, arrow keys, mouse and typing to search), converted open-source themes and wallpapers with licences audited in `NOTICE`, plain Tenrin wordmark wallpaper per theme, and wallpapers packaged separately to keep the ISO small

### Tenrin Shell slices (each works by keyboard and mouse, dark/light, two screens and after sleep)

- [ ] **Bar, workspaces, clock and wallpaper:** per-output bar, active workspaces from compositor state, one panel for each icon (USB drives, notifications, battery, display, sound, Wi-Fi, Bluetooth and a power button at the far right), Tab to move between panels, plain on/off switches beside the clock (stay awake, Do Not Disturb, night light, sudoless password), keyboard-navigable clock/calendar, StatusNotifierItem app tray, clean terminal-app icons, per-output wallpaper with solid fallback, and focus-safe outside-click/Escape dismissal
- [ ] **System controls:** Wi-Fi (NetworkManager D-Bus, hidden and enterprise networks, secure credential handling, themed `nmtui` fallback), Bluetooth (BlueZ, discoverable only while open, numeric-code confirmation), audio outputs/mics/per-app volume (PipeWire), brightness, power profiles, battery details & 80% charge-limit toggle (`charge_control_end_threshold`, persisted across boots, honest unavailable state), USB drives (UDisks2 open/mount/eject with ~3 s safe-to-unplug message), display settings (resolution, refresh, scale, position, rotation, brightness), night light (left click toggle, right click schedule) and stay awake (dim inactive cup)
- [ ] **Notifications and overlays:** single D-Bus `org.freedesktop.Notifications` owner, actions, history, clear all, Do Not Disturb, volume/brightness OSD, dictation listening indicator, and non-focus-stealing fingerprint touch prompt (opt-in, hidden during passwordless admin, never claims an unknown caller)
- [ ] **One settings app and session actions:** a Gristle app in `foot`, with searchable settings editing managed plain files (showing Layer 3 overrides, with undo where supported); safe lock, logout, restart and shutdown honouring inhibitors with a 5-second stuck-app guard and explicit force confirm. Lock screen stays independent (`tenrin-lock` / `ext-session-lock-v1`), never a shell overlay

### Reversible cutover (Noctalia → Tenrin Shell)

- [ ] Resolve the retired `tenrin-shell` conflict in `packages/tenrin-desktop/PKGBUILD`, wire startup and readiness signals cleanly with zero duplicate D-Bus owners, ship idempotent user migrations preserving Layer 3, verify fresh and upgraded VM sessions, and remove Noctalia from default dependencies on maintainer approval

**Gate:** Full daily desktop runs on Tenrin Shell without Noctalia; idle CPU/RAM, multi-monitor, lock/sleep and user upgrades all pass in the VM.

---

## Stage 5 — First-party Rust apps, agent layer and upstream apps

Replace Tenrin's Qt Quick apps with Rust-native implementations, wire the shared agent control layer, and complete the core upstream app set.

### Agentic layer and first-party Rust rewrites

- [ ] **Shared agent control layer (`tenrin agent`):** provider-neutral typed interface across the Command Bar, terminal, settings, diagnostics and apps. Explicit provider choice (local or hosted), context preview, secret redaction, confirmation before side effects and undo for reversible changes. Zero access to root, LUKS, lock or private clipboard. Essentials work offline with AI off. Offer `onefold` or `tenrin agent sync` for shared AI rules
- [ ] **Tenrin Command Bar (Rust):** rewrite the provider/ranking engine with a Gristle interface, after checking how quickly it opens against the Stage 1 baseline; apps (safe XDG `Exec` parsing), files, URLs, window switcher, calculator/unit/currency/time conversions, dynamic themes, app install/remove, `tenrin agent` actions, and full **clipboard history** (preview, Enter-to-paste, pins, filters for text/links/colours/code/files/pictures, password managers excluded, no duplicate watchers)
- [ ] **Tenrin Radio (Rust):** a Gristle app; preserve station storage and formats, proven audio/HLS playback backend, reconnect/backoff, low-CPU visualiser, MPRIS and theme integration; AUR release when ready
- [ ] **Tenrin Write (Rust):** choose between a terminal app and its own window once Command Bar has proved text editing; proven Rust text/rope editor, Unicode/IME, accessibility, byte-preserving atomic save, external-edit detection, private crash recovery, undo/redo and Markdown checklist
- [ ] **Shared parts & system helpers:** move shared interface parts into Gristle and Rumble; migrate complex helpers (`tenrin-gpu-detect`, `tenrin-controls`, `tenrin-drives`) to Rust where justified (trivial hooks may stay Bash)

### Upstream apps, hardware and ISO budget

- [ ] **Email & calendar — Hyperbox** (`daedlock/hyperbox`, GPL-3.0+): package from source, theme it, keep its own updater off in favour of `tenrin update`, verify keyring prompts and Proton Mail Bridge
- [ ] **PDFs, forms, signing & OCR — Darkline** (`anomalyco/darkline`, MIT/Apache-2.0): package from source, verify touchpad scrolling, replace Papers once parity is confirmed
- [ ] **Notes — Obsidian:** ship or install from Arch's package; label plainly as free, not open source; check redistribution terms before embedding in the ISO
- [ ] **Removable default apps bundle:** separate package for LibreOffice, Bitwarden, Pinta, GIMP, Inkscape, LocalSend, Voxtype (hold-to-talk / toggle dictation with listening indicator), `yt-dlp`, `lazygit`, `tmux`, GNOME Disks and Pika Backup — each removable without touching the desktop and never reinstalled on upgrade
- [ ] **Get more apps & web apps:** searchable install menu in Command Bar (digiKam, Jellyfin, beets, qBittorrent, Nicotine+, optional AI tools); `tenrin webapp` for standalone browser windows with ten removable ready-made entries (WhatsApp, YouTube, X, Instagram, Google Maps, Spotify with Widevine check, Bandcamp, ChatGPT, Gemini, Claude) plus named/custom URLs, clearly noting external closed services
- [ ] **Hardware & Flea polish:** ship Intel/AMD Vulkan and hardware video decoding (`vulkan-intel`, `vulkan-radeon`, `intel-media-driver`, `libva-mesa-driver`), `fwupd`, synthetic + VM `tenrin-gpu-detect` checks (mark real NVIDIA untested until verified), and bottom-bar dragging in `tenrin-flea`
- [ ] **USB image under 5.5 GB (aim 5 GB):** print actual ISO size in `tools/build-iso.sh` and flag excess without failing the build

**Gate:** Rust Command Bar, Radio, Write and shared UI reach parity with zero data loss; core upstream apps install cleanly and respect themes; ISO stays within budget.

---

## Stage 6 — Niri compositor cutover and Rust boot renderer

Move from Hyprland to **Niri** (Rust + Smithay) as the default compositor, then port the early boot renderer to Rust once DRM handoff is settled.

- [ ] **Niri adapter & Tenrin defaults:** implement `NiriAdapter` for Tenrin Shell using Niri's JSON IPC and event stream; ship layered Niri defaults (`/usr/share/tenrin/defaults/niri/`, migrated defaults, untouched `custom.*`) matching Tenrin shortcuts, square corners, 1 px active accent border, built-in **Window Overview**, display settings and safe **undo-close** (`Super + W` hide / `Super + Z` restore, ~30 s timeout, never hiding active mic/camera windows)
- [ ] **Tenrin's tools on Niri:** lock screen, screenshots and Command Bar get screen and window details through the shared compositor interface; the Command Bar and file picker open as floating windows; whole-screen sharing uses `xdg-desktop-portal-wlr`, with single-window sharing still to check
- [ ] **Security, portals and X11 parity:** verify `ext-session-lock-v1` (fail-closed, locked across output hotplug, zero input/capture leaks), `xwayland-satellite` for X11 apps, Flea file picker and PipeWire screen-sharing/screenshot portals, IME and clipboard/drag-and-drop
- [ ] **Reversible cutover (Hyprland → Niri):** keep Hyprland as an independent fallback session until every check passes; give existing users a clear migration report for custom Hyprland rules without modifying Layer 3; test on VM (including two screens) **and** real hardware before making Niri default and retiring custom `tenrin-hyprland`/`tenrin-aquamarine` packages
- [ ] **Rust boot renderer:** port `tenrin-unlock`, `tenrin-cover`, `tenrin-signin-screen` and shutdown visuals from C (`tenrin-plymouth`) to Rust, preserving `systemd`/cryptsetup/greetd/PAM authority, safe password clearing, emergency text fallback, real readiness signals and boot timing tests on disposable encrypted VM disks
- [ ] **Performance pass:** compare boot time (aim ≤ 20 s from unlock to ready desktop), idle RAM (below the Stage 1 baseline of ~1 GiB in the VM and ~461 MiB core desktop RSS on hardware), idle CPU wakeups and app launch latency against the Stage 1 baseline on VM and real hardware

**Gate:** Desktop boots and runs end-to-end on Niri + Tenrin Shell + Rust apps + Rust boot/installer with verified lock, capture, portals, multi-monitor, sleep/wake and reversible fallback.

---

## Stage 7 — Package hosting and first tagged release

- [ ] **Signed package hosting:** audit licences of bundled libraries and crates (`NOTICE` complete), host signed packages with published signing-key fingerprint, and remove `/var/lib/tenrin/repo` fallback once live
- [ ] **Must-work journeys (VM & hardware verified):** encrypted install → recovery key → sign-in → language/layout → Wi-Fi → theme switching → Flea, Hyperbox, Darkline, Obsidian, Radio, Write, Command Bar → install/remove → display & audio → safe update & interrupted-update repair → Pika Backup & restore → lock/sleep/shutdown → offline work with AI off → undo a Linux change → older-install upgrade
- [ ] **USB image hosting:** host the ISO behind a stable Tenrin URL (such as `download.tenrinlinux.org` on Cloudflare R2 after checking current pricing and DNS needs) with signed checksums on GitHub
- [ ] **First tagged release:** maintainer approves git tag, truthful release notes (including known hardware limits and untested NVIDIA), and download link on GitHub

---

## After the first release

### Later Tenrin apps (ship independently, never block core OS)

- [ ] **Tenrin Viewer:** photos, video and music (grid browsing, playback controls, video trim, photo crop/rotate/resize, later music library) preserving originals
- [ ] **Tenrin Theme Maker:** derive palettes from an image, edit live, check contrast, save/share one theme file or restore previous
- [ ] **Tenrin Recorder:** local screen, voice or both with visible indicator and end-trimming over `gpu-screen-recorder`
- [ ] **Tenrin Slides:** plain-text slides in Write shown full screen in the active theme, with PDF export
- [ ] **Tenrin Tools Hub:** native hub to browse, install, update and launch Tenrin apps and opt-in plugins (bar file sharing, battery-aware video wallpapers, local Wi-Fi device list)
- [ ] **Tenrin Media Writer:** fetch and verify signed ISOs and safely write/restore USB drives on Linux, macOS and Windows in Tenrin's external brand colours

### Other Jupiter Mission tools & docs

- [ ] **Other Jupiter Mission tools:** offer **Domino**, a dashboard for your terminal, and **Strider**, one place to see open terminals and coding agents. Move from `foot` to **Ruckus**, a lightweight terminal emulator, once it does everything Tenrin needs and properly runs a set list of everyday terminal apps (Bash, Neovim, tmux, lazygit, `nmtui`, coding agents and Tenrin's own)
- [ ] **User guide & man pages:** concise practical offline user guide, GitHub docs, `tenrin` CLI man pages and automated Arch/Niri compatibility checks
- [ ] **Website (`tenrinlinux.org`):** Hugo on GitHub Pages in Tenrin's external brand colours with Media Writer download and measured benchmarks

---

## Risks to watch

Upstream Arch or Niri regressions; `xwayland-satellite` or portal quirks; theme drift across third-party apps; toolkit limits in text editing, IME or accessibility; broken Cargo workspace archives in clean package builds; boot, installer or restore-point regressions; missed licences; untested hardware (especially NVIDIA).
