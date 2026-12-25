//! The assistant's tools, against the simulated box.

mod common;

use boxbroom_core::adb::{Adb, Target};
use boxbroom_core::history::History;
use boxbroom_core::mcp::{Server, TOOLS};
use common::*;
use serde_json::{json, Value};

fn talk(bench: &Bench, messages: &[Value]) -> Vec<Value> {
    let input: String = messages.iter().map(|m| format!("{m}\n")).collect();
    let open = || {
        let target = Target::new("192.0.2.10", 5555).unwrap();
        Ok((Adb::new(&bench.device, target), bench.settings.clone()))
    };
    let history = History::new(bench.path());
    let mut output = Vec::new();
    Server::new(&open, &history).serve(input.as_bytes(), &mut output).unwrap();
    let output = String::from_utf8(output).unwrap();
    output.lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

/// Returns the text and whether it is an error.
fn call(bench: &Bench, name: &str, arguments: Value) -> (String, bool) {
    let message = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                          "params": { "name": name, "arguments": arguments } });
    let result = &talk(bench, &[message])[0]["result"];
    let text = result["content"][0]["text"].as_str().unwrap().to_string();
    (text, result["isError"].as_bool().unwrap())
}

fn proposal(action: &str, package: Option<&str>) -> Value {
    let mut value = json!({ "action": action, "reason": "a", "expected_effect": "b",
                            "risk": "low", "risk_note": "c" });
    if let Some(package) = package {
        value["package"] = json!(package);
    }
    value
}

#[test]
fn handshake_and_tool_list() {
    let replies = talk(
        &Bench::new(),
        &[
            json!({ "jsonrpc": "2.0", "id": "a", "method": "server/discover" }),
            json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize",
                    "params": { "protocolVersion": "2025-11-25" } }),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
        ],
    );
    assert_eq!(replies.len(), 3);
    assert_eq!(replies[0]["error"]["code"], -32601);
    assert_eq!(replies[1]["result"]["protocolVersion"], "2025-11-25");
    let tools = replies[2]["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, TOOLS);
}

#[test]
fn no_tool_changes_the_box_or_the_history() {
    let bench = Bench::new();
    for name in TOOLS {
        call(&bench, name, json!({ "package": GAME }));
    }
    for (action, package) in [
        ("clear_caches", None),
        ("reboot", None),
        ("disable_app", Some(GAME)),
        ("uninstall", Some(GAME)),
    ] {
        let (text, is_error) = call(&bench, "propose_action", proposal(action, package));
        assert!(!is_error, "{action}: {text}");
    }
    assert!(call(&bench, "run_action", json!({})).1);
    assert!(bench.state().changes.is_empty());
    assert!(!bench.path().exists());
}

#[test]
fn proposals_follow_the_safety_rules() {
    let bench = Bench::new();
    for (package, reason) in [
        ("com.android.systemui", "protected"),
        ("com.vendor.mystery", "unknownSystem"),
        ("com.wbd.stream", "Kullanıyoruz"),
        ("com.example.gone", "notInstalled"),
    ] {
        let (text, is_error) =
            call(&bench, "propose_action", proposal("disable_app", Some(package)));
        assert!(is_error && text.contains(reason), "{package}: {text}");
    }
}

#[test]
fn app_details_show_state_and_limits() {
    let bench = Bench::new();
    let (text, _) = call(&bench, "get_app_details", json!({ "package": "com.wbd.stream" }));
    let details: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(details["app"]["markedAsUsed"], true);
    assert_eq!(details["app"]["enabled"], true);
    assert!(call(&bench, "get_app_details", json!({ "package": "com.a;ls" })).1);
}

#[test]
fn a_long_app_list_stays_short_and_complete() {
    let bench = Bench::new();
    let names: Vec<String> = (0..250).map(|i| format!("com.vendor.part{i}")).collect();
    bench.state().system.extend(names.iter().cloned());
    let (text, is_error) = call(&bench, "list_apps", json!({}));
    assert!(!is_error && text.len() < 15_000, "{}", text.len());
    let list: Value = serde_json::from_str(&text).unwrap();
    let rest = list["smallProtectedApps"].as_array().unwrap();
    assert!(names.iter().all(|n| rest.contains(&json!(n))));
    let apps = list["apps"].as_array().unwrap();
    assert!(apps.iter().any(|a| a["package"] == GAME));
}
