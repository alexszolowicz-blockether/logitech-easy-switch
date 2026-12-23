//! Keeps a Logitech mouse on the same computer as the keyboard.
//!
//! Shared by the `lesd` daemon, the `les` command and the settings window.

pub mod battery;
pub mod config;
pub mod follow;
pub mod hidpp;
pub mod mover;
pub mod net;
pub mod notify;
pub mod permission;
pub mod presence;
pub mod status;
