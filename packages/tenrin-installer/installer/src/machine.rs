//! Typed eight-phase installer state machine:
//!
//! `Discover -> Answers -> Plan (pure, no writes) -> Validate -> Confirm
//!  -> PreflightRevalidate -> Execute -> Verify`
//!
//! Each phase consumes the previous state and produces a new Rust type, so
//! execution cannot happen without discovery, pure planning, validation,
//! explicit disk confirmation (exact model, serial and size) and a fresh
//! preflight revalidation immediately before the first write.
use crate::{
    choose, erase, files, is_recovery_key,
    journal::{Journal, Outcome, Phase},
    layout, packages,
    settings::Secret,
    system, unchanged, Choices, Disk, Folders, Identity, Installed, Settings, Slot,
};
use anyhow::{bail, ensure, Result};
use std::ops::Range;
use uuid::Uuid;

/// Read-only snapshot collected during `Discover` and refreshed during
/// `PreflightRevalidate`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Discovered {
    /// `None` when Secure Boot is off (or not exposed by firmware).
    /// `Some(reason)` when Secure Boot is on or cannot be determined.
    pub secure_boot_error: Option<String>,
    pub choices: Choices,
    pub needs_nvidia: bool,
}

/// Every answer supplied by the user (or harness), carrying the password in a
/// wiped `Secret` that is never logged or placed into a `Plan`.
pub struct InstallAnswers {
    pub settings: Settings,
    pub disk: Identity,
    pub confirmation: String,
    pub password: Secret,
    pub folders: Folders,
}

impl std::fmt::Debug for InstallAnswers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InstallAnswers")
            .field("settings", &self.settings)
            .field("disk", &self.disk)
            .field("confirmation", &self.confirmation)
            .field("password", &"<redacted>")
            .field("folders", &self.folders)
            .finish()
    }
}

/// The exact disk identity presented to and confirmed by the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmedDisk {
    pub model: Option<String>,
    pub serial: String,
    pub wwn: Option<String>,
    pub size: u64,
    pub size_words: String,
}

impl ConfirmedDisk {
    pub fn from_disk(disk: &Disk) -> Result<Self> {
        let id = disk
            .identity()
            .ok_or_else(|| anyhow::anyhow!("The chosen disk has no valid identity"))?;
        Ok(Self {
            model: id.model,
            serial: id.serial,
            wwn: id.wwn,
            size: id.size,
            size_words: disk.exact_size_words(),
        })
    }

    pub fn matches_identity(&self, id: &Identity) -> bool {
        self.model == id.model
            && self.serial == id.serial
            && self.wwn == id.wwn
            && self.size == id.size
    }
}

/// Pure, side-effect-free installation plan built before any disk write.
/// Contains no secrets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub disk: Disk,
    pub identity: Identity,
    pub confirmed_disk: ConfirmedDisk,
    pub esp_uuid: Uuid,
    pub root_uuid: Uuid,
    pub machine_id: String,
    pub slots: [Slot; 2],
    pub wipe_ranges: Vec<Range<u64>>,
    pub subvolumes: Vec<(&'static str, &'static str)>,
    pub packages: Vec<&'static str>,
    pub services: Vec<&'static str>,
    pub settings: Settings,
    pub folders: Folders,
}

impl Plan {
    /// Builds a pure plan using fresh random partition and machine UUIDs.
    pub fn build(
        disk: Disk,
        settings: Settings,
        folders: Folders,
        needs_nvidia: bool,
    ) -> Result<Self> {
        Self::build_with_ids(
            disk,
            settings,
            folders,
            needs_nvidia,
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4().simple().to_string(),
        )
    }

    /// Pure deterministic constructor for tests and mechanical dry runs.
    pub fn build_with_ids(
        disk: Disk,
        settings: Settings,
        folders: Folders,
        needs_nvidia: bool,
        esp_uuid: Uuid,
        root_uuid: Uuid,
        machine_id: String,
    ) -> Result<Self> {
        let identity = disk
            .identity()
            .ok_or_else(|| anyhow::anyhow!("The chosen disk has no valid identity"))?;
        let confirmed_disk = ConfirmedDisk::from_disk(&disk)?;
        let slots = layout(disk.size, &esp_uuid, &root_uuid);
        let wipe_ranges = erase::stale(disk.size, &slots);
        let packages = packages::wanted(needs_nvidia);
        Ok(Self {
            disk,
            identity,
            confirmed_disk,
            esp_uuid,
            root_uuid,
            machine_id,
            slots,
            wipe_ranges,
            subvolumes: files::SUBVOLUMES.to_vec(),
            packages,
            services: system::SERVICES.to_vec(),
            settings,
            folders,
        })
    }
}

