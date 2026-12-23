//! The icon in the menu bar, or next to the clock on Windows.

use std::process::Command;
use std::time::Duration;

use les::status::DeviceStatus;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::Shared;

const REFRESH: Duration = Duration::from_secs(1);

/// Shows the icon while the configuration says so. Never returns: Quit in the
/// menu ends the process.
pub fn run(shared: &Shared) -> ! {
    let mut events = system::Events::new();
    let mut tray: Option<Tray> = None;
    let mut failed = false;
    loop {
        events.handle(REFRESH);

        let (wanted, status) = {
            let state = shared.state();
            (state.config.tray, state.status)
        };
        match &tray {
            Some(_) if !wanted => tray = None,
            Some(tray) => tray.show(status.keyboard, status.mouse),
            None if wanted => match Tray::new() {
                Ok(new) => tray = Some(new),
                // At login the taskbar may not be there yet, so keep trying.
                Err(error) if !failed => {
                    shared.log.line(format!("icon: {error}"));
                    failed = true;
                }
                Err(_) => {}
            },
            None => {}
        }

        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            // On the Mac a click opens the menu, as everywhere in the menu bar.
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
                && cfg!(windows)
            {
                open_settings(shared);
            }
        }
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            let Some(tray) = &tray else { continue };
            if event.id() == tray.settings.id() {
                open_settings(shared);
            } else if event.id() == tray.quit.id() {
                shared.log.line("quit from the menu");
                std::process::exit(0);
            }
        }
    }
}

struct Tray {
    keyboard: MenuItem,
    mouse: MenuItem,
    settings: MenuItem,
    quit: MenuItem,
    _icon: TrayIcon,
}

impl Tray {
    fn new() -> anyhow::Result<Self> {
        let keyboard = MenuItem::new("Keyboard", false, None);
        let mouse = MenuItem::new("Mouse", false, None);
        let settings = MenuItem::new("Settings…", true, None);
        let quit = MenuItem::new("Quit", true, None);
        let menu = Menu::with_items(&[
            &keyboard,
            &mouse,
            &PredefinedMenuItem::separator(),
            &settings,
            &quit,
        ])?;
        let builder = TrayIconBuilder::new();
        #[cfg(target_os = "macos")]
        let builder = builder.with_icon_templated(icon()?);
        #[cfg(windows)]
        let builder = builder.with_icon(icon()?);
        let icon = builder
            .with_tooltip("Easy Switch")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(cfg!(target_os = "macos"))
            .build()?;
        Ok(Self {
            keyboard,
            mouse,
            settings,
            quit,
            _icon: icon,
        })
    }

    fn show(&self, keyboard: DeviceStatus, mouse: DeviceStatus) {
        for (item, name, device) in [
            (&self.keyboard, "Keyboard", keyboard),
            (&self.mouse, "Mouse", mouse),
        ] {
            let text = format!("{name}: {}", describe(device));
            if item.text() != text {
                item.set_text(text);
            }
        }
    }
}

fn describe(device: DeviceStatus) -> String {
    match device.battery {
        _ if !device.connected => "not on this computer".into(),
        Some(b) if b.charging => format!("{}%, charging", b.percent),
        Some(b) => format!("{}%", b.percent),
        None => "connected".into(),
    }
}

fn open_settings(shared: &Shared) {
    let result = if cfg!(target_os = "macos") {
        Command::new("/usr/bin/open")
            .args(["-b", "com.blockether.les.settings"])
            .spawn()
    } else {
        std::env::current_exe()
            .and_then(|lesd| Command::new(lesd.with_file_name("les-app.exe")).spawn())
    };
    match result {
        // Someone has to collect it when it ends.
        Ok(mut app) => drop(std::thread::spawn(move || app.wait())),
        Err(error) => shared.log.line(format!("open settings: {error}")),
    }
}

/// The icon of the program, from its own file.
#[cfg(windows)]
fn icon() -> Result<Icon, tray_icon::BadIcon> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};

    // SAFETY: takes a plain number and has no requirements.
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) } as u32;
    Icon::from_resource(1, Some((size, size)))
}

/// A mouse seen from above. Only its shape counts: macOS picks the color that
/// suits the menu bar.
#[cfg(target_os = "macos")]
fn icon() -> Result<Icon, tray_icon::BadIcon> {
    const SIZE: u32 = 36;
    // Distance from an upright pill in the middle of the icon.
    let pill = |x: f32, y: f32, middle: f32, half_length: f32| {
        let y = (y - middle).abs() - half_length;
        (x - SIZE as f32 / 2.).hypot(y.max(0.))
    };
    let mut rgba = Vec::new();
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
            let outline = 1.5 - (pill(x, y, 18., 5.) - 9.).abs();
            let wheel = 1.5 - pill(x, y, 13., 2.);
            let alpha = (outline.max(wheel) + 0.5).clamp(0., 1.);
            rgba.extend([0, 0, 0, (alpha * 255.) as u8]);
        }
    }
    Icon::from_rgba(rgba, SIZE, SIZE)
}

#[cfg(target_os = "macos")]
mod system {
    use std::time::Duration;

    use objc2::MainThreadMarker;
    use objc2::rc::{Retained, autoreleasepool};
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSEventMask};
    use objc2_foundation::{NSDate, NSDefaultRunLoopMode};

    pub struct Events(Retained<NSApplication>);

    impl Events {
        pub fn new() -> Self {
            let app = NSApplication::sharedApplication(MainThreadMarker::new().unwrap());
            // No Dock icon.
            app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
            app.finishLaunching();
            Self(app)
        }

        /// Waits for a click, or until `timeout`, and has the system handle it.
        pub fn handle(&mut self, timeout: Duration) {
            autoreleasepool(|_| {
                let until = NSDate::dateWithTimeIntervalSinceNow(timeout.as_secs_f64());
                // SAFETY: a constant that AppKit sets before any of our code runs.
                let mode = unsafe { NSDefaultRunLoopMode };
                let event = self.0.nextEventMatchingMask_untilDate_inMode_dequeue(
                    NSEventMask::Any,
                    Some(&until),
                    mode,
                    true,
                );
                if let Some(event) = event {
                    self.0.sendEvent(&event);
                }
            });
        }
    }
}

#[cfg(windows)]
mod system {
    use std::ptr::{null, null_mut};
    use std::time::Duration;

    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT,
        TranslateMessage,
    };

    pub struct Events;

    impl Events {
        pub fn new() -> Self {
            // Otherwise Windows draws the menu small and stretches it.
            // SAFETY: only takes a predefined constant.
            unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
            Self
        }

        /// Waits for a click, or until `timeout`, and has the system handle it.
        pub fn handle(&mut self, timeout: Duration) {
            // SAFETY: no handles to wait for, so a null list is allowed; the message
            // is plain data that PeekMessageW fills in before it is used.
            unsafe {
                MsgWaitForMultipleObjects(0, null(), 0, timeout.as_millis() as u32, QS_ALLINPUT);
                let mut message = std::mem::zeroed();
                while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        }
    }
}
