//! Pulls the icon out of a running program's .exe (Windows only) so any detected
//! app, not just games in Discord's list, can show its real icon.

use std::path::PathBuf;

fn hash(s: &str) -> u64 {
    // FNV-1a: stable across runs, unlike the std hasher.
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.to_lowercase().bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn cache_path(exe_path: &str) -> PathBuf {
    crate::config::dir()
        .join("icons-v2")
        .join(format!("{:016x}.png", hash(exe_path)))
}

/// PowerShell that saves the exe's icon as a PNG.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn script(exe: &str, out: &str) -> String {
    let q = |s: &str| s.replace('\'', "''");
    format!(
        "Add-Type -AssemblyName System.Drawing; \
         $i = [System.Drawing.Icon]::ExtractAssociatedIcon('{}'); \
         if ($i) {{ \
             try {{ $b = $i.ToBitmap(); try {{ $b.Save('{}', [System.Drawing.Imaging.ImageFormat]::Png) }} \
                 finally {{ $b.Dispose() }} }} finally {{ $i.Dispose() }} \
         }}",
        q(exe),
        q(out)
    )
}

/// Returns the cached or freshly extracted PNG path, or `None` if it can't be had.
pub async fn extract(exe_path: String) -> Option<PathBuf> {
    tokio::task::spawn_blocking(move || extract_blocking(&exe_path))
        .await
        .ok()
        .flatten()
}

fn extract_blocking(exe_path: &str) -> Option<PathBuf> {
    let out = cache_path(exe_path);
    if std::fs::metadata(&out).is_ok_and(|metadata| metadata.len() > 0) {
        return Some(out);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if !std::path::Path::new(exe_path).is_file() {
            return None;
        }
        std::fs::create_dir_all(out.parent()?).ok()?;
        let status = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(script(exe_path, &out.to_string_lossy()))
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .status()
            .ok()?;
        if status.success() && out.exists() {
            return Some(out);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_escapes_quotes() {
        let s = script("C:\\Users\\O'Neil\\app.exe", "C:\\out.png");
        assert!(s.contains("O''Neil"));
        assert!(s.contains("ExtractAssociatedIcon"));
    }

    #[test]
    fn cache_path_is_stable_and_case_insensitive() {
        assert_eq!(cache_path("C:\\A\\B.exe"), cache_path("c:\\a\\b.EXE"));
        assert_ne!(cache_path("C:\\A\\B.exe"), cache_path("C:\\A\\C.exe"));
    }

    #[test]
    fn missing_exe_gives_none_off_windows() {
        #[cfg(not(windows))]
        assert!(extract_blocking("/definitely/not/here.exe").is_none());
    }
}
