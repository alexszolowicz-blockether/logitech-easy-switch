//! `config.toml`, which every program here reads.

use std::net::SocketAddr;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The messages include the cause, so it is not a `source` as well.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("{}: {error}", path.display())]
    Read {
        path: PathBuf,
        error: std::io::Error,
    },
    #[error("{}: {error}", path.display())]
    Parse { path: PathBuf, error: ParseError },
}

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error(transparent)]
    Toml(#[from] toml::de::Error),
    #[error("channel {0} is not 1, 2 or 3")]
    Channel(u8),
    #[error("channel and peer_channel are the same")]
    SameChannel,
    #[error("wheel_force {0} is not between {min} and {max}", min = WHEEL_FORCE.start(), max = WHEEL_FORCE.end())]
    WheelForce(u8),
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Address this computer listens on. Use the Tailscale one: it is what
    /// keeps strangers out.
    pub listen: SocketAddr,
    pub peer: SocketAddr,
    /// Easy-Switch channels as printed on the keys: 1, 2 or 3.
    pub channel: u8,
    pub peer_channel: u8,
    pub keyboard: Device,
    pub mouse: Device,
    /// Whether the mouse moves with the keyboard.
    #[serde(default = "default_follow")]
    pub follow: bool,
    /// Warn when a battery is at this many percent or less. 0 turns it off.
    #[serde(default = "default_low_battery")]
    pub low_battery: u8,
    /// Whether to show an icon in the menu bar, or next to the clock on Windows.
    #[serde(default = "default_tray")]
    pub tray: bool,
    /// Set on the mouse whenever it connects. Its default if missing.
    pub dpi: Option<u16>,
    /// Set likewise, but left alone if missing.
    pub wheel: Option<WheelMode>,
    /// How fast the wheel must spin to let go in the automatic mode, in
    /// quarter turns per second.
    #[serde(default = "default_wheel_force")]
    pub wheel_force: u8,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum WheelMode {
    /// Clicks, and spins freely once turned fast enough.
    Auto,
    /// Always clicks.
    Ratchet,
    /// Always spins freely.
    Free,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub vendor: u16,
    pub product: u16,
}

fn default_follow() -> bool {
    true
}

fn default_tray() -> bool {
    true
}

fn default_low_battery() -> u8 {
    20
}

pub const WHEEL_FORCE: std::ops::RangeInclusive<u8> = 1..=50;

/// What the MX Master 3S comes with.
fn default_wheel_force() -> u8 {
    10
}

pub fn dir() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA").expect("APPDATA is not set"))
            .join("logitech-easy-switch")
    } else {
        PathBuf::from(std::env::var_os("HOME").expect("HOME is not set"))
            .join(".config/logitech-easy-switch")
    }
}

pub fn path() -> PathBuf {
    dir().join("config.toml")
}

pub fn load() -> Result<Config, LoadError> {
    let path = path();
    match std::fs::read_to_string(&path) {
        Ok(text) => parse(&text).map_err(|error| LoadError::Parse { path, error }),
        Err(error) => Err(LoadError::Read { path, error }),
    }
}

pub fn parse(text: &str) -> Result<Config, ParseError> {
    let config: Config = toml::from_str(text)?;
    for channel in [config.channel, config.peer_channel] {
        if !(1..=3).contains(&channel) {
            return Err(ParseError::Channel(channel));
        }
    }
    if config.channel == config.peer_channel {
        return Err(ParseError::SameChannel);
    }
    if !WHEEL_FORCE.contains(&config.wheel_force) {
        return Err(ParseError::WheelForce(config.wheel_force));
    }
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"
        listen = "100.64.0.1:47811"
        peer = "100.64.0.2:47811"
        channel = 1
        peer_channel = 2
        keyboard = { vendor = 0x046d, product = 0xb361 }
        mouse = { vendor = 0x046d, product = 0xb034 }
    "#;

    #[test]
    fn mouse_settings_are_optional() {
        let config = parse(MINIMAL).unwrap();
        assert!(config.follow);
        assert_eq!(
            (config.low_battery, config.dpi, config.wheel),
            (20, None, None)
        );

        let config = parse(&format!("{MINIMAL}\ndpi = 1600\nwheel = \"ratchet\"")).unwrap();
        assert_eq!(
            (config.dpi, config.wheel),
            (Some(1600), Some(WheelMode::Ratchet))
        );
    }

    #[test]
    fn mistakes_are_refused() {
        for line in ["wheel_force = 0", "wheel = \"fast\"", "dip = 1600"] {
            assert!(parse(&format!("{MINIMAL}\n{line}")).is_err(), "{line}");
        }
        assert!(parse(&MINIMAL.replace("peer_channel = 2", "peer_channel = 1")).is_err());
    }
}
