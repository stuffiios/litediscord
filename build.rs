fn main() {
    // Embed the app icon in the Windows exe (taskbar, Explorer, Alt+Tab).
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("assets/icon.ico", "1");
        res.compile().expect("could not embed assets/icon.ico");
    }
    println!("cargo:rerun-if-changed=assets/icon.ico");
}
