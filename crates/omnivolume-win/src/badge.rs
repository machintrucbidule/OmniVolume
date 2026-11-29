//! An icon made of a short number, drawn at run time: the battery level
//! shown in the notification area.
//!
//! The digits are drawn by Windows' own text renderer, as large as the icon
//! allows, then centred. Only their shape is kept: the colour is the
//! caller's, so that the number can match the taskbar.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::ptr;

use windows_sys::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateCompatibleDC,
    CreateDIBSection, CreateFontW, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetTextFaceW,
    HBITMAP, HDC, HGDIOBJ, SelectObject, SetBkMode, SetTextColor, TRANSPARENT, TextOutW,
};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DI_NORMAL, DestroyIcon, DrawIconEx, HICON, ICONINFO,
};

/// Coverage from which a pixel counts as part of a digit when measuring.
const INK: u8 = 48;

/// The typeface of the digits.
#[derive(Debug, Clone, Copy)]
pub struct Font<'a> {
    pub face: &'a str,
    /// 400 is regular, 600 semi-bold, 700 bold.
    pub weight: i32,
}

/// Narrow, sturdy digits: two of them fill a square icon, and three still
/// fit. Part of Windows since Windows 10 version 1709.
pub const DIGITS: Font<'static> = Font {
    face: "Bahnschrift SemiBold Condensed",
    weight: 600,
};

/// Used when [`DIGITS`] is not installed.
const FALLBACK: Font<'static> = Font {
    face: "Segoe UI",
    weight: 700,
};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A 32-bit bitmap, top row first, with a device context to draw on it.
struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
    width: usize,
    height: usize,
}

/// A 32-bit, top-down bitmap whose pixels are at the returned address, 4
/// bytes each in the order blue, green, red, alpha.
fn dib(width: usize, height: usize) -> Option<(HBITMAP, *mut u8)> {
    // SAFETY: BITMAPINFO is plain data for which all-zero is a valid value.
    let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
    info.bmiHeader.biSize = u32::try_from(size_of::<BITMAPINFOHEADER>()).ok()?;
    info.bmiHeader.biWidth = i32::try_from(width).ok()?;
    // A negative height puts the top row first.
    info.bmiHeader.biHeight = -i32::try_from(height).ok()?;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    let mut bits: *mut c_void = ptr::null_mut();
    // SAFETY: `info` describes an uncompressed 32-bit bitmap, which needs no
    // colour table and no device context; `bits` is a valid place for the
    // address of the pixels; no file mapping is used.
    let bitmap = unsafe {
        CreateDIBSection(
            ptr::null_mut(),
            &raw const info,
            DIB_RGB_COLORS,
            &raw mut bits,
            ptr::null_mut(),
            0,
        )
    };
    (!bitmap.is_null() && !bits.is_null()).then_some((bitmap, bits.cast()))
}

impl Canvas {
    fn new(width: usize, height: usize) -> Option<Self> {
        // SAFETY: a null device context asks for a memory context
        // compatible with the screen; a null result is handled.
        let dc = unsafe { CreateCompatibleDC(ptr::null_mut()) };
        if dc.is_null() {
            return None;
        }
        let Some((bitmap, bits)) = dib(width, height) else {
            // SAFETY: `dc` was created above and is not used again.
            unsafe { DeleteDC(dc) };
            return None;
        };
        // SAFETY: both handles are live and belong to this thread.
        let previous = unsafe { SelectObject(dc, bitmap) };
        Some(Self {
            dc,
            bitmap,
            previous,
            bits,
            width,
            height,
        })
    }

