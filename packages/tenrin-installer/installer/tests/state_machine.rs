//! Mechanical dry runs of the typed eight-phase installer state machine
//! against a fake backend: verifies phase ordering, pure planning, exact disk
//! confirmation, preflight revalidation, durable non-secret journaling, and
//! zero writes before `Execute`.
use anyhow::{bail, Result};
use std::{
    collections::VecDeque,
    fs::{self, File},
};
use tenrin_installer::{
    journal::{Journal, Outcome, Phase},
    machine::{self, DiscoverPhase, Discovered, Executed, InstallAnswers, MachineBackend, Plan},
    Choices, Disk, Folders, Identity, Installed, Refused, Secret, Settings,
};
use uuid::Uuid;

const GIB: u64 = 1 << 30;
const FAKE_PASSWORD: &str = "correct horse battery staple";
const FAKE_RECOVERY_KEY: &str =
    "rrgrnkjb-bvijhncj-tebtjutv-ccrenkif-itdjvkjv-drbbinnk-tjktibhc-jlgfidbn";

fn make_disk(path: &str, device: &str, model: &str, serial: &str, size: u64) -> Disk {
    Disk {
        path: path.into(),
        device: device.into(),
        serial: Some(serial.into()),
        model: Some(model.into()),
        wwn: Some(format!("0x5000c500{serial}")),
        size,
        kind: "disk".into(),
        mountpoints: vec![None],
        ..Disk::default()
    }
}

fn default_target() -> Disk {
    make_disk(
        "/dev/nvme0n1",
        "259:0",
        "Nimbus 900 Pro",
        "NIMBUS-01",
        64 * GIB,
    )
}

fn default_bystander() -> Disk {
    make_disk("/dev/sda", "8:0", "Harbour Backup", "KEEP-02", 128 * GIB)
}

fn default_discovered() -> Discovered {
    let mut refused = make_disk("/dev/sdb", "8:16", "Mystery Stick", "NONE", 64 * GIB);
    refused.serial = None;
    Discovered {
        secure_boot_error: None,
        choices: Choices {
            offered: vec![default_target(), default_bystander()],
            refused: vec![Refused {
                disk: refused,
                reason:
                    "This disk does not give a serial number, so it cannot be told apart safely.",
            }],
            start_known: true,
        },
        needs_nvidia: false,
    }
}

fn default_answers(disk: &Disk) -> InstallAnswers {
    InstallAnswers {
        settings: Settings {
            full_name: "Ada Lovelace".into(),
            username: "ada".into(),
            layout: "gb".into(),
            locale: "en_GB.UTF-8".into(),
        },
        disk: disk.identity().unwrap(),
        confirmation: "erase".into(),
        password: Secret::from_bytes(FAKE_PASSWORD.as_bytes()),
        folders: Folders {
            arch: "/stick/arch".into(),
            lists: "/stick/lists".into(),
            tenrin: "/stick/tenrin".into(),
        },
    }
}

struct FakeBackend {
    discoveries: VecDeque<Result<Discovered>>,
    locale_error: Option<String>,
    packages_error: Option<String>,
    execute_error: Option<String>,
    verify_error: Option<String>,
    corrupt_esp_uuid: bool,
    corrupt_recovery_key: bool,
    flushed: bool,
    startup_checked: bool,
    sign_in_checked: bool,
    calls: Vec<&'static str>,
    writes: usize,
    bystander_touched: bool,
    executed_plan: Option<Plan>,
}

impl FakeBackend {
    fn happy() -> Self {
        Self {
            discoveries: VecDeque::from([Ok(default_discovered()), Ok(default_discovered())]),
            locale_error: None,
            packages_error: None,
            execute_error: None,
            verify_error: None,
            corrupt_esp_uuid: false,
            corrupt_recovery_key: false,
            flushed: true,
            startup_checked: true,
            sign_in_checked: true,
            calls: Vec::new(),
            writes: 0,
            bystander_touched: false,
            executed_plan: None,
        }
    }
}

impl MachineBackend for FakeBackend {
    fn discover(&mut self) -> Result<Discovered> {
        self.calls.push("discover");
        self.discoveries
            .pop_front()
            .unwrap_or_else(|| Ok(default_discovered()))
    }

    fn check_locale_exists(&self, _settings: &Settings) -> Result<()> {
        if let Some(err) = &self.locale_error {
            bail!("{err}");
        }
        Ok(())
    }

    fn check_packages(&self, _folders: &Folders, _packages: &[&str]) -> Result<()> {
        if let Some(err) = &self.packages_error {
            bail!("{err}");
        }
        Ok(())
    }

