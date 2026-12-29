use shed_ui_core::{DeviceCall, Reply};

use crate::auth::LOCAL;
use crate::hub::Hub;
use crate::push::Phone;
use crate::{Error, fail};

impl Hub {
    pub(super) fn device_call(&self, call: DeviceCall, device: &str) -> Result<Reply, Error> {
        if let DeviceCall::Hear {
            token,
            topic,
            sandbox,
            done,
            asks,
        } = call
        {
            let phone = Phone {
                token: token.to_ascii_lowercase(),
                topic,
                sandbox,
                done,
                asks,
            };
            let reached = self.hear_at(device, Some(phone).filter(|p| !p.token.is_empty()))?;
            let text = if reached { "reached" } else { "" }.to_owned();
            return Ok(Reply::Text { text });
        }
        if device != LOCAL {
            return fail("Devices are managed on the computer itself");
        }
        match call {
            DeviceCall::PairingCode => {
                let (code, expires) = self.pairing.open()?;
                return Ok(Reply::Code { code, expires });
            }
            DeviceCall::List | DeviceCall::Hear { .. } => {}
            DeviceCall::Revoke { device } => {
                self.world().db.remove_device(&device)?;
                self.forget_names(&device)?;
            }
        }
        Ok(Reply::Devices {
            devices: self.world().db.devices()?,
        })
    }
}
