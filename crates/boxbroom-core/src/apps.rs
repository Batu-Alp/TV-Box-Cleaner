//! Package name rules shared by every feature.

/// Apps the household uses. The user can change each one in the UI.
pub const IN_USE_BY_DEFAULT: &[&str] = &[
    "com.ssportplus.dice",
    "com.trt.tabii.android",
    "com.wbd.stream",
    "com.turkcell.ott",
    "com.phlox.tvwebbrowser",
    "com.google.android.youtube.tv",
    "com.netflix.ninja",
];

/// Follows the Android package name rules. The single-word name `android` is
/// the system itself and is valid too.
pub fn is_valid_package_name(name: &str) -> bool {
    if name == "android" {
        return true;
    }
    name.len() <= 255
        && name.contains('.')
        && name.split('.').all(|part| {
            part.starts_with(|c: char| c.is_ascii_alphabetic())
                && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_names_are_validated() {
        for good in ["android", "com.wbd.stream", "com.a_b.C1"] {
            assert!(is_valid_package_name(good), "{good}");
        }
        for bad in [
            "",
            "netflix",
            "com.",
            ".com",
            "com..a",
            "com.1a",
            "com.a;reboot",
            "com.a b",
            "-s.a",
        ] {
            assert!(!is_valid_package_name(bad), "{bad:?}");
        }
        assert!(IN_USE_BY_DEFAULT.iter().all(|p| is_valid_package_name(p)));
    }
}
