//! Icons the user chooses for dock apps: picking one (a picture, an `.ico`,
//! or one of the icons in a program or library) and the PNG copy Muelle
//! keeps of it, so that updating or reinstalling the app cannot change it.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

use windows::{
    Win32::{
        Foundation::{E_FAIL, GENERIC_WRITE, HWND},
        Graphics::Imaging::{
            CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
            GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapEncoderNoCache,
            WICBitmapInterpolationModeHighQualityCubic,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize, StructuredStorage::IPropertyBag2,
        },
        UI::Shell::{ExtractIconExW, PickIconDlg},
    },
    core::HSTRING,
};

use crate::{
    folder,
    icons::{IconImage, load_icon_at},
    imagery,
};

/// Files whose icons are resources in them, read by index rather than
/// decoded as pictures.
const ICON_FILES: &[&str] = &["ico", "exe", "dll", "icl", "cpl", "mun", "ocx", "scr"];
/// The largest picture read: its file, and its pixels before scaling.
const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_PIXELS: u64 = 16_384 * 16_384;
/// Room for the path `PickIconDlg` writes back.
const PATH_CAPACITY: usize = 1024;
/// Pictures are read at most this large, before their margins are trimmed.
const READ_SIDE: u32 = 1024;
/// Pixels this faint or clearer are margin, not picture (a soft shadow).
const FAINT: u8 = 16;
/// How much of its square a chosen icon fills: all of it, as app icons
/// already drawn in the macOS outline do (Claude's), so a changed icon is
/// as large as those.
const BODY: f32 = 1.0;
/// The macOS app icon outline is close to the superellipse
/// |x|ⁿ + |y|ⁿ = 1 with this n: corners of the macOS radius (22.5% of the
/// side) that curve into the edges without a seam.
const SQUIRCLE: i32 = 5;

/// Where Muelle keeps the chosen icons: `%LOCALAPPDATA%\Muelle\custom-icons`.
#[must_use]
pub fn folder() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join("Muelle")
        .join("custom-icons")
}

/// What came of asking for an icon.
#[derive(Debug)]
pub enum Chosen {
    Cancelled,
    /// A file was chosen, but no icon could be read from it.
    Unreadable,
    Icon(IconImage),
}

/// Asks for a picture or an icon with the standard Windows dialog, then,
/// for a program or library with several icons, which of them with the
/// Windows "Change Icon" dialog. The icon comes square, at most `size`
/// pixels a side. `pictures` and `all` name the file dialog's two types.
#[must_use]
pub fn pick(owner: isize, pictures: &str, all: &str, size: u32) -> Chosen {
    let _apartment = Apartment::enter();
    let Some(path) = folder::pick_icon_file(owner, pictures, all) else {
        return Chosen::Cancelled;
    };
    let (path, index) = if has_icon_resources(&path) && icon_count(&path) > 1 {
        match choose_icon(owner, &path) {
            Some(chosen) => chosen,
            None => return Chosen::Cancelled,
        }
    } else {
        (path, 0)
    };
    read(&path, index, size).map_or(Chosen::Unreadable, Chosen::Icon)
}

/// Saves `icon` as a PNG at `path`.
pub fn save(icon: &IconImage, path: &Path) -> windows::core::Result<()> {
    let expected = (icon.width as usize)
        .checked_mul(icon.height as usize)
        .and_then(|pixels| pixels.checked_mul(4));
    if icon.width == 0 || expected != Some(icon.bgra.len()) {
        return Err(E_FAIL.into());
    }
    let straight = unpremultiplied(&icon.bgra);
    let _apartment = Apartment::enter();
    // SAFETY: WIC calls with arguments that live for each call; every COM
    // object is released inside the apartment entered above.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        frame.Initialize(None::<&IPropertyBag2>)?;
        frame.SetSize(icon.width, icon.height)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format)?;
        // PNG takes these pixels as they are; anything else would need converting.
        if format != GUID_WICPixelFormat32bppBGRA {
            return Err(E_FAIL.into());
        }
        frame.WritePixels(icon.height, icon.width * 4, &straight)?;
        frame.Commit()?;
        encoder.Commit()?;
    }
    Ok(())
}

/// A saved icon as the dock draws it: `size` pixels a side whatever the
/// picture's own size (small ones are scaled up, so every chosen icon is
/// alike), in the macOS app icon outline (see [`shaped`]).
///
/// Requires COM to be initialized on the calling thread.
#[must_use]
pub fn load(path: &Path, size: u32) -> Option<IconImage> {
    let picture = read_picture(path, size, false)?;
    shaped(&squared(picture), size)
}

