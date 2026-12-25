//! Runs `adb` with fixed arguments. There is no way to pass a free-form command.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::apps::Package;

/// Commands that talk to the adb server on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostCommand {
    StartServer,
    Connect,
    Disconnect,
    Devices,
}

/// Commands that run on the box. Every one of them only reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadCommand {
    Model,
    AndroidVersion,
    MemInfo,
    DataUsage,
    DiskStats,
    ProcessMemory,
    SystemPackages,
    UserPackages,
    DisabledPackages,
    Animation(AnimationKey),
    BootCount,
    BootCompleted,
    Keyboard,
    HomeApp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimationKey {
    Window,
    Transition,
    Animator,
}

impl AnimationKey {
    pub const ALL: [Self; 3] = [Self::Window, Self::Transition, Self::Animator];

    fn setting(self) -> &'static str {
        match self {
            Self::Window => "window_animation_scale",
            Self::Transition => "transition_animation_scale",
            Self::Animator => "animator_duration_scale",
        }
    }
}

/// Commands that change the box. Only this crate can run them, so every caller
/// has to go through the safety checks in `cleaner`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum WriteCommand {
    TrimCaches,
    Disable(Package),
    Enable(Package),
    Uninstall(Package),
    /// `None` removes the setting, which is how an untouched box looks.
    SetAnimation(AnimationKey, Option<f64>),
    Sync,
    Reboot,
}

impl WriteCommand {
    fn args(&self, target: &Target) -> Vec<String> {
        let words: Vec<String> = match self {
            Self::TrimCaches => to_strings(&["shell", "pm", "trim-caches", "4G"]),
            Self::Disable(p) => {
                to_strings(&["shell", "pm", "disable-user", "--user", "0", p.as_str()])
            }
            Self::Enable(p) => to_strings(&["shell", "pm", "enable", "--user", "0", p.as_str()]),
            Self::Uninstall(p) => to_strings(&["shell", "pm", "uninstall", p.as_str()]),
            Self::SetAnimation(key, Some(value)) => to_strings(&[
                "shell",
                "settings",
                "put",
                "global",
                key.setting(),
                &value.to_string(),
            ]),
            Self::SetAnimation(key, None) => {
                to_strings(&["shell", "settings", "delete", "global", key.setting()])
            }
            Self::Sync => to_strings(&["shell", "sync"]),
            Self::Reboot => to_strings(&["reboot"]),
        };
        let mut args = vec!["-s".to_string(), target.serial()];
        args.extend(words);
        args
    }

    fn timeout(&self) -> Duration {
        Duration::from_secs(match self {
            Self::TrimCaches => 180,
            Self::Uninstall(_) | Self::Sync => 60,
            _ => 20,
        })
    }
}

fn to_strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| w.to_string()).collect()
}

impl HostCommand {
    pub fn args(self, target: &Target) -> Vec<String> {
        match self {
            Self::StartServer => vec!["start-server".into()],
            Self::Connect => vec!["connect".into(), target.serial()],
            Self::Disconnect => vec!["disconnect".into(), target.serial()],
            Self::Devices => vec!["devices".into()],
        }
    }

    fn timeout(self) -> Duration {
        Duration::from_secs(match self {
            Self::StartServer => 20,
            Self::Connect => 12,
            Self::Disconnect | Self::Devices => 5,
        })
    }
}

impl ReadCommand {
    pub const ALL: [Self; 16] = [
        Self::Model,
        Self::AndroidVersion,
        Self::MemInfo,
        Self::DataUsage,
        Self::DiskStats,
        Self::ProcessMemory,
        Self::SystemPackages,
        Self::UserPackages,
        Self::DisabledPackages,
        Self::Animation(AnimationKey::Window),
        Self::Animation(AnimationKey::Transition),
        Self::Animation(AnimationKey::Animator),
        Self::BootCount,
        Self::BootCompleted,
        Self::Keyboard,
        Self::HomeApp,
    ];

