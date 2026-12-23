//! macOS only lets a program talk to a mouse or keyboard once the user has
//! allowed it in System Settings > Privacy & Security > Input Monitoring.

#[cfg(target_os = "macos")]
mod imp {
    const LISTEN_EVENT: u32 = 1;
    const GRANTED: u32 = 0;

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOHIDCheckAccess(request: u32) -> u32;
        fn IOHIDRequestAccess(request: u32) -> bool;
    }

    /// Asks the user the first time it is called without permission.
    pub fn granted() -> bool {
        // SAFETY: both take and return plain numbers and may be called any time.
        unsafe { IOHIDCheckAccess(LISTEN_EVENT) == GRANTED || IOHIDRequestAccess(LISTEN_EVENT) }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    pub fn granted() -> bool {
        true
    }
}

pub use imp::granted;