/// Output produced by the `Execute` phase and handed to `Verify`.
#[derive(Debug)]
pub struct Executed {
    pub esp: Uuid,
    pub root: Uuid,
    pub recovery_key: Secret,
    pub startup_checked: bool,
    pub sign_in_checked: bool,
    pub flushed: bool,
}

/// System boundary used by the state machine.
///
/// The real installer implements this over Arch tools and Linux syscalls; tests
/// implement a mechanical fake backend that records every call and asserts zero
/// writes happen before `Execute`.
pub trait MachineBackend {
    /// Phase 1 (`Discover`) and Phase 6 (`PreflightRevalidate`): read-only view
    /// of Secure Boot, available/refused disks and graphics hardware.
    fn discover(&mut self) -> Result<Discovered>;

    /// Phase 4 (`Validate`): verify the chosen locale exists on the system.
    fn check_locale_exists(&self, settings: &Settings) -> Result<()>;

    /// Phase 4 (`Validate`): verify the offline package folders contain every
    /// package named in the plan, with signatures.
    fn check_packages(&self, folders: &Folders, packages: &[&str]) -> Result<()>;

    /// Phase 7 (`Execute`): carry out the destructive install plan.
    fn execute(&mut self, plan: &Plan, password: &[u8], journal: &mut Journal) -> Result<Executed>;

    /// Phase 8 (`Verify`): perform final post-install checks (e.g. no leftover
    /// mappings/mounts) and return the final `Installed` metadata.
    fn verify(
        &mut self,
        plan: &Plan,
        executed: Executed,
        journal: &mut Journal,
    ) -> Result<Installed>;
}

/// Phase 1: `Discover`.
pub struct DiscoverPhase {
    discovered: Discovered,
}

impl DiscoverPhase {
    pub fn run(backend: &mut dyn MachineBackend, journal: &mut Journal) -> Result<Self> {
        journal.start(Phase::Discover, None);
        match backend.discover() {
            Ok(discovered) => {
                let detail = format!(
                    "offered={}, refused={}, start_known={}, nvidia={}",
                    discovered.choices.offered.len(),
                    discovered.choices.refused.len(),
                    discovered.choices.start_known,
                    discovered.needs_nvidia,
                );
                journal.ok(Phase::Discover, None, Some(&detail));
                Ok(Self { discovered })
            }
            Err(error) => {
                journal.fail(Phase::Discover, None, &error);
                Err(error)
            }
        }
    }

    pub fn discovered(&self) -> &Discovered {
        &self.discovered
    }

    /// Phase 2: `Answers`. Records non-secret target disk metadata only.
    pub fn with_answers(self, answers: InstallAnswers, journal: &mut Journal) -> AnswersPhase {
        journal.start(Phase::Answers, Some(&answers.disk));
        let detail = format!(
            "user={}, layout={}, locale={}",
            answers.settings.username, answers.settings.layout, answers.settings.locale
        );
        journal.ok(Phase::Answers, Some(&answers.disk), Some(&detail));
        AnswersPhase {
            discovered: self.discovered,
            answers,
        }
    }
}

/// Phase 2: `Answers`.
pub struct AnswersPhase {
    discovered: Discovered,
    answers: InstallAnswers,
}

impl AnswersPhase {
    /// Phase 3: `Plan` — pure computation, takes no backend and performs zero
    /// I/O or writes.
    pub fn plan(self, journal: &mut Journal) -> Result<PlanPhase> {
        journal.start(Phase::Plan, Some(&self.answers.disk));
        let built = (|| -> Result<Plan> {
            let disk = choose::pick(&self.discovered.choices, &self.answers.disk)?;
            Plan::build(
                disk,
                self.answers.settings,
                self.answers.folders,
                self.discovered.needs_nvidia,
            )
        })();
        match built {
            Ok(plan) => {
                let detail = format!(
                    "esp={}, root={}, packages={}, subvolumes={}",
                    plan.esp_uuid,
                    plan.root_uuid,
                    plan.packages.len(),
                    plan.subvolumes.len()
                );
                journal.ok(Phase::Plan, Some(&plan.identity), Some(&detail));
                Ok(PlanPhase {
                    discovered: self.discovered,
                    plan,
                    confirmation: self.answers.confirmation,
                    password: self.answers.password,
                })
            }
            Err(error) => {
                journal.fail(Phase::Plan, Some(&self.answers.disk), &error);
                Err(error)
            }
        }
    }
}

