//! Windows desktop notifications, shown through PowerShell's toast API.
//! Nothing stays resident: a PowerShell process runs only for the moment a toast is shown.

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// The id Windows files our notifications under. Its display name is "Discord".
#[cfg_attr(not(windows), allow(dead_code))]
const APP_ID: &str = "DiscordLite";

fn toast_xml(title: &str, body: &str) -> String {
    let clean = |s: &str| {
        let one: String = s.replace(['\r', '\n'], " ").chars().take(200).collect();
        xml_escape(&one)
    };
    format!(
        "<toast><visual><binding template='ToastGeneric'><text>{}</text><text>{}</text></binding></visual></toast>",
        clean(title),
        clean(body)
    )
}

/// PowerShell fallback that shows one toast. Contains no double quotes.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn script(title: &str, body: &str) -> String {
    let xml = toast_xml(title, body).replace('\'', "''");
    format!(
        "$ErrorActionPreference='SilentlyContinue';\
         [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null;\
         [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null;\
         $x = New-Object Windows.Data.Xml.Dom.XmlDocument;\
         $x.LoadXml('{xml}');\
         $t = [Windows.UI.Notifications.ToastNotification]::new($x);\
         [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('{APP_ID}').Show($t)"
    )
}

#[cfg(windows)]
mod win {
    use std::os::windows::process::CommandExt;
    use std::sync::Once;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    use windows::core::HSTRING;

    const NO_WINDOW: u32 = 0x0800_0000;

    /// Tells Windows that "DiscordLite" is called "Discord" and has our icon,
    /// so toasts show that name instead of "Windows PowerShell".
    pub fn register() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            let dir = crate::config::dir();
            let _ = std::fs::create_dir_all(&dir);
            let icon = dir.join("icon.png");
            let _ = std::fs::write(&icon, include_bytes!("../assets/icon.png"));
            let key = format!(r"HKCU\Software\Classes\AppUserModelId\{}", super::APP_ID);
            let icon = icon.to_string_lossy().to_string();
            for (name, value) in [
                ("DisplayName", "Discord"),
                ("IconUri", icon.as_str()),
                ("IconBackgroundColor", "FF8B0000"),
            ] {
                let _ = std::process::Command::new("reg")
                    .args(["add", &key, "/v", name, "/t", "REG_SZ", "/d", value, "/f"])
                    .creation_flags(NO_WINDOW)
                    .status();
            }
        });
    }

    /// Shows the toast directly through the Windows API (instant, no extra process).
    pub fn show(xml: &str) -> windows::core::Result<()> {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(xml))?;
        let toast = ToastNotification::CreateToastNotification(&doc)?;
        let notifier =
            ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(super::APP_ID))?;
        notifier.Show(&toast)?;
        Ok(())
    }
}

/// Shows a notification. Does nothing outside Windows.
pub async fn show(title: String, body: String) {
    #[cfg(windows)]
    {
        let _ = tokio::task::spawn_blocking(move || {
            win::register();
            if win::show(&toast_xml(&title, &body)).is_err() {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new("powershell")
                    .args(["-NoProfile", "-NonInteractive", "-Command", &script(&title, &body)])
                    .creation_flags(0x0800_0000)
                    .status();
            }
        })
        .await;
    }
    #[cfg(not(windows))]
    {
        let _ = (title, body);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_escapes_and_has_no_double_quotes() {
        let s = script("A & B <x>", "it's \"quoted\"\nnext line");
        assert!(s.contains("A &amp; B &lt;x&gt;"));
        assert!(s.contains("it&apos;s"));
        assert!(!s.contains('"'));
        assert!(!s.contains('\n'));
        assert!(s.contains("DiscordLite"));
    }

    #[test]
    fn toast_xml_is_escaped() {
        let x = toast_xml("a<b", "c&d");
        assert!(x.contains("a&lt;b") && x.contains("c&amp;d"));
    }
}