/// The picture or icon at `index` in `path`, as Muelle keeps it: without
/// its empty margins, square, and at most `size` pixels a side. Icon files
/// give their largest image, programs and libraries their icon at `size`.
fn read(path: &str, index: i32, size: u32) -> Option<IconImage> {
    let file = Path::new(path);
    let is_ico = file
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("ico"));
    let picture = if is_ico {
        read_picture(file, READ_SIDE, true).or_else(|| load_icon_at(path, 0, size).ok())
    } else if has_icon_resources(path) {
        load_icon_at(path, index, size).ok()
    } else {
        read_picture(file, READ_SIDE, false)
    }?;
    prepared(&picture, size)
}

/// `picture` as Muelle keeps it: trimmed, square, at most `size` a side.
fn prepared(picture: &IconImage, size: u32) -> Option<IconImage> {
    let picture = trimmed(picture)?;
    // A photo fills the rounded square, as macOS icons do; a logo on a
    // clear ground keeps all of itself, centred.
    let square = if fills_its_frame(&picture) {
        imagery::square(picture)
    } else {
        squared(picture)
    };
    if square.width > size {
        resized(&square, size)
    } else {
        Some(square)
    }
}

/// Whether nearly all of `picture`'s border is opaque: a photo or a full
/// tile, not a shape on a clear ground.
fn fills_its_frame(picture: &IconImage) -> bool {
    let (width, height) = (picture.width as usize, picture.height as usize);
    let pixels = picture.bgra.as_chunks::<4>().0;
    let border = (0..width)
        .flat_map(|x| [(x, 0), (x, height.saturating_sub(1))])
        .chain((0..height).flat_map(|y| [(0, y), (width.saturating_sub(1), y)]));
    let (mut opaque, mut all) = (0usize, 0usize);
    for (x, y) in border {
        all += 1;
        opaque += usize::from(pixels.get(y * width + x).is_some_and(|px| px[3] >= 250));
    }
    all > 0 && opaque * 10 >= all * 9
}

/// A picture file, at most `side` pixels a side; its largest image with
/// `largest` (an `.ico`).
fn read_picture(path: &Path, side: u32, largest: bool) -> Option<IconImage> {
    if fs::metadata(path).ok()?.len() > MAX_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if largest {
        imagery::decode_largest(&bytes, side, MAX_PIXELS)
    } else {
        imagery::decode(&bytes, side, MAX_PIXELS)
    }
}

/// `picture` without its margins of (nearly) clear pixels, so that a small
/// logo in a big empty frame fills its icon like the others. `None` when
/// nothing in it shows.
fn trimmed(picture: &IconImage) -> Option<IconImage> {
    let width = picture.width as usize;
    let (mut left, mut top, mut right, mut bottom) = (usize::MAX, usize::MAX, 0, 0);
    for (index, px) in picture.bgra.as_chunks::<4>().0.iter().enumerate() {
        if px[3] > FAINT {
            let (x, y) = (index % width, index / width);
            left = left.min(x);
            right = right.max(x);
            top = top.min(y);
            bottom = bottom.max(y);
        }
    }
    if left > right || top > bottom {
        return None;
    }
    let row = (right - left + 1) * 4;
    let mut bgra = Vec::with_capacity(row * (bottom - top + 1));
    for y in top..=bottom {
        let start = (y * width + left) * 4;
        bgra.extend_from_slice(picture.bgra.get(start..start + row)?);
    }
    Some(IconImage {
        width: (right - left + 1) as u32,
        height: (bottom - top + 1) as u32,
        bgra,
    })
}

/// A square `picture` drawn as macOS draws app icons: scaled (up or down)
/// to fill [`BODY`] of a `size` square, centred, and cut to the macOS
/// outline, a superellipse whose corners match the macOS corner radius
/// (about 22.5% of the side) and run smoothly into the straight edges.
fn shaped(picture: &IconImage, size: u32) -> Option<IconImage> {
    let body = ((size as f32 * BODY).round() as u32).clamp(1, size);
    let scaled = if picture.width == body && picture.height == body {
        picture.clone()
    } else {
        resized(picture, body)?
    };
    let offset = ((size - body) / 2) as usize;
    let (size, body) = (size as usize, body as usize);
    let mut bgra = vec![0; size * size * 4];
    let pixels = scaled.bgra.as_chunks::<4>().0;
    for y in 0..body {
        for x in 0..body {
            let cover = coverage(x, y, body);
            let (Some(px), Some(target)) = (
                pixels.get(y * body + x),
                bgra.get_mut(((y + offset) * size + x + offset) * 4..)
                    .and_then(|rest| rest.first_chunk_mut::<4>()),
            ) else {
                continue;
            };
            for (out, channel) in target.iter_mut().zip(px) {
                *out = (f32::from(*channel) * cover).round() as u8;
            }
        }
    }
    Some(IconImage {
        width: size as u32,
        height: size as u32,
        bgra,
    })
}

