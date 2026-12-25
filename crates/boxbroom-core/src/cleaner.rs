//! Runs actions. This is the only way to change the box, so all safety checks
//! happen here, whoever asked for the action.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::action::{Action, AnimationValues, Confirmation};
use crate::adb::{Adb, AdbError, AnimationKey, ReadCommand, Runner, WriteCommand};
use crate::apps::Package;
use crate::history::{Finished, History, Outcome, Record, Snapshot, Started};
use crate::parse;
use crate::policy::{self, Block, Inventory};
use crate::service::{now_ms, Connection, EXPECTED_MODEL};
use crate::settings::Settings;

/// The box once forgot disabled apps when it was rebooted right after the change.
const SETTLE_BEFORE_REBOOT: Duration = Duration::from_secs(30);
const REBOOT_FIRST_WAIT: Duration = Duration::from_secs(20);
const REBOOT_POLL: Duration = Duration::from_secs(5);
const REBOOT_POLLS: usize = 40;
const REBOOT_LIMIT: Duration = Duration::from_secs(300);

/// Why an action was not started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Refusal {
    Adb(AdbError),
    Blocked(Block),
    InUse,
    WrongDevice,
    ConfirmationMissing,
    AlreadyDone,
    InvalidValue,
    /// The current state could not be read, so there is nothing to compare with.
    StateUnknown,
    CannotUndo,
    HistoryFailed,
}

impl From<AdbError> for Refusal {
    fn from(error: AdbError) -> Self {
        Self::Adb(error)
    }
}

/// What was read from the box before an action.
#[derive(Default)]
struct Prepared {
    previous_animation: Option<AnimationValues>,
    disabled_before: BTreeSet<String>,
    boot_count: Option<u64>,
}

pub struct Cleaner<'a, R: Runner> {
    adb: &'a Adb<R>,
    settings: &'a Settings,
    history: &'a History,
    sleep: &'a dyn Fn(Duration),
}

impl<'a, R: Runner> Cleaner<'a, R> {
    /// `sleep` is a parameter so that tests do not have to wait.
    pub fn new(
        adb: &'a Adb<R>,
        settings: &'a Settings,
        history: &'a History,
        sleep: &'a dyn Fn(Duration),
    ) -> Self {
        Self { adb, settings, history, sleep }
    }

    pub fn run(
        &self,
        action: Action,
        confirmation: Option<Confirmation>,
    ) -> Result<Record, Refusal> {
        self.execute(action, confirmation, None)
    }

    /// Undo is a normal action and passes the same checks.
    pub fn undo(&self, id: u64) -> Result<Record, Refusal> {
        let list = self.history.read().map_err(|_| Refusal::HistoryFailed)?;
        let record = list
            .records
            .iter()
            .find(|r| r.started.id == id && r.can_undo)
            .ok_or(Refusal::CannotUndo)?;
        let action = record.undo_action().ok_or(Refusal::CannotUndo)?;
        self.execute(action, None, Some(id))
    }

    /// Apps that history says are disabled but the box has enabled again.
    pub fn returned_apps(&self) -> Result<Vec<String>, Refusal> {
        let expected = self.history.read().map_err(|_| Refusal::HistoryFailed)?.expected_disabled();
        if expected.is_empty() {
            return Ok(Vec::new());
        }
        let inventory = self.adb.inventory()?;
        let disabled = inventory.disabled.as_ref().ok_or(Refusal::StateUnknown)?;
        Ok(expected
            .into_iter()
            .filter(|p| inventory.is_installed(p) && !disabled.contains(p))
            .collect())
    }

    pub fn animation(&self) -> Result<AnimationValues, Refusal> {
        let mut values = [None; 3];
        for (value, key) in values.iter_mut().zip(AnimationKey::ALL) {
            let text = self.adb.read(ReadCommand::Animation(key))?;
            *value = parse::animation_scale(&text).ok_or(Refusal::StateUnknown)?;
        }
        Ok(values)
    }

