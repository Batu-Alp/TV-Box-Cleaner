//! Which apps may be disabled or uninstalled. The answer is "no" by default.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::apps::IN_USE_BY_DEFAULT;

/// Never touched, together with everything below them (`com.x` covers `com.x.y`).
const PROTECTED: &[&str] = &[
    // Android core, System UI and settings
    "android",
    "com.android.certinstaller",
    "com.android.keychain",
    "com.android.location.fused",
    "com.android.settings",
    "com.android.shell",
    "com.android.systemui",
    "com.android.tv.settings",
    "com.google.android.ext.services",
    "com.google.android.ext.shared",
    "com.google.android.gsf",
    "com.google.android.modulemetadata",
    // Launcher
    "com.google.android.apps.tv.launcherx",
    "com.google.android.tvlauncher",
    // Google Play services, Play Store, WebView
    "com.android.vending",
    "com.android.webview",
    "com.google.android.gms",
    "com.google.android.webview",
    // Permissions and installing
    "com.android.packageinstaller",
    "com.android.permissioncontroller",
    "com.google.android.packageinstaller",
    "com.google.android.permissioncontroller",
    // Keyboard, Bluetooth, remote
    "com.android.bluetooth",
    "com.android.inputmethod",
    "com.google.android.inputmethod",
    "com.google.android.tv.remote",
    // Networking
    "com.android.captiveportallogin",
    "com.android.networkstack",
    "com.android.vpndialogs",
    "com.android.wifi",
    "com.google.android.captiveportallogin",
    "com.google.android.networkstack",
    // Media and other providers
    "com.android.providers",
    "com.google.android.providers",
    // Droidlogic and Xiaomi system services, including the system updater
    "com.droidlogic",
    "com.miui",
    "com.mitv",
    "com.xiaomi",
];

/// The only system apps that may be disabled. They win over `PROTECTED`.
const DISABLE_ALLOWED: &[&str] = &[
    "com.google.android.feedback",
    "com.google.android.play.games",
    "com.google.android.videos",
    "com.google.android.youtube.tvmusic",
    "com.mitv.tvhome.atv",
    "com.mitv.tvhome.mitvplus",
    "com.mitv.tvhome.oemtab",
    "com.miui.tv.analytics",
    "com.xiaomi.statistic",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Block {
    Protected,
    /// A system app that nobody has checked yet.
    UnknownSystem,
    /// The keyboard or home screen the box uses right now.
    ActiveRole,
    /// The box did not tell which keyboard and home screen it uses.
    Unverified,
    NotInstalled,
    NotUserInstalled,
}

/// The installed apps as the box reports them.
#[derive(Debug, Clone, Default)]
pub struct Inventory {
    pub system: BTreeSet<String>,
    pub user: BTreeSet<String>,
    pub disabled: Option<BTreeSet<String>>,
    /// Current keyboard and home screen, or `None` when unreadable.
    pub roles: Option<BTreeSet<String>>,
}

impl Inventory {
    pub fn is_installed(&self, package: &str) -> bool {
        self.system.contains(package) || self.user.contains(package)
    }
}

fn is_listed(list: &[&str], package: &str) -> bool {
    list.iter().any(|entry| {
        package.strip_prefix(entry).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    })
}

pub fn disable_block(package: &str, inventory: &Inventory) -> Option<Block> {
    if !inventory.is_installed(package) {
        return Some(Block::NotInstalled);
    }
    match &inventory.roles {
        None => return Some(Block::Unverified),
        Some(roles) if roles.contains(package) => return Some(Block::ActiveRole),
        Some(_) => {}
    }
    // Streaming apps can ship with the box, but they are safe to disable.
    if DISABLE_ALLOWED.contains(&package) || IN_USE_BY_DEFAULT.contains(&package) {
        return None;
    }
    if is_listed(PROTECTED, package) {
        return Some(Block::Protected);
    }
    (!inventory.user.contains(package) || inventory.system.contains(package))
        .then_some(Block::UnknownSystem)
}

pub fn uninstall_block(package: &str, inventory: &Inventory) -> Option<Block> {
    disable_block(package, inventory).or_else(|| {
        (inventory.system.contains(package) || !inventory.user.contains(package))
            .then_some(Block::NotUserInstalled)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    fn inventory(system: &[&str], user: &[&str]) -> Inventory {
        Inventory {
            system: set(system),
            user: set(user),
            disabled: Some(set(&[])),
            roles: Some(set(&["com.example.keyboard"])),
        }
    }

    #[test]
    fn every_protected_group_is_blocked() {
        let names = [
            "android",
            "com.android.systemui",
            "com.android.tv.settings",
            "com.google.android.tvlauncher",
            "com.google.android.gms",
            "com.android.vending",
            "com.google.android.webview",
            "com.android.permissioncontroller",
            "com.google.android.packageinstaller",
            "com.google.android.inputmethod.latin",
            "com.android.bluetooth",
            "com.google.android.tv.remote.service",
            "com.google.android.networkstack.tethering",
            "com.android.providers.media",
            "com.droidlogic.tvinput",
            "com.xiaomi.mitv.updateservice",
            "com.mitv.something",
        ];
        for name in names {
            // Also when the package claims to be a user app.
            for inventory in [inventory(&[name], &[]), inventory(&[], &[name])] {
                assert_eq!(disable_block(name, &inventory), Some(Block::Protected), "{name}");
                assert_eq!(uninstall_block(name, &inventory), Some(Block::Protected), "{name}");
            }
        }
    }

    #[test]
    fn protection_matches_whole_name_parts() {
        let inventory = inventory(&[], &["com.xiaomifan.app"]);
        assert_eq!(disable_block("com.xiaomifan.app", &inventory), None);
    }

    #[test]
    fn unknown_system_apps_are_blocked_by_default() {
        let inventory = inventory(&["com.vendor.mystery"], &[]);
        assert_eq!(disable_block("com.vendor.mystery", &inventory), Some(Block::UnknownSystem));
    }

    #[test]
    fn checked_system_apps_can_be_disabled_but_not_uninstalled() {
        for name in DISABLE_ALLOWED {
            let inventory = inventory(&[name], &[]);
            assert_eq!(disable_block(name, &inventory), None, "{name}");
            assert_eq!(uninstall_block(name, &inventory), Some(Block::NotUserInstalled), "{name}");
        }
    }

    #[test]
    fn user_apps_are_allowed_unless_missing_or_active() {
        let inventory = inventory(&[], &["com.example.game", "com.example.keyboard"]);
        assert_eq!(uninstall_block("com.example.game", &inventory), None);
        assert_eq!(disable_block("com.example.keyboard", &inventory), Some(Block::ActiveRole));
        assert_eq!(disable_block("com.example.gone", &inventory), Some(Block::NotInstalled));
        let unread = Inventory { roles: None, ..inventory };
        assert_eq!(disable_block("com.example.game", &unread), Some(Block::Unverified));
    }
}