/// How much of pixel (`x`, `y`) of a `side` square lies inside the macOS
/// outline, from 0 to 1. Pixels near the edge are sampled 4 × 4 times so
/// the edge is smooth.
fn coverage(x: usize, y: usize, side: usize) -> f32 {
    let half = side as f32 / 2.0;
    let inside = |px: f32, py: f32| {
        let (u, v) = (((px - half) / half).abs(), ((py - half) / half).abs());
        u.powi(SQUIRCLE) + v.powi(SQUIRCLE) <= 1.0
    };
    let centre = {
        let (u, v) = (
            ((x as f32 + 0.5 - half) / half).abs(),
            ((y as f32 + 0.5 - half) / half).abs(),
        );
        u.powi(SQUIRCLE) + v.powi(SQUIRCLE)
    };
    // Far from the edge (a pixel moves this sum by under 0.05 there).
    if centre < 0.85 {
        return 1.0;
    }
    if centre > 1.15 {
        return 0.0;
    }
    let mut hits = 0u8;
    for sy in 0..4u8 {
        for sx in 0..4u8 {
            let px = x as f32 + (f32::from(sx) + 0.5) / 4.0;
            let py = y as f32 + (f32::from(sy) + 0.5) / 4.0;
            hits += u8::from(inside(px, py));
        }
    }
    f32::from(hits) / 16.0
}

/// A square `picture` at `side` pixels a side, smoothly scaled up or down.
fn resized(picture: &IconImage, side: u32) -> Option<IconImage> {
    let stride = picture.width.checked_mul(4)?;
    let mut bgra = vec![0; side as usize * side as usize * 4];
    // SAFETY: WIC reads the source buffer, which outlives the scaler, and
    // writes the destination, sized for its exact stride.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let source = factory
            .CreateBitmapFromMemory(
                picture.width,
                picture.height,
                &GUID_WICPixelFormat32bppPBGRA,
                stride,
                &picture.bgra,
            )
            .ok()?;
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(
                &source,
                side,
                side,
                WICBitmapInterpolationModeHighQualityCubic,
            )
            .ok()?;
        scaler
            .CopyPixels(std::ptr::null(), side * 4, &mut bgra)
            .ok()?;
    }
    // Cubic filtering can overshoot; premultiplied colour never exceeds alpha.
    for px in bgra.as_chunks_mut::<4>().0 {
        let alpha = px[3];
        for channel in &mut px[..3] {
            *channel = (*channel).min(alpha);
        }
    }
    Some(IconImage {
        width: side,
        height: side,
        bgra,
    })
}

fn has_icon_resources(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ICON_FILES
                .iter()
                .any(|known| known.eq_ignore_ascii_case(extension))
        })
}

/// How many icons the file has.
fn icon_count(path: &str) -> u32 {
    // SAFETY: Index -1 only counts; no icon is created.
    unsafe { ExtractIconExW(&HSTRING::from(path), -1, None, None, 0) }
}

/// Windows' "Change Icon" dialog over the icons of `path`: the file (the
/// user may browse to another) and the index chosen, `None` if cancelled.
fn choose_icon(owner: isize, path: &str) -> Option<(String, i32)> {
    let mut buffer = [0u16; PATH_CAPACITY];
    let wide: Vec<u16> = path.encode_utf16().collect();
    // A longer path cannot go in: its first icon will do.
    let Some(start) = buffer
        .get_mut(..wide.len())
        .filter(|_| wide.len() < PATH_CAPACITY)
    else {
        return Some((path.to_owned(), 0));
    };
    start.copy_from_slice(&wide);
    let mut index = 0;
    // SAFETY: The buffer and index outlive the modal dialog, which writes a
    // null-terminated path within the buffer's length.
    let chosen = unsafe { PickIconDlg(Some(HWND(owner as *mut _)), &mut buffer, Some(&mut index)) };
    if chosen == 0 {
        return None;
    }
    let end = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(PATH_CAPACITY);
    let chosen = String::from_utf16_lossy(buffer.get(..end)?);
    Some((expand_variables(&chosen), index))
}

