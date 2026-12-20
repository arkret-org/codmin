//! UI-facing names for coauth's shared device-admin contract.
//!
//! The wire DTOs live in `coauth-admin-types`; this module only preserves the
//! existing codmin names and presentation helpers.

use arkret_canonical::Timestamp;
pub use coauth_admin_types::{
    DeviceMfaState as CoauthDeviceMfaState, DeviceRecord as CoauthDeviceRow,
    DeviceRiskLevel as CoauthDeviceRiskLevel,
};

pub fn render_optional_timestamp(value: Option<&Timestamp>) -> String {
    value
        .map(|value| arkret_canonical::format_timestamp_canonical(value.to_owned()))
        .unwrap_or_else(|| "-".to_owned())
}

pub trait CoauthDeviceLabel {
    fn label(&self) -> String;
}

impl CoauthDeviceLabel for CoauthDeviceRiskLevel {
    fn label(&self) -> String {
        match self {
            Self::Low => crate::utils::i18n::t("coauth_devices.status_low"),
            Self::Medium => crate::utils::i18n::t("coauth_devices.status_medium"),
            Self::High => crate::utils::i18n::t("coauth_devices.status_high"),
            Self::Unknown => crate::utils::i18n::t("coauth_devices.status_unknown"),
        }
    }
}

impl CoauthDeviceLabel for CoauthDeviceMfaState {
    fn label(&self) -> String {
        match self {
            Self::Verified => crate::utils::i18n::t("coauth_devices.status_verified"),
            Self::Required => crate::utils::i18n::t("coauth_devices.status_required"),
            Self::Unknown => crate::utils::i18n::t("coauth_devices.status_unknown"),
        }
    }
}
