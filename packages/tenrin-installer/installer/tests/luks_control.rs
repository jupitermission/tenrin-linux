//! Mechanical fake-runner tests for `tenrin_installer::luks`.
//!
//! Proves command ordering, verify-before-remove key rotation safety, USB
//! repair checks, and that no passphrase or recovery key ever leaks into
//! command-line arguments or error messages.
use anyhow::Result;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use tenrin_installer::{
    luks::{
        CommandOutput, KeyslotKind, LuksControl, LuksRunner, OpenOptions, Passphrase, UnlockKey,
    },
    Secret,
};

const RECOVERY_1: &str = "rrgrnkjb-bvijhncj-tebtjutv-ccrenkif-itdjvkjv-drbbinnk-tjktibhc-jlgfidbn";
const RECOVERY_2: &str = "abcdefgh-ijklmnop-qrstuvwx-yzabcdef-ghijklmn-opqrstuv-wxyzabcd-efghijkl";

#[derive(Clone, Debug, PartialEq, Eq)]
struct RecordedCall {
    kind: String,
    program: String,
    args: Vec<String>,
}

struct FakeLuksRunner {
    is_luks2: bool,
    uuid: String,
    slots: BTreeMap<u32, (String, Vec<u8>)>,
    next_slot: u32,
    open_mappings: BTreeSet<String>,
    calls: Vec<RecordedCall>,
    next_recovery_keys: Vec<String>,
    fail_add_key: bool,
    fail_test_passphrase_for: Option<Vec<u8>>,
    fail_enrol_recovery: bool,
    interactive_succeeds: bool,
}

impl FakeLuksRunner {
    fn blank() -> Self {
        Self {
            is_luks2: false,
            uuid: "00000000-1111-2222-3333-444444444444".into(),
            slots: BTreeMap::new(),
            next_slot: 0,
            open_mappings: BTreeSet::new(),
            calls: Vec::new(),
            next_recovery_keys: vec![RECOVERY_1.into(), RECOVERY_2.into()],
            fail_add_key: false,
            fail_test_passphrase_for: None,
            fail_enrol_recovery: false,
            interactive_succeeds: true,
        }
    }

    fn formatted(passphrase: &[u8]) -> Self {
        let mut runner = Self::blank();
        runner.is_luks2 = true;
        runner
            .slots
            .insert(0, ("password".into(), passphrase.to_vec()));
        runner.next_slot = 1;
        runner
    }

    fn record(&mut self, kind: &str, program: &str, args: &[&str]) {
        self.calls.push(RecordedCall {
            kind: kind.into(),
            program: program.into(),
            args: args.iter().map(|s| (*s).to_owned()).collect(),
        });
    }

    fn slot_table(&self) -> Vec<u8> {
        let mut out = String::from("SLOT TYPE\n");
        for (slot, (kind, _)) in &self.slots {
            out.push_str(&format!("{slot:>4} {kind}\n"));
        }
        out.into_bytes()
    }

    fn key_matches(&self, key: &[u8]) -> Option<u32> {
        self.slots
            .iter()
            .find_map(|(&slot, (_, stored))| (stored.as_slice() == key).then_some(slot))
    }

    fn alloc_slot(&mut self) -> u32 {
        let slot = self.next_slot;
        self.next_slot += 1;
        slot
    }

    fn ok(stdout: Vec<u8>) -> CommandOutput {
        CommandOutput {
            exit_code: Some(0),
            stdout,
            stderr: String::new(),
        }
    }

    fn fail(code: i32, stderr: &str) -> CommandOutput {
        CommandOutput {
            exit_code: Some(code),
            stdout: Vec::new(),
            stderr: stderr.into(),
        }
    }

    fn all_args_joined(&self) -> String {
        self.calls
            .iter()
            .flat_map(|c| c.args.iter())
            .cloned()
            .collect::<Vec<_>>()
            .join(" ")
    }
}

