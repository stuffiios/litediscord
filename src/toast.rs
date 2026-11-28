//! Windows desktop notifications, shown through PowerShell's toast API.
//! Nothing stays resident: a PowerShell process runs only for the moment a toast is shown.

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// PowerShell source that shows one toast. Contains no double quotes.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn script(title: &str, body: &str) -> String {
    let clean = |s: &str| {
        let one: String = s.replace(['\r', '\n'], " ").chars().take(200).collect();
        xml_escape(&one).replace('\'', "''")
    };
    format!(
        "$ErrorActionPreference='SilentlyContinue';\
         [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null;\
         [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null;\
         $x = New-Object Windows.Data.Xml.Dom.XmlDocument;\
         $x.LoadXml('<toast><visual><binding template=''ToastGeneric''><text>{}</text><text>{}</text></binding></visual></toast>');\
         $t = [Windows.UI.Notifications.ToastNotification]::new($x);\
         [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('{{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}}\\WindowsPowerShell\\v1.0\\powershell.exe').Show($t)",
        clean(title),
        clean(body)
    )
}

/// Shows a notification. Does nothing outside Windows.
pub async fn show(title: String, body: String) {
    #[cfg(windows)]
    {
        let _ = tokio::task::spawn_blocking(move || {
            use std::os::windows::process::CommandExt;
            let _ = std::process::Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", &script(&title, &body)])
                .creation_flags(0x0800_0000)
                .status();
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
    }
}
