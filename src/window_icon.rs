use iced::window::{Window, raw_window_handle::RawWindowHandle};
use windows::Win32::{
    Foundation::{HINSTANCE, HWND, LPARAM, WPARAM},
    System::{
        Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize},
        LibraryLoader::GetModuleHandleW,
    },
    UI::{
        Shell::{ITaskbarList3, TaskbarList},
        WindowsAndMessaging::{CreateIcon, DestroyIcon, HICON, ICON_BIG, ICON_SMALL, LoadIconW, SendMessageW, WM_SETICON},
    },
};
use windows::core::PCWSTR;

fn native_handle(window: &dyn Window) -> Option<HWND> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return None;
    };
    Some(HWND(handle.hwnd.get() as *mut _))
}

pub fn apply(window: &dyn Window) {
    let Some(hwnd) = native_handle(window) else {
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
        for size in [ICON_BIG, ICON_SMALL] {
            SendMessageW(hwnd, WM_SETICON, WPARAM(size as usize), LPARAM(icon.0 as isize));
        }
    }
}

pub fn set_badge(window: &dyn Window, count: u32) {
    let Some(hwnd) = native_handle(window) else {
        return;
    };

    // Work on the window thread. Balance successful COM initialization, including S_FALSE.
    unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let _ = set_overlay(hwnd, count);
        if initialized {
            CoUninitialize();
        }
    }
}

unsafe fn set_overlay(hwnd: HWND, count: u32) -> windows::core::Result<()> {
    // The HWND is valid for the window callback. The taskbar copies the overlay icon.
    unsafe {
        let taskbar: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
        taskbar.HrInit()?;
        if count == 0 {
            return taskbar.SetOverlayIcon(hwnd, HICON::default(), PCWSTR::null());
        }

        let (mask, pixels) = badge_pixels(count);
        let module = GetModuleHandleW(PCWSTR::null())?;
        let icon = CreateIcon(HINSTANCE(module.0), 16, 16, 1, 32, mask.as_ptr(), pixels.as_ptr())?;
        let description: Vec<u16> = format!("{count} unread notifications")
            .encode_utf16()
            .chain([0])
            .collect();
        let result = taskbar.SetOverlayIcon(hwnd, icon, PCWSTR(description.as_ptr()));
        let _ = DestroyIcon(icon);
        result
    }
}

fn badge_pixels(count: u32) -> ([u8; 32], [u8; 1024]) {
    const GLYPHS: [[u8; 5]; 11] = [
        [7, 5, 5, 5, 7], [2, 6, 2, 2, 7], [7, 1, 7, 4, 7],
        [7, 1, 7, 1, 7], [5, 5, 7, 1, 1], [7, 4, 7, 1, 7],
        [7, 4, 7, 5, 7], [7, 1, 1, 2, 2], [7, 5, 7, 5, 7],
        [7, 5, 7, 1, 7], [0, 2, 7, 2, 0],
    ];
    let mut mask = [0xff; 32];
    let mut pixels = [0; 1024];
    // CreateIcon takes bottom-up, word-aligned transparency masks and BGRA pixels.
    for y in 0..16 {
        for x in 0..16 {
            let dx = 2 * x as i32 - 15;
            let dy = 2 * y as i32 - 15;
            if dx * dx + dy * dy <= 15 * 15 {
                let row = 15 - y;
                mask[row * 2 + x / 8] &= !(0x80 >> (x % 8));
                let offset = (row * 16 + x) * 4;
                pixels[offset..offset + 4].copy_from_slice(&[68, 45, 215, 255]);
            }
        }
    }

    let label = if count > 99 { "99+".to_string() } else { count.to_string() };
    let scale = if label.len() == 1 { 2 } else { 1 };
    let left = (16 - (label.len() * 4 - 1) * scale) / 2;
    let top = (16 - 5 * scale) / 2;
    for (index, digit) in label.bytes().enumerate() {
        let glyph = GLYPHS[if digit == b'+' { 10 } else { (digit - b'0') as usize }];
        for (y, row) in glyph.into_iter().enumerate() {
            for x in 0..3 {
                if row & (4 >> x) == 0 {
                    continue;
                }
                for dy in 0..scale {
                    for dx in 0..scale {
                        let px = left + (index * 4 + x) * scale + dx;
                        let py = top + y * scale + dy;
                        let offset = ((15 - py) * 16 + px) * 4;
                        pixels[offset..offset + 4].fill(255);
                    }
                }
            }
        }
    }

    (mask, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_has_transparent_corners_and_draws_counts() {
        let (mask, one) = badge_pixels(1);
        let (_, many) = badge_pixels(99);
        assert_eq!(&one[..4], &[0; 4]);
        assert_eq!(mask[0] & 0x80, 0x80);
        assert!(one.chunks_exact(4).any(|pixel| pixel == [255; 4]));
        assert_ne!(one, many);
        assert_eq!(badge_pixels(100), badge_pixels(u32::MAX));
    }
}
