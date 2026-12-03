//! Local screen capture for the Windows call preview.
use futures_util::{SinkExt, Stream};
use iced::widget::image::Handle;
use std::time::Duration;
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

pub fn preview() -> impl Stream<Item = Result<Handle, String>> {
    iced::stream::channel(1, async |mut out| {
        loop {
            let frame = tokio::task::spawn_blocking(capture)
                .await
                .map_err(|_| "The screen capture worker stopped.".to_owned())
                .and_then(|frame| frame)
                .map(|frame| Handle::from_rgba(frame.width, frame.height, frame.rgba));
            let failed = frame.is_err();
            if out.send(frame).await.is_err() || failed {
                break;
            }
            tokio::time::sleep(Duration::from_millis(170)).await;
        }
    })
}

pub struct ScreenFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn capture() -> Result<ScreenFrame, String> {
    // Every GDI handle stays on this worker thread and is released before returning.
    unsafe {
        let (source_width, source_height) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        if source_width <= 0 || source_height <= 0 {
            return Err("Windows couldn't find the primary display.".into());
        }
        let scale = f64::min(640.0 / f64::from(source_width), 360.0 / f64::from(source_height)).min(1.0);
        let width = ((f64::from(source_width) * scale) as i32 & !1).max(2);
        let height = ((f64::from(source_height) * scale) as i32 & !1).max(2);
        let desktop = GetDC(HWND::default());
        if desktop.0.is_null() {
            return Err("Windows couldn't access the primary display.".into());
        }
        let target = CreateCompatibleDC(desktop);
        let result = if target.0.is_null() {
            Err("Windows couldn't create a screen capture surface.".into())
        } else {
            let result = capture_into(desktop, target, (source_width, source_height), (width, height));
            let _ = DeleteDC(target);
            result
        };
        ReleaseDC(HWND::default(), desktop);
        result
    }
}

unsafe fn capture_into(
    desktop: HDC, target: HDC, (source_width, source_height): (i32, i32), (width, height): (i32, i32),
) -> Result<ScreenFrame, String> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    unsafe {
        let bitmap = CreateDIBSection(target, &info, DIB_RGB_COLORS, &mut bits, HANDLE::default(), 0)
            .map_err(|_| "Windows couldn't allocate a screen capture frame.".to_owned())?;
        let previous = SelectObject(target, bitmap);
        let result = if previous.0.is_null() || bits.is_null() {
            Err("Windows couldn't select the screen capture frame.".into())
        } else if StretchBlt(target, 0, 0, width, height, desktop, 0, 0, source_width, source_height, SRCCOPY).as_bool()
            && GdiFlush().as_bool()
        {
            // The top-down 32-bit DIB is BGRA with an unused alpha byte.
            let mut rgba = std::slice::from_raw_parts(bits.cast::<u8>(), (width * height * 4) as usize).to_vec();
            for pixel in rgba.chunks_exact_mut(4) {
                pixel.swap(0, 2);
                pixel[3] = 255;
            }
            Ok(ScreenFrame { width: width as u32, height: height as u32, rgba })
        } else {
            Err("Windows couldn't read pixels from the primary display.".into())
        };
        if !previous.0.is_null() {
            SelectObject(target, previous);
        }
        let _ = DeleteObject(bitmap);
        result
    }
}