    fn execute(&mut self, plan: &Plan, password: &[u8], journal: &mut Journal) -> Result<Executed> {
        self.calls.push("execute");
        assert_eq!(password, FAKE_PASSWORD.as_bytes());
        if plan.identity.serial == "KEEP-02" {
            self.bystander_touched = true;
        }
        self.writes += 1;
        self.executed_plan = Some(plan.clone());
        journal.step(
            Phase::Execute,
            "partition",
            Outcome::Ok,
            Some(&plan.identity),
            None,
        );
        journal.step(
            Phase::Execute,
            "luks-format",
            Outcome::Ok,
            Some(&plan.identity),
            None,
        );
        if let Some(err) = &self.execute_error {
            bail!("{err}");
        }
        let esp = if self.corrupt_esp_uuid {
            Uuid::new_v4()
        } else {
            plan.esp_uuid
        };
        let key = if self.corrupt_recovery_key {
            "not-a-recovery-key"
        } else {
            FAKE_RECOVERY_KEY
        };
        Ok(Executed {
            esp,
            root: plan.root_uuid,
            recovery_key: Secret::from_bytes(key.as_bytes()),
            startup_checked: self.startup_checked,
            sign_in_checked: self.sign_in_checked,
            flushed: self.flushed,
        })
    }

    fn verify(
        &mut self,
        plan: &Plan,
        executed: Executed,
        journal: &mut Journal,
    ) -> Result<Installed> {
        self.calls.push("verify");
        if let Some(err) = &self.verify_error {
            bail!("{err}");
        }
        journal.step(
            Phase::Verify,
            "verify-cleanup",
            Outcome::Ok,
            Some(&plan.identity),
            None,
        );
        Ok(Installed {
            esp: executed.esp,
            root: executed.root,
            recovery_key: executed.recovery_key,
        })
    }
}

#[test]
fn full_mechanical_dry_run_walks_all_eight_phases_without_leaking_secrets() {
    let target = default_target();
    let mut backend = FakeBackend::happy();
    let mut journal = Journal::in_memory();

    let installed = machine::run(&mut backend, default_answers(&target), &mut journal).unwrap();
    let plan = backend.executed_plan.as_ref().unwrap();

    assert_eq!(backend.calls, ["discover", "discover", "execute", "verify"]);
    assert_eq!(backend.writes, 1);
    assert!(!backend.bystander_touched);
    assert_eq!(installed.esp, plan.esp_uuid);
    assert_eq!(installed.root, plan.root_uuid);
    assert_eq!(installed.recovery_key.bytes(), FAKE_RECOVERY_KEY.as_bytes());
    assert_eq!(plan.subvolumes.len(), 5);
    assert!(!plan.wipe_ranges.is_empty());
    assert!(!plan.packages.contains(&"nvidia-open"));

    // Every single phase in Phase::ALL succeeded in strict order.
    let ok_phases: Vec<Phase> = journal
        .entries()
        .iter()
        .filter(|e| e.step.is_none() && e.outcome == Outcome::Ok)
        .map(|e| e.phase)
        .collect();
    assert_eq!(ok_phases, Phase::ALL);

    // Sequence numbers are strictly monotonic starting at 1.
    for (idx, entry) in journal.entries().iter().enumerate() {
        assert_eq!(entry.seq, (idx + 1) as u64);
    }

    // Confirm entry records exact model, serial and byte size.
    let confirm = journal
        .entries()
        .iter()
        .find(|e| e.phase == Phase::Confirm && e.outcome == Outcome::Ok)
        .unwrap();
    let disk_record = confirm.disk.as_ref().unwrap();
    assert_eq!(disk_record.model.as_deref(), Some("Nimbus 900 Pro"));
    assert_eq!(disk_record.serial, "NIMBUS-01");
    assert_eq!(disk_record.size, 64 * GIB);

    // Zero secrets anywhere in the serialised journal.
    let raw = journal.raw_jsonl();
    assert!(!raw.contains(FAKE_PASSWORD), "passphrase leaked to journal");
    assert!(
        !raw.contains(FAKE_RECOVERY_KEY),
        "recovery key leaked to journal"
    );
    assert!(!raw.contains("battery"), "password word leaked to journal");
}

#[test]
fn durable_file_journal_round_trips_from_disk() {
    let path = std::env::temp_dir().join(format!("tenrin-machine-{}.jsonl", Uuid::new_v4()));
    let target = default_target();
    let mut backend = FakeBackend::happy();
    {
        let mut journal = Journal::from_file(File::create(&path).unwrap());
        machine::run(&mut backend, default_answers(&target), &mut journal).unwrap();
    }

    let raw = fs::read_to_string(&path).unwrap();
    assert!(!raw.contains(FAKE_PASSWORD));
    assert!(!raw.contains(FAKE_RECOVERY_KEY));

    let entries = Journal::read_file(&path).unwrap();
    let ok_phases: Vec<Phase> = entries
        .iter()
        .filter(|e| e.step.is_none() && e.outcome == Outcome::Ok)
        .map(|e| e.phase)
        .collect();
    assert_eq!(ok_phases, Phase::ALL);

    let _ = fs::remove_file(&path);
}