/// `%SystemRoot%\System32\shell32.dll` with its variables filled in, as the
/// "Change Icon" dialog may write paths. Unknown variables are left as is.
fn expand_variables(path: &str) -> String {
    let mut expanded = String::with_capacity(path.len());
    let mut rest = path;
    while let Some((before, after)) = rest.split_once('%') {
        expanded.push_str(before);
        let Some((name, remaining)) = after.split_once('%') else {
            expanded.push('%');
            rest = after;
            break;
        };
        match env::var(name) {
            Ok(value) if !name.is_empty() => expanded.push_str(&value),
            _ => {
                expanded.push('%');
                expanded.push_str(name);
                expanded.push('%');
            }
        }
        rest = remaining;
    }
    expanded.push_str(rest);
    expanded
}

/// `icon` in the middle of a transparent square, if it is not one already.
fn squared(icon: IconImage) -> IconImage {
    if icon.width == icon.height {
        return icon;
    }
    let side = icon.width.max(icon.height);
    let (left, top) = ((side - icon.width) / 2, (side - icon.height) / 2);
    let row = icon.width as usize * 4;
    let mut bgra = vec![0; side as usize * side as usize * 4];
    for (y, source) in icon.bgra.chunks_exact(row).enumerate() {
        let start = ((y + top as usize) * side as usize + left as usize) * 4;
        if let Some(target) = bgra.get_mut(start..start + row) {
            target.copy_from_slice(source);
        }
    }
    IconImage {
        width: side,
        height: side,
        bgra,
    }
}

/// The dock keeps premultiplied pixels; PNG files keep straight alpha.
fn unpremultiplied(bgra: &[u8]) -> Vec<u8> {
    let mut straight = bgra.to_vec();
    for px in straight.as_chunks_mut::<4>().0 {
        let alpha = u16::from(px[3]);
        if alpha == 0 {
            *px = [0; 4];
            continue;
        }
        for channel in &mut px[..3] {
            *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
        }
    }
    straight
}

/// COM for the duration of a call, balanced when dropped.
struct Apartment(bool);

impl Apartment {
    fn enter() -> Self {
        // SAFETY: Balanced in `drop` when it succeeded (also when COM was
        // already initialized on this thread).
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Balances this thread's successful initialization.
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32, pixel: [u8; 4]) -> IconImage {
        IconImage {
            width,
            height,
            bgra: pixel.repeat((width * height) as usize),
        }
    }

    #[test]
    fn a_wide_picture_is_centred_in_a_transparent_square() {
        let square = squared(image(4, 2, [9, 9, 9, 255]));
        assert_eq!((square.width, square.height), (4, 4));
        assert_eq!(square.bgra[..16], [0; 16]);
        assert_eq!(square.bgra[16..48], [9, 9, 9, 255].repeat(8));
        assert_eq!(square.bgra[48..], [0; 16]);
        let tall = squared(image(1, 3, [1, 2, 3, 255]));
        assert_eq!((tall.width, tall.height), (3, 3));
        assert_eq!(tall.bgra[4..8], [1, 2, 3, 255]);
        assert_eq!(tall.bgra[..4], [0; 4]);
    }

    #[test]
    fn pixels_lose_their_premultiplication_for_png() {
        assert_eq!(
            unpremultiplied(&[64, 0, 128, 128, 0, 0, 0, 0, 10, 20, 30, 255]),
            [128, 0, 255, 128, 0, 0, 0, 0, 10, 20, 30, 255]
        );
    }

    #[test]
    fn icon_files_are_told_from_pictures_by_extension() {
        assert!(has_icon_resources(r"C:\Windows\System32\imageres.DLL"));
        assert!(has_icon_resources(r"D:\Icons\app.ico"));
        assert!(!has_icon_resources(r"D:\Icons\app.png"));
        assert!(!has_icon_resources(r"D:\Icons\ico"));
    }

    #[test]
    fn the_change_icon_dialogs_variables_are_filled_in() {
        let root = env::var("SystemRoot").unwrap_or_default();
        assert_eq!(
            expand_variables(r"%SystemRoot%\System32\shell32.dll"),
            format!(r"{root}\System32\shell32.dll")
        );
        assert_eq!(
            expand_variables(r"C:\100%\%MUELLE_NOT_SET%\a.ico"),
            r"C:\100%\%MUELLE_NOT_SET%\a.ico"
        );
        assert_eq!(expand_variables(r"C:\plain.ico"), r"C:\plain.ico");
    }

