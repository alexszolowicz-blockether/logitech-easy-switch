//! Desktop notifications.

use std::io;

#[cfg(target_os = "macos")]
pub fn show(title: &str, text: &str) -> io::Result<()> {
    // Passed as arguments, so nothing in them can be run as a script.
    let script = "on run {title, message}\ndisplay notification message with title title\nend run";
    let output = std::process::Command::new("/usr/bin/osascript")
        .args(["-e", script, title, text])
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim(),
        ))
    }
}

/// Windows shows notifications only for registered applications:
/// `scripts/install-windows.ps1` registers this one.
#[cfg(windows)]
pub fn show(title: &str, text: &str) -> io::Result<()> {
    use windows::UI::Notifications::{
        ToastNotification, ToastNotificationManager, ToastTemplateType,
    };
    use windows::core::HSTRING;

    let toast = || -> windows::core::Result<()> {
        let xml = ToastNotificationManager::GetTemplateContent(ToastTemplateType::ToastText02)?;
        let lines = xml.GetElementsByTagName(&HSTRING::from("text"))?;
        for (i, line) in [title, text].into_iter().enumerate() {
            let node = xml.CreateTextNode(&HSTRING::from(line))?;
            lines.Item(i as u32)?.AppendChild(&node)?;
        }
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from("Blockether.les"))?
            .Show(&ToastNotification::CreateToastNotification(&xml)?)
    };
    Ok(toast()?)
}