#[test]
fn pure_plan_phase_is_deterministic_and_does_not_touch_backend() {
    let target = default_target();
    let esp = Uuid::new_v4();
    let root = Uuid::new_v4();
    let machine_id = "0123456789abcdef0123456789abcdef".to_owned();
    let answers = default_answers(&target);

    let plan_a = Plan::build_with_ids(
        target.clone(),
        answers.settings.clone(),
        answers.folders.clone(),
        true,
        esp,
        root,
        machine_id.clone(),
    )
    .unwrap();
    let plan_b = Plan::build_with_ids(
        target,
        answers.settings,
        answers.folders,
        true,
        esp,
        root,
        machine_id,
    )
    .unwrap();

    assert_eq!(plan_a, plan_b);
    assert!(plan_a.packages.contains(&"nvidia-open"));
    assert!(plan_a.packages.contains(&"nvidia-utils"));
    assert_eq!(plan_a.confirmed_disk.serial, "NIMBUS-01");
    assert_eq!(
        plan_a.confirmed_disk.model.as_deref(),
        Some("Nimbus 900 Pro")
    );
    assert_eq!(plan_a.confirmed_disk.size, 64 * GIB);
}

#[test]
fn step_by_step_typestate_performs_zero_writes_until_execute() {
    let target = default_target();
    let mut backend = FakeBackend::happy();
    let mut journal = Journal::in_memory();

    let discovered = DiscoverPhase::run(&mut backend, &mut journal).unwrap();
    assert_eq!(backend.writes, 0);
    assert_eq!(discovered.discovered().choices.offered.len(), 2);

    let with_answers = discovered.with_answers(default_answers(&target), &mut journal);
    assert_eq!(backend.writes, 0);

    let planned = with_answers.plan(&mut journal).unwrap();
    assert_eq!(backend.writes, 0);
    assert_eq!(planned.plan_details().identity.serial, "NIMBUS-01");

    let validated = planned.validate(&backend, &mut journal).unwrap();
    assert_eq!(backend.writes, 0);

    let confirmed = validated.confirm(&mut journal).unwrap();
    assert_eq!(backend.writes, 0);

    let preflight = confirmed
        .preflight_revalidate(&mut backend, &mut journal)
        .unwrap();
    assert_eq!(backend.writes, 0);

    let executed = preflight.execute(&mut backend, &mut journal).unwrap();
    assert_eq!(backend.writes, 1);

    let installed = executed.verify(&mut backend, &mut journal).unwrap();
    assert_eq!(installed.recovery_key.bytes(), FAKE_RECOVERY_KEY.as_bytes());
}

