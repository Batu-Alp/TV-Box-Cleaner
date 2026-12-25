//! Runs the whole read path against a fake adb.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use boxbroom_core::adb::*;
use boxbroom_core::service::*;
use boxbroom_core::settings::Settings;

type Reply = Result<Output, AdbError>;

#[derive(Default)]
struct FakeAdb {
    replies: HashMap<String, Reply>,
    calls: Mutex<Vec<String>>,
}

impl Runner for &FakeAdb {
    fn run(&self, args: &[String], _: Duration) -> Reply {
        let command = args.join(" ").replace("-s 192.0.2.10:5555 shell ", "");
        self.calls.lock().unwrap().push(command.clone());
        self.replies
            .get(&command)
            .cloned()
            .unwrap_or_else(|| ok(""))
    }
}

fn ok(text: &str) -> Reply {
    Ok(Output {
        success: true,
        stdout: text.into(),
        stderr: String::new(),
    })
}

fn fail(text: &str) -> Reply {
    Ok(Output {
        success: false,
        stdout: String::new(),
        stderr: text.into(),
    })
}

fn devices(state: &str) -> Reply {
    ok(&format!(
        "List of devices attached\n192.0.2.10:5555\t{state}\n"
    ))
}

fn healthy() -> FakeAdb {
    let mut fake = FakeAdb::default();
    for (command, reply) in [
        ("devices", devices("device")),
        ("getprop ro.product.model", ok("MiTV-AFKR0\n")),
        ("getprop ro.build.version.release", ok("11\n")),
        (
            "cat /proc/meminfo",
            ok(include_str!("fixtures/meminfo.txt")),
        ),
        ("df -k /data", ok(include_str!("fixtures/df_data.txt"))),
        (
            "dumpsys diskstats",
            ok(include_str!("fixtures/diskstats.txt")),
        ),
        (
            "dumpsys meminfo",
            ok(include_str!("fixtures/dumpsys_meminfo.txt")),
        ),
        (
            "pm list packages --user 0 -s",
            ok(include_str!("fixtures/packages_system.txt")),
        ),
        (
            "pm list packages --user 0 -3",
            ok(include_str!("fixtures/packages_user.txt")),
        ),
        (
            "pm list packages --user 0 -d",
            ok(include_str!("fixtures/packages_disabled.txt")),
        ),
    ] {
        fake.replies.insert(command.into(), reply);
    }
    fake
}

impl FakeAdb {
    fn with(mut self, command: &str, reply: Reply) -> Self {
        self.replies.insert(command.into(), reply);
        self
    }

    fn adb(&self) -> Adb<&FakeAdb> {
        Adb::new(self, Target::new("192.0.2.10", 5555).unwrap())
    }

    fn count(&self, prefix: &str) -> usize {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.starts_with(prefix))
            .count()
    }
}

#[test]
fn connects_and_checks_the_model() {
    let connected = |expected_model, model: &str| Connection::Connected {
        model: model.into(),
        android_version: Some("11".into()),
        expected_model,
    };
    assert_eq!(healthy().adb().connect(), connected(true, "MiTV-AFKR0"));
    let other = healthy().with("getprop ro.product.model", ok("Other\n"));
    assert_eq!(other.adb().connect(), connected(false, "Other"));
}

#[test]
fn every_connection_problem_has_its_own_state() {
    let missing = healthy().with("start-server", Err(AdbError::Missing));
    assert_eq!(missing.adb().connect(), Connection::AdbMissing);

    let waiting = healthy().with("devices", devices("unauthorized"));
    assert_eq!(waiting.adb().connect(), Connection::Unauthorized);

    let nobody = healthy()
        .with(
            "connect 192.0.2.10:5555",
            ok("cannot connect to 192.0.2.10:5555"),
        )
        .with("devices", ok("List of devices attached\n"));
    assert_eq!(nobody.adb().connect(), Connection::Unreachable);

    let slow = healthy().with("connect 192.0.2.10:5555", Err(AdbError::Timeout));
    assert_eq!(slow.adb().connect(), Connection::Unreachable);
}

#[test]
fn offline_box_gets_one_clean_reconnect() {
    let fake = healthy().with("devices", devices("offline"));
    assert_eq!(fake.adb().connect(), Connection::Offline);
    assert_eq!((fake.count("connect"), fake.count("disconnect")), (2, 1));
}

#[test]
fn unplugged_box_is_not_reported_as_connected() {
    let fake = healthy().with("getprop ro.product.model", Err(AdbError::Timeout));
    assert_eq!(fake.adb().connect(), Connection::Unreachable);
    assert_eq!(fake.count("disconnect"), 1);
}

#[test]
fn status_keeps_the_values_it_could_read() {
    let partial = healthy().with("df -k /data", fail("df: failed"));
    let status = partial.adb().status().unwrap();
    assert!(status.ram.is_some());
    assert_eq!(status.storage, None);

    let lost = healthy().with("df -k /data", fail("error: device offline"));
    assert_eq!(lost.adb().status(), Err(AdbError::Disconnected));
}

#[test]
fn app_list_combines_all_sources() {
    let list = healthy().adb().apps(&Settings::default()).unwrap();
    let app = |package: &str| list.apps.iter().find(|a| a.package == package).unwrap();
    assert_eq!(list.apps.len(), 6);
    assert_eq!(app("com.mitv.tvhome.atv").enabled, Some(false));
    assert!(app("com.mitv.tvhome.atv").system);
    let netflix = app("com.netflix.ninja");
    assert_eq!(
        (netflix.name.as_str(), netflix.enabled),
        ("Netflix", Some(true))
    );
    assert!(netflix.in_use && !netflix.system && netflix.storage.is_some());
    assert_eq!(app("com.android.systemui").name, "com.android.systemui");
    assert_eq!(app("com.android.systemui").storage, None);
}

#[test]
fn unreadable_details_stay_unknown() {
    let fake = healthy()
        .with("pm list packages --user 0 -d", fail("Exception"))
        .with("dumpsys diskstats", Err(AdbError::Timeout));
    let list = fake.adb().apps(&Settings::default()).unwrap();
    assert!(list
        .apps
        .iter()
        .all(|a| a.enabled.is_none() && a.storage.is_none()));

    let empty = healthy().with("pm list packages --user 0 -s", ok(""));
    assert_eq!(
        empty.adb().apps(&Settings::default()),
        Err(AdbError::Failed)
    );
}

#[test]
fn app_memory_failure_is_an_error_not_zero() {
    let memory = healthy().adb().app_memory().unwrap();
    assert_eq!(memory.bytes["com.wbd.stream"], 100_000 * 1024);
    let broken = healthy().with("dumpsys meminfo", ok("Can't find service: meminfo"));
    assert_eq!(broken.adb().app_memory(), Err(AdbError::Failed));
}
