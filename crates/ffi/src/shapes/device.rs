use shed_ui_core::call::Paired;
use shed_ui_core::{Device, DeviceCall};

#[uniffi::remote(Enum)]
pub enum DeviceCall {
    PairingCode,
    List,
    Revoke { device: String },
}

#[uniffi::remote(Record)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub created: u64,
    pub seen: u64,
}

#[uniffi::remote(Record)]
pub struct Paired {
    pub token: String,
    pub host: String,
}
