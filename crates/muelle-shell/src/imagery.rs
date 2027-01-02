//! Bounded Windows image decoding for small UI previews, off the UI thread.
use crate::icons::IconImage;
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::Imaging::{
            CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
            WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
            WICDecodeMetadataCacheOnDemand,
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
        UI::Shell::{IDesktopWallpaper, SHCreateMemStream},
    },
    core::{PCWSTR, PWSTR},
};

/// Caller initializes COM. Limits are checked before decoding pixels; only a
/// downscaled BGRA buffer is retained. No URI fetching or shell extensions.
#[must_use]
pub fn decode(bytes: &[u8], side: u32, max_pixels: u64) -> Option<IconImage> {
    decode_frame(bytes, side, max_pixels, false)
}

/// Like [`decode`], but reads the file's largest image: an `.ico` holds
/// one for each size, and its first may be the smallest.
#[must_use]
pub fn decode_largest(bytes: &[u8], side: u32, max_pixels: u64) -> Option<IconImage> {
    decode_frame(bytes, side, max_pixels, true)
}

fn decode_frame(bytes: &[u8], side: u32, max_pixels: u64, largest: bool) -> Option<IconImage> {
    if bytes.is_empty() || bytes.len() > 32 * 1024 * 1024 || !(1..=1024).contains(&side) {
        return None;
    }
    // SAFETY: Input bytes and all WIC objects remain alive until CopyPixels
    // completes. The destination is checked and sized for its exact stride.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = SHCreateMemStream(Some(bytes))?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frames = if largest {
            decoder.GetFrameCount().ok()?.min(64)
        } else {
            1
        };
        let mut chosen = None;
        for index in 0..frames {
            let Ok(frame) = decoder.GetFrame(index) else {
                continue;
            };
            let (mut width, mut height) = (0, 0);
            if frame.GetSize(&mut width, &mut height).is_err() {
                continue;
            }
            let area = u64::from(width) * u64::from(height);
            if chosen.as_ref().is_none_or(|(_, best)| area > *best) {
                chosen = Some((frame, area));
            }
        }
        let (frame, _) = chosen?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height).ok()?;
        if width == 0 || height == 0 || u64::from(width) * u64::from(height) > max_pixels {
            return None;
        }
        let divisor = width.max(height).max(side);
        width = ((u64::from(width) * u64::from(side)) / u64::from(divisor)).max(1) as u32;
        height = ((u64::from(height) * u64::from(side)) / u64::from(divisor)).max(1) as u32;
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, width, height, WICBitmapInterpolationModeFant)
            .ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let mut bgra = vec![0; (width * height * 4) as usize];
        converter
            .CopyPixels(std::ptr::null(), width * 4, &mut bgra)
            .ok()?;
        Some(IconImage {
            width,
            height,
            bgra,
        })
    }
}

/// `image` with its longer side `side` pixels long. Caller initializes COM.
#[must_use]
pub fn scaled(image: &IconImage, side: u32) -> Option<IconImage> {
    let longer = image.width.max(image.height).max(1);
    let length = |v: u32| (u64::from(v) * u64::from(side) / u64::from(longer)).max(1) as u32;
    let (width, height) = (length(image.width), length(image.height));
    if (width, height) == (image.width, image.height) {
        return Some(image.clone());
    }
    let mut bgra = vec![0; (width * height * 4) as usize];
    // SAFETY: WIC checks the size of the source, which it copies; the result
    // is sized for its stride.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let source = factory
            .CreateBitmapFromMemory(
                image.width,
                image.height,
                &GUID_WICPixelFormat32bppPBGRA,
                image.width * 4,
                &image.bgra,
            )
            .ok()?;
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&source, width, height, WICBitmapInterpolationModeFant)
            .ok()?;
        scaler
            .CopyPixels(std::ptr::null(), width * 4, &mut bgra)
            .ok()?;
    }
    Some(IconImage {
        width,
        height,
        bgra,
    })
}

