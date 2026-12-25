# tests

Tests for the ISO, scripts and migrations.

- `setup-user-test.sh`: `tenrin-setup-user` and the default configs, in a throwaway home folder.
- `migration-test.sh`: every migration's name and syntax, and each migration run on a user set up from an older commit, then run again to show it changes nothing.
- `drives-test.sh`: what `tenrin-drives` makes of the drives plugged in, from a made-up list.
- `controls-test.sh`: what `tenrin-controls` makes of the Wi-Fi, from made-up answers.
- `desktop-package-test.sh`: looks inside a built `tenrin-desktop` package.
- `gpu-detect-test.sh`: `tenrin-gpu-detect` on fake computers.
- `time-zone-test.sh`: the first-connection time zone lookup, with made-up answers and no network.
- `bash-cd-test.sh`: the `cd` in `config/bash/rc` that goes to folders you've visited, with a stand-in zoxide.
- `installer-tidy-test.sh`: the installer tests keep only their newest three results folders, on empty folders made for it.
- `text-fallback-test.sh`: the live session's text-fallback paths (`nomodeset`, missing `/dev/dri/card*`, failed desktop start, and non-looping re-entry) without needing a VM.
- `archiso-profile-test.sh`: the ISO's profile without building it: every package exists, UEFI only, each boot entry finds the stick, no "Arch Linux"; the live session's files, permissions and sudo rule; and that nothing of it could reach an installed system.
- `boot-qemu.sh`: starts a built ISO (`tools/build-iso.sh`) in QEMU with UEFI firmware and no window, and passes when the live system has signed in on the serial line and shown its welcome. Run on the host machine, not inside a container.
- `installer-guest.sh`: the installer's disk step, inside a throwaway VM with three virtual disks. `tools/installer-vm.sh` starts it; never run on a host machine directly. Its `system` case (not in `all`; `everything` runs both) installs Tenrin from the saved packages with no network, then starts the new disk alone: it reads the screen to type the disk password and sign in, reinstalls the kernel, starts a restore point from Limine's menu, then starts the system itself again. It dismisses the desktop restore question, then keeps a later restore point through `tenrin restore keep` and checks the following start. Give it `INSTALLER_STORE` and `INSTALLER_TENRIN_REPO`; pictures and logs go to the results folder it names.
- The live stick, `tools/installer-vm.sh live [blank|nvme|used|text|all]`: starts a built ISO as a USB stick, as a person would, beside a target disk and a bystander, in a throwaway VM with no network and no window.
  - `blank`: the installer opens by itself; closing it leaves the desktop with the chosen keyboard layout intact across dark and light mode switches, and Install Tenrin in the menu opens it again, never twice. It answers the five questions on the keyboard, counts no write to the target before the last answer, installs, takes the stick out, restarts, then runs every check of the `system` case on the new disk.
  - `nvme`: the same full install and post-install checks onto a virtual NVMe drive (`/dev/nvme0n1`) beside a SCSI bystander, checking that the installer lists it as NVMe and that the installed system boots, unlocks and restores from NVMe.
  - `used`: the same install onto a USB disk that already has partitions and file systems, then starts it as far as the sign-in. Beside it are a USB disk with an MBR and swap, plugged in once the desktop is up, and a disk with an encrypted partition. None may be mounted or otherwise in use, all must be offered, and one must still open by hand; nor may a RAID start by itself.
  - `text`: the stick's safe graphics entry opens the installer as text, and closing it leaves a shell. The installer's root half is also asked directly to install with a password of seven characters, and with Secure Boot on the screens ask for the keyboard first and both halves refuse to install with nothing written. Installs nothing.
  - After each, the stick must be unchanged, byte for byte; after an install, every other disk and the firmware's boot list too, and the password in no log.
  - Give it `INSTALLER_ISO`, `INSTALLER_TENRIN_REPO` (the signed packages the ISO was built from; `out/repo` if not given) and `INSTALLER_STORE`. The words and keys it expects from the installer are in one block at the top of `tools/installer-vm-live.sh`.
- `live-guest.sh`: the checks inside that live session, typed on its serial line.
- `installed-check.sh`: the checks inside that new system. `installer-guest.sh` puts it on the test disk; the installer never does.
- `vm-session/`: the VM session's scripts, run inside the Arch VM by `tools/vm-session.sh` (which `tools/vm-local.sh` runs after building locally): `prepare-vm.sh` once, then at each start-up `system.sh` (packages, migrations, system checks) and, at the test user's automatic login, `desktop.sh` and `desktop-checks.sh` (Noctalia, Tokyo Night & Nord live theming, Flea file manager + XDG portal picker via `open-file.py`, Command Bar, Capture/Satty, Tenrin Radio, Tenrin Write, GPU env and lock screen), sharing `lib.sh`. With `--upgrade-from <dir>` the VM is first set up from an older signed set, then moved by `tenrin update` itself. Results in `out/vm-session/<date-time>/`.
- `container-check.sh`: the CLI and its package on a clean Arch Linux, in a container, and every recipe's `.SRCINFO` against its PKGBUILD. Auto-detects `docker` or `podman` (`CONTAINER=` overrides), and accepts `CHECK_CACHE=<dir>` to reuse downloads between runs. Run it before every pull request.

The first two need `tenrin` on `PATH`; build it first (`cargo build` in `packages/tenrin-cli/cli`), since an old build can make a test fail for the wrong reason.
