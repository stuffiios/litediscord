use iced::window::{Window, raw_window_handle::RawWindowHandle};
use image::{Rgba, RgbaImage, imageops};
use std::{cell::RefCell, sync::OnceLock};
use windows::Win32::{
    Foundation::{BOOL, HINSTANCE, HWND, LPARAM, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::{
        CreateIconFromResourceEx, DestroyIcon, HICON, ICON_BIG, ICON_SMALL, IMAGE_FLAGS,
        LoadIconW, SendMessageW, WM_SETICON,
    },
};
use windows::core::PCWSTR;

const SIZE: usize = 64;
const MASK_STRIDE: usize = SIZE.div_ceil(32) * 4;
const BITMAP_HEADER: usize = 40;
const COLOR_BYTES: usize = SIZE * SIZE * 4;
const RESOURCE_BYTES: usize = BITMAP_HEADER + COLOR_BYTES + MASK_STRIDE * SIZE;

struct OwnedIcon(HICON);

impl Drop for OwnedIcon {
    fn drop(&mut self) {
        // Only dynamically created icons are owned here. The resource icon is shared.
        unsafe { let _ = DestroyIcon(self.0); }
    }
}

thread_local! {
    static CURRENT_BADGE: RefCell<Option<OwnedIcon>> = const { RefCell::new(None) };
}

fn native_handle(window: &dyn Window) -> Option<HWND> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return None;
    };
    Some(HWND(handle.hwnd.get() as *mut _))
}

pub fn set_badge(window: &dyn Window, count: u32) {
    let Some(hwnd) = native_handle(window) else {
        return;
    };
    if count == 0 {
        // Resource 1 is the shared icon compiled into this executable by build.rs.
        unsafe {
            let Ok(module) = GetModuleHandleW(PCWSTR::null()) else { return };
            let Ok(icon) = LoadIconW(HINSTANCE(module.0), PCWSTR(1usize as *const u16)) else { return };
            apply_icon(hwnd, icon);
        }
        CURRENT_BADGE.with(|current| current.replace(None));
    } else if let Some(icon) = badged_icon(count) {
        // Windows retains the handles passed to WM_SETICON, so keep the icon alive
        // until both window icons have been replaced.
        unsafe { apply_icon(hwnd, icon.0); }
        CURRENT_BADGE.with(|current| current.replace(Some(icon)));
    }
}

unsafe fn apply_icon(hwnd: HWND, icon: HICON) {
    // The HWND is valid for this callback on iced's window thread.
    unsafe {
        for size in [ICON_BIG, ICON_SMALL] {
            SendMessageW(hwnd, WM_SETICON, WPARAM(size as usize), LPARAM(icon.0 as isize));
        }
    }
}

fn badge_pixels(count: u32) -> Option<RgbaImage> {
    static BASE: OnceLock<Option<RgbaImage>> = OnceLock::new();
    let base = BASE.get_or_init(|| {
        let decoded = image::load_from_memory_with_format(
            include_bytes!("../assets/icon.png"), image::ImageFormat::Png,
        ).ok()?;
        Some(imageops::resize(
            &decoded.to_rgba8(), SIZE as u32, SIZE as u32, imageops::FilterType::Lanczos3,
        ))
    }).as_ref()?;
    let mut pixels = base.clone();
    if count > 0 {
        draw_count(&mut pixels, count);
    }
    Some(pixels)
}

fn badged_icon(count: u32) -> Option<OwnedIcon> {
    let pixels = badge_pixels(count)?;
    let resource = icon_resource(&pixels);
    // The buffer uses the RT_ICON bitmap format and must remain live for this call.
    unsafe {
        CreateIconFromResourceEx(&resource.0, BOOL(1), 0x0003_0000, SIZE as i32, SIZE as i32, IMAGE_FLAGS(0))
            .ok()
            .map(OwnedIcon)
    }
}