impl LuksRunner for FakeLuksRunner {
    fn run(&mut self, program: &str, args: &[&str], stdin: Option<&[u8]>) -> Result<CommandOutput> {
        self.record("run", program, args);
        match (program, args) {
            ("cryptsetup", ["isLuks", "--type", "luks2", _]) => {
                if self.is_luks2 {
                    Ok(Self::ok(Vec::new()))
                } else {
                    Ok(Self::fail(1, ""))
                }
            }
            ("cryptsetup", ["luksUUID", _]) => {
                if self.is_luks2 {
                    Ok(Self::ok(format!("{}\n", self.uuid).into_bytes()))
                } else {
                    Ok(Self::fail(1, "not a LUKS device"))
                }
            }
            (
                "cryptsetup",
                ["luksFormat", "--batch-mode", "--type", "luks2", "--key-file", "-", _],
            ) => {
                let key = stdin.expect("passphrase on stdin");
                self.is_luks2 = true;
                self.slots.clear();
                self.slots.insert(0, ("password".into(), key.to_vec()));
                self.next_slot = 1;
                Ok(Self::ok(Vec::new()))
            }
            ("cryptsetup", ["open", "--test-passphrase", "--key-file", "-", _]) => {
                let key = stdin.expect("key on stdin");
                if self
                    .fail_test_passphrase_for
                    .as_deref()
                    .is_some_and(|bad| bad == key)
                {
                    return Ok(Self::fail(2, "No key available with this passphrase."));
                }
                if self.is_luks2 && self.key_matches(key).is_some() {
                    Ok(Self::ok(Vec::new()))
                } else {
                    Ok(Self::fail(2, "No key available with this passphrase."))
                }
            }
            ("cryptsetup", ["open", "--key-file", "-", _, map])
            | ("cryptsetup", ["open", "--readonly", "--key-file", "-", _, map]) => {
                let key = stdin.expect("key on stdin");
                if self.is_luks2 && self.key_matches(key).is_some() {
                    self.open_mappings.insert((*map).to_owned());
                    Ok(Self::ok(Vec::new()))
                } else {
                    Ok(Self::fail(2, "No key available with this passphrase."))
                }
            }
            ("cryptsetup", ["close", map]) => {
                if self.open_mappings.remove(*map) {
                    Ok(Self::ok(Vec::new()))
                } else {
                    Ok(Self::fail(4, "Device is not active."))
                }
            }
            ("cryptsetup", ["luksRemoveKey", "--batch-mode", "--key-file", "-", _]) => {
                let key = stdin.expect("key on stdin");
                if let Some(slot) = self.key_matches(key) {
                    self.slots.remove(&slot);
                    Ok(Self::ok(Vec::new()))
                } else {
                    Ok(Self::fail(2, "No key available with this passphrase."))
                }
            }
            ("systemd-cryptenroll", [_device]) => {
                if self.is_luks2 {
                    Ok(Self::ok(self.slot_table()))
                } else {
                    Ok(Self::fail(1, "not a LUKS2 device"))
                }
            }
            ("systemd-cryptenroll", [wipe_arg, _device])
                if wipe_arg.starts_with("--wipe-slot=") =>
            {
                let slot: u32 = wipe_arg
                    .strip_prefix("--wipe-slot=")
                    .unwrap()
                    .parse()
                    .unwrap();
                self.slots.remove(&slot);
                Ok(Self::ok(Vec::new()))
            }
            other => panic!("unexpected call: {other:?}"),
        }
    }

    fn run_luks_add_key(
        &mut self,
        device: &str,
        extra_args: &[&str],
        existing_key: &[u8],
        new_key: &[u8],
    ) -> Result<CommandOutput> {
        let mut args = vec!["luksAddKey", "--batch-mode"];
        args.extend_from_slice(extra_args);
        args.push(device);
        self.record("luks_add_key", "cryptsetup", &args);
        if self.fail_add_key {
            return Ok(Self::fail(1, "simulated luksAddKey failure"));
        }
        if !self.is_luks2 || self.key_matches(existing_key).is_none() {
            return Ok(Self::fail(2, "No key available with this passphrase."));
        }
        let slot = self.alloc_slot();
        self.slots
            .insert(slot, ("password".into(), new_key.to_vec()));
        Ok(Self::ok(Vec::new()))
    }