/// The image without its empty edges, if what it shows is much smaller than
/// itself: some web apps come with a small logo in the middle of nothing.
#[must_use]
pub fn filling(image: IconImage) -> IconImage {
    let (width, height) = (image.width as usize, image.height as usize);
    if width != height || image.bgra.len() != width * height * 4 {
        return image;
    }
    let pixels = image.bgra.as_chunks::<4>().0;
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    for (at, _) in pixels.iter().enumerate().filter(|(_, pixel)| pixel[3] > 24) {
        let (x, y) = (at % width, at / width);
        (left, right) = (left.min(x), right.max(x + 1));
        (top, bottom) = (top.min(y), bottom.max(y + 1));
    }
    let shown = right.saturating_sub(left).max(bottom.saturating_sub(top));
    if shown == 0 || shown * 5 > width * 3 {
        return image;
    }
    let side = (shown + shown / 8).min(width);
    let start = |from: usize, to: usize| {
        let middle = (from + to) / 2;
        middle.saturating_sub(side / 2).min(width - side)
    };
    let (x, y) = (start(left, right), start(top, bottom));
    let rows = pixels.chunks_exact(width).skip(y).take(side);
    IconImage {
        width: side as u32,
        height: side as u32,
        bgra: rows
            .flat_map(|row| row[x..x + side].as_flattened())
            .copied()
            .collect(),
    }
}

/// The largest centered square of the image, unrounded: the place that
/// shows it rounds its corners (or makes it a circle) as it draws it.
#[must_use]
pub fn square(image: IconImage) -> IconImage {
    let side = image.width.min(image.height);
    if image.width == image.height {
        return image;
    }
    let (left, top) = ((image.width - side) / 2, (image.height - side) / 2);
    let mut bgra = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        let start = (((y + top) * image.width + left) * 4) as usize;
        bgra.extend_from_slice(&image.bgra[start..start + (side * 4) as usize]);
    }
    IconImage {
        width: side,
        height: side,
        bgra,
    }
}

/// Center crop and antialias the edge once, before sharing the image with UI.
#[must_use]
pub fn circular(image: IconImage) -> IconImage {
    let side = image.width.min(image.height);
    let (left, top) = ((image.width - side) / 2, (image.height - side) / 2);
    let mut bgra = Vec::with_capacity((side * side * 4) as usize);
    let radius = side as f32 / 2.0;
    for y in 0..side {
        for x in 0..side {
            let offset = (((y + top) * image.width + x + left) * 4) as usize;
            let distance = (x as f32 + 0.5 - radius).hypot(y as f32 + 0.5 - radius);
            let coverage = (radius - distance + 0.5).clamp(0.0, 1.0);
            for channel in &image.bgra[offset..offset + 4] {
                bgra.push((f32::from(*channel) * coverage).round() as u8);
            }
        }
    }
    IconImage {
        width: side,
        height: side,
        bgra,
    }
}

/// Read the current monitor's wallpaper once on a blocking worker. Only the
/// small decoded preview leaves this function; its local path is not exposed.
#[must_use]
pub fn wallpaper_preview(window: isize) -> Option<IconImage> {
    use windows::Win32::{
        Foundation::HWND,
        Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        },
    };
    with_wallpapers(|desktop| {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: Read-only monitor query; the structure lives for the call.
        let known = unsafe {
            let monitor = MonitorFromWindow(HWND(window as *mut _), MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(monitor, &mut info).as_bool()
        };
        let path = known.then(|| wallpaper_path(desktop, info.rcMonitor))??;
        wallpaper_picture(desktop, &path)
    })
}

