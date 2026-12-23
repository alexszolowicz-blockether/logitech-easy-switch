//! Cheap "is this device connected to this computer right now?" checks.
//!
//! The daemon asks several times a second, so neither version opens a device
//! or talks to it.

pub use imp::is_connected;

#[cfg(target_os = "macos")]
mod imp {
    use core_foundation::base::TCFType;
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::number::CFNumber;
    use core_foundation::string::CFString;
    use io_kit_sys::{
        IOObjectRelease, IOServiceGetMatchingService, kIOMasterPortDefault,
        keys::kIOPropertyMatchKey,
    };

    /// macOS removes a Bluetooth LE device from the registry when it disconnects.
    pub fn is_connected(vendor: u16, product: u16) -> bool {
        let ids = CFDictionary::from_CFType_pairs(&[
            (
                CFString::from_static_string("VendorID"),
                CFNumber::from(vendor as i32),
            ),
            (
                CFString::from_static_string("ProductID"),
                CFNumber::from(product as i32),
            ),
        ]);
        // SAFETY: a constant, NUL-terminated string from the IOKit headers.
        let key = unsafe { std::ffi::CStr::from_ptr(kIOPropertyMatchKey) };
        let matching = CFDictionary::from_CFType_pairs(&[
            (
                CFString::from_static_string("IOProviderClass"),
                CFString::from_static_string("IOHIDDevice").as_CFType(),
            ),
            (CFString::new(key.to_str().unwrap()), ids.as_CFType()),
        ]);
        // IOServiceGetMatchingService consumes one reference to the dictionary.
        std::mem::forget(matching.clone());
        // SAFETY: the dictionary is alive and has the extra reference; the service
        // is released once, and only if there is one.
        unsafe {
            let service =
                IOServiceGetMatchingService(kIOMasterPortDefault, matching.as_concrete_TypeRef());
            if service != 0 {
                IOObjectRelease(service);
            }
            service != 0
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::ptr::null;

    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
        CM_Get_Device_Interface_ListW, CR_BUFFER_SMALL, CR_SUCCESS,
    };
    use windows_sys::Win32::Devices::HumanInterfaceDevice::HidD_GetHidGuid;

    /// Windows keeps the Bluetooth node of a disconnected device, but its HID
    /// interfaces are only "present" while it is connected.
    pub fn is_connected(vendor: u16, product: u16) -> bool {
        // "02" marks a vendor id assigned by the USB forum.
        let ids = format!("vid&02{vendor:04x}_pid&{product:04x}");
        present_hid_interfaces().to_lowercase().contains(&ids)
    }

    /// Paths of all present HID interfaces, separated by NUL.
    fn present_hid_interfaces() -> String {
        // SAFETY: a GUID may be all zeros, and the buffer is as long as we say.
        unsafe {
            let mut hid = std::mem::zeroed();
            HidD_GetHidGuid(&mut hid);
            loop {
                let mut len = 0;
                let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
                if CM_Get_Device_Interface_List_SizeW(&mut len, &hid, null(), flags) != CR_SUCCESS {
                    return String::new();
                }
                let mut buf = vec![0u16; len as usize];
                match CM_Get_Device_Interface_ListW(&hid, null(), buf.as_mut_ptr(), len, flags) {
                    CR_SUCCESS => return String::from_utf16_lossy(&buf),
                    // A device arrived between the two calls.
                    CR_BUFFER_SMALL => continue,
                    _ => return String::new(),
                }
            }
        }
    }
}
