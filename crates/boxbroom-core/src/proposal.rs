//! What the assistant may suggest. A proposal never runs by itself.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::action::Action;
use crate::apps::Package;
use crate::names::display_name;

const MAX_TEXT: usize = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Risk {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub action: Action,
    pub app_name: Option<String>,
    pub reason: String,
    pub expected_effect: String,
    pub risk: Risk,
    pub risk_note: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    ClearCaches,
    DisableApp,
    EnableApp,
    SetAnimation,
    Reboot,
    Uninstall,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Animation {
    Off,
    Fast,
    Normal,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    action: Kind,
    package: Option<String>,
    animation: Option<Animation>,
    reason: String,
    expected_effect: String,
    risk: Risk,
    risk_note: String,
}

pub fn input_schema() -> Value {
    let text = |description: &str| json!({ "type": "string", "maxLength": MAX_TEXT, "description": description });
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["action", "reason", "expected_effect", "risk", "risk_note"],
        "properties": {
            "action": {
                "type": "string",
                "enum": ["clear_caches", "disable_app", "enable_app", "set_animation", "reboot", "uninstall"]
            },
            "package": {
                "type": "string",
                "description": "Package name. Required for disable_app, enable_app and uninstall, not allowed otherwise."
            },
            "animation": {
                "type": "string",
                "enum": ["off", "fast", "normal"],
                "description": "Required for set_animation, not allowed otherwise."
            },
            "reason": text("Why this helps, in plain words and in the language of your answers."),
            "expected_effect": text("What will change and roughly how much, in plain words and in the language of your answers."),
            "risk": { "type": "string", "enum": ["low", "medium", "high"] },
            "risk_note": text("What could go wrong and whether it can be undone, in plain words and in the language of your answers.")
        }
    })
}

/// Turns tool input into a proposal. The error is written for the assistant.
pub fn parse(input: &Value) -> Result<Proposal, String> {
    let input: Input = serde_json::from_value(input.clone()).map_err(|e| e.to_string())?;
    let action = match (input.action, input.package, input.animation) {
        (Kind::ClearCaches, None, None) => Action::ClearCaches,
        (Kind::Reboot, None, None) => Action::Reboot,
        (Kind::SetAnimation, None, Some(animation)) => {
            let scale = match animation {
                Animation::Off => 0.0,
                Animation::Fast => 0.5,
                Animation::Normal => 1.0,
            };
            Action::SetAnimation { values: [Some(scale); 3] }
        }
        (kind, Some(name), None) => {
            let package = Package::parse(&name).ok_or("invalid package name")?;
            match kind {
                Kind::DisableApp => Action::DisableApp { package },
                Kind::EnableApp => Action::EnableApp { package },
                Kind::Uninstall => Action::Uninstall { package },
                _ => return Err("package is not allowed for this action".into()),
            }
        }
        _ => return Err("package or animation is missing or not allowed for this action".into()),
    };
    let text = |value: String| {
        let value = value.trim().to_string();
        if value.is_empty() || value.chars().count() > MAX_TEXT {
            return Err(format!("texts must have 1 to {MAX_TEXT} characters"));
        }
        Ok(value)
    };
    Ok(Proposal {
        app_name: action.package().map(|p| display_name(p.as_str()).to_string()),
        action,
        reason: text(input.reason)?,
        expected_effect: text(input.expected_effect)?,
        risk: input.risk,
        risk_note: text(input.risk_note)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(extra: Value) -> Value {
        let mut value = json!({
            "reason": "a", "expected_effect": "b", "risk": "low", "risk_note": "c"
        });
        value.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        value
    }

    #[test]
    fn known_actions_are_accepted() {
        let game = input(json!({ "action": "disable_app", "package": "com.example.game" }));
        assert_eq!(parse(&game).unwrap().app_name.as_deref(), Some("com.example.game"));
        let fast = input(json!({ "action": "set_animation", "animation": "fast" }));
        assert_eq!(parse(&fast).unwrap().action, Action::SetAnimation { values: [Some(0.5); 3] });
        assert_eq!(parse(&input(json!({ "action": "reboot" }))).unwrap().action, Action::Reboot);
    }

    #[test]
    fn anything_else_is_rejected() {
        for bad in [
            json!({ "action": "shell", "command": "ls" }),
            json!({ "action": "keep_enabled", "package": "com.a.b" }),
            json!({ "action": "clear_caches", "command": "ls" }),
            json!({ "action": "clear_caches", "package": "com.a.b" }),
            json!({ "action": "disable_app" }),
            json!({ "action": "disable_app", "package": "com.a;reboot" }),
            json!({ "action": "set_animation" }),
            json!({ "action": "reboot", "reason": " " }),
            json!({ "action": "reboot", "reason": "x".repeat(MAX_TEXT + 1) }),
        ] {
            assert!(parse(&input(bad.clone())).is_err(), "{bad}");
        }
    }
}