    fn run_capturing_secret(
        &mut self,
        program: &str,
        args: &[&str],
        stdin: Option<&[u8]>,
    ) -> Result<(bool, Result<Secret>, String)> {
        self.record("capture_secret", program, args);
        if self.fail_enrol_recovery {
            return Ok((
                false,
                Ok(Secret::from_bytes(b"")),
                "simulated enrol failure".into(),
            ));
        }
        let key = stdin.expect("unlock key on stdin");
        if !self.is_luks2 || self.key_matches(key).is_none() {
            return Ok((
                false,
                Ok(Secret::from_bytes(b"")),
                "Failed to unlock LUKS2 device".into(),
            ));
        }
        let generated = self.next_recovery_keys.remove(0);
        let slot = self.alloc_slot();
        self.slots
            .insert(slot, ("recovery".into(), generated.as_bytes().to_vec()));
        Ok((
            true,
            Ok(Secret::from_bytes(generated.as_bytes())),
            String::new(),
        ))
    }

    fn run_interactive(&mut self, program: &str, args: &[&str]) -> Result<bool> {
        self.record("interactive", program, args);
        if self.interactive_succeeds {
            if let ["open", _, map] = args {
                self.open_mappings.insert((*map).to_owned());
            }
        }
        Ok(self.interactive_succeeds)
    }
}

#[test]
fn format_inspect_open_close_and_enrol_keep_secrets_out_of_argv() {
    let dev = Path::new("/dev/nvme0n1p2");
    let mut luks = LuksControl::with_runner(FakeLuksRunner::blank());
    assert!(!luks.is_luks2(dev).unwrap());
    assert!(luks.inspect(dev).unwrap().is_none());

    let pass = Passphrase::from_bytes(b"super-secret-passphrase").unwrap();
    luks.format(dev, &pass).unwrap();
    assert!(luks.is_luks2(dev).unwrap());

    let info = luks.inspect(dev).unwrap().unwrap();
    assert_eq!(info.uuid, "00000000-1111-2222-3333-444444444444");
    assert_eq!(info.password_slots(), vec![0]);
    assert!(!info.has_recovery_key());

    let recovery = luks
        .enrol_recovery_key(dev, UnlockKey::Passphrase(&pass))
        .unwrap();
    assert_eq!(recovery.as_bytes(), RECOVERY_1.as_bytes());
    let after = luks.inspect(dev).unwrap().unwrap();
    assert!(after.has_recovery_key());
    assert_eq!(after.recovery_slots(), vec![1]);
    assert_eq!(after.keyslots[1].kind, KeyslotKind::Recovery);

    let vol = luks
        .open(
            dev,
            "tenrin-root",
            UnlockKey::RecoveryKey(&recovery),
            OpenOptions { readonly: true },
        )
        .unwrap();
    assert_eq!(vol.name(), "tenrin-root");
    assert_eq!(vol.path(), Path::new("/dev/mapper/tenrin-root"));
    luks.close("tenrin-root").unwrap();

    let joined_args = luks.runner().all_args_joined();
    assert!(!joined_args.contains("super-secret-passphrase"));
    assert!(!joined_args.contains(RECOVERY_1));
}

#[test]
fn passphrase_rotation_verifies_new_keyslot_before_removing_old() {
    let dev = Path::new("/dev/vda2");
    let old = Passphrase::from_bytes(b"old-passphrase-123").unwrap();
    let new = Passphrase::from_bytes(b"new-passphrase-456").unwrap();

    let mut luks = LuksControl::with_runner(FakeLuksRunner::formatted(old.as_bytes()));
    let outcome = luks.rotate_passphrase(dev, &old, &new).unwrap();
    assert_eq!(outcome.added_slots, vec![1]);
    assert_eq!(outcome.remaining_slots, vec![1]);

    // Verify exact ordering: luksAddKey -> test-passphrase -> luksRemoveKey.
    let calls = &luks.runner().calls;
    let add_idx = calls
        .iter()
        .position(|c| c.kind == "luks_add_key")
        .expect("luksAddKey called");
    let test_idx = calls
        .iter()
        .position(|c| {
            c.program == "cryptsetup"
                && c.args.first().map(String::as_str) == Some("open")
                && c.args.iter().any(|a| a == "--test-passphrase")
        })
        .expect("test-passphrase called");
    let remove_idx = calls
        .iter()
        .position(|c| {
            c.program == "cryptsetup" && c.args.first().map(String::as_str) == Some("luksRemoveKey")
        })
        .expect("luksRemoveKey called");
    assert!(
        add_idx < test_idx && test_idx < remove_idx,
        "Expected add ({add_idx}) < verify ({test_idx}) < remove ({remove_idx})"
    );

    assert!(!luks.test_key(dev, UnlockKey::Passphrase(&old)).unwrap());
    assert!(luks.test_key(dev, UnlockKey::Passphrase(&new)).unwrap());

    let joined_args = luks.runner().all_args_joined();
    assert!(!joined_args.contains("old-passphrase-123"));
    assert!(!joined_args.contains("new-passphrase-456"));
}

