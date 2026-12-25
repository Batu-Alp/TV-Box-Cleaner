//! MCP server for the assistant: JSON-RPC, one message per line. No tool can
//! change the box. `propose_action` only checks a proposal.

use std::io::{self, BufRead, Write};

use serde_json::{json, Value};

use crate::adb::{Adb, AdbError, Runner};
use crate::apps::is_valid_package_name;
use crate::cleaner::{Cleaner, Refusal};
use crate::history::History;
use crate::proposal;
use crate::service::{App, AppMemory};
use crate::settings::Settings;

pub const SERVER_NAME: &str = "tvbox";
pub const TOOLS: [&str; 5] =
    ["get_status", "list_apps", "get_app_details", "get_history", "propose_action"];

const PROTOCOL_VERSION: &str = "2025-06-18";
const MARKED_AS_USED: &str = "the user marked this app with the \"Kullanıyoruz\" (\"We use this\" in English) switch on the \
    Uygulamalar screen. It says nothing about whether the app is running. Only the user can \
    turn the switch off";
const HISTORY_LIMIT: usize = 40;

/// Opens the connection to the box for one tool call.
pub type OpenBox<'a, R> = dyn Fn() -> Result<(Adb<R>, Settings), AdbError> + 'a;

pub struct Server<'a, R: Runner> {
    open: &'a OpenBox<'a, R>,
    history: &'a History,
}

impl<'a, R: Runner> Server<'a, R> {
    pub fn new(open: &'a OpenBox<'a, R>, history: &'a History) -> Self {
        Self { open, history }
    }

    /// Serves until the input ends.
    pub fn serve(&self, input: impl BufRead, mut output: impl Write) -> io::Result<()> {
        for line in input.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            if let Some(reply) = self.handle(&line) {
                writeln!(output, "{reply}")?;
                output.flush()?;
            }
        }
        Ok(())
    }

    fn handle(&self, line: &str) -> Option<Value> {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return Some(error(Value::Null, -32700, "parse error"));
        };
        // Notifications have no id and get no answer.
        let id = message.get("id")?.clone();
        let params = &message["params"];
        let result = match message["method"].as_str() {
            Some("initialize") => json!({
                "protocolVersion": params["protocolVersion"].as_str().unwrap_or(PROTOCOL_VERSION),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION") }
            }),
            Some("ping") => json!({}),
            Some("tools/list") => json!({ "tools": tool_list() }),
            Some("tools/call") => {
                let name = params["name"].as_str().unwrap_or_default();
                let (text, is_error) = match self.call(name, &params["arguments"]) {
                    Ok(value) => (value.to_string(), false),
                    Err(message) => (message, true),
                };
                json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
            }
            _ => return Some(error(id, -32601, "method not found")),
        };
        Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }

    fn call(&self, name: &str, arguments: &Value) -> Result<Value, String> {
        match name {
            "get_status" => self.status(),
            "list_apps" => self.apps(),
            "get_app_details" => {
                self.app_details(arguments["package"].as_str().unwrap_or_default())
            }
            "get_history" => self.recent_history(),
            "propose_action" => self.propose(arguments),
            _ => Err("unknown tool".into()),
        }
    }

    fn status(&self) -> Result<Value, String> {
        let (adb, settings) = (self.open)().map_err(describe)?;
        let status = adb.status().map_err(describe)?;
        // A scale that was never set works like 1.
        let animation = self.cleaner(&adb, &settings).animation().ok();
        let animation = animation.map(|values| values.map(|v| v.unwrap_or(1.0)));
        Ok(json!({ "status": status, "animationScales": animation }))
    }

    fn apps(&self) -> Result<Value, String> {
        let (adb, settings) = (self.open)().map_err(describe)?;
        let list = adb.apps(&settings).map_err(describe)?;
        let memory = adb.app_memory().ok();
        let (details, rest): (Vec<_>, Vec<_>) =
            list.apps.iter().partition(|app| is_interesting(app, memory.as_ref()));
        let details: Vec<_> = details.iter().map(|app| app_json(app, memory.as_ref())).collect();
        let rest: Vec<_> = rest.iter().map(|app| &app.package).collect();
        Ok(json!({ "readAtMs": list.read_at_ms, "apps": details, "smallProtectedApps": rest }))
    }

    fn app_details(&self, package: &str) -> Result<Value, String> {
        if !is_valid_package_name(package) {
            return Err("invalid package name".into());
        }
        let (adb, settings) = (self.open)().map_err(describe)?;
        let list = adb.apps(&settings).map_err(describe)?;
        let app = list.apps.iter().find(|a| a.package == package).ok_or("not installed")?;
        let history = self.history.read().map_err(|_| "history could not be read")?;
        let records: Vec<_> = history
            .records
            .iter()
            .filter(|r| r.started.action.package().is_some_and(|p| p.as_str() == package))
            .collect();
        Ok(json!({ "app": app_json(app, adb.app_memory().ok().as_ref()), "history": records }))
    }

    fn recent_history(&self) -> Result<Value, String> {
        let list = self.history.read().map_err(|_| "history could not be read")?;
        let skip = list.records.len().saturating_sub(HISTORY_LIMIT);
        Ok(json!({ "oldestFirst": &list.records[skip..] }))
    }

    fn propose(&self, arguments: &Value) -> Result<Value, String> {
        let proposal = proposal::parse(arguments)?;
        let (adb, settings) = (self.open)().map_err(describe)?;
        self.cleaner(&adb, &settings).check(&proposal.action).map_err(|refusal| {
            let reason = match refusal {
                Refusal::InUse => json!(MARKED_AS_USED),
                other => json!(other),
            };
            format!("refused by the safety rules, no card was shown: {reason}")
        })?;
        Ok(json!("The card is shown. Nothing has run. The user decides."))
    }

    fn cleaner<'b>(&'b self, adb: &'b Adb<R>, settings: &'b Settings) -> Cleaner<'b, R> {
        Cleaner::new(adb, settings, self.history, &|_| {})
    }
}

