//! What the screens need, built from single adb reads.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::adb::{Adb, AdbError, HostCommand, ReadCommand, Runner};
use crate::names::display_name;
use crate::parse::{self, AppStorage, DeviceState, Usage};
use crate::policy::{self, Block, Inventory};
use crate::settings::Settings;

pub const EXPECTED_MODEL: &str = "MiTV-AFKR0";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Connection {
    AdbMissing,
    Unreachable,
    /// Someone has to accept the prompt on the TV.
    Unauthorized,
    Offline,
    Connected {
        model: String,
        android_version: Option<String>,
        expected_model: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub ram: Option<Usage>,
    pub swap: Option<Usage>,
    pub storage: Option<Usage>,
    pub read_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct App {
    pub package: String,
    pub name: String,
    pub system: bool,
    pub enabled: Option<bool>,
    pub storage: Option<AppStorage>,
    pub in_use: bool,
    /// Why the app cannot be disabled or uninstalled, apart from being in use.
    pub disable_block: Option<Block>,
    pub uninstall_block: Option<Block>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppList {
    pub apps: Vec<App>,
    pub read_at_ms: u64,
}

/// RAM per package. A package that is not listed had no visible process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppMemory {
    pub bytes: BTreeMap<String, u64>,
    pub read_at_ms: u64,
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Turns an unreadable value into `None`, but reports a lost connection.
fn optional<T>(result: Result<T, AdbError>) -> Result<Option<T>, AdbError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.is_connection_problem() => Err(e),
        Err(_) => Ok(None),
    }
}

/// Like `optional`, but one slow command does not hide the other values.
fn optional_if_slow<T>(result: Result<T, AdbError>) -> Result<Option<T>, AdbError> {
    match result {
        Err(AdbError::Timeout) => Ok(None),
        other => optional(other),
    }
}

impl<R: Runner> Adb<R> {
    pub fn connect(&self) -> Connection {
        match self.try_connect() {
            Ok(connection) => connection,
            Err(AdbError::Missing) => Connection::AdbMissing,
            Err(AdbError::Unauthorized) => Connection::Unauthorized,
            Err(_) => {
                // Drop the dead link, or adb keeps calling it connected.
                let _ = self.host(HostCommand::Disconnect);
                Connection::Unreachable
            }
        }
    }

    fn try_connect(&self) -> Result<Connection, AdbError> {
        self.host(HostCommand::StartServer)?;
        let mut state = self.connect_once()?;
        if state == Some(DeviceState::Offline) {
            self.host(HostCommand::Disconnect)?;
            state = self.connect_once()?;
        }
        match state {
            None => Ok(Connection::Unreachable),
            Some(DeviceState::Offline) => Ok(Connection::Offline),
            Some(DeviceState::Unauthorized) => Ok(Connection::Unauthorized),
            Some(DeviceState::Connected) => {
                let model = self.read(ReadCommand::Model)?.trim().to_string();
                let version = optional(self.read(ReadCommand::AndroidVersion))?;
                Ok(Connection::Connected {
                    expected_model: model == EXPECTED_MODEL,
                    model,
                    android_version: version
                        .map(|v| v.trim().to_string())
                        .filter(|v| !v.is_empty()),
                })
            }
        }
    }

    fn connect_once(&self) -> Result<Option<DeviceState>, AdbError> {
        // `adb connect` can report success for a failed connection, so the
        // device list decides.
        let output = self.host(HostCommand::Connect)?;
        let devices = self.host(HostCommand::Devices)?.stdout;
        let state = parse::device_state(&devices, &self.target().serial());
        let refused =
            format!("{}{}", output.stdout, output.stderr).contains("failed to authenticate");
        Ok(state.or(refused.then_some(DeviceState::Unauthorized)))
    }

    pub fn status(&self) -> Result<Status, AdbError> {
        let memory = optional(self.read(ReadCommand::MemInfo))?.map(|t| parse::meminfo(&t));
        let storage = optional(self.read(ReadCommand::DataUsage))?;
        Ok(Status {
            ram: memory.and_then(|m| m.ram),
            swap: memory.and_then(|m| m.swap),
            storage: storage.and_then(|t| parse::data_usage(&t)),
            read_at_ms: now_ms(),
        })
    }

    pub fn apps(&self, settings: &Settings) -> Result<AppList, AdbError> {
        let inventory = self.inventory()?;
        let sizes =
            optional_if_slow(self.read(ReadCommand::DiskStats))?.and_then(|t| parse::diskstats(&t));
        let apps = inventory
            .system
            .union(&inventory.user)
            .map(|package| App {
                name: display_name(package).to_string(),
                system: inventory.system.contains(package),
                enabled: inventory.disabled.as_ref().map(|d| !d.contains(package)),
                storage: sizes.as_ref().and_then(|s| s.get(package).copied()),
                in_use: settings.is_in_use(package),
                disable_block: policy::disable_block(package, &inventory),
                uninstall_block: policy::uninstall_block(package, &inventory),
                package: package.clone(),
            })
            .collect();
        Ok(AppList { apps, read_at_ms: now_ms() })
    }

    /// Everything the safety rules need to know about the installed apps.
    pub fn inventory(&self) -> Result<Inventory, AdbError> {
        let system = parse::packages(&self.read(ReadCommand::SystemPackages)?);
        let user = parse::packages(&self.read(ReadCommand::UserPackages)?);
        if system.is_empty() {
            return Err(AdbError::Failed);
        }
        let disabled =
            optional(self.read(ReadCommand::DisabledPackages))?.map(|t| parse::packages(&t));
        let keyboard = optional(self.read(ReadCommand::Keyboard))?;
        let home = optional(self.read(ReadCommand::HomeApp))?;
        let roles = keyboard.zip(home).map(|(keyboard, home)| {
            let mut roles = parse::component_packages(&keyboard);
            roles.extend(parse::component_packages(&home));
            roles
        });
        Ok(Inventory { system, user, disabled, roles })
    }

    pub fn app_memory(&self) -> Result<AppMemory, AdbError> {
        let text = self.read(ReadCommand::ProcessMemory)?;
        Ok(AppMemory {
            bytes: parse::process_memory(&text).ok_or(AdbError::Failed)?,
            read_at_ms: now_ms(),
        })
    }
}