/// Asks Windows about its wallpapers. Blocks: not for the UI thread.
pub(crate) fn with_wallpapers<T>(ask: impl FnOnce(&IDesktopWallpaper) -> Option<T>) -> Option<T> {
    use windows::Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
                SetThreadDpiAwarenessContext,
            },
            Shell::DesktopWallpaper,
        },
    };
    struct Apartment(bool);
    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: Balances this thread's successful initialization.
                unsafe { CoUninitialize() };
            }
        }
    }
    struct DpiContext(DPI_AWARENESS_CONTEXT);
    impl Drop for DpiContext {
        fn drop(&mut self) {
            if !self.0.0.is_null() {
                // SAFETY: Restore this worker thread's previous DPI context.
                unsafe {
                    SetThreadDpiAwarenessContext(self.0);
                }
            }
        }
    }
    // SAFETY: The COM object is scoped inside the apartment.
    unsafe {
        let initialized = CoInitializeEx(None, COINIT_MULTITHREADED);
        if initialized.is_err() && initialized != RPC_E_CHANGED_MODE {
            return None;
        }
        let _apartment = Apartment(initialized.is_ok());
        // DesktopWallpaper always returns physical rectangles; GetMonitorInfo
        // otherwise virtualizes them on pool/test threads at e.g. 125% DPI.
        let _dpi = DpiContext(SetThreadDpiAwarenessContext(
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        ));
        let desktop: IDesktopWallpaper =
            CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).ok()?;
        ask(&desktop)
    }
}

struct Text(PWSTR);
impl Drop for Text {
    fn drop(&mut self) {
        // SAFETY: GetWallpaper/GetMonitorDevicePathAt allocate with COM.
        unsafe { CoTaskMemFree(Some(self.0.0.cast())) };
    }
}

/// The file shown on the display with these bounds. Empty: it has none, and
/// shows the background colour.
pub(crate) fn wallpaper_path(desktop: &IDesktopWallpaper, screen: RECT) -> Option<String> {
    // SAFETY: Read-only desktop queries; allocated strings are freed by `Text`.
    unsafe {
        for index in 0..desktop.GetMonitorDevicePathCount().ok()?.min(64) {
            let id = Text(desktop.GetMonitorDevicePathAt(index).ok()?);
            if id.0.is_null() {
                continue;
            }
            if desktop.GetMonitorRECT(PCWSTR(id.0.0)).ok()? == screen {
                let wallpaper = Text(desktop.GetWallpaper(PCWSTR(id.0.0)).ok()?);
                if wallpaper.0.is_null() {
                    return Some(String::new());
                }
                return wallpaper.0.to_string().ok();
            }
        }
    }
    None
}

/// A small copy of it. No shell thumbnail handlers.
pub(crate) fn wallpaper_picture(desktop: &IDesktopWallpaper, path: &str) -> Option<IconImage> {
    if path.is_empty() {
        return None;
    }
    if let Some(image) = read_wallpaper_image(std::path::Path::new(path)) {
        return Some(image);
    }
    // Windows can retain a displayed image after its original was removed.
    // Its shared local cache is only safe for a single or unified wallpaper;
    // never substitute another monitor's image or a solid-color desktop.
    // SAFETY: Read-only desktop queries; the allocated string is freed by `Text`.
    let shared = unsafe {
        desktop.GetMonitorDevicePathCount().ok()? == 1 || {
            let wallpaper = Text(desktop.GetWallpaper(PCWSTR::null()).ok()?);
            !wallpaper.0.is_null() && wallpaper.0.to_string().ok()?.eq_ignore_ascii_case(path)
        }
    };
    if !shared {
        return None;
    }
    let cached = std::path::PathBuf::from(std::env::var_os("APPDATA")?)
        .join("Microsoft/Windows/Themes/TranscodedWallpaper");
    read_wallpaper_image(&cached)
}