    fn execute(
        &self,
        action: Action,
        confirmation: Option<Confirmation>,
        undo_of: Option<u64>,
    ) -> Result<Record, Refusal> {
        check_confirmation(&action, confirmation.as_ref())?;
        let Prepared { previous_animation, disabled_before, boot_count } = self.prepare(&action)?;

        let before = self.snapshot();
        let started_ms = now_ms();
        let started = Started {
            id: self.next_id(started_ms)?,
            at_ms: started_ms,
            action: action.clone(),
            before,
            undo_of,
            previous_animation,
            disabled_before,
        };
        let id = started.id;
        // Without the pending record nothing may happen on the box.
        self.history.start(started).map_err(|_| Refusal::HistoryFailed)?;

        let outcome = self.perform(&action, boot_count);
        let finished = Finished { id, at_ms: now_ms(), outcome, after: self.snapshot() };
        self.history.finish(finished).map_err(|_| Refusal::HistoryFailed)?;

        let list = self.history.read().map_err(|_| Refusal::HistoryFailed)?;
        list.records.into_iter().rev().find(|r| r.started.id == id).ok_or(Refusal::HistoryFailed)
    }

    /// Applies every rule except the confirmation, without changing anything.
    pub fn check(&self, action: &Action) -> Result<(), Refusal> {
        self.prepare(action).map(|_| ())
    }

    fn prepare(&self, action: &Action) -> Result<Prepared, Refusal> {
        if self.adb.read(ReadCommand::Model)?.trim() != EXPECTED_MODEL {
            return Err(Refusal::WrongDevice);
        }
        let mut prepared = Prepared::default();
        match action {
            Action::ClearCaches => {}
            Action::SetAnimation { values } => {
                if !values.iter().flatten().all(|v| parse::is_valid_animation_scale(*v)) {
                    return Err(Refusal::InvalidValue);
                }
                let current = self.animation()?;
                if current == *values {
                    return Err(Refusal::AlreadyDone);
                }
                prepared.previous_animation = Some(current);
            }
            Action::Reboot => {
                prepared.disabled_before =
                    self.adb.inventory()?.disabled.ok_or(Refusal::StateUnknown)?;
                prepared.boot_count = self.boot_count();
            }
            Action::DisableApp { package }
            | Action::EnableApp { package }
            | Action::KeepEnabled { package }
            | Action::Uninstall { package } => {
                self.check_app(action, package, &self.adb.inventory()?)?;
            }
        }
        Ok(prepared)
    }

    fn next_id(&self, now: u64) -> Result<u64, Refusal> {
        let list = self.history.read().map_err(|_| Refusal::HistoryFailed)?;
        let last = list.records.iter().map(|r| r.started.id).max().unwrap_or(0);
        Ok(now.max(last + 1))
    }

    fn check_app(
        &self,
        action: &Action,
        package: &Package,
        inventory: &Inventory,
    ) -> Result<(), Refusal> {
        let name = package.as_str();
        if !inventory.is_installed(name) {
            return Err(Refusal::Blocked(Block::NotInstalled));
        }
        let disabled = inventory.disabled.as_ref().ok_or(Refusal::StateUnknown)?;
        let is_disabled = disabled.contains(name);
        let block = match action {
            Action::DisableApp { .. } if is_disabled => return Err(Refusal::AlreadyDone),
            Action::DisableApp { .. } => policy::disable_block(name, inventory),
            Action::Uninstall { .. } => policy::uninstall_block(name, inventory),
            // Turning an app back on is always safe.
            Action::EnableApp { .. } if !is_disabled => return Err(Refusal::AlreadyDone),
            Action::KeepEnabled { .. } if is_disabled => return Err(Refusal::InvalidValue),
            _ => return Ok(()),
        };
        if let Some(block) = block {
            return Err(Refusal::Blocked(block));
        }
        if self.settings.is_in_use(name) {
            return Err(Refusal::InUse);
        }
        Ok(())
    }

