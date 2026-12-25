//! Every safety rule, checked against a simulated box.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fs;
use std::sync::Mutex;
use std::time::Duration;

use boxbroom_core::action::{Action, Confirmation};
use boxbroom_core::adb::*;
use boxbroom_core::apps::Package;
use boxbroom_core::cleaner::{Cleaner, Refusal};
use boxbroom_core::history::{History, HistoryList, Outcome};
use boxbroom_core::policy::Block;
use boxbroom_core::settings::Settings;

const ANALYTICS: &str = "com.miui.tv.analytics";
const GAME: &str = "com.example.game";

struct State {
    model: &'static str,
    system: BTreeSet<String>,
    user: BTreeSet<String>,
    disabled: BTreeSet<String>,
    animation: [String; 3],
    boot_count: u32,
    /// How often the old count is still seen after a reboot was sent.
    slow_shutdown: u32,
    rebooting: bool,
    home: &'static str,
    free_kb: u64,
    /// Commands the box ignores while claiming success.
    ignores_changes: bool,
    /// The connection drops after the next change.
    dies_after_change: bool,
    dead: bool,
    sync_fails: bool,
    /// Apps the box enables again while it reboots.
    returns_on_reboot: Vec<String>,
    changes: Vec<String>,
}

struct FakeBox(Mutex<State>);

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| n.to_string()).collect()
}