/// Best-effort local file only: never follow a network wallpaper path. COM must
/// already be initialized by the caller, and both input and output are bounded.
fn read_wallpaper_image(path: &std::path::Path) -> Option<IconImage> {
    use std::{fs::File, io::Read};
    if !path.is_absolute() || path.as_os_str().to_string_lossy().starts_with(r"\\") {
        return None;
    }
    let file = File::open(path).ok()?;
    if file.metadata().ok()?.len() > 32 * 1024 * 1024 {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(32 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    decode(&bytes, 384, 40_000_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 64 pixels a side, white where `shown` says so.
    fn picture(shown: impl Fn(u32, u32) -> bool) -> IconImage {
        let pixels = (0..64 * 64).map(|at| [if shown(at % 64, at / 64) { 255 } else { 0 }; 4]);
        IconImage {
            width: 64,
            height: 64,
            bgra: pixels.flatten().collect(),
        }
    }

    #[test]
    fn a_tiny_logo_should_fill_its_place() {
        let tiny = picture(|x, y| (20..36).contains(&x) && (24..34).contains(&y));
        let filled = filling(tiny);
        assert_eq!((filled.width, filled.height), (18, 18));
        let rows = filled.bgra.as_chunks::<72>().0.iter();
        let seen: Vec<bool> = rows.map(|row| row.iter().any(|part| *part > 0)).collect();
        assert_eq!(seen.iter().filter(|seen| **seen).count(), 10);
        // Above and below the logo as much, one pixel more or less.
        let above = seen.iter().position(|seen| *seen);
        assert!(matches!(above, Some(3..=5)), "{above:?}");
        // One in a corner stays within the image.
        let corner = picture(|x, y| x < 10 && y > 53);
        assert_eq!(filling(corner).width, 11);
    }

    #[test]
    fn an_ordinary_icon_should_stay_as_it_is() {
        for image in [
            picture(|x, y| (8..56).contains(&x) && (20..40).contains(&y)),
            picture(|_, _| false),
        ] {
            assert_eq!(filling(image.clone()), image);
        }
    }

    #[test]
    fn circular_crop_preserves_the_center_and_premultiplied_alpha() {
        let image = IconImage {
            width: 12,
            height: 8,
            bgra: (0..96)
                .flat_map(|i| [(i % 12) as u8, 20, 40, 128])
                .collect(),
        };
        let circle = circular(image);
        assert_eq!((circle.width, circle.height), (8, 8));
        assert_eq!(
            &circle.bgra[(4 * 8 + 4) * 4..(4 * 8 + 4) * 4 + 4],
            &[6, 20, 40, 128]
        );
        assert_eq!(&circle.bgra[..4], &[0, 0, 0, 0]);
        assert!(
            circle
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[..3].iter().all(|channel| *channel <= pixel[3]))
        );
    }

    #[test]
    fn native_decoder_limits_images_and_rejects_corrupt_inputs() -> windows::core::Result<()> {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
        // SAFETY: This test owns and balances this thread's COM initialization.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        }
        let bytes = include_bytes!("../../../assets/media-fallback.png");
        let image = decode(bytes, 32, 1_000_000);
        let too_many_pixels = decode(bytes, 32, 1);
        let corrupt = decode(b"not an encoded image", 32, 1_000_000);
        unsafe {
            CoUninitialize();
        }
        let image = image.ok_or_else(|| {
            windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL)
        })?;
        assert!(image.width <= 32 && image.height <= 32);
        assert_eq!(image.bgra.len(), (image.width * image.height * 4) as usize);
        assert!(too_many_pixels.is_none() && corrupt.is_none());
        assert!(decode(bytes, 0, 1_000_000).is_none());
        assert!(decode(bytes, 1025, 1_000_000).is_none());
        Ok(())
    }

    #[test]
    #[ignore = "Read-only probe of the connected Windows desktop wallpaper"]
    fn native_wallpaper_preview_is_bounded() {
        let started = std::time::Instant::now();
        let desktop = unsafe { windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow() };
        if let Some(image) = wallpaper_preview(desktop.0 as isize) {
            assert!(image.width <= 384 && image.height <= 384);
            assert_eq!(image.bgra.len(), (image.width * image.height * 4) as usize);
            eprintln!(
                "wallpaper preview: {}x{}, {:?}",
                image.width,
                image.height,
                started.elapsed()
            );
        } else {
            eprintln!(
                "No readable image wallpaper (a supported fallback), {:?}",
                started.elapsed()
            );
        }
    }
}