#[test]
fn passphrase_rotation_keeps_old_key_when_verification_or_add_fails() {
    let dev = Path::new("/dev/vda2");
    let old = Passphrase::from_bytes(b"old-passphrase-123").unwrap();
    let new = Passphrase::from_bytes(b"new-passphrase-456").unwrap();

    // Case 1: luksAddKey fails -> luksRemoveKey never runs, old key still works.
    let mut runner = FakeLuksRunner::formatted(old.as_bytes());
    runner.fail_add_key = true;
    let mut luks = LuksControl::with_runner(runner);
    assert!(luks.rotate_passphrase(dev, &old, &new).is_err());
    assert!(!luks
        .runner()
        .calls
        .iter()
        .any(|c| c.args.iter().any(|a| a == "luksRemoveKey")));
    assert!(luks.test_key(dev, UnlockKey::Passphrase(&old)).unwrap());

    // Case 2: luksAddKey succeeds, but test-passphrase on new key fails ->
    // luksRemoveKey MUST NOT run and old key remains untouched.
    let mut runner = FakeLuksRunner::formatted(old.as_bytes());
    runner.fail_test_passphrase_for = Some(new.as_bytes().to_vec());
    let mut luks = LuksControl::with_runner(runner);
    let err = luks.rotate_passphrase(dev, &old, &new).unwrap_err();
    assert!(err.to_string().contains("keeping the existing passphrase"));
    assert!(!luks
        .runner()
        .calls
        .iter()
        .any(|c| c.args.iter().any(|a| a == "luksRemoveKey")));
    assert!(luks.test_key(dev, UnlockKey::Passphrase(&old)).unwrap());

    // Case 3: identical passphrases rejected before any tool runs.
    let mut luks = LuksControl::with_runner(FakeLuksRunner::formatted(old.as_bytes()));
    assert!(luks.rotate_passphrase(dev, &old, &old).is_err());
    assert!(luks.runner().calls.is_empty());
}

#[test]
fn recovery_key_rotation_verifies_new_key_before_wiping_old_slot() {
    let dev = Path::new("/dev/vda2");
    let pass = Passphrase::from_bytes(b"disk-passphrase-123").unwrap();
    let mut luks = LuksControl::with_runner(FakeLuksRunner::formatted(pass.as_bytes()));

    let first = luks
        .enrol_recovery_key(dev, UnlockKey::Passphrase(&pass))
        .unwrap();
    assert_eq!(first.as_bytes(), RECOVERY_1.as_bytes());

    let second = luks
        .rotate_recovery_key(dev, UnlockKey::Passphrase(&pass))
        .unwrap();
    assert_eq!(second.as_bytes(), RECOVERY_2.as_bytes());

    let calls = &luks.runner().calls;
    let enrol_idx = calls
        .iter()
        .rposition(|c| c.kind == "capture_secret")
        .expect("enrol called");
    let verify_idx = calls
        .iter()
        .rposition(|c| c.program == "cryptsetup" && c.args.iter().any(|a| a == "--test-passphrase"))
        .expect("test-passphrase called");
    let wipe_idx = calls
        .iter()
        .rposition(|c| {
            c.program == "systemd-cryptenroll"
                && c.args.iter().any(|a| a.starts_with("--wipe-slot="))
        })
        .expect("wipe-slot called");
    assert!(
        enrol_idx < verify_idx && verify_idx < wipe_idx,
        "Expected enrol ({enrol_idx}) < verify ({verify_idx}) < wipe ({wipe_idx})"
    );

    assert!(!luks.test_key(dev, UnlockKey::RecoveryKey(&first)).unwrap());
    assert!(luks.test_key(dev, UnlockKey::RecoveryKey(&second)).unwrap());
    let joined_args = luks.runner().all_args_joined();
    assert!(!joined_args.contains(RECOVERY_1));
    assert!(!joined_args.contains(RECOVERY_2));
}

