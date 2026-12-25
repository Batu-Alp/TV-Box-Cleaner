//! Thin layer between the UI and the core crate.

use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use boxbroom_core::adb::{Adb, AdbError, ProcessRunner, Target};
use boxbroom_core::service::{AppList, AppMemory, Connection, Status};
use boxbroom_core::settings::{Settings, Theme};
use serde::Serialize;
use tauri::State;

/// The UI turns each kind into a plain sentence.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CommandError {
    InvalidAddress,
    InvalidPackage,
    SettingsNotSaved,
    AdbMissing,
    Timeout,
    Unauthorized,
    Disconnected,
    Failed,
}

impl From<AdbError> for CommandError {
    fn from(error: AdbError) -> Self {
        match error {
            AdbError::Missing => Self::AdbMissing,
            AdbError::Timeout => Self::Timeout,
            AdbError::Unauthorized => Self::Unauthorized,
            AdbError::Disconnected => Self::Disconnected,
            AdbError::Failed => Self::Failed,
        }
    }
}

type CommandResult<T> = Result<T, CommandError>;

pub struct AppState {
    path: PathBuf,
    settings: Mutex<Settings>,
}

impl AppState {
    pub fn load(path: PathBuf) -> io::Result<Self> {
        let settings = Mutex::new(Settings::load(&path)?);
        Ok(Self { path, settings })
    }

    fn settings(&self) -> Settings {
        self.settings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Keeps the change only when it reached the disk.
    fn update(
        &self,
        change: impl FnOnce(&mut Settings) -> CommandResult<()>,
    ) -> CommandResult<Settings> {
        let mut current = self.settings.lock().unwrap_or_else(PoisonError::into_inner);
        let mut next = current.clone();
        change(&mut next)?;
        next.save(&self.path)
            .map_err(|_| CommandError::SettingsNotSaved)?;
        *current = next.clone();
        Ok(next)
    }
}

/// adb calls can take seconds, so they run away from the UI thread.
async fn with_box<T: Send + 'static>(
    settings: Settings,
    work: impl FnOnce(Adb<ProcessRunner>, Settings) -> CommandResult<T> + Send + 'static,
) -> CommandResult<T> {
    tauri::async_runtime::spawn_blocking(move || {
        let target = settings.target().ok_or(CommandError::InvalidAddress)?;
        let runner = ProcessRunner::new(&settings.adb_path)?;
        work(Adb::new(runner, target), settings)
    })
    .await
    .unwrap_or(Err(CommandError::Failed))
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    state.settings()
}

#[tauri::command]
pub fn save_connection(
    state: State<'_, AppState>,
    host: String,
    port: u16,
    adb_path: PathBuf,
) -> CommandResult<Settings> {
    Target::new(&host, port).ok_or(CommandError::InvalidAddress)?;
    ProcessRunner::new(&adb_path)?;
    state.update(|s| {
        s.host = host.trim().to_string();
        s.port = port;
        s.adb_path = adb_path;
        Ok(())
    })
}

#[tauri::command]
pub fn set_theme(state: State<'_, AppState>, theme: Theme) -> CommandResult<Settings> {
    state.update(|s| {
        s.theme = theme;
        Ok(())
    })
}

#[tauri::command]
pub fn set_in_use(
    state: State<'_, AppState>,
    package: String,
    in_use: bool,
) -> CommandResult<Settings> {
    state.update(|s| {
        if s.set_in_use(&package, in_use) {
            Ok(())
        } else {
            Err(CommandError::InvalidPackage)
        }
    })
}

#[tauri::command]
pub async fn connect(state: State<'_, AppState>) -> CommandResult<Connection> {
    with_box(state.settings(), |adb, _| Ok(adb.connect())).await
}

#[tauri::command]
pub async fn read_status(state: State<'_, AppState>) -> CommandResult<Status> {
    with_box(state.settings(), |adb, _| Ok(adb.status()?)).await
}

#[tauri::command]
pub async fn read_apps(state: State<'_, AppState>) -> CommandResult<AppList> {
    with_box(state.settings(), |adb, settings| Ok(adb.apps(&settings)?)).await
}

#[tauri::command]
pub async fn read_app_memory(state: State<'_, AppState>) -> CommandResult<AppMemory> {
    with_box(state.settings(), |adb, _| Ok(adb.app_memory()?)).await
}