/// Phase 3: `Plan` (pure, no writes).
pub struct PlanPhase {
    discovered: Discovered,
    plan: Plan,
    confirmation: String,
    password: Secret,
}

impl PlanPhase {
    pub fn plan_details(&self) -> &Plan {
        &self.plan
    }

    /// Phase 4: `Validate`. Checks Secure Boot, settings, locale, password,
    /// package folders and unique disk eligibility without writing anything.
    pub fn validate(
        self,
        backend: &dyn MachineBackend,
        journal: &mut Journal,
    ) -> Result<ValidatedPhase> {
        journal.start(Phase::Validate, Some(&self.plan.identity));
        let checked = (|| -> Result<()> {
            if let Some(reason) = &self.discovered.secure_boot_error {
                bail!("{reason}");
            }
            ensure!(
                self.discovered.choices.start_known,
                "The disk the installer started from could not be identified, so no disk can be offered safely."
            );
            self.plan.settings.check()?;
            backend.check_locale_exists(&self.plan.settings)?;
            self.plan.settings.check_password(self.password.bytes())?;
            backend.check_packages(&self.plan.folders, &self.plan.packages)?;
            // Confirm the planned disk is still uniquely offered in discovery.
            let picked = choose::pick(&self.discovered.choices, &self.plan.identity)?;
            ensure!(picked == self.plan.disk, "Disk selection changed");
            Ok(())
        })();
        match checked {
            Ok(()) => {
                journal.ok(Phase::Validate, Some(&self.plan.identity), None);
                Ok(ValidatedPhase {
                    plan: self.plan,
                    confirmation: self.confirmation,
                    password: self.password,
                })
            }
            Err(error) => {
                journal.fail(Phase::Validate, Some(&self.plan.identity), &error);
                Err(error)
            }
        }
    }
}

/// Phase 4: `Validate`.
pub struct ValidatedPhase {
    plan: Plan,
    confirmation: String,
    password: Secret,
}

impl ValidatedPhase {
    pub fn plan_details(&self) -> &Plan {
        &self.plan
    }

    /// Phase 5: `Confirm`. Requires explicit `"erase"` confirmation tied to the
    /// exact disk model, serial and size.
    pub fn confirm(self, journal: &mut Journal) -> Result<ConfirmedPhase> {
        journal.start(Phase::Confirm, Some(&self.plan.identity));
        let checked = (|| -> Result<()> {
            ensure!(
                self.confirmation == "erase" && !self.password.bytes().is_empty(),
                "Confirmation and passphrase required"
            );
            ensure!(
                self.plan
                    .confirmed_disk
                    .matches_identity(&self.plan.identity),
                "Confirmed disk identity does not match planned disk"
            );
            Ok(())
        })();
        match checked {
            Ok(()) => {
                let model = self
                    .plan
                    .confirmed_disk
                    .model
                    .as_deref()
                    .unwrap_or("(no model)");
                let detail = format!(
                    "confirmed erase of model={model}, serial={}, size={}",
                    self.plan.confirmed_disk.serial, self.plan.confirmed_disk.size
                );
                journal.ok(Phase::Confirm, Some(&self.plan.identity), Some(&detail));
                Ok(ConfirmedPhase {
                    plan: self.plan,
                    password: self.password,
                })
            }
            Err(error) => {
                journal.fail(Phase::Confirm, Some(&self.plan.identity), &error);
                Err(error)
            }
        }
    }
}

/// Phase 5: `Confirm`.
pub struct ConfirmedPhase {
    plan: Plan,
    password: Secret,
}

impl ConfirmedPhase {
    pub fn plan_details(&self) -> &Plan {
        &self.plan
    }

