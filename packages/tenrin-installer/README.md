# tenrin-installer

Tenrin's installer, in Rust: five questions, then Tenrin sets itself up with no network. Installs `/usr/bin/tenrin-installer`, on the live stick only: never a dependency of `tenrin-desktop`.

**Designed for UEFI x86_64 computers with Secure Boot off.** If Secure Boot is on, the installer still asks for your keyboard layout first (so the live desktop uses it until you restart), then says why installing stops and makes no changes.

The Rust crate lives in `installer/`, so it never collides with makepkg's own `src/` and `pkg/` build folders next to the PKGBUILD.

## Two halves

- **`tenrin-installer`**: the screens, run by the live session's ordinary user, in any terminal or on the plain text screen. Nothing is written before the last answer.
- **`tenrin-installer install`**: the root half, which the screens start with `sudo -n`. It runs the typed eight-phase state machine (`Discover → Answers → Plan → Validate → Confirm → PreflightRevalidate → Execute → Verify`), checking every answer again and looking the disk up afresh before any write. All LUKS2 inspection, provisioning, unlock/close, recovery-key enrolment, key rotation (verifying the new keyslot before removing the old one) and live-USB repair go through `src/luks.rs`, keeping passphrases and recovery keys in zeroed, non-logged secret types. The answers come in as one line of JSON, then the password, on standard input only; progress goes out as one JSON object a line (`src/progress.rs`). Everything the tools say goes to `/run/tenrin-installer/install.log`, and structured non-secret phase records go to `/run/tenrin-installer/journal.jsonl`: both in memory, for root only.
- **`tenrin-installer keyboard <layout>`**: the plain text screens' keyboard layout, for when Hyprland isn't running. Known layouts only.

The packages come from `/usr/lib/tenrin-live/packages/` (`arch`, `lists` and `tenrin`), checked against their signatures.

Exit codes: 0 ok, 1 error, 2 usage.

## Looking at the screens

The preview shows every screen on made-up disks with a made-up install. It's a separate build with no way to install in it, safe on any computer:

```sh
cd installer
cargo run --features rehearsal-hooks -- --preview # add --fail for a failure
```

## Checks

```sh
cd installer
cargo fmt --check
cargo clippy --all-targets -- -D warnings && cargo test
cargo clippy --all-targets --features rehearsal-hooks -- -D warnings
cargo test --features rehearsal-hooks # the screens, in a made-up terminal
```

The disk and system steps are tested only in a throwaway VM (`tools/installer-vm.sh`).