    /// Sends the commands and then trusts only what the box reports.
    fn perform(&self, action: &Action, boot_count: Option<u64>) -> Outcome {
        match action {
            Action::ClearCaches => match self.adb.write(&WriteCommand::TrimCaches) {
                Ok(output) if !output.success => Outcome::Failed,
                // Without a new `df` reading nobody knows what was freed.
                Ok(_) if self.snapshot().free_storage_bytes.is_some() => Outcome::Success,
                _ => Outcome::Unconfirmed,
            },
            Action::DisableApp { package } => {
                let _ = self.adb.write(&WriteCommand::Disable(package.clone()));
                self.verify_apps(|i| Some(i.disabled.as_ref()?.contains(package.as_str())))
            }
            Action::EnableApp { package } => {
                let _ = self.adb.write(&WriteCommand::Enable(package.clone()));
                self.verify_apps(|i| {
                    let disabled = i.disabled.as_ref()?.contains(package.as_str());
                    Some(i.is_installed(package.as_str()) && !disabled)
                })
            }
            Action::KeepEnabled { .. } => Outcome::Success,
            Action::Uninstall { package } => {
                let _ = self.adb.write(&WriteCommand::Uninstall(package.clone()));
                self.verify_apps(|i| Some(!i.is_installed(package.as_str())))
            }
            Action::SetAnimation { values } => {
                for (key, value) in AnimationKey::ALL.into_iter().zip(values) {
                    let _ = self.adb.write(&WriteCommand::SetAnimation(key, *value));
                }
                match self.animation() {
                    Ok(current) if current == *values => Outcome::Success,
                    Ok(_) => Outcome::Failed,
                    Err(_) => Outcome::Unconfirmed,
                }
            }
            Action::Reboot => self.reboot(boot_count),
        }
    }

    fn verify_apps(&self, is_done: impl Fn(&Inventory) -> Option<bool>) -> Outcome {
        match self.adb.inventory().ok().as_ref().and_then(is_done) {
            Some(true) => Outcome::Success,
            Some(false) => Outcome::Failed,
            None => Outcome::Unconfirmed,
        }
    }

    fn reboot(&self, old_count: Option<u64>) -> Outcome {
        // Changes made outside this app need the same time, so always wait.
        (self.sleep)(SETTLE_BEFORE_REBOOT);
        // Without a finished sync the last changes could be lost.
        if !self.adb.write(&WriteCommand::Sync).is_ok_and(|o| o.success) {
            return Outcome::Failed;
        }
        // The connection drops here, so the answer says nothing.
        let _ = self.adb.write(&WriteCommand::Reboot);

        (self.sleep)(REBOOT_FIRST_WAIT);
        let begin = Instant::now();
        let mut outcome = Outcome::Unconfirmed;
        for _ in 0..REBOOT_POLLS {
            if begin.elapsed() > REBOOT_LIMIT {
                break;
            }
            outcome = Outcome::Unconfirmed;
            if matches!(self.adb.connect(), Connection::Connected { .. }) && self.boot_completed() {
                match (old_count, self.boot_count()) {
                    (Some(old), Some(new)) if new > old => return Outcome::Success,
                    // Still shutting down, or it never rebooted. Keep looking.
                    (Some(_), Some(_)) => outcome = Outcome::Failed,
                    _ => {}
                }
            }
            (self.sleep)(REBOOT_POLL);
        }
        outcome
    }

    fn boot_completed(&self) -> bool {
        self.adb.read(ReadCommand::BootCompleted).is_ok_and(|t| t.trim() == "1")
    }

    fn boot_count(&self) -> Option<u64> {
        self.adb.read(ReadCommand::BootCount).ok()?.trim().parse().ok()
    }

    fn snapshot(&self) -> Snapshot {
        self.adb.status().map_or(Snapshot::default(), |status| Snapshot {
            free_storage_bytes: status.storage.map(|s| s.free_bytes),
            free_ram_bytes: status.ram.map(|r| r.free_bytes),
        })
    }
}

fn check_confirmation(action: &Action, confirmation: Option<&Confirmation>) -> Result<(), Refusal> {
    let confirmed = match action {
        Action::Reboot => confirmation == Some(&Confirmation::Reboot),
        Action::Uninstall { package } => {
            confirmation == Some(&Confirmation::UninstallAndLoseData { package: package.clone() })
        }
        _ => true,
    };
    confirmed.then_some(()).ok_or(Refusal::ConfirmationMissing)
}
