//! A simulated box that remembers changes.
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::Duration;

use boxbroom_core::action::{Action, Confirmation};
use boxbroom_core::adb::*;
use boxbroom_core::apps::Package;
use boxbroom_core::cleaner::{Cleaner, Refusal};
use boxbroom_core::history::{History, HistoryList, Outcome};
use boxbroom_core::settings::Settings;

pub const ANALYTICS: &str = "com.miui.tv.analytics";
pub const GAME: &str = "com.example.game";

pub struct State {
    pub model: &'static str,
    pub system: BTreeSet<String>,
    pub user: BTreeSet<String>,
    pub disabled: BTreeSet<String>,
    pub animation: [String; 3],
    pub boot_count: u32,
    /// How often the old count is still seen after a reboot was sent.
    pub slow_shutdown: u32,
    pub rebooting: bool,
    pub home: &'static str,
    pub free_kb: u64,
    /// Commands the box ignores while claiming success.
    pub ignores_changes: bool,
    /// The connection drops after the next change.
    pub dies_after_change: bool,
    pub dead: bool,
    pub sync_fails: bool,
    /// Apps the box enables again while it reboots.
    pub returns_on_reboot: Vec<String>,
    pub changes: Vec<String>,
}

pub struct FakeBox(pub Mutex<State>);

pub fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| n.to_string()).collect()
}

pub fn list(names: &BTreeSet<String>) -> String {
    names.iter().map(|n| format!("package:{n}\n")).collect()
}

impl Runner for &FakeBox {
    fn run(&self, args: &[String], _: Duration) -> Result<Output, AdbError> {
        let mut s = self.0.lock().unwrap();
        let ok = |text: String| Ok(Output { success: true, stdout: text, stderr: String::new() });
        let command = args.join(" ").replace("-s 192.0.2.10:5555 ", "");
        let command = command.trim_start_matches("shell ");
        match command {
            "start-server" | "connect 192.0.2.10:5555" | "disconnect 192.0.2.10:5555" => {
                return ok(String::new())
            }
            "devices" => return ok("192.0.2.10:5555\tdevice\n".into()),
            _ if s.dead => return Err(AdbError::Disconnected),
            _ => {}
        }
        let animation = |key: &str| match key {
            "window_animation_scale" => 0,
            "transition_animation_scale" => 1,
            "animator_duration_scale" => 2,
            other => panic!("unexpected setting {other}"),
        };
        let words: Vec<&str> = command.split(' ').collect();
        match words.as_slice() {
            ["getprop", "ro.product.model"] => return ok(s.model.into()),
            ["getprop", "ro.build.version.release"] => return ok("11".into()),
            ["getprop", "sys.boot_completed"] => return ok("1\n".into()),
            ["cat", "/proc/meminfo"] => return ok(include_str!("../fixtures/meminfo.txt").into()),
            ["dumpsys", "diskstats"] => return ok(include_str!("../fixtures/diskstats.txt").into()),
            ["dumpsys", "meminfo"] => {
                return ok(include_str!("../fixtures/dumpsys_meminfo.txt").into())
            }
            ["df", ..] => {
                let free = s.free_kb;
                return ok(format!("Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/x 4000000 1 {free} 1% /data\n"));
            }
            ["pm", "list", .., "-s"] => return ok(list(&s.system)),
            ["pm", "list", .., "-3"] => return ok(list(&s.user)),
            ["pm", "list", .., "-d"] => return ok(list(&s.disabled)),
            ["settings", "get", "secure", _] => return ok("com.example.keyboard/.Ime\n".into()),
            ["settings", "get", "global", "boot_count"] => {
                if s.rebooting && s.slow_shutdown > 0 {
                    s.slow_shutdown -= 1;
                } else if s.rebooting {
                    s.rebooting = false;
                    s.boot_count += 1;
                }
                return ok(s.boot_count.to_string());
            }
            ["settings", "get", "global", key] => return ok(s.animation[animation(key)].clone()),
            ["cmd", "package", "resolve-activity", ..] => return ok(s.home.into()),
            _ => {}
        }
        s.changes.push(command.to_string());
        if s.dies_after_change {
            s.dead = true;
        }
        if s.ignores_changes {
            return ok("Success".into());
        }
        match words.as_slice() {
            ["pm", "trim-caches", "4G"] => s.free_kb += 762_880,
            ["pm", "disable-user", "--user", "0", app] => {
                s.disabled.insert(app.to_string());
            }
            ["pm", "enable", "--user", "0", app] => {
                s.disabled.remove(*app);
            }
            ["pm", "uninstall", app] => {
                s.user.remove(*app);
            }
            ["settings", "put", "global", key, value] => {
                s.animation[animation(key)] = value.to_string()
            }
            ["settings", "delete", "global", key] => s.animation[animation(key)] = "null".into(),
            ["sync"] => {
                let success = !s.sync_fails;
                return Ok(Output { success, ..Output::default() });
            }
            ["reboot"] => {
                s.rebooting = true;
                for app in std::mem::take(&mut s.returns_on_reboot) {
                    s.disabled.remove(&app);
                }
            }
            other => panic!("unexpected command {other:?}"),
        }
        ok("Success".into())
    }
}

