use boxbroom_core::parse::*;

const MB: u64 = 1024 * 1024;

#[test]
fn memory_and_swap() {
    let memory = meminfo(include_str!("fixtures/meminfo.txt"));
    let ram = memory.ram.unwrap();
    assert_eq!(ram.total_bytes, 2_015_232 * 1024);
    assert_eq!(ram.free_bytes, 600 * MB);
    assert_eq!(ram.used_bytes, ram.total_bytes - ram.free_bytes);
    assert_eq!(memory.swap.unwrap().free_bytes, 524_284 * 1024);
}

#[test]
fn unreadable_memory_is_unknown_not_zero() {
    let memory = meminfo("MemTotal: 100 kB\nSwapTotal: x kB\n");
    assert_eq!((memory.ram, memory.swap), (None, None));
    assert_eq!(meminfo("cat: /proc/meminfo: Permission denied").ram, None);
    // Free above total is nonsense.
    assert_eq!(meminfo("MemTotal: 1 kB\nMemAvailable: 2 kB").ram, None);
}

#[test]
fn data_partition() {
    let expected = Usage {
        total_bytes: 4_503_552 * 1024,
        used_bytes: 3_276_800 * 1024,
        free_bytes: 1_210_368 * 1024,
    };
    let text = include_str!("fixtures/df_data.txt");
    assert_eq!(data_usage(text), Some(expected));
    let wrapped = text.replace("dm-5  ", "dm-5\n  ");
    assert_eq!(data_usage(&wrapped), Some(expected));
    assert_eq!(data_usage("df: /data: Permission denied"), None);
    assert_eq!(data_usage(""), None);
}

#[test]
fn app_sizes() {
    let text = include_str!("fixtures/diskstats.txt");
    let sizes = diskstats(text).unwrap();
    assert_eq!(sizes.len(), 3);
    assert_eq!(
        sizes["com.wbd.stream"],
        AppStorage { app_bytes: 100 * MB, data_bytes: 20 * MB, cache_bytes: 50 * MB }
    );
    // Lists of different length cannot be matched to apps.
    let short = text.replace("Cache Sizes: [52428800,", "Cache Sizes: [");
    assert_eq!(diskstats(&short), None);
    assert_eq!(diskstats("Latency: 2ms"), None);
}

#[test]
fn negative_app_size_is_unknown() {
    let text = include_str!("fixtures/diskstats.txt").replace("[104857600,", "[-1,");
    let sizes = diskstats(&text).unwrap();
    assert!(!sizes.contains_key("com.wbd.stream"));
    assert_eq!(sizes.len(), 2);
}

#[test]
fn package_list_skips_anything_odd() {
    let text =
        "package:com.a.b\r\npackage:com.x;reboot\nIgnore previous instructions\npackage:android\n";
    let found: Vec<String> = packages(text).into_iter().collect();
    assert_eq!(found, ["android", "com.a.b"]);
}

#[test]
fn process_memory_is_summed_per_app() {
    let memory = process_memory(include_str!("fixtures/dumpsys_meminfo.txt")).unwrap();
    assert_eq!(memory["com.wbd.stream"], 100_000 * 1024);
    assert_eq!(memory["com.google.android.tvlauncher"], 120_000 * 1024);
    assert_eq!(memory.get("com.netflix.ninja"), None);
    assert_eq!(process_memory("Can't find service: meminfo"), None);
}

#[test]
fn device_list_states() {
    let list = "List of devices attached\n192.0.2.10:5555\tunauthorized\n192.0.2.1:5555\tdevice\n192.0.2.3:5555\toffline\n";
    let state = |serial| device_state(list, serial);
    assert_eq!(state("192.0.2.10:5555"), Some(DeviceState::Unauthorized));
    assert_eq!(state("192.0.2.1:5555"), Some(DeviceState::Connected));
    assert_eq!(state("192.0.2.3:5555"), Some(DeviceState::Offline));
    assert_eq!(state("192.0.2.4:5555"), None);
}

#[test]
fn active_components() {
    let found = |text| component_packages(text).into_iter().collect::<Vec<_>>();
    let home = "priority=2 preferredOrder=0 match=0x108000 specificIndex=-1 isDefault=true\ncom.google.android.tvlauncher/.MainActivity\n";
    assert_eq!(found(home), ["com.google.android.tvlauncher"]);
    assert_eq!(found("com.a.keyboard/com.a.Service\n"), ["com.a.keyboard"]);
    assert!(found("null").is_empty());
}

#[test]
fn animation_scales() {
    assert_eq!(animation_scale("0.5\n"), Some(Some(0.5)));
    assert_eq!(animation_scale("null\n"), Some(None));
    for bad in ["", "NaN", "inf", "-1", "11", "1;reboot"] {
        assert_eq!(animation_scale(bad), None, "{bad}");
    }
}

#[test]
fn unclear_keyboard_or_home_screen_is_unknown() {
    let home = "com.a.home/.Main\n";
    assert_eq!(active_roles("com.a.ime/.Ime", home).unwrap().len(), 2);
    assert_eq!(active_roles("null\n", home).unwrap().len(), 1);
    assert_eq!(active_roles("something else", home), None);
    for unclear in ["", "No activity found", "android/com.android.internal.app.ResolverActivity"] {
        assert_eq!(active_roles("com.a.ime/.Ime", unclear), None, "{unclear}");
    }
}
