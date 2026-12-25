//! Append-only history, one JSON object per line. Every action writes a line
//! before it starts and another one with the real result.

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::action::{Action, AnimationValues};
use crate::names::display_name;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub free_storage_bytes: Option<u64>,
    pub free_ram_bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    /// The new state was read back from the box.
    Success,
    /// The box still has the old state.
    Failed,
    /// The command was sent, but the new state could not be read.
    Unconfirmed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Started {
    pub id: u64,
    pub at_ms: u64,
    pub action: Action,
    pub before: Snapshot,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_of: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_animation: Option<AnimationValues>,
    /// Apps that were disabled just before a reboot.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub disabled_before: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Finished {
    pub id: u64,
    pub at_ms: u64,
    pub outcome: Outcome,
    pub after: Snapshot,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "camelCase")]
enum Line {
    Started(Started),
    Finished(Finished),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    #[serde(flatten)]
    pub started: Started,
    /// Missing when the app was closed before the result was known.
    pub finished: Option<Finished>,
    pub app_name: Option<String>,
    pub can_undo: bool,
}

impl Record {
    pub fn succeeded(&self) -> bool {
        self.finished.as_ref().is_some_and(|f| f.outcome == Outcome::Success)
    }

    /// The action that brings the old state back, if there is one.
    pub fn undo_action(&self) -> Option<Action> {
        match &self.started.action {
            Action::DisableApp { package } => Some(Action::EnableApp { package: package.clone() }),
            Action::EnableApp { package } => Some(Action::DisableApp { package: package.clone() }),
            Action::SetAnimation { .. } => {
                self.started.previous_animation.map(|values| Action::SetAnimation { values })
            }
            Action::ClearCaches
            | Action::KeepEnabled { .. }
            | Action::Reboot
            | Action::Uninstall { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryList {
    /// Oldest first.
    pub records: Vec<Record>,
    pub unreadable_lines: usize,
}

#[derive(Debug, Clone)]
pub struct History {
    path: PathBuf,
}

impl History {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub(crate) fn start(&self, started: Started) -> io::Result<()> {
        self.append(&Line::Started(started))
    }

    pub(crate) fn finish(&self, finished: Finished) -> io::Result<()> {
        self.append(&Line::Finished(finished))
    }

    fn append(&self, line: &Line) -> io::Result<()> {
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut file = OpenOptions::new().create(true).read(true).append(true).open(&self.path)?;
        let mut text = serde_json::to_string(line)?;
        text.push('\n');
        if ends_mid_line(&mut file)? {
            text.insert(0, '\n');
        }
        file.write_all(text.as_bytes())?;
        file.sync_all()
    }

    pub fn read(&self) -> io::Result<HistoryList> {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(HistoryList::default()),
            Err(e) => return Err(e),
        };
        let mut list = HistoryList::default();
        for text in String::from_utf8_lossy(&bytes).lines().filter(|l| !l.trim().is_empty()) {
            match serde_json::from_str(text) {
                Ok(Line::Started(started)) => list.records.push(Record {
                    app_name: started
                        .action
                        .package()
                        .map(|p| display_name(p.as_str()).to_string()),
                    started,
                    finished: None,
                    can_undo: false,
                }),
                Ok(Line::Finished(finished)) => {
                    if let Some(record) =
                        list.records.iter_mut().rev().find(|r| r.started.id == finished.id)
                    {
                        record.finished = Some(finished);
                    }
                }
                Err(_) => list.unreadable_lines += 1,
            }
        }
        for index in 0..list.records.len() {
            let record = &list.records[index];
            // Anything later that may have touched the same thing blocks undo.
            let replaced = list.records[index + 1..].iter().any(|later| {
                record.started.action.is_replaced_by(&later.started.action)
                    && later.finished.as_ref().is_none_or(|f| f.outcome != Outcome::Failed)
            });
            let can_undo = record.succeeded() && !replaced && record.undo_action().is_some();
            list.records[index].can_undo = can_undo;
        }
        Ok(list)
    }
}

impl HistoryList {
    /// Apps that should be disabled according to the history.
    pub fn expected_disabled(&self) -> BTreeSet<String> {
        let mut expected = BTreeSet::new();
        for record in &self.records {
            expected.extend(record.started.disabled_before.iter().cloned());
            let Some(package) = record.started.action.package() else {
                continue;
            };
            if !record.succeeded() {
                continue;
            }
            if matches!(record.started.action, Action::DisableApp { .. }) {
                expected.insert(package.as_str().to_string());
            } else {
                expected.remove(package.as_str());
            }
        }
        expected
    }

    /// When an app was last disabled or enabled, or may have been.
    pub(crate) fn last_app_change_ms(&self) -> Option<u64> {
        self.records
            .iter()
            .filter(|r| {
                matches!(r.started.action, Action::DisableApp { .. } | Action::EnableApp { .. })
            })
            .map(|r| r.finished.as_ref().map_or(r.started.at_ms, |f| f.at_ms))
            .max()
    }
}

fn ends_mid_line(file: &mut File) -> io::Result<bool> {
    if file.metadata()?.len() == 0 {
        return Ok(false);
    }
    let mut last = [0];
    file.seek(SeekFrom::End(-1))?;
    file.read_exact(&mut last)?;
    Ok(last[0] != b'\n')
}
