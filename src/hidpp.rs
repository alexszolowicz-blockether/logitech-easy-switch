//! The few HID++ 2.0 calls we need, over a direct Bluetooth LE connection.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use hidapi::{HidDevice, HidError};
use serde::{Deserialize, Serialize};

use crate::config::WheelMode;

/// HID++ "long" report: the only one Logitech devices accept over Bluetooth LE.
const LONG_REPORT: u8 = 0x11;
const LONG_LEN: usize = 20;
/// Addresses the device itself, as opposed to one paired through a receiver.
const DIRECT: u8 = 0xFF;
/// Tags our requests, so replies meant for other HID++ software are ignored.
const SOFTWARE_ID: u8 = 0x0B;
const ERROR: u8 = 0xFF;
const REPLY_TIMEOUT: Duration = Duration::from_millis(1500);

const ROOT_INDEX: u8 = 0;
/// Battery charge: newer devices have the first, older ones the second.
const FEATURE_UNIFIED_BATTERY: u16 = 0x1004;
const FEATURE_BATTERY_STATUS: u16 = 0x1000;
const FEATURE_CHANGE_HOST: u16 = 0x1814;
const FEATURE_DPI: u16 = 0x2201;
/// SmartShift, the wheel that lets go when spun fast. Newer mice have the
/// second one, with the same functions one number up.
const FEATURE_SMART_SHIFT: u16 = 0x2110;
const FEATURE_SMART_SHIFT_ENHANCED: u16 = 0x2111;

const WHEEL_FREE: u8 = 1;
const WHEEL_RATCHET: u8 = 2;
/// Spinning speed the wheel never lets go at.
const NEVER: u8 = 255;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not connected")]
    NotConnected,
    #[error("{action}: {error}")]
    Hid {
        action: &'static str,
        error: HidError,
    },
    #[error("no reply")]
    NoReply,
    #[error("HID++ error {0}")]
    Refused(u8),
    #[error("unexpected reply")]
    UnexpectedReply,
    #[error("the device does not support {0}")]
    Unsupported(&'static str),
}

impl Error {
    /// For `map_err`: says what we were doing when hidapi failed.
    pub(crate) fn hid(action: &'static str) -> impl Fn(HidError) -> Self {
        move |error| Self::Hid { action, error }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub struct HostInfo {
    pub count: u8,
    /// Zero-based, unlike the numbers printed on the keys.
    pub current: u8,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Dpi {
    pub current: u16,
    pub default: u16,
    pub min: u16,
    pub max: u16,
    pub step: u16,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Wheel {
    pub mode: WheelMode,
    /// How fast the wheel must spin to let go, in quarter turns per second.
    /// Only means something in the automatic mode.
    pub force: u8,
}

/// Where a device keeps its features: 0 for one it does not have. Fixed per
/// firmware, and asking costs a Bluetooth round trip.
pub type FeatureIndexes = HashMap<u16, u8>;

/// An open device.
pub struct Link<'a> {
    pub dev: HidDevice,
    pub indexes: &'a mut FeatureIndexes,
}

fn send(dev: &HidDevice, feature: u8, function: u8, params: &[u8]) -> Result<()> {
    let mut report = [0u8; LONG_LEN];
    report[..4].copy_from_slice(&[LONG_REPORT, DIRECT, feature, function << 4 | SOFTWARE_ID]);
    report[4..4 + params.len()].copy_from_slice(params);
    dev.write(&report).map_err(Error::hid("write"))?;
    Ok(())
}

fn call(dev: &HidDevice, feature: u8, function: u8, params: &[u8]) -> Result<[u8; 16]> {
    send(dev, feature, function, params)?;
    let tag = function << 4 | SOFTWARE_ID;
    let deadline = Instant::now() + REPLY_TIMEOUT;
    let mut buf = [0u8; 64];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Error::NoReply);
        }
        let n = dev
            .read_timeout(&mut buf, left.as_millis().max(1) as i32)
            .map_err(Error::hid("read"))?;
        if n < LONG_LEN || buf[0] != LONG_REPORT {
            continue;
        }
        if buf[2] == feature && buf[3] == tag {
            return Ok(buf[4..20].try_into().unwrap());
        }
        if buf[2] == ERROR && buf[3] == feature && buf[4] == tag {
            return Err(Error::Refused(buf[5]));
        }
    }
}

