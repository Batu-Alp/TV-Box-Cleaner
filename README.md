# TV Box Cleaner

A Windows desktop app that keeps one Xiaomi TV box (model MiTV-AFKR0, Android 11) tidy over ADB.
The interface is in Turkish and English.

![Status screen](docs/status.png)

> Early version. Reading has been checked on the real box, the cleaning steps so far only on a
> simulated one.
> The app refuses to work with any other model.

## What it does

- Shows storage, RAM, swap and the installed apps
- Clears app caches without signing you out
- Disables, enables and uninstalls apps
- Changes the animation speed
- Restarts the box and reports disabled apps that came back
- Keeps a history, with undo where it is possible
- Optional: lets Claude inspect the box and suggest steps

## Safety

- There is no free-form shell. Every action is a fixed command with checked arguments.
- System parts are protected, and unknown system packages are protected by default.
- Apps marked "We use this" cannot be disabled or uninstalled.
- App data is never cleared. Root, bootloader and ROM changes are not supported.
- Each action is written to the history first. The result is then read back from the box.

![Suggestion card](docs/assistant.png)

Claude can only read and suggest. Nothing runs until you press Approve, and an approved step goes
through the same checks as a manual one. When you use this screen, the app list and the state of the
box are sent to Claude through your own account.

## Setup

You need Windows 10 or 11 and
[Android platform-tools](https://developer.android.com/tools/releases/platform-tools) (`adb.exe`).
The Claude screen also needs [Claude Code](https://code.claude.com/docs), installed and signed in.
Everything else works without it.

1. Turn on developer options and USB debugging on the box.
2. Install the app and open it.
3. In the connection settings, enter the IP address of the box and the location of `adb.exe`.
4. Accept the debugging request on the TV.

The installer is not signed, so Windows may show a warning.

## Development

Requires Node.js 22, stable Rust and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```
npm install
npm run tauri dev
npm run tauri build
cargo test --workspace
```

The installer is written to `target/release/bundle/nsis`. The tests never need a real box.

| Folder | Content |
| --- | --- |
| `crates/boxbroom-core` | All logic and safety rules |
| `src-tauri` | Thin desktop layer |
| `src` | Vue interface |