    fn pixels(&mut self) -> &mut [u8] {
        // SAFETY: drawing calls are flushed first; `bits` points to the
        // `width * height * 4` bytes of the bitmap, which lives as long as
        // `self`, and `&mut self` makes this the only view of them.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, self.width * self.height * 4)
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: the handles were created in `new` and are released once,
        // the bitmap after it has been taken out of the device context.
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// The smallest rectangle holding the drawn pixels: left, top, width, height.
fn ink_box(pixels: &[u8], width: usize) -> Option<(usize, usize, usize, usize)> {
    let mut bounds: Option<(usize, usize, usize, usize)> = None;
    for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        if pixel[1] < INK {
            continue;
        }
        let (x, y) = (index % width, index / width);
        bounds = Some(match bounds {
            None => (x, y, x, y),
            Some((left, top, right, bottom)) => {
                (left.min(x), top.min(y), right.max(x), bottom.max(y))
            }
        });
    }
    bounds.map(|(left, top, right, bottom)| (left, top, right - left + 1, bottom - top + 1))
}

/// Draws `text` in white on the cleared canvas with a font `height` pixels
/// tall. Returns whether the wanted typeface was really used.
fn draw(canvas: &mut Canvas, text: &[u16], font: Font, height: i32, x: i32, y: i32) -> bool {
    canvas.pixels().fill(0);
    let face = wide(font.face);
    let count = i32::try_from(text.len()).unwrap_or(0);
    let mut used = [0u16; 64];
    // SAFETY: `face` is null-terminated and alive for the call; a null font
    // is handled; the font is taken out of the device context before it is
    // deleted; `text` is readable for `count` characters; `used` is
    // writable for the 64 characters announced.
    unsafe {
        let handle = CreateFontW(
            -height,
            0,
            0,
            0,
            font.weight,
            0,
            0,
            0,
            0,
            0,
            0,
            u32::from(ANTIALIASED_QUALITY),
            0,
            face.as_ptr(),
        );
        if handle.is_null() {
            return false;
        }
        let previous = SelectObject(canvas.dc, handle);
        SetBkMode(canvas.dc, TRANSPARENT.cast_signed());
        SetTextColor(canvas.dc, 0x00FF_FFFF);
        TextOutW(canvas.dc, x, y, text.as_ptr(), count);
        GetTextFaceW(canvas.dc, 64, used.as_mut_ptr());
        SelectObject(canvas.dc, previous);
        DeleteObject(handle);
    }
    let used: Vec<u16> = used.iter().copied().take_while(|&unit| unit != 0).collect();
    String::from_utf16_lossy(&used).eq_ignore_ascii_case(font.face)
}

/// The shape of `text` as coverage values, one byte per pixel of a square
/// of `size` pixels: the largest size of `font` at which the text fits,
/// centred.
fn shape(text: &str, size: usize, font: Font) -> Option<Vec<u8>> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let (width, height) = (size * 4, size * 3);
    let mut canvas = Canvas::new(width, height)?;
    let origin = i32::try_from(size / 2).ok()?;
    let tallest = i32::try_from(size * 2).ok()?;
    for font_height in (4..=tallest).rev() {
        if !draw(&mut canvas, &units, font, font_height, origin, origin) {
            return None;
        }
        let pixels = canvas.pixels();
        let Some((left, top, ink_width, ink_height)) = ink_box(pixels, width) else {
            continue;
        };
        if ink_width > size || ink_height > size {
            continue;
        }
        // Where the icon's top-left corner falls on the canvas. The canvas
        // has more than `size` pixels of margin on every side of the text.
        let from_x = left.checked_sub((size - ink_width) / 2)?;
        let from_y = top.checked_sub((size - ink_height) / 2)?;
        let mut coverage = vec![0u8; size * size];
        for y in 0..size {
            for x in 0..size {
                let source = ((from_y + y) * width + from_x + x) * 4 + 1;
                coverage[y * size + x] = pixels.get(source).copied().unwrap_or(0);
            }
        }
        return Some(coverage);
    }
    None
}

/// An icon owned by this program, destroyed when dropped.
pub struct Icon(HICON);

impl Icon {
    #[must_use]
    pub fn handle(&self) -> HICON {
        self.0
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateIconIndirect and is destroyed
        // once, here.
        unsafe { DestroyIcon(self.0) };
    }
}

/// A square icon of `size` pixels showing `text` in the colour `rgb`, on a
/// transparent background. `None` when Windows cannot draw it.
#[must_use]
pub fn number_icon(text: &str, size: u16, rgb: [u8; 3], font: Font) -> Option<Icon> {
    let size = usize::from(size);
    if size == 0 || text.is_empty() {
        return None;
    }
    let coverage = shape(text, size, font).or_else(|| shape(text, size, FALLBACK))?;
    let (colour, bits) = dib(size, size)?;
    // One bit per pixel, rows padded to 16 bits. All zero: the transparency
    // comes from the alpha values of the colour bitmap.
    let mask_bits = vec![0u8; size.div_ceil(16) * 2 * size];
    let side = i32::try_from(size).ok()?;
    // SAFETY: `bits` points to the `size * size * 4` bytes of `colour`,
    // which nothing else reads or writes; `mask_bits` holds the rows the
    // call reads; both bitmaps are live for CreateIconIndirect, which
    // copies them, and are deleted once afterwards.
    let icon = unsafe {
        let pixels = std::slice::from_raw_parts_mut(bits, size * size * 4);
        for (pixel, &alpha) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(&coverage) {
            *pixel = [rgb[2], rgb[1], rgb[0], alpha];
        }
        let mask = CreateBitmap(side, side, 1, 1, mask_bits.as_ptr().cast());
        let info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: colour,
        };
        let icon = CreateIconIndirect(&raw const info);
        DeleteObject(mask);
        DeleteObject(colour);
        icon
    };
    (!icon.is_null()).then_some(Icon(icon))
}

/// What `icon` looks like once drawn by Windows on a plain background:
/// `size * size` pixels, 3 bytes each (red, green, blue), top row first.
/// For previews; the program itself never needs it.
#[must_use]
pub fn preview(icon: &Icon, size: u16, background: [u8; 3]) -> Option<Vec<u8>> {
    let side = usize::from(size);
    let mut canvas = Canvas::new(side, side)?;
    for pixel in canvas.pixels().as_chunks_mut::<4>().0 {
        *pixel = [background[2], background[1], background[0], 0xFF];
    }
    // SAFETY: the device context and the icon are live; no brush is used.
    unsafe {
        DrawIconEx(
            canvas.dc,
            0,
            0,
            icon.0,
            i32::from(size),
            i32::from(size),
            0,
            ptr::null_mut(),
            DI_NORMAL,
        );
    }
    Some(
        canvas
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|pixel| [pixel[2], pixel[1], pixel[0]])
            .collect(),
    )
}

/// Whether the taskbar is light, which calls for dark digits. Dark when
/// Windows does not say.
#[must_use]
pub fn taskbar_is_light() -> bool {
    let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let value = wide("SystemUsesLightTheme");
    let mut data: u32 = 0;
    let mut len = u32::try_from(size_of::<u32>()).unwrap_or(0);
    // SAFETY: both strings are null-terminated and alive for the call; the
    // value is restricted to a 32-bit number, for which `data` and `len`
    // describe a buffer of the right size.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            (&raw mut data).cast(),
            &raw mut len,
        )
    };
    status == 0 && data != 0
}
