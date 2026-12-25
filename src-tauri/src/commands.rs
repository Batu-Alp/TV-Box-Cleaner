//! Thin layer between the UI and the core crate.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError, TryLockError};
use std::thread;

use boxbroom_core::action::{Action, AnimationValues, Confirmation};
use boxbroom_core::adb::{Adb, AdbError, ProcessRunner, Target};
use boxbroom_core::assistant::{
    find_claude, inspect_message, Assistant, AssistantError, Event, StopHandle,
};
use boxbroom_core::cleaner::{Cleaner, Refusal};
use boxbroom_core::history::{History, HistoryList, Record};
use boxbroom_core::names::display_name;
use boxbroom_core::service::{AppList, AppMemory, Connection, Status};
use boxbroom_core::settings::{Language, Settings, Theme};
use serde::Serialize;
use tauri::ipc::Channel;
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
    /// Another action is still running.
    Busy,
    #[serde(untagged)]
    Refused(Refusal),
    #[serde(untagged)]
    Assistant(AssistantError),
}

impl From<AssistantError> for CommandError {
    fn from(error: AssistantError) -> Self {
        Self::Assistant(error)
    }
}

impl From<Refusal> for CommandError {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Adb(error) => error.into(),
            other => Self::Refused(other),
        }
    }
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
    history: History,
    /// Held while an action runs, so that actions never overlap.
    action: Arc<Mutex<()>>,
    /// Held while an answer is written. Contains the session to continue.
    session: Arc<Mutex<Option<String>>>,
    stop: Arc<StopHandle>,
}

impl AppState {
    pub fn load(path: PathBuf) -> io::Result<Self> {
        let settings = Mutex::new(Settings::load(&path)?);
        let history = History::new(path.with_file_name("history.jsonl"));
        Ok(Self {
            path,
            settings,
            history,
            action: Arc::default(),
            session: Arc::default(),
            stop: Arc::default(),
        })
    }

    pub fn stop_assistant(&self) {
        self.stop.stop();
    }

    fn assistant(&self) -> CommandResult<Assistant> {
        let failed = CommandError::Assistant(AssistantError::AssistantFailed);
        Ok(Assistant {
            claude: find_claude().ok_or(AssistantError::ClaudeMissing)?,
            server: std::env::current_exe().map_err(|_| failed)?,
            data_dir: self.path.parent().ok_or(failed)?.to_path_buf(),
            language: self.settings().language,
        })
    }

    fn settings(&self) -> Settings {
        self.settings.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Keeps the change only when it reached the disk.
    fn update(
        &self,
        change: impl FnOnce(&mut Settings) -> CommandResult<()>,
    ) -> CommandResult<Settings> {
        let mut current = self.settings.lock().unwrap_or_else(PoisonError::into_inner);
        let mut next = current.clone();
        change(&mut next)?;
        next.save(&self.path).map_err(|_| CommandError::SettingsNotSaved)?;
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
pub fn set_language(state: State<'_, AppState>, language: Language) -> CommandResult<Settings> {
    state.update(|s| {
        s.language = language;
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

async fn with_cleaner<T: Send + 'static>(
    state: &AppState,
    work: impl FnOnce(&Cleaner<ProcessRunner>) -> Result<T, Refusal> + Send + 'static,
) -> CommandResult<T> {
    let history = state.history.clone();
    with_box(state.settings(), move |adb, settings| {
        Ok(work(&Cleaner::new(&adb, &settings, &history, &thread::sleep))?)
    })
    .await
}

/// Like `with_cleaner`, but refuses to start while another action runs.
async fn change_box(
    state: &AppState,
    work: impl FnOnce(&Cleaner<ProcessRunner>) -> Result<Record, Refusal> + Send + 'static,
) -> CommandResult<Record> {
    let action = state.action.clone();
    let result = with_cleaner(state, move |cleaner| {
        let _guard = match action.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return Ok(None),
        };
        work(cleaner).map(Some)
    })
    .await?;
    result.ok_or(CommandError::Busy)
}

#[tauri::command]
pub async fn run_action(
    state: State<'_, AppState>,
    action: Action,
    confirmation: Option<Confirmation>,
) -> CommandResult<Record> {
    change_box(&state, move |cleaner| cleaner.run(action, confirmation)).await
}

#[tauri::command]
pub async fn undo_action(state: State<'_, AppState>, id: u64) -> CommandResult<Record> {
    change_box(&state, move |cleaner| cleaner.undo(id)).await
}

#[tauri::command]
pub async fn read_animation(state: State<'_, AppState>) -> CommandResult<AnimationValues> {
    with_cleaner(&state, |cleaner| cleaner.animation()).await
}

#[tauri::command]
pub async fn read_returned_apps(state: State<'_, AppState>) -> CommandResult<Vec<ReturnedApp>> {
    let packages = with_cleaner(&state, |cleaner| cleaner.returned_apps()).await?;
    Ok(packages
        .into_iter()
        .map(|package| ReturnedApp { name: display_name(&package).to_string(), package })
        .collect())
}

/// Works without the box.
#[tauri::command]
pub fn read_history(state: State<'_, AppState>) -> CommandResult<HistoryList> {
    state.history.read().map_err(|_| Refusal::HistoryFailed.into())
}

/// A disabled app that the box enabled again.
#[derive(Debug, Serialize)]
pub struct ReturnedApp {
    package: String,
    name: String,
}

#[tauri::command]
pub async fn assistant_ready(state: State<'_, AppState>) -> CommandResult<()> {
    let assistant = state.assistant()?;
    tauri::async_runtime::spawn_blocking(move || Ok(assistant.check_ready()?))
        .await
        .unwrap_or(Err(CommandError::Failed))
}

/// Without a message the assistant inspects the box.
#[tauri::command]
pub async fn assistant_send(
    state: State<'_, AppState>,
    message: Option<String>,
    on_event: Channel<Event>,
) -> CommandResult<()> {
    let assistant = state.assistant()?;
    let (session, stop) = (state.session.clone(), state.stop.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let mut session = match session.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return Err(CommandError::Busy),
        };
        let message = message.as_deref().unwrap_or(inspect_message(assistant.language));
        let result = assistant.send(message, session.as_deref(), &stop, |event| {
            // The window may be closing.
            let _ = on_event.send(event);
        });
        match result {
            Ok(next) => *session = Some(next),
            Err(error) => {
                if error == AssistantError::ConversationLost {
                    *session = None;
                }
                return Err(error.into());
            }
        }
        Ok(())
    })
    .await
    .unwrap_or(Err(CommandError::Failed))
}

#[tauri::command]
pub async fn assistant_stop(state: State<'_, AppState>) -> CommandResult<()> {
    let stop = state.stop.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || stop.stop()).await;
    Ok(())
}

/// Starts a new conversation.
#[tauri::command]
pub fn assistant_reset(state: State<'_, AppState>) -> CommandResult<()> {
    *state.session.try_lock().map_err(|_| CommandError::Busy)? = None;
    Ok(())
}
