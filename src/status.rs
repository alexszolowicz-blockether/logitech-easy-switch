//! What a daemon knows, as told to the settings window and the command line.

use std::net::SocketAddr;

use serde::{Deserialize, Serialize};

use crate::hidpp::Battery;
use crate::mover::MouseSettings;
use crate::net;

#[derive(Serialize, Deserialize, Debug, Default, Clone, Copy, PartialEq)]
pub struct Status {
    pub keyboard: DeviceStatus,
    pub mouse: DeviceStatus,
    /// From the last time the mouse was connected here.
    pub mouse_settings: Option<MouseSettings>,
}

#[derive(Serialize, Deserialize, Debug, Default, Clone, Copy, PartialEq)]
pub struct DeviceStatus {
    pub connected: bool,
    pub battery: Option<Battery>,
}

/// Why there is no status. Completes the sentence "lesd on that computer ...".
#[derive(thiserror::Error, Debug, Clone, Copy, PartialEq)]
pub enum FetchError {
    #[error("does not answer")]
    NoAnswer,
    #[error("runs another version")]
    OtherVersion,
}

pub fn fetch(from: SocketAddr) -> Result<Status, FetchError> {
    let reply = net::request(from, "status").map_err(|_| FetchError::NoAnswer)?;
    serde_json::from_str(&reply).map_err(|_| FetchError::OtherVersion)
}
