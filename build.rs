fn main() {
    println!("cargo:rustc-check-cfg=cfg(bundled_noto_sans)");
    println!("cargo:rustc-check-cfg=cfg(bundled_jetbrains_mono)");
    check_fonts("bundled_noto_sans", &[
        "NotoSans-Regular.ttf", "NotoSans-Medium.ttf", "NotoSans-SemiBold.ttf",
        "NotoSans-Bold.ttf", "NotoSans-Italic.ttf", "NotoSans-BoldItalic.ttf",
    ]);
    check_fonts("bundled_jetbrains_mono", &["JetBrainsMono-Regular.ttf"]);
    // Embed the app icon in the Windows exe (taskbar, Explorer, Alt+Tab).
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("assets/icon.ico", "1");
        res.compile().expect("could not embed assets/icon.ico");
    }
    println!("cargo:rerun-if-changed=assets/icon.ico");
}

fn check_fonts(cfg: &str, files: &[&str]) {
    let mut available = true;
    for file in files {
        let path = std::path::Path::new("assets/fonts").join(file);
        println!("cargo:rerun-if-changed={}", path.display());
        available &= std::fs::read(&path).is_ok_and(|bytes| {
            bytes.len() > 12 && bytes.starts_with(&[0, 1, 0, 0])
        });
    }
    if available {
        println!("cargo:rustc-cfg={cfg}");
    }
}