fn list(names: &BTreeSet<String>) -> String {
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
            ["cat", "/proc/meminfo"] => return ok(include_str!("fixtures/meminfo.txt").into()),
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

struct Bench {
    device: FakeBox,
    settings: Settings,
    folder: tempfile::TempDir,
    waits: RefCell<Vec<Duration>>,
}

impl Bench {
    fn new() -> Self {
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

    fn path(&self) -> std::path::PathBuf {
        self.folder.path().join("history.jsonl")
    }

    fn with<T>(&self, work: impl FnOnce(&Cleaner<&FakeBox>) -> T) -> T {
        let adb = Adb::new(&self.device, Target::new("192.0.2.10", 5555).unwrap());
        let history = History::new(self.path());
        let sleep = |time| self.waits.borrow_mut().push(time);
        work(&Cleaner::new(&adb, &self.settings, &history, &sleep))
    }

    fn run(&self, action: Action) -> Result<boxbroom_core::history::Record, Refusal> {
        self.with(|c| c.run(action, None))
    }

    fn outcome(&self, action: Action) -> Outcome {
        self.run(action).unwrap().finished.unwrap().outcome
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.device.0.lock().unwrap()
    }

    fn history(&self) -> HistoryList {
        History::new(self.path()).read().unwrap()
    }

    /// The action was refused before anything happened or was recorded.
    fn assert_refused(&self, action: Action, expected: Refusal) {
        assert_eq!(self.run(action.clone()), Err(expected), "{action:?}");
        assert!(self.state().changes.is_empty(), "{action:?}");
        assert!(self.history().records.is_empty(), "{action:?}");
    }
}

fn pkg(name: &str) -> Package {
    Package::parse(name).unwrap()
}
fn disable(name: &str) -> Action {
    Action::DisableApp { package: pkg(name) }
}
fn enable(name: &str) -> Action {
    Action::EnableApp { package: pkg(name) }
}
fn uninstall(name: &str) -> (Action, Option<Confirmation>) {
    let confirmation = Confirmation::UninstallAndLoseData { package: pkg(name) };
    (Action::Uninstall { package: pkg(name) }, Some(confirmation))
}

#[test]
fn protected_unknown_active_and_missing_apps_are_refused() {
    for (name, block) in [
        ("com.android.systemui", Block::Protected),
        ("com.vendor.mystery", Block::UnknownSystem),
        ("com.example.keyboard", Block::ActiveRole),
        ("com.example.home", Block::ActiveRole),
        ("com.example.gone", Block::NotInstalled),
    ] {
        let bench = Bench::new();
        bench.assert_refused(disable(name), Refusal::Blocked(block));
        let (action, confirmation) = uninstall(name);
        assert_eq!(bench.with(|c| c.run(action, confirmation)), Err(Refusal::Blocked(block)));
        assert!(bench.state().changes.is_empty());
    }
}

#[test]
fn apps_in_use_are_refused_until_the_switch_is_off() {
    let mut bench = Bench::new();
    bench.assert_refused(disable("com.wbd.stream"), Refusal::InUse);
    let (action, confirmation) = uninstall("com.wbd.stream");
    assert_eq!(bench.with(|c| c.run(action, confirmation)), Err(Refusal::InUse));

    bench.settings.set_in_use("com.wbd.stream", false);
    bench.settings.set_in_use(GAME, true);
    assert_eq!(bench.outcome(disable("com.wbd.stream")), Outcome::Success);
    assert_eq!(bench.run(disable(GAME)), Err(Refusal::InUse));
}

#[test]
fn system_apps_cannot_be_uninstalled() {
    let bench = Bench::new();
    let (action, confirmation) = uninstall(ANALYTICS);
    let result = bench.with(|c| c.run(action, confirmation));
    assert_eq!(result, Err(Refusal::Blocked(Block::NotUserInstalled)));
}

#[test]
fn risky_actions_need_their_own_confirmation() {
    let bench = Bench::new();
    let (action, _) = uninstall(GAME);
    bench.assert_refused(action.clone(), Refusal::ConfirmationMissing);
    bench.assert_refused(Action::Reboot, Refusal::ConfirmationMissing);
    let wrong = [Confirmation::Reboot, uninstall("com.wbd.stream").1.unwrap()];
    for confirmation in wrong {
        let result = bench.with(|c| c.run(action.clone(), Some(confirmation)));
        assert_eq!(result, Err(Refusal::ConfirmationMissing));
    }
    let (action, confirmation) = uninstall(GAME);
    let record = bench.with(|c| c.run(action, confirmation)).unwrap();
    assert!(record.succeeded() && !record.can_undo);
    assert!(!bench.state().user.contains(GAME));
}

#[test]
fn another_device_is_never_changed() {
    let bench = Bench::new();
    bench.state().model = "Other";
    bench.assert_refused(Action::ClearCaches, Refusal::WrongDevice);
    bench.assert_refused(disable(GAME), Refusal::WrongDevice);
}

#[test]
fn package_names_from_outside_are_validated() {
    for bad in ["com.a;reboot", "-s", "com.a b", ""] {
        let json = format!(r#"{{"kind":"disableApp","package":"{bad}"}}"#);
        assert!(serde_json::from_str::<Action>(&json).is_err(), "{bad}");
    }
    assert!(serde_json::from_str::<Action>(r#"{"kind":"shell","command":"ls"}"#).is_err());
}

#[test]
fn clearing_caches_measures_the_gain_and_cannot_be_undone() {
    let bench = Bench::new();
    let record = bench.run(Action::ClearCaches).unwrap();
    let after = record.finished.as_ref().unwrap().after.free_storage_bytes.unwrap();
    assert_eq!(after - record.started.before.free_storage_bytes.unwrap(), 745 * 1024 * 1024);
    assert!(record.succeeded() && !record.can_undo);
    let undo = bench.with(|c| c.undo(record.started.id));
    assert_eq!(undo, Err(Refusal::CannotUndo));
}

#[test]
fn nothing_happens_when_history_cannot_be_written() {
    let bench = Bench::new();
    fs::create_dir(bench.path()).unwrap();
    assert_eq!(bench.run(Action::ClearCaches), Err(Refusal::HistoryFailed));
    assert!(bench.state().changes.is_empty());
}

#[test]
fn success_is_only_reported_when_the_box_confirms_it() {
    let bench = Bench::new();
    bench.state().ignores_changes = true;
    assert_eq!(bench.outcome(disable(GAME)), Outcome::Failed);
    let half = Action::SetAnimation { values: [Some(0.5); 3] };
    assert_eq!(bench.outcome(half), Outcome::Failed);

    let bench = Bench::new();
    bench.state().dies_after_change = true;
    let record = bench.run(disable(GAME)).unwrap();
    assert_eq!(record.finished.unwrap().outcome, Outcome::Unconfirmed);
    assert!(!record.can_undo);
}

#[test]
fn disable_can_be_undone_once() {
    let bench = Bench::new();
    let id = bench.run(disable(ANALYTICS)).unwrap().started.id;
    assert_eq!(bench.run(disable(ANALYTICS)), Err(Refusal::AlreadyDone));
    let undone = bench.with(|c| c.undo(id)).unwrap();
    assert_eq!(undone.started.undo_of, Some(id));
    assert!(bench.state().disabled.is_empty());
    assert_eq!(bench.with(|c| c.undo(id)), Err(Refusal::CannotUndo));
}

#[test]
fn undo_obeys_the_same_rules() {
    let mut bench = Bench::new();
    bench.state().disabled = set(&[GAME]);
    let id = bench.run(enable(GAME)).unwrap().started.id;
    bench.settings.set_in_use(GAME, true);
    assert_eq!(bench.with(|c| c.undo(id)), Err(Refusal::InUse));
}

#[test]
fn animation_undo_restores_the_exact_previous_values() {
    let bench = Bench::new();
    let id = bench.run(Action::SetAnimation { values: [Some(0.5); 3] }).unwrap().started.id;
    assert_eq!(bench.state().animation, ["0.5", "0.5", "0.5"]);
    assert!(bench.with(|c| c.undo(id)).unwrap().succeeded());
    assert_eq!(bench.state().animation, ["1", "null", "1"]);
}

#[test]
fn invalid_animation_values_are_refused() {
    for value in [-1.0, 11.0, f64::NAN] {
        let action = Action::SetAnimation { values: [Some(value), None, None] };
        let bench = Bench::new();
        assert_eq!(bench.run(action), Err(Refusal::InvalidValue));
        assert!(bench.state().changes.is_empty());
    }
}

#[test]
fn reboot_waits_syncs_and_reports_apps_that_came_back() {
    let bench = Bench::new();
    // One app disabled here, one disabled earlier by hand.
    bench.state().disabled = set(&[GAME]);
    bench.run(disable(ANALYTICS)).unwrap();
    bench.state().returns_on_reboot = vec![GAME.into(), ANALYTICS.into()];
    let record = bench.with(|c| c.run(Action::Reboot, Some(Confirmation::Reboot))).unwrap();
    assert!(record.succeeded() && !record.can_undo);

    assert!(bench.waits.borrow()[0] > Duration::from_secs(25), "{:?}", bench.waits);
    let changes = bench.state().changes.clone();
    assert_eq!(changes[changes.len() - 2..], ["sync", "reboot"]);

    assert_eq!(bench.with(|c| c.returned_apps()).unwrap(), [GAME, ANALYTICS]);
    // Both answers to the warning settle it.
    bench.run(disable(ANALYTICS)).unwrap();
    bench.run(Action::KeepEnabled { package: pkg(GAME) }).unwrap();
    assert!(bench.with(|c| c.returned_apps()).unwrap().is_empty());
}

#[test]
fn reboot_is_not_sent_when_sync_fails() {
    let bench = Bench::new();
    bench.state().sync_fails = true;
    let record = bench.with(|c| c.run(Action::Reboot, Some(Confirmation::Reboot))).unwrap();
    assert_eq!(record.finished.unwrap().outcome, Outcome::Failed);
    assert_eq!(bench.state().changes, ["sync"]);
}

#[test]
fn reboot_that_never_happened_is_a_failure() {
    let bench = Bench::new();
    bench.state().ignores_changes = true;
    let record = bench.with(|c| c.run(Action::Reboot, Some(Confirmation::Reboot))).unwrap();
    assert_eq!(record.finished.unwrap().outcome, Outcome::Failed);
}

#[test]
fn history_survives_an_interrupted_write() {
    let bench = Bench::new();
    bench.run(disable(GAME)).unwrap();
    let text = fs::read_to_string(bench.path()).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains("started") && lines[1].contains("finished"));

    // The app was closed in the middle of the second line.
    fs::write(bench.path(), format!("{}\n{}", lines[0], &lines[1][..20])).unwrap();
    bench.run(Action::ClearCaches).unwrap();
    let history = bench.history();
    assert_eq!((history.records.len(), history.unreadable_lines), (2, 1));
    assert_eq!(history.records[0].finished, None);
    assert!(history.records[1].succeeded());
}

#[test]
fn reboot_always_waits_even_without_history() {
    let bench = Bench::new();
    let record = bench.with(|c| c.run(Action::Reboot, Some(Confirmation::Reboot))).unwrap();
    assert!(record.succeeded());
    assert_eq!(bench.waits.borrow()[0], Duration::from_secs(30));
}

#[test]
fn slow_shutdown_is_not_mistaken_for_a_failed_reboot() {
    let bench = Bench::new();
    bench.state().slow_shutdown = 3;
    let record = bench.with(|c| c.run(Action::Reboot, Some(Confirmation::Reboot))).unwrap();
    assert!(record.succeeded());
}

#[test]
fn cache_clearing_without_a_new_reading_is_unconfirmed() {
    let bench = Bench::new();
    bench.state().dies_after_change = true;
    assert_eq!(bench.outcome(Action::ClearCaches), Outcome::Unconfirmed);
}

#[test]
fn nothing_is_disabled_while_the_home_screen_is_unclear() {
    let bench = Bench::new();
    bench.state().home = "No activity found\n";
    bench.assert_refused(disable(GAME), Refusal::Blocked(Block::Unverified));
}
