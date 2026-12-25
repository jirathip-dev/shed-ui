use shed_ui_core::{Strain, strain};

/// The strains to show, given those a person hid on this device.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn strains_shown(quiet: &str, strains: Vec<Strain>, now: u64) -> Vec<Strain> {
    strain::shown(quiet, &strains, now)
}

/// `quiet` without what no longer counts.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn strains_still(quiet: &str, strains: Vec<Strain>, now: u64) -> String {
    strain::still(quiet, &strains, now)
}

/// `quiet` with another strain hidden until then, or until it is over when `until` is 0.
#[uniffi::export]
#[must_use]
pub fn strains_hide(quiet: &str, id: &str, until: u64) -> String {
    strain::hide(quiet, id, until)
}
