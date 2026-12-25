use serde::{Deserialize, Serialize};

/// What to do with the devices that may connect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum DeviceCall {
    PairingCode,
    List,
    Revoke {
        device: String,
    },
    Hear {
        token: String,
        topic: String,
        sandbox: bool,
        done: bool,
        asks: bool,
    },
}

/// A device asking to pair.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairRequest {
    pub code: String,
    pub name: String,
}

/// The token a paired device keeps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Paired {
    pub token: String,
    pub host: String,
}