    #[test]
    fn a_saved_picture_reads_back_as_it_was() -> windows::core::Result<()> {
        let _apartment = Apartment::enter();
        let folder = env::temp_dir().join(format!("muelle-custom-icon-{}", std::process::id()));
        let _ = fs::create_dir_all(&folder);
        let path = folder.join("icon.png");
        let mut icon = image(4, 4, [0, 0, 200, 255]);
        icon.bgra[..4].copy_from_slice(&[0, 0, 0, 0]);
        save(&icon, &path)?;
        let loaded = read_picture(&path, 256, false);
        let _ = fs::remove_dir_all(&folder);
        assert_eq!(loaded, Some(icon));
        Ok(())
    }

    #[test]
    fn a_small_picture_is_drawn_as_large_as_any_icon_with_rounded_corners()
    -> windows::core::Result<()> {
        let _apartment = Apartment::enter();
        let folder = env::temp_dir().join(format!("muelle-small-icon-{}", std::process::id()));
        let _ = fs::create_dir_all(&folder);
        let path = folder.join("small.png");
        save(&image(16, 16, [0, 0, 200, 255]), &path)?;
        let icon = load(&path, 100);
        let _ = fs::remove_dir_all(&folder);
        let Some(icon) = icon else {
            panic!("the saved picture should load");
        };
        assert_eq!((icon.width, icon.height), (100, 100));
        let at = |x: usize, y: usize| icon.bgra[(y * 100 + x) * 4..][..4].to_vec();
        assert_eq!(at(50, 50), [0, 0, 200, 255], "filled in the middle");
        assert_eq!(at(3, 3), [0; 4], "corners cut round");
        assert_eq!(at(50, 1)[3], 255, "filled out to its edges");
        assert_eq!(at(1, 50)[3], 255, "filled out to its edges");
        Ok(())
    }

    #[test]
    fn the_outline_has_the_macos_corner_radius() {
        // A rounded square with corners 22.5% of its side reaches about
        // 6.6% of the way in along its diagonal; the outline does too.
        assert_eq!(coverage(3, 3, 100), 0.0);
        assert_eq!(coverage(10, 10, 100), 1.0);
        assert!((0.0..1.0).contains(&coverage(6, 6, 100)));
        assert_eq!(coverage(50, 50, 100), 1.0);
        assert!(coverage(0, 50, 100) > 0.5, "edges reach the frame");
    }

    #[test]
    fn empty_margins_are_trimmed() {
        let mut picture = image(4, 3, [0; 4]);
        // Two shown pixels, at (1, 1) and (2, 1); a faint one at (3, 2).
        picture.bgra[(4 + 1) * 4..][..4].copy_from_slice(&[1, 2, 3, 255]);
        picture.bgra[(4 + 2) * 4..][..4].copy_from_slice(&[4, 5, 6, 200]);
        picture.bgra[(8 + 3) * 4..][..4].copy_from_slice(&[0, 0, 0, FAINT]);
        let trimmed = trimmed(&picture);
        assert_eq!(
            trimmed,
            Some(IconImage {
                width: 2,
                height: 1,
                bgra: vec![1, 2, 3, 255, 4, 5, 6, 200],
            })
        );
        assert_eq!(super::trimmed(&image(2, 2, [0; 4])), None);
    }

    #[test]
    fn a_photo_is_cropped_to_fill_its_icon_and_a_logo_is_kept_whole() {
        let photo = prepared(&image(6, 4, [9, 9, 9, 255]), 256);
        assert_eq!(photo.map(|icon| (icon.width, icon.height)), Some((4, 4)));
        // A wide shape with clear corners: all of it stays, centred.
        let mut logo = image(6, 4, [9, 9, 9, 255]);
        for corner in [0, 5, 18, 23] {
            logo.bgra[corner * 4..][..4].copy_from_slice(&[0; 4]);
        }
        let logo = prepared(&logo, 256);
        assert_eq!(logo.map(|icon| (icon.width, icon.height)), Some((6, 6)));
    }

    #[test]
    fn an_icon_is_read_from_a_program() {
        let _apartment = Apartment::enter();
        let notepad = format!(r"{}\notepad.exe", env::var("WINDIR").unwrap_or_default());
        let icon = read(&notepad, 0, 64);
        assert!(icon.is_some_and(|icon| icon.width == icon.height && icon.width <= 64));
    }
}