/// The box has far more than a hundred packages. Small protected ones that are
/// not running are only named, so that the answer stays short enough.
fn is_interesting(app: &App, memory: Option<&AppMemory>) -> bool {
    const LARGE_BYTES: u64 = 20 * 1024 * 1024;
    let size = app.storage.map_or(0, |s| s.app_bytes + s.data_bytes + s.cache_bytes);
    app.disable_block.is_none()
        || app.in_use
        || app.enabled == Some(false)
        || size >= LARGE_BYTES
        || memory.is_some_and(|m| m.bytes.contains_key(&app.package))
}

fn app_json(app: &App, memory: Option<&AppMemory>) -> Value {
    json!({
        "package": app.package,
        "name": app.name,
        "system": app.system,
        "enabled": app.enabled,
        "storage": app.storage,
        // Null means that no process was seen or that RAM could not be read.
        "ramBytes": memory.and_then(|m| m.bytes.get(&app.package)),
        "markedAsUsed": app.in_use,
        "disableBlock": app.disable_block,
        "uninstallBlock": app.uninstall_block,
    })
}

fn describe(error: AdbError) -> String {
    match error {
        AdbError::Missing => "adb was not found on this computer",
        AdbError::Timeout => "the box did not answer in time",
        AdbError::Unauthorized => "the connection must be accepted on the TV first",
        AdbError::Disconnected => "the box is not connected",
        AdbError::Failed => "the box could not be read",
    }
    .into()
}

fn error(id: Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn tool_list() -> Value {
    let read = |name: &str, description: &str, properties: Value, required: Value| {
        json!({
            "name": name,
            "description": description,
            "inputSchema": {
                "type": "object",
                "properties": properties,
                "required": required,
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true }
        })
    };
    json!([
        read(
            "get_status",
            "RAM, swap, storage and animation scales (1 is normal speed, 0.5 is fast, 0 is off) of the box, read now.",
            json!({}),
            json!([])
        ),
        read(
            "list_apps",
            "All installed apps with storage, RAM, state and whether the safety rules or the household block changing them. enabled means that the app may run, not that it is running. ramBytes is null when no process was seen or RAM could not be read. markedAsUsed is the switch \"Kullanıyoruz\" (\"We use this\" in English) that the user sets by hand to protect an app, it does not mean that the app is running. App sizes are cached by the box and can be old. smallProtectedApps are under 20 MB or of unknown size, not running and cannot be changed. Can take a minute.",
            json!({}),
            json!([])
        ),
        read(
            "get_app_details",
            "One installed app and what was done to it before.",
            json!({ "package": { "type": "string" } }),
            json!(["package"])
        ),
        read(
            "get_history",
            "What this program did to the box, with before and after numbers.",
            json!({}),
            json!([])
        ),
        {
            "name": "propose_action",
            "description": "Shows the user a card with one suggested action. It never runs the action. Returns an error when the safety rules forbid it.",
            "inputSchema": proposal::input_schema(),
            "annotations": { "readOnlyHint": true }
        }
    ])
}