    /// Phase 6: `PreflightRevalidate`. Re-discovers hardware right before the
    /// first write and verifies Secure Boot is still off and the chosen disk is
    /// still present, offered, and unchanged.
    pub fn preflight_revalidate(
        self,
        backend: &mut dyn MachineBackend,
        journal: &mut Journal,
    ) -> Result<PreflightPhase> {
        journal.start(Phase::PreflightRevalidate, Some(&self.plan.identity));
        let rechecked = (|| -> Result<Disk> {
            let fresh = backend.discover()?;
            if let Some(reason) = &fresh.secure_boot_error {
                bail!("{reason}");
            }
            ensure!(
                fresh.choices.start_known,
                "The disk the installer started from could not be identified, so no disk can be offered safely."
            );
            let disk = choose::pick(&fresh.choices, &self.plan.identity)?;
            ensure!(
                self.plan
                    .confirmed_disk
                    .matches_identity(&disk.identity().ok_or_else(|| {
                        anyhow::anyhow!("The chosen disk lost its identity before install")
                    })?),
                "Disk identity changed before install"
            );
            ensure!(
                unchanged(&self.plan.disk, &disk),
                "Disk changed since selection"
            );
            Ok(disk)
        })();
        match rechecked {
            Ok(disk) => {
                let mut plan = self.plan;
                plan.disk = disk;
                journal.ok(Phase::PreflightRevalidate, Some(&plan.identity), None);
                Ok(PreflightPhase {
                    plan,
                    password: self.password,
                })
            }
            Err(error) => {
                journal.fail(
                    Phase::PreflightRevalidate,
                    Some(&self.plan.identity),
                    &error,
                );
                Err(error)
            }
        }
    }
}

/// Phase 6: `PreflightRevalidate`.
pub struct PreflightPhase {
    plan: Plan,
    password: Secret,
}

impl PreflightPhase {
    pub fn plan_details(&self) -> &Plan {
        &self.plan
    }

    /// Phase 7: `Execute`. Runs the destructive install and drops/wipes the
    /// passphrase immediately afterwards.
    pub fn execute(
        self,
        backend: &mut dyn MachineBackend,
        journal: &mut Journal,
    ) -> Result<ExecutedPhase> {
        journal.start(Phase::Execute, Some(&self.plan.identity));
        let result = backend.execute(&self.plan, self.password.bytes(), journal);
        // Wipe passphrase from memory before entering Verify or returning error.
        drop(self.password);
        match result {
            Ok(executed) => {
                journal.ok(Phase::Execute, Some(&self.plan.identity), None);
                Ok(ExecutedPhase {
                    plan: self.plan,
                    executed,
                })
            }
            Err(error) => {
                journal.fail(Phase::Execute, Some(&self.plan.identity), &error);
                Err(error)
            }
        }
    }
}

/// Phase 7: `Execute`.
pub struct ExecutedPhase {
    plan: Plan,
    executed: Executed,
}

impl ExecutedPhase {
    /// Phase 8: `Verify`. Checks post-install invariants and delegates final
    /// environment verification to the backend.
    pub fn verify(
        self,
        backend: &mut dyn MachineBackend,
        journal: &mut Journal,
    ) -> Result<Installed> {
        journal.start(Phase::Verify, Some(&self.plan.identity));
        let verified = (|| -> Result<Installed> {
            ensure!(
                self.executed.esp == self.plan.esp_uuid
                    && self.executed.root == self.plan.root_uuid,
                "Installed partition IDs do not match the plan"
            );
            ensure!(
                self.executed.startup_checked,
                "Start-up verification did not complete"
            );
            ensure!(
                self.executed.sign_in_checked,
                "Sign-in verification did not complete"
            );
            ensure!(self.executed.flushed, "Disk writes were not flushed");
            ensure!(
                is_recovery_key(self.executed.recovery_key.bytes()),
                "Recovery key failed format verification"
            );
            let installed = backend.verify(&self.plan, self.executed, journal)?;
            ensure!(
                installed.esp == self.plan.esp_uuid
                    && installed.root == self.plan.root_uuid
                    && is_recovery_key(installed.recovery_key.bytes()),
                "Verified installation does not match the plan"
            );
            Ok(installed)
        })();
        match verified {
            Ok(installed) => {
                let detail = format!("esp={}, root={}", installed.esp, installed.root);
                journal.step(
                    Phase::Verify,
                    "complete",
                    Outcome::Ok,
                    Some(&self.plan.identity),
                    Some(&detail),
                );
                journal.ok(Phase::Verify, Some(&self.plan.identity), Some(&detail));
                Ok(installed)
            }
            Err(error) => {
                journal.fail(Phase::Verify, Some(&self.plan.identity), &error);
                Err(error)
            }
        }
    }
}

/// Drives all eight phases in strict order from `Discover` to `Verify`.
pub fn run(
    backend: &mut dyn MachineBackend,
    answers: InstallAnswers,
    journal: &mut Journal,
) -> Result<Installed> {
    DiscoverPhase::run(backend, journal)?
        .with_answers(answers, journal)
        .plan(journal)?
        .validate(backend, journal)?
        .confirm(journal)?
        .preflight_revalidate(backend, journal)?
        .execute(backend, journal)?
        .verify(backend, journal)
}
