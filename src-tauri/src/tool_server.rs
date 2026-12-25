//! The app without a window: a tool server that Claude Code talks to over stdio.

use std::io;
use std::path::PathBuf;

use boxbroom_core::adb::{Adb, AdbError, ProcessRunner};
use boxbroom_core::history::History;
use boxbroom_core::mcp::Server;
use boxbroom_core::settings::Settings;

pub fn run(data_dir: PathBuf) -> io::Result<()> {
    let settings_path = data_dir.join("settings.json");
    // Read for every call, because the user can flip a switch meanwhile.
    let open = || {
        let settings = Settings::load(&settings_path).map_err(|_| AdbError::Failed)?;
        let target = settings.target().ok_or(AdbError::Disconnected)?;
        let runner = ProcessRunner::new(&settings.adb_path)?;
        Ok((Adb::new(runner, target), settings))
    };
    let history = History::new(data_dir.join("history.jsonl"));
    Server::new(&open, &history).serve(io::stdin().lock(), io::stdout().lock())
}
