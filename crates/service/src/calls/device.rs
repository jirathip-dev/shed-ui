use shed_ui_core::{DeviceCall, Reply};

use crate::auth::LOCAL;
use crate::hub::Hub;
use crate::{Error, fail};

impl Hub {
    pub(super) fn device_call(&self, call: DeviceCall, device: &str) -> Result<Reply, Error> {
        if device != LOCAL {
            return fail("Devices are managed on the computer itself");
        }
        match call {
            DeviceCall::PairingCode => {
                let (code, expires) = self.pairing.open()?;
                return Ok(Reply::Code { code, expires });
            }
            DeviceCall::List => {}
            DeviceCall::Revoke { device } => {
                self.world().db.remove_device(&device)?;
            }
        }
        Ok(Reply::Devices {
            devices: self.world().db.devices()?,
        })
    }
}
