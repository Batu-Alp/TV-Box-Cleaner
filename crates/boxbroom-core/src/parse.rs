//! Parsers for adb output. They return `None` or skip a line instead of guessing.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::apps::is_valid_package_name;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceState {
    Connected,
    Unauthorized,
    Offline,
}

/// Finds one device in `adb devices`.
pub fn device_state(text: &str, serial: &str) -> Option<DeviceState> {
    text.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        if fields.next()? != serial {
            return None;
        }
        Some(match fields.next()? {
            "device" => DeviceState::Connected,
            "unauthorized" | "authorizing" => DeviceState::Unauthorized,
            _ => DeviceState::Offline,
        })
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Memory {
    pub ram: Option<Usage>,
    pub swap: Option<Usage>,
}

/// Parses `/proc/meminfo`. Free RAM is `MemAvailable`, which includes memory
/// that Android can take back at once.
pub fn meminfo(text: &str) -> Memory {
    let bytes = |key: &str| {
        text.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.trim() != key {
                return None;
            }
            let kb: u64 = value.trim().strip_suffix("kB")?.trim().parse().ok()?;
            kb.checked_mul(1024)
        })
    };
    let usage = |total: Option<u64>, free: Option<u64>| {
        let (total_bytes, free_bytes) = (total?, free?);
        Some(Usage { total_bytes, free_bytes, used_bytes: total_bytes.checked_sub(free_bytes)? })
    };
    Memory {
        ram: usage(bytes("MemTotal"), bytes("MemAvailable")).filter(|u| u.total_bytes > 0),
        swap: usage(bytes("SwapTotal"), bytes("SwapFree")),
    }
}

/// Parses `df -k /data`. Used and free do not add up to the total, because the
/// file system keeps a reserve.
pub fn data_usage(text: &str) -> Option<Usage> {
    let mut lines = text.lines().skip_while(|l| !l.starts_with("Filesystem"));
    lines.next()?;
    // A long device name can push the numbers to the next line.
    let rest = lines.collect::<Vec<_>>().join(" ");
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let kb = |index: usize| fields.get(index)?.parse::<u64>().ok()?.checked_mul(1024);
    fields.get(4)?.strip_suffix('%')?;
    Some(Usage { total_bytes: kb(1).filter(|t| *t > 0)?, used_bytes: kb(2)?, free_bytes: kb(3)? })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStorage {
    pub app_bytes: u64,
    /// Without the cache.
    pub data_bytes: u64,
    pub cache_bytes: u64,
}

/// Parses the per-app part of `dumpsys diskstats`. The box caches these numbers,
/// so they can be old.
pub fn diskstats(text: &str) -> Option<BTreeMap<String, AppStorage>> {
    let value = |key: &str| text.lines().find_map(|l| l.trim().strip_prefix(key));
    let sizes = |key: &str| serde_json::from_str::<Vec<i64>>(value(key)?.trim()).ok();
    let names: Vec<String> = serde_json::from_str(value("Package Names:")?.trim()).ok()?;
    let app = sizes("App Sizes:")?;
    let data = sizes("App Data Sizes:")?;
    let cache = sizes("Cache Sizes:")?;
    // The lists only make sense together.
    if [app.len(), data.len(), cache.len()].iter().any(|n| *n != names.len()) {
        return None;
    }
    let mut result = BTreeMap::new();
    for (index, name) in names.into_iter().enumerate() {
        let size = |list: &[i64]| u64::try_from(list[index]).ok();
        if let (Some(app_bytes), Some(data_bytes), Some(cache_bytes)) =
            (size(&app), size(&data), size(&cache))
        {
            // Android counts the cache as part of the data.
            let data_bytes = data_bytes.saturating_sub(cache_bytes);
            result.insert(name, AppStorage { app_bytes, data_bytes, cache_bytes });
        }
    }
    Some(result)
}

/// Parses `pm list packages`.
pub fn packages(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("package:"))
        .filter(|name| is_valid_package_name(name))
        .map(str::to_string)
        .collect()
}

/// Finds the packages in component names such as `com.app/.Activity`.
pub fn component_packages(text: &str) -> BTreeSet<String> {
    text.split_whitespace()
        .filter_map(|word| word.split_once('/'))
        .map(|(package, _)| package)
        .filter(|name| is_valid_package_name(name))
        .map(str::to_string)
        .collect()
}

/// The keyboard and home screen in use, or `None` when the box did not name
/// them clearly.
pub fn active_roles(keyboard: &str, home: &str) -> Option<BTreeSet<String>> {
    let mut roles = component_packages(home);
    // `android` is the "choose an app" screen, not a home screen.
    roles.remove("android");
    if roles.is_empty() {
        return None;
    }
    let keyboards = component_packages(keyboard);
    if keyboards.is_empty() && !matches!(keyboard.trim(), "" | "null") {
        return None;
    }
    roles.extend(keyboards);
    Some(roles)
}

/// Reads one animation scale. The outer `None` means unreadable, the inner one
/// that the setting was never changed.
pub fn animation_scale(text: &str) -> Option<Option<f64>> {
    match text.trim() {
        "null" => Some(None),
        value => value.parse().ok().filter(|v| is_valid_animation_scale(*v)).map(Some),
    }
}

pub fn is_valid_animation_scale(value: f64) -> bool {
    (0.0..=10.0).contains(&value)
}

/// Parses "Total PSS by process" from `dumpsys meminfo` and adds up the
/// processes of each app. `com.app:player` belongs to `com.app`.
pub fn process_memory(text: &str) -> Option<BTreeMap<String, u64>> {
    let mut lines = text.lines().skip_while(|l| l.trim() != "Total PSS by process:");
    lines.next()?;
    let mut result = BTreeMap::new();
    for line in lines.take_while(|l| !l.trim().is_empty()) {
        let Some((size, process)) = line.trim().split_once("K: ") else {
            continue;
        };
        let Ok(kb) = size.replace(',', "").parse::<u64>() else {
            continue;
        };
        let Some((name, _)) = process.split_once(" (pid ") else {
            continue;
        };
        let package = name.split(':').next().unwrap_or(name);
        *result.entry(package.to_string()).or_insert(0) += kb * 1024;
    }
    (!result.is_empty()).then_some(result)
}
