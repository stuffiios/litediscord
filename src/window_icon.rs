use iced::window::{Window, raw_window_handle::RawWindowHandle};
use windows::Win32::{
    Foundation::{HINSTANCE, HWND, LPARAM, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::{ICON_BIG, ICON_SMALL, LoadIconW, SendMessageW, WM_SETICON},
};
use windows::core::PCWSTR;

pub fn apply(window: &dyn Window) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };

    // Resource 1 is the shared icon compiled into this executable by build.rs.
    // The window handle remains valid for this callback. Windows owns the shared icon.
    unsafe {
        let Ok(module) = GetModuleHandleW(PCWSTR::null()) else {
            return;
        };
        let Ok(icon) = LoadIconW(HINSTANCE(module.0), PCWSTR(1usize as *const u16)) else {
            return;
        };
        let hwnd = HWND(handle.hwnd.get() as *mut _);
        for size in [ICON_BIG, ICON_SMALL] {
            SendMessageW(hwnd, WM_SETICON, WPARAM(size as usize), LPARAM(icon.0 as isize));
        }
    }
}