#[test]
fn recovery_key_rotation_preserves_old_slot_if_verification_or_enrol_fails() {
    let dev = Path::new("/dev/vda2");
    let pass = Passphrase::from_bytes(b"disk-passphrase-123").unwrap();

    // Case 1: verification of newly enrolled recovery key fails -> old slot NOT wiped.
    let mut runner = FakeLuksRunner::formatted(pass.as_bytes());
    runner.fail_test_passphrase_for = Some(RECOVERY_2.as_bytes().to_vec());
    let mut luks = LuksControl::with_runner(runner);
    let first = luks
        .enrol_recovery_key(dev, UnlockKey::Passphrase(&pass))
        .unwrap();
    let err = luks
        .rotate_recovery_key(dev, UnlockKey::Passphrase(&pass))
        .unwrap_err();
    assert!(err.to_string().contains("keeping existing recovery slots"));
    assert!(!luks
        .runner()
        .calls
        .iter()
        .any(|c| c.args.iter().any(|a| a.starts_with("--wipe-slot="))));
    assert!(luks.test_key(dev, UnlockKey::RecoveryKey(&first)).unwrap());

    // Case 2: enrolment fails -> old slot NOT wiped.
    let runner = FakeLuksRunner::formatted(pass.as_bytes());
    let mut luks = LuksControl::with_runner(runner);
    let first = luks
        .enrol_recovery_key(dev, UnlockKey::Passphrase(&pass))
        .unwrap();
    let mut runner = luks.into_runner();
    runner.fail_enrol_recovery = true;
    let mut luks = LuksControl::with_runner(runner);
    assert!(luks
        .rotate_recovery_key(dev, UnlockKey::Passphrase(&pass))
        .is_err());
    assert!(!luks
        .runner()
        .calls
        .iter()
        .any(|c| c.args.iter().any(|a| a.starts_with("--wipe-slot="))));
    assert!(luks.test_key(dev, UnlockKey::RecoveryKey(&first)).unwrap());
}

#[test]
fn usb_repair_checks_luks2_and_supports_interactive_and_secret_unlock() {
    let dev = Path::new("/dev/sda2");
    let pass = Passphrase::from_bytes(b"repair-passphrase").unwrap();

    // Refuses non-LUKS2 device before attempting unlock.
    let mut blank = LuksControl::with_runner(FakeLuksRunner::blank());
    assert!(blank
        .repair_open_interactive(dev, "tenrin-reset-1")
        .is_err());
    assert!(blank
        .repair_open_with_key(dev, "tenrin-reset-1", UnlockKey::Passphrase(&pass))
        .is_err());
    assert!(!blank.runner().calls.iter().any(|c| c.kind == "interactive"));

    // Interactive unlock + close.
    let mut luks = LuksControl::with_runner(FakeLuksRunner::formatted(pass.as_bytes()));
    let mapped = luks.repair_open_interactive(dev, "tenrin-reset-1").unwrap();
    assert_eq!(mapped.path(), Path::new("/dev/mapper/tenrin-reset-1"));
    luks.close(mapped.name()).unwrap();

    // Secret-based unlock (recovery key) + close.
    let recovery = luks
        .enrol_recovery_key(dev, UnlockKey::Passphrase(&pass))
        .unwrap();
    let mapped = luks
        .repair_open_with_key(dev, "tenrin-reset-2", UnlockKey::RecoveryKey(&recovery))
        .unwrap();
    assert_eq!(mapped.path(), Path::new("/dev/mapper/tenrin-reset-2"));
    luks.close(mapped.name()).unwrap();
}
