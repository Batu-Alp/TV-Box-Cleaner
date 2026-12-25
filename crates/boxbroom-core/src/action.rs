//! The complete list of things the app can do to the box.

use serde::{Deserialize, Serialize};

use crate::apps::Package;

/// Window, transition and animator scale. `None` means "never set".
pub type AnimationValues = [Option<f64>; 3];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Action {
    ClearCaches,
    DisableApp {
        package: Package,
    },
    EnableApp {
        package: Package,
    },
    /// Accepts that a disabled app came back. Changes nothing on the box.
    KeepEnabled {
        package: Package,
    },
    SetAnimation {
        values: AnimationValues,
    },
    Reboot,
    Uninstall {
        package: Package,
    },
}

impl Action {
    pub fn package(&self) -> Option<&Package> {
        match self {
            Self::DisableApp { package }
            | Self::EnableApp { package }
            | Self::KeepEnabled { package }
            | Self::Uninstall { package } => Some(package),
            Self::ClearCaches | Self::SetAnimation { .. } | Self::Reboot => None,
        }
    }

    /// True when `later` makes undoing this action pointless.
    pub(crate) fn is_replaced_by(&self, later: &Action) -> bool {
        match (self.package(), later.package()) {
            (Some(mine), Some(other)) => mine == other,
            (None, None) => {
                matches!((self, later), (Self::SetAnimation { .. }, Self::SetAnimation { .. }))
            }
            _ => false,
        }
    }
}

/// The extra yes that a risky action needs. The UI sends it only from the
/// dialog of that action.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Confirmation {
    Reboot,
    UninstallAndLoseData { package: Package },
}
