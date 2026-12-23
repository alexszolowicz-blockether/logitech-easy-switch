//! The settings window of `lesd`.
//!
//! It never touches the devices. It changes `config.toml`, tells the daemon to
//! read it again, and shows what the daemons on both computers report.

#![windows_subsystem = "windows"]

mod settings_file;
mod window;

use gpui_kit::component::Theme;
use gpui_kit::{
    App, AppContext as _, Bounds, KeyBinding, Menu, MenuItem, TitlebarOptions, WindowBounds,
    WindowOptions, actions, px, size,
};

actions!(les, [Quit]);

fn main() {
    #[cfg(windows)]
    if show_running() {
        return;
    }
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            cx.on_action(|_: &Quit, cx| cx.quit());
            let (quit, close) = if cfg!(target_os = "macos") {
                ("cmd-q", "cmd-w")
            } else {
                ("ctrl-q", "ctrl-w")
            };
            cx.bind_keys([quit, close].map(|keys| KeyBinding::new(keys, Quit, None)));
            cx.set_menus([
                Menu::new("Easy Switch").items([MenuItem::action("Quit Easy Switch", Quit)])
            ]);
            cx.on_window_closed(|cx, _| cx.quit()).detach();

            let size = size(px(480.), px(850.));
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
                window_min_size: Some(gpui_kit::size(px(420.), px(400.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Easy Switch".into()),
                    ..Default::default()
                }),
                app_id: Some("com.blockether.les".into()),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                Theme::sync_system_appearance(Some(window), cx);
                window
                    .observe_window_appearance(|window, cx| {
                        Theme::sync_system_appearance(Some(window), cx)
                    })
                    .detach();
                cx.new(|cx| window::SettingsWindow::new(window, cx))
            })
            .detach();
            cx.activate(true);
        });
}

/// Brings the window to the front if it is open already. macOS does that itself.
#[cfg(windows)]
fn show_running() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow,
    };
    use windows_sys::w;

    // SAFETY: both strings are constant and NUL-terminated, and Windows checks
    // the handle itself if the window closes in the meantime.
    unsafe {
        // The class is what GPUI gives all its windows.
        let window = FindWindowW(w!("Zed::Window"), w!("Easy Switch"));
        if window.is_null() {
            return false;
        }
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        }
        SetForegroundWindow(window);
        true
    }
}