    fn shell_args(self) -> &'static [&'static str] {
        match self {
            Self::Model => &["getprop", "ro.product.model"],
            Self::AndroidVersion => &["getprop", "ro.build.version.release"],
            Self::MemInfo => &["cat", "/proc/meminfo"],
            Self::DataUsage => &["df", "-k", "/data"],
            Self::DiskStats => &["dumpsys", "diskstats"],
            Self::ProcessMemory => &["dumpsys", "meminfo"],
            Self::SystemPackages => &["pm", "list", "packages", "--user", "0", "-s"],
            Self::UserPackages => &["pm", "list", "packages", "--user", "0", "-3"],
            Self::DisabledPackages => &["pm", "list", "packages", "--user", "0", "-d"],
            Self::Animation(AnimationKey::Window) => {
                &["settings", "get", "global", "window_animation_scale"]
            }
            Self::Animation(AnimationKey::Transition) => {
                &["settings", "get", "global", "transition_animation_scale"]
            }
            Self::Animation(AnimationKey::Animator) => {
                &["settings", "get", "global", "animator_duration_scale"]
            }
            Self::BootCount => &["settings", "get", "global", "boot_count"],
            Self::BootCompleted => &["getprop", "sys.boot_completed"],
            Self::Keyboard => &["settings", "get", "secure", "default_input_method"],
            Self::HomeApp => &[
                "cmd",
                "package",
                "resolve-activity",
                "--brief",
                "-a",
                "android.intent.action.MAIN",
                "-c",
                "android.intent.category.HOME",
            ],
        }
    }

    pub fn args(self, target: &Target) -> Vec<String> {
        let mut args = vec!["-s".to_string(), target.serial(), "shell".to_string()];
        args.extend(self.shell_args().iter().map(|s| s.to_string()));
        args
    }

    fn timeout(self) -> Duration {
        Duration::from_secs(match self {
            Self::ProcessMemory => 60,
            Self::DiskStats => 30,
            Self::SystemPackages | Self::UserPackages | Self::DisabledPackages => 20,
            _ => 10,
        })
    }
}

/// A validated network address of the box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    host: String,
    port: u16,
}

impl Target {
    /// Accepts an IPv4 address or a plain host name. Rejects anything that adb
    /// could read as an option.
    pub fn new(host: &str, port: u16) -> Option<Self> {
        let host = host.trim();
        let valid = !host.is_empty()
            && host.len() <= 253
            && host.starts_with(|c: char| c.is_ascii_alphanumeric())
            && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
        let numeric = host.chars().all(|c| c.is_ascii_digit() || c == '.');
        if !valid || port == 0 || (numeric && host.parse::<std::net::Ipv4Addr>().is_err()) {
            return None;
        }
        Some(Self { host: host.to_string(), port })
    }

    pub fn serial(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AdbError {
    /// The adb program was not found or could not be started.
    Missing,
    Timeout,
    Unauthorized,
    /// The connection to the box was lost.
    Disconnected,
    /// adb or the box answered with something we cannot use.
    Failed,
}

impl AdbError {
    /// True when retrying other reads on the same connection is pointless.
    pub fn is_connection_problem(self) -> bool {
        !matches!(self, Self::Failed)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Output {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Lets tests replace the real adb program.
pub trait Runner: Send + Sync {
    fn run(&self, args: &[String], timeout: Duration) -> Result<Output, AdbError>;
}

pub struct ProcessRunner {
    adb: PathBuf,
}

impl ProcessRunner {
    /// Only accepts an existing file that is named adb.
    pub fn new(adb: &Path) -> Result<Self, AdbError> {
        let named_adb = adb.file_stem().is_some_and(|stem| stem.eq_ignore_ascii_case("adb"));
        if !named_adb || !adb.is_file() {
            return Err(AdbError::Missing);
        }
        Ok(Self { adb: adb.to_path_buf() })
    }
}

fn read_in_background(mut pipe: impl Read + Send + 'static) -> mpsc::Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        let _ = sender.send(bytes);
    });
    receiver
}

impl Runner for ProcessRunner {
    fn run(&self, args: &[String], timeout: Duration) -> Result<Output, AdbError> {
        // The adb server outlives this call and may keep inherited pipes open,
        // so the command that starts it gets none.
        let starts_server = args.first().is_some_and(|a| a == "start-server");
        let pipe = || {
            if starts_server {
                Stdio::null()
            } else {
                Stdio::piped()
            }
        };

        let mut command = Command::new(&self.adb);
        command.args(args).stdin(Stdio::null()).stdout(pipe()).stderr(pipe());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = command.spawn().map_err(|_| AdbError::Missing)?;
        let stdout = child.stdout.take().map(read_in_background);
        let stderr = child.stderr.take().map(read_in_background);

        let deadline = Instant::now() + timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(AdbError::Timeout);
                }
                Err(_) => return Err(AdbError::Failed),
            }
        };

        let collect = |receiver: Option<mpsc::Receiver<Vec<u8>>>| match receiver {
            None => Ok(String::new()),
            Some(receiver) => receiver
                .recv_timeout(Duration::from_secs(2))
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .map_err(|_| AdbError::Failed),
        };
        Ok(Output { success: status.success(), stdout: collect(stdout)?, stderr: collect(stderr)? })
    }
}

/// adb bound to one box.
pub struct Adb<R: Runner> {
    runner: R,
    target: Target,
}

impl<R: Runner> Adb<R> {
    pub fn new(runner: R, target: Target) -> Self {
        Self { runner, target }
    }

    pub fn target(&self) -> &Target {
        &self.target
    }