fn draw_count(image: &mut RgbaImage, count: u32) {
    const GLYPHS: [[u8; 5]; 11] = [
        [7, 5, 5, 5, 7], [2, 6, 2, 2, 7], [7, 1, 7, 4, 7],
        [7, 1, 7, 1, 7], [5, 5, 7, 1, 1], [7, 4, 7, 1, 7],
        [7, 4, 7, 5, 7], [7, 1, 1, 2, 2], [7, 5, 7, 5, 7],
        [7, 5, 7, 1, 7], [0, 2, 7, 2, 0],
    ];
    const LEFT: usize = 32;
    const DIAMETER: usize = 32;
    for y in 0..DIAMETER {
        for x in 0..DIAMETER {
            let dx = 2 * x as i32 - 31;
            let dy = 2 * y as i32 - 31;
            let distance = dx * dx + dy * dy;
            if distance <= 31 * 31 {
                let color = if distance <= 26 * 26 {
                    Rgba([224, 45, 67, 255])
                } else {
                    Rgba([35, 26, 30, 255])
                };
                image.put_pixel((LEFT + x) as u32, y as u32, color);
            }
        }
    }

    let label = if count > 99 { "99+".to_string() } else { count.to_string() };
    let scale = if label.len() == 1 { 3 } else { 2 };
    let left = LEFT + (DIAMETER - (label.len() * 4 - 1) * scale) / 2;
    let top = (DIAMETER - 5 * scale) / 2;
    for (index, digit) in label.bytes().enumerate() {
        let glyph = GLYPHS[if digit == b'+' { 10 } else { (digit - b'0') as usize }];
        for (y, row) in glyph.into_iter().enumerate() {
            for x in 0..3 {
                if row & (4 >> x) != 0 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            let px = left + (index * 4 + x) * scale + dx;
                            let py = top + y * scale + dy;
                            image.put_pixel(px as u32, py as u32, Rgba([255, 255, 255, 255]));
                        }
                    }
                }
            }
        }
    }
}

#[repr(align(4))]
struct IconResource([u8; RESOURCE_BYTES]);

fn icon_resource(image: &RgbaImage) -> IconResource {
    let mut bytes = [0; RESOURCE_BYTES];
    bytes[0..4].copy_from_slice(&(BITMAP_HEADER as u32).to_le_bytes());
    bytes[4..8].copy_from_slice(&(SIZE as i32).to_le_bytes());
    // An icon DIB stores both the color bitmap and the monochrome transparency mask.
    bytes[8..12].copy_from_slice(&(2 * SIZE as i32).to_le_bytes());
    bytes[12..14].copy_from_slice(&1u16.to_le_bytes());
    bytes[14..16].copy_from_slice(&32u16.to_le_bytes());

    for y in 0..SIZE {
        let row = SIZE - 1 - y;
        for x in 0..SIZE {
            let [r, g, b, a] = image.get_pixel(x as u32, y as u32).0;
            let offset = BITMAP_HEADER + (row * SIZE + x) * 4;
            bytes[offset..offset + 4].copy_from_slice(&[b, g, r, a]);
            if a == 0 {
                bytes[BITMAP_HEADER + COLOR_BYTES + row * MASK_STRIDE + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    IconResource(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unread_badge_keeps_the_logo_at_its_original_size_and_position() {
        let source = image::load_from_memory_with_format(
            include_bytes!("../assets/icon.png"), image::ImageFormat::Png,
        ).unwrap().to_rgba8();
        let original = imageops::resize(
            &source, SIZE as u32, SIZE as u32, imageops::FilterType::Lanczos3,
        );
        assert_eq!(badge_pixels(0).unwrap(), original);
        let badged = badge_pixels(5).unwrap();
        assert_ne!(badged, original);
        for (x, y, pixel) in badged.enumerate_pixels() {
            if x < SIZE as u32 / 2 || y >= SIZE as u32 / 2 {
                assert_eq!(pixel, original.get_pixel(x, y), "logo changed at ({x}, {y})");
            }
        }
    }

    #[test]
    fn counts_change_the_icon_and_cap_at_99_plus() {
        let draw = |count| {
            let mut image = RgbaImage::new(SIZE as u32, SIZE as u32);
            draw_count(&mut image, count);
            image
        };
        assert_ne!(draw(1), draw(2));
        assert_eq!(draw(100), draw(u32::MAX));
        assert_eq!(draw(1).get_pixel(0, 0).0, [0, 0, 0, 0]);
        assert!(draw(1).pixels().any(|pixel| pixel.0 == [255; 4]));
    }
}