impl Link<'_> {
    /// None if the device does not have the feature.
    fn index(&mut self, feature: u16) -> Result<Option<u8>> {
        let index = match self.indexes.get(&feature) {
            Some(index) => *index,
            None => {
                let index = call(&self.dev, ROOT_INDEX, 0, &feature.to_be_bytes())?[0];
                self.indexes.insert(feature, index);
                index
            }
        };
        Ok((index != 0).then_some(index))
    }

    fn change_host(&mut self) -> Result<u8> {
        self.index(FEATURE_CHANGE_HOST)?
            .ok_or(Error::Unsupported("switching computers"))
    }

    pub fn host_info(&mut self) -> Result<HostInfo> {
        let index = self.change_host()?;
        let reply = call(&self.dev, index, 0, &[])?;
        Ok(HostInfo {
            count: reply[0],
            current: reply[1],
        })
    }

    /// Moves the device to another host, counted from zero. It disconnects
    /// instead of replying, so success can only be seen by it going away.
    pub fn set_host(&mut self, host: u8) -> Result<()> {
        let index = self.change_host()?;
        send(&self.dev, index, 1, &[host])
    }

    pub fn battery(&mut self) -> Result<Battery> {
        if let Some(index) = self.index(FEATURE_UNIFIED_BATTERY)? {
            let reply = call(&self.dev, index, 1, &[])?;
            return Ok(Battery {
                percent: reply[0],
                charging: reply[3] != 0,
            });
        }
        let index = self
            .index(FEATURE_BATTERY_STATUS)?
            .ok_or(Error::Unsupported("reporting its battery"))?;
        let reply = call(&self.dev, index, 0, &[])?;
        Ok(Battery {
            percent: reply[0],
            // 0 is discharging, 1 to 4 are stages of charging, the rest errors.
            charging: (1..=4).contains(&reply[2]),
        })
    }

    pub fn dpi(&mut self) -> Result<Option<Dpi>> {
        let Some(index) = self.index(FEATURE_DPI)? else {
            return Ok(None);
        };
        let supported = call(&self.dev, index, 1, &[0])?;
        let (min, max, step) = dpi_range(&supported[1..]).ok_or(Error::UnexpectedReply)?;
        let reply = call(&self.dev, index, 2, &[0])?;
        let current = u16::from_be_bytes([reply[1], reply[2]]);
        let default = u16::from_be_bytes([reply[3], reply[4]]);
        Ok(Some(Dpi {
            // 0 means "the default".
            current: if current == 0 { default } else { current },
            default,
            min,
            max,
            step,
        }))
    }

    pub fn set_dpi(&mut self, dpi: u16) -> Result<()> {
        let index = self
            .index(FEATURE_DPI)?
            .ok_or(Error::Unsupported("changing the DPI"))?;
        let [high, low] = dpi.to_be_bytes();
        call(&self.dev, index, 3, &[0, high, low]).map(drop)
    }

    /// Index of the SmartShift feature and the number of its read function;
    /// the write function follows it.
    fn smart_shift(&mut self) -> Result<Option<(u8, u8)>> {
        if let Some(index) = self.index(FEATURE_SMART_SHIFT_ENHANCED)? {
            return Ok(Some((index, 1)));
        }
        Ok(self.index(FEATURE_SMART_SHIFT)?.map(|index| (index, 0)))
    }

    pub fn wheel(&mut self) -> Result<Option<Wheel>> {
        let Some((index, read)) = self.smart_shift()? else {
            return Ok(None);
        };
        let reply = call(&self.dev, index, read, &[])?;
        let mode = match (reply[0], reply[1]) {
            (WHEEL_FREE, _) => WheelMode::Free,
            (_, NEVER) => WheelMode::Ratchet,
            _ => WheelMode::Auto,
        };
        Ok(Some(Wheel {
            mode,
            force: reply[1],
        }))
    }

    pub fn set_wheel(&mut self, wheel: Wheel) -> Result<()> {
        let (index, read) = self
            .smart_shift()?
            .ok_or(Error::Unsupported("SmartShift"))?;
        // A zero leaves that value as it is.
        let params = match wheel.mode {
            WheelMode::Free => [WHEEL_FREE, 0, 0],
            WheelMode::Ratchet => [WHEEL_RATCHET, NEVER, 0],
            WheelMode::Auto => [WHEEL_RATCHET, wheel.force, 0],
        };
        call(&self.dev, index, read + 1, &params).map(drop)
    }
}

/// Smallest and largest value and the step between them, from a list of
/// big-endian values ending in zero. A value from 0xE000 up is not a DPI but
/// says that everything in between, in steps of the lower bits, is possible.
fn dpi_range(list: &[u8]) -> Option<(u16, u16, u16)> {
    let (mut values, mut step) = (Vec::new(), 0);
    for pair in list.as_chunks().0 {
        match u16::from_be_bytes(*pair) {
            0 => break,
            value if value >= 0xE000 => step = value & 0x1FFF,
            value => values.push(value),
        }
    }
    let (min, max) = (*values.iter().min()?, *values.iter().max()?);
    if step == 0 {
        // Separate values: the closest ones are the step.
        values.sort();
        step = values.windows(2).map(|w| w[1] - w[0]).min().unwrap_or(1);
    }
    Some((min, max, step.max(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpi_lists() {
        let range = [0x00, 0xC8, 0xE0, 0x32, 0x1F, 0x40, 0, 0];
        assert_eq!(dpi_range(&range), Some((200, 8000, 50)));
        let values = [0x01, 0x90, 0x03, 0x20, 0x06, 0x40, 0, 0];
        assert_eq!(dpi_range(&values), Some((400, 1600, 400)));
        assert_eq!(dpi_range(&[0, 0]), None);
    }
}
