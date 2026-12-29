//! What the tests that draw in real windows have in common.
use anyhow::Result;
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, HDC, SelectObject,
    },
    UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW},
};

#[link(name = "user32")]
unsafe extern "system" {
    fn PrintWindow(window: HWND, to: HDC, flags: u32) -> i32;
}

/// Lets the compositor work for a while.
pub fn pump(wait: Duration) {
    let until = Instant::now() + wait;
    while Instant::now() < until {
        // SAFETY: The messages of this test's own thread.
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The pixels (BGRA) of a window, wherever it is.
pub fn picture_of(window: HWND, width: i32, height: i32) -> Result<Vec<u8>> {
    const PW_RENDERFULLCONTENT: u32 = 2;
    let size = (width * height * 4) as usize;
    // SAFETY: A bitmap of our own, read before it is deleted.
    unsafe {
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let old = SelectObject(dc, bitmap.into());
        let drawn = PrintWindow(window, dc, PW_RENDERFULLCONTENT) != 0;
        let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), size).to_vec();
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        anyhow::ensure!(drawn, "the window could not be read");
        Ok(pixels)
    }
}

/// Keeps a picture in a file: its width and height as two little-endian u32,
/// and its pixels (BGRA).
pub fn keep(file: &std::path::Path, width: i32, height: i32, pixels: &[u8]) -> Result<()> {
    let mut all = Vec::with_capacity(pixels.len() + 8);
    all.extend((width as u32).to_le_bytes());
    all.extend((height as u32).to_le_bytes());
    all.extend(pixels);
    Ok(std::fs::write(file, all)?)
}
