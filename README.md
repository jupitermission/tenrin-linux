<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/identity/tenrin-lockup-echo-white.svg">
    <img src="assets/identity/tenrin-lockup-echo-black.svg" alt="Tenrin, Linux Computer System" width="600">
  </picture>
</p>

# Tenrin Linux

**Linux Computer System.**

Tenrin Linux is an independent, Rust-first, Arch-based Linux distribution. It brings together a minimal, keyboard-driven desktop, a small set of open-source apps, Tenrin's own tools and user-controlled AI agents, so they look and work like one system.

> **Tenrin is in development.** There's nothing to download yet, and it isn't ready for a computer you rely on. Things will change and break.

## Screenshots

Captured from the working baseline in a test virtual machine (click any image for full size):

| Desktop & About (Matte Black) | Command Bar |
| --- | --- |
| ![Tenrin Linux desktop with About window in Matte Black theme](docs/screenshots/desktop-about.webp) | ![Tenrin Command Bar in Matte Black theme](docs/screenshots/command-bar.webp) |
| **Tenrin Radio & Tenrin Write** | **Live theme switching (Nord)** |
| ![Tenrin Radio and Tenrin Write tiled side by side](docs/screenshots/radio-and-write.webp) | ![Tenrin Command Bar showing live theme switching in Nord](docs/screenshots/theme-switcher.webp) |

## What works today

- A desktop built on [Hyprland](https://github.com/hyprwm/Hyprland) and [Noctalia](https://github.com/noctalia-dev/noctalia), with the Matte Black theme and others like Tokyo Night to choose from
- Changing theme changes the desktop, the terminal and Tenrin's own apps together
- Tenrin's own CLI and encrypted-disk installer (in Rust), plus Tenrin Radio, Tenrin Write and the Command Bar
- Restore points, made before each update, to go back to if something goes wrong

## What doesn't yet

- The first-party Rust shell, Rust rewrites of Tenrin's apps, hardened LUKS2 recovery flow and Niri compositor transition are planned in the [roadmap](docs/ROADMAP.md), not finished yet
- It has been tested on one laptop and in virtual machines. Other computers may not work
- NVIDIA graphics are untested, and Secure Boot has to be off
- There are no hosted packages or USB image, so you'd have to build it yourself

The [roadmap](docs/ROADMAP.md) says what comes next. It's a list of plans, not promises.

## Start here

- [Roadmap](docs/ROADMAP.md) — what to build next (the only plan)
- [AGENTS.md](AGENTS.md) — how people and AI helpers work in this repo
- [assets/identity/](assets/identity/) — Tenrin's logos, emblems and brand colours

## Building and testing

Packages, desktop defaults, a test virtual machine and a live USB image live in this repo.

```sh
CONTAINER=podman tests/container-check.sh   # CLI, scripts and PKGBUILD checks in a clean Arch container
tools/vm-local.sh                           # build changed packages, sign, and run VM checks
```

## Thanks

Tenrin is built on other people's open-source work. [NOTICE](NOTICE) lists what it includes, with the licences.

It has also learned a lot from [Omarchy](https://github.com/omacom/omarchy), [COSMIC](https://github.com/pop-os/cosmic-epoch), [AerynOS](https://github.com/AerynOS/os-tools), [Niri](https://github.com/niri-wm/niri) and the people making things for them. These projects gave us ideas. Some are built and some are still plans. Four of Omarchy's patches keep the start-up picture on the screen, and the Matte Black theme's colours and wallpapers come from Omarchy.

| Idea | Thanks to |
| --- | --- |
| Keyboard-first defaults, terminal workflows and day-one polish | [Omarchy](https://github.com/omacom/omarchy) |
| Rust desktop architecture, shell components and installer design | [COSMIC](https://github.com/pop-os/cosmic-epoch) |
| Rust distribution tooling and safe system-state ideas | [AerynOS](https://github.com/AerynOS/os-tools) |
| Scrolling Wayland workspaces and built-in window overview | [Niri](https://github.com/niri-wm/niri) |
| The look of Tenrin's apps, menus and pop-ups | [Flea](https://github.com/thisisgm/flea) by GM |
| Start-up, disk password, sign-in and lock screens | [Omarchy](https://github.com/omacom/omarchy) |
| Command Bar and its clipboard history | [omarchy-commandbar](https://github.com/Saikomantisu/omarchy-commandbar) |
| Undo closing a window | [Reprieve](https://github.com/GreyforgeLabs/reprieve) |
| Window overview | [Fathom](https://github.com/mtolhuys/fathom), [omarchy-expose](https://github.com/kristofferR/omarchy-expose) |
| USB drives on the bar | [USB Manager](https://github.com/noctalia-dev/community-plugins) by Marco Ziliani |
| Screen settings | [Monitor-TUI-Omarchy](https://github.com/28allday/Monitor-TUI-Omarchy) |
| One settings app | [omarchy-control](https://github.com/last-refuge/omarchy-control) |
| Tenrin Viewer | [Omaview](https://github.com/omacom/omaview), [OmaTunes](https://github.com/Balthazzahr/omatunes) |
| Tenrin Tools Hub | [OmaTools](https://www.omatools.org/), a [No Signal](https://github.com/28allday) project |
| Tenrin Media Writer | [omarchy-media-writer](https://github.com/TheLinuxITGuy/omarchy-media-writer) |
| Hold a key to talk | [Voxtype-Keybind-Omarchy](https://github.com/28allday/Voxtype-Keybind-Omarchy) |
| The theme's colours in About | [Omarchy](https://github.com/omacom/omarchy) |
| Battery details on the bar | [omarchy-battery-tooltip](https://github.com/28allday/omarchy-battery-tooltip) |
| Sending files from the bar | [omasend-quattro](https://github.com/28allday/omasend-quattro) |
| Matte Black, and more themes and wallpapers to come | [Omarchy](https://github.com/omacom/omarchy) |
| Browsing themes in a carousel | [Omarchy](https://github.com/omacom/omarchy) |
| One picker for themes and wallpapers | [vsHypr Theme Manager](https://github.com/victorsosaMx/vshypr-theme-manager) by Víctor Sosa |
| Video wallpapers | [Motion-Wallpaper-Omarchy](https://github.com/28allday/Motion-Wallpaper-Omarchy) |
| What's on the Wi-Fi | [omarchy-network-scan](https://github.com/28allday/omarchy-network-scan) |
| Tenrin Write's quiet Markdown editing | [Typora](https://typora.io/), [Omawrite](https://github.com/omacom/omawrite), [MarkText](https://github.com/marktext/marktext) |

## Contributing

Tenrin is early and moving fast. Bug reports, hardware notes and questions are welcome in GitHub Issues. If you plan to open a pull request, read [AGENTS.md](AGENTS.md) first so your changes match the repo's rules and checks.

## Licence

Tenrin's own code is under the [MIT License](LICENSE). Third-party software, icons, patches and wallpapers included in or packaged by this repository keep their own licences, listed in [NOTICE](NOTICE).
