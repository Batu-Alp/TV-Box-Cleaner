//! Friendly names. `pm list packages` does not report them, so this is a small
//! hand-written list for this one box.

const NAMES: &[(&str, &str)] = &[
    ("com.android.vending", "Google Play Store"),
    ("com.disney.disneyplus", "Disney+"),
    ("com.google.android.gms", "Google Play Hizmetleri"),
    ("com.google.android.katniss", "Google Asistan"),
    ("com.google.android.play.games", "Google Play Games"),
    ("com.google.android.tvlauncher", "Android TV Ana Ekran"),
    ("com.google.android.webview", "Android WebView"),
    ("com.google.android.youtube.tv", "YouTube"),
    ("com.google.android.youtube.tvmusic", "YouTube Music"),
    ("com.miui.tv.analytics", "Xiaomi TV Analytics"),
    ("com.mitv.tvhome.atv", "Xiaomi TV Home (ATV)"),
    ("com.mitv.tvhome.mitvplus", "Xiaomi TV+"),
    ("com.mitv.tvhome.oemtab", "Xiaomi TV Home (OEM Tab)"),
    ("com.netflix.ninja", "Netflix"),
    ("com.phlox.tvwebbrowser", "TV Bro"),
    ("com.spotify.tv.android", "Spotify"),
    ("com.ssportplus.dice", "S Sport Plus"),
    ("com.trt.tabii.android", "tabii"),
    ("com.turkcell.ott", "TV+"),
    ("com.wbd.stream", "HBO Max"),
    ("com.xiaomi.statistic", "Xiaomi Statistic"),
];

/// Falls back to the package name.
pub fn display_name(package: &str) -> &str {
    NAMES
        .iter()
        .find(|(known, _)| *known == package)
        .map_or(package, |(_, name)| name)
}
