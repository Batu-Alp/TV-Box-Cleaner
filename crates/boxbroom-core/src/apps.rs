//! Package name rules shared by every feature.

use serde::{Deserialize, Serialize};

/// A package name that passed validation. It can hold no shell characters.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Package(String);

impl Package {
    pub fn parse(name: &str) -> Option<Self> {
        is_valid_package_name(name).then(|| Self(name.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Package {
    type Error = &'static str;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        Self::parse(&name).ok_or("invalid package name")
    }
}

impl From<Package> for String {
    fn from(package: Package) -> Self {
        package.0
    }
}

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
        for bad in
            ["", "netflix", "com.", ".com", "com..a", "com.1a", "com.a;reboot", "com.a b", "-s.a"]
        {
            assert!(!is_valid_package_name(bad), "{bad:?}");
        }
        assert!(IN_USE_BY_DEFAULT.iter().all(|p| is_valid_package_name(p)));
    }
}