pub struct Bench {
    pub device: FakeBox,
    pub settings: Settings,
    pub folder: tempfile::TempDir,
    pub waits: RefCell<Vec<Duration>>,
}

impl Bench {
    pub fn new() -> Self {
        let state = State {
            model: "MiTV-AFKR0\n",
            system: set(&["android", "com.android.systemui", "com.vendor.mystery", ANALYTICS]),
            user: set(&[GAME, "com.wbd.stream", "com.example.keyboard", "com.example.home"]),
            disabled: set(&[]),
            animation: ["1.0".into(), "null".into(), "1".into()],
            boot_count: 7,
            slow_shutdown: 0,
            rebooting: false,
            home: "com.example.home/.Main\n",
            free_kb: 1_000_000,
            ignores_changes: false,
            dies_after_change: false,
            dead: false,
            sync_fails: false,
            returns_on_reboot: Vec::new(),
            changes: Vec::new(),
        };
        Self {
            device: FakeBox(Mutex::new(state)),
            settings: Settings::default(),
            folder: tempfile::tempdir().unwrap(),
            waits: RefCell::default(),
        }
    }

    pub fn path(&self) -> std::path::PathBuf {
        self.folder.path().join("history.jsonl")
    }

    pub fn with<T>(&self, work: impl FnOnce(&Cleaner<&FakeBox>) -> T) -> T {
        let adb = Adb::new(&self.device, Target::new("192.0.2.10", 5555).unwrap());
        let history = History::new(self.path());
        let sleep = |time| self.waits.borrow_mut().push(time);
        work(&Cleaner::new(&adb, &self.settings, &history, &sleep))
    }

    pub fn run(&self, action: Action) -> Result<boxbroom_core::history::Record, Refusal> {
        self.with(|c| c.run(action, None))
    }

    pub fn outcome(&self, action: Action) -> Outcome {
        self.run(action).unwrap().finished.unwrap().outcome
    }

    pub fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.device.0.lock().unwrap()
    }

    pub fn history(&self) -> HistoryList {
        History::new(self.path()).read().unwrap()
    }

    /// The action was refused before anything happened or was recorded.
    pub fn assert_refused(&self, action: Action, expected: Refusal) {
        assert_eq!(self.run(action.clone()), Err(expected), "{action:?}");
        assert!(self.state().changes.is_empty(), "{action:?}");
        assert!(self.history().records.is_empty(), "{action:?}");
    }
}

pub fn pkg(name: &str) -> Package {
    Package::parse(name).unwrap()
}
pub fn disable(name: &str) -> Action {
    Action::DisableApp { package: pkg(name) }
}
pub fn enable(name: &str) -> Action {
    Action::EnableApp { package: pkg(name) }
}
pub fn uninstall(name: &str) -> (Action, Option<Confirmation>) {
    let confirmation = Confirmation::UninstallAndLoseData { package: pkg(name) };
    (Action::Uninstall { package: pkg(name) }, Some(confirmation))
}