#[test]
fn failures_before_execute_never_write_to_any_disk() {
    let target = default_target();

    // 1. Discover fails.
    {
        let mut backend = FakeBackend::happy();
        backend.discoveries = VecDeque::from([Err(anyhow::anyhow!("lsblk crashed"))]);
        let mut journal = Journal::in_memory();
        let err = machine::run(&mut backend, default_answers(&target), &mut journal).unwrap_err();
        assert!(err.to_string().contains("lsblk crashed"));
        assert_eq!(backend.writes, 0);
        assert_eq!(journal.entries().last().unwrap().phase, Phase::Discover);
        assert_eq!(journal.entries().last().unwrap().outcome, Outcome::Failed);
    }

    // 2. Plan fails (chosen disk missing).
    {
        let mut backend = FakeBackend::happy();
        let mut answers = default_answers(&target);
        answers.disk = Identity {
            serial: "MISSING-99".into(),
            wwn: None,
            model: Some("Ghost".into()),
            size: 64 * GIB,
        };
        let mut journal = Journal::in_memory();
        let err = machine::run(&mut backend, answers, &mut journal).unwrap_err();
        assert!(err.to_string().contains("no longer"));
        assert_eq!(backend.writes, 0);
        assert_eq!(journal.entries().last().unwrap().phase, Phase::Plan);
    }

    // 3. Validate fails: Secure Boot on.
    {
        let mut backend = FakeBackend::happy();
        let mut disc = default_discovered();
        disc.secure_boot_error = Some("Secure Boot is on.".into());
        backend.discoveries = VecDeque::from([Ok(disc)]);
        let mut journal = Journal::in_memory();
        let err = machine::run(&mut backend, default_answers(&target), &mut journal).unwrap_err();
        assert!(err.to_string().contains("Secure Boot is on"));
        assert_eq!(backend.writes, 0);
        assert_eq!(journal.entries().last().unwrap().phase, Phase::Validate);
    }

    // 4. Validate fails: reserved username.
    {
        let mut backend = FakeBackend::happy();
        let mut answers = default_answers(&target);
        answers.settings.username = "root".into();
        let mut journal = Journal::in_memory();
        let err = machine::run(&mut backend, answers, &mut journal).unwrap_err();
        assert!(err.to_string().contains("uses the username root"));
        assert_eq!(backend.writes, 0);
        assert_eq!(journal.entries().last().unwrap().phase, Phase::Validate);
    }

    // 5. Validate fails: missing locale or missing package.
    {
        let mut backend = FakeBackend::happy();
        backend.locale_error = Some("No locale".into());
        let mut journal = Journal::in_memory();
        assert!(machine::run(&mut backend, default_answers(&target), &mut journal).is_err());
        assert_eq!(backend.writes, 0);
        assert_eq!(journal.entries().last().unwrap().phase, Phase::Validate);

        let mut backend = FakeBackend::happy();
        backend.packages_error = Some("Missing tenrin-desktop".into());
        let mut journal = Journal::in_memory();
        assert!(machine::run(&mut backend, default_answers(&target), &mut journal).is_err());
        assert_eq!(backend.writes, 0);
        assert_eq!(journal.entries().last().unwrap().phase, Phase::Validate);
    }

    // 6. Confirm fails: wrong confirmation string.
    for bad_confirm in ["", "yes", "ERASE", "erase "] {
        let mut backend = FakeBackend::happy();
        let mut answers = default_answers(&target);
        answers.confirmation = bad_confirm.into();
        let mut journal = Journal::in_memory();
        let err = machine::run(&mut backend, answers, &mut journal).unwrap_err();
        assert!(err.to_string().contains("Confirmation"));
        assert_eq!(backend.writes, 0);
        assert_eq!(journal.entries().last().unwrap().phase, Phase::Confirm);
    }

    // 7. PreflightRevalidate fails: disk changed (mounted / unplugged / size drift).
    {
        let mut mutated = default_discovered();
        mutated.choices.offered[0].mountpoints = vec![Some("/mnt".into())];
        let mut backend = FakeBackend::happy();
        backend.discoveries = VecDeque::from([Ok(default_discovered()), Ok(mutated)]);
        let mut journal = Journal::in_memory();
        let err = machine::run(&mut backend, default_answers(&target), &mut journal).unwrap_err();
        assert!(err.to_string().contains("changed since selection"));
        assert_eq!(backend.writes, 0);
        assert_eq!(
            journal.entries().last().unwrap().phase,
            Phase::PreflightRevalidate
        );
    }
    {
        let mut unplugged = default_discovered();
        unplugged.choices.offered.remove(0);
        let mut backend = FakeBackend::happy();
        backend.discoveries = VecDeque::from([Ok(default_discovered()), Ok(unplugged)]);
        let mut journal = Journal::in_memory();
        assert!(machine::run(&mut backend, default_answers(&target), &mut journal).is_err());
        assert_eq!(backend.writes, 0);
        assert_eq!(
            journal.entries().last().unwrap().phase,
            Phase::PreflightRevalidate
        );
    }
}

#[test]
fn execute_and_verify_failures_are_recorded_safely() {
    let target = default_target();

    // Execute failure carrying an accidental recovery key string is redacted.
    {
        let mut backend = FakeBackend::happy();
        backend.execute_error = Some(format!("tool died near {FAKE_RECOVERY_KEY}"));
        let mut journal = Journal::in_memory();
        assert!(machine::run(&mut backend, default_answers(&target), &mut journal).is_err());
        assert_eq!(backend.writes, 1);
        assert_eq!(backend.calls, ["discover", "discover", "execute"]);
        assert_eq!(journal.entries().last().unwrap().phase, Phase::Execute);
        assert_eq!(journal.entries().last().unwrap().outcome, Outcome::Failed);
        assert!(!journal.raw_jsonl().contains(FAKE_RECOVERY_KEY));
        assert!(journal.raw_jsonl().contains("<redacted>"));
    }

    // Verify fails on mismatched UUID, malformed recovery key, unflushed disk, or backend error.
    for mutate in [
        (|b: &mut FakeBackend| b.corrupt_esp_uuid = true) as fn(&mut FakeBackend),
        |b| b.corrupt_recovery_key = true,
        |b| b.flushed = false,
        |b| b.startup_checked = false,
        |b| b.sign_in_checked = false,
        |b| b.verify_error = Some("mapping still open".into()),
    ] {
        let mut backend = FakeBackend::happy();
        mutate(&mut backend);
        let mut journal = Journal::in_memory();
        assert!(machine::run(&mut backend, default_answers(&target), &mut journal).is_err());
        assert_eq!(journal.entries().last().unwrap().phase, Phase::Verify);
        assert_eq!(journal.entries().last().unwrap().outcome, Outcome::Failed);
    }
}