    pub fn host(&self, command: HostCommand) -> Result<Output, AdbError> {
        self.runner.run(&command.args(&self.target), command.timeout())
    }

    pub fn read(&self, command: ReadCommand) -> Result<String, AdbError> {
        let output = self.runner.run(&command.args(&self.target), command.timeout())?;
        if output.success {
            Ok(output.stdout)
        } else {
            Err(classify_failure(&output.stderr))
        }
    }

    pub(crate) fn write(&self, command: &WriteCommand) -> Result<Output, AdbError> {
        self.runner.run(&command.args(&self.target), command.timeout())
    }
}

fn classify_failure(stderr: &str) -> AdbError {
    let text = stderr.to_ascii_lowercase();
    if text.contains("unauthorized") || text.contains("still authorizing") {
        AdbError::Unauthorized
    } else if text.contains("device offline")
        || text.contains("not found") && text.contains("device '")
        || text.contains("no devices")
        || text.contains("error: closed")
        || text.contains("protocol fault")
        || text.contains("connection reset")
    {
        AdbError::Disconnected
    } else {
        AdbError::Failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> Target {
        Target::new("tv.example", 5555).unwrap()
    }

    #[test]
    fn device_commands_are_exactly_the_approved_read_only_list() {
        let actual: Vec<String> =
            ReadCommand::ALL.iter().map(|c| c.args(&target()).join(" ")).collect();
        let expected = [
            "getprop ro.product.model",
            "getprop ro.build.version.release",
            "cat /proc/meminfo",
            "df -k /data",
            "dumpsys diskstats",
            "dumpsys meminfo",
            "pm list packages --user 0 -s",
            "pm list packages --user 0 -3",
            "pm list packages --user 0 -d",
            "settings get global window_animation_scale",
            "settings get global transition_animation_scale",
            "settings get global animator_duration_scale",
            "settings get global boot_count",
            "getprop sys.boot_completed",
            "settings get secure default_input_method",
            "cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.HOME",
        ]
        .map(|c| format!("-s tv.example:5555 shell {c}"));
        assert_eq!(actual, expected);
    }

    #[test]
    fn changing_commands_have_fixed_arguments() {
        let app = Package::parse("com.example.app").unwrap();
        let cases = [
            (WriteCommand::TrimCaches, "shell pm trim-caches 4G"),
            (WriteCommand::Disable(app.clone()), "shell pm disable-user --user 0 com.example.app"),
            (WriteCommand::Enable(app.clone()), "shell pm enable --user 0 com.example.app"),
            (WriteCommand::Uninstall(app), "shell pm uninstall com.example.app"),
            (
                WriteCommand::SetAnimation(AnimationKey::Window, Some(0.5)),
                "shell settings put global window_animation_scale 0.5",
            ),
            (
                WriteCommand::SetAnimation(AnimationKey::Animator, None),
                "shell settings delete global animator_duration_scale",
            ),
            (WriteCommand::Sync, "shell sync"),
            (WriteCommand::Reboot, "reboot"),
        ];
        for (command, expected) in cases {
            let args = command.args(&target()).join(" ");
            assert_eq!(args, format!("-s tv.example:5555 {expected}"));
            // `pm clear` would sign the user out of the app.
            assert!(!args.contains("pm clear"));
        }
    }

    #[test]
    fn target_rejects_options_and_shell_text() {
        for bad in ["", " ", "-s", "a b", "a;reboot", "a:1", "$(id)", "999.1.1.1", "1.2.3"] {
            assert!(Target::new(bad, 5555).is_none(), "{bad:?} was accepted");
        }
        assert!(Target::new("tv.example", 0).is_none());
        assert_eq!(Target::new(" 192.0.2.10 ", 5555).unwrap().serial(), "192.0.2.10:5555");
    }

    #[test]
    fn runner_only_accepts_an_existing_adb_file() {
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("cmd.exe");
        std::fs::write(&other, "").unwrap();
        let adb = dir.path().join("adb.exe");
        assert!(ProcessRunner::new(&other).is_err());
        assert!(ProcessRunner::new(&adb).is_err());
        std::fs::write(&adb, "").unwrap();
        assert!(ProcessRunner::new(&adb).is_ok());
    }

    #[test]
    fn failures_are_classified() {
        let cases = [
            ("error: device unauthorized.\nThis adb server's ...", AdbError::Unauthorized),
            ("adb.exe: device offline", AdbError::Disconnected),
            ("adb.exe: device 'tv.example:5555' not found", AdbError::Disconnected),
            ("error: closed", AdbError::Disconnected),
            ("sh: pm: not found", AdbError::Failed),
        ];
        for (text, expected) in cases {
            assert_eq!(classify_failure(text), expected, "{text}");
        }
    }
}
