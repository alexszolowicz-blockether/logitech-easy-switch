//! Opens connected devices and talks to them.

use std::collections::HashMap;

use hidapi::HidApi;
use serde::{Deserialize, Serialize};

use crate::config::{Config, Device, WheelMode};
use crate::hidpp::{Battery, Dpi, Error, FeatureIndexes, Link, Result, Wheel};

/// The vendor-defined HID collection that carries HID++.
const HIDPP_USAGE_PAGE: u16 = 0xFF43;

/// What the mouse is set to. None for what it does not have.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct MouseSettings {
    pub dpi: Option<Dpi>,
    pub wheel: Option<Wheel>,
}

pub struct Mover {
    api: HidApi,
    indexes: HashMap<u16, FeatureIndexes>,
}

impl Mover {
    pub fn new() -> Result<Self> {
        let api = HidApi::new().map_err(Error::hid("start hidapi"))?;
        Ok(Self {
            api,
            indexes: HashMap::new(),
        })
    }

    /// `channel` is the number printed on the Easy-Switch key.
    pub fn send(&mut self, device: Device, channel: u8) -> Result<()> {
        self.open(device)?.set_host(channel - 1)
    }

    /// Current channel, and battery charge if the device reports it.
    pub fn describe(&mut self, device: Device) -> Result<String> {
        let mut link = self.open(device)?;
        let host = link.host_info()?;
        let battery = match link.battery() {
            Ok(b) if b.charging => format!(", battery {}% (charging)", b.percent),
            Ok(b) => format!(", battery {}%", b.percent),
            Err(_) => String::new(),
        };
        Ok(format!(
            "channel {} of {}{battery}",
            host.current + 1,
            host.count
        ))
    }

    pub fn battery(&mut self, device: Device) -> Result<Battery> {
        self.open(device)?.battery()
    }

    /// Sets the mouse to what the configuration says and returns the settings
    /// now in effect.
    pub fn apply(&mut self, config: &Config) -> Result<MouseSettings> {
        let mut link = self.open(config.mouse)?;
        let mut now = MouseSettings {
            dpi: link.dpi()?,
            wheel: link.wheel()?,
        };
        if let Some(is) = now.dpi {
            // The mouse carries its DPI over from the other computer, so one
            // without a setting of its own has to undo that.
            let dpi = config.dpi.unwrap_or(is.default).clamp(is.min, is.max);
            if dpi != is.current {
                link.set_dpi(dpi)?;
                now.dpi = link.dpi()?;
            }
        }
        if let (Some(mode), Some(is)) = (config.wheel, now.wheel) {
            let wheel = Wheel {
                mode,
                force: config.wheel_force,
            };
            if mode != is.mode || (mode == WheelMode::Auto && wheel != is) {
                link.set_wheel(wheel)?;
                now.wheel = link.wheel()?;
            }
        }
        Ok(now)
    }

    fn open(&mut self, device: Device) -> Result<Link<'_>> {
        self.api
            .reset_devices()
            .and_then(|()| self.api.add_devices(device.vendor, device.product))
            .map_err(Error::hid("list"))?;
        let dev = self
            .api
            .device_list()
            .find(|d| d.usage_page() == HIDPP_USAGE_PAGE)
            .ok_or(Error::NotConnected)?
            .open_device(&self.api)
            .map_err(Error::hid("open"))?;
        Ok(Link {
            dev,
            indexes: self.indexes.entry(device.product).or_default(),
        })
    }
}
