//! The battery level as an icon drawn at run time, for the notification
//! area: a number, a gauge, or both.
//!
//! The digits are drawn by Windows' own text renderer, as large as their
//! place allows, then centred; only their shape is kept, and coloured here.
//! The gauge is drawn by this module, several samples per pixel.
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
struct Font<'a> {
    face: &'a str,
    /// 400 is regular, 600 semi-bold, 700 bold.
    weight: i32,
}

/// Narrow, sturdy digits: two of them fill a square icon, and three still
/// fit. Part of Windows since Windows 10 version 1709.
const DIGITS: Font<'static> = Font {
    face: "Bahnschrift SemiBold Condensed",
    weight: 600,
};

/// Digits inside the gauge: wider and bolder, for a place a few pixels tall.
const DIGITS_IN_GAUGE: Font<'static> = Font {
    face: "Bahnschrift SemiCondensed",
    weight: 700,
};

/// Used when [`DIGITS`] or [`DIGITS_IN_GAUGE`] is not installed.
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

/// A rectangle in whole pixels: left, top, width, height.
type Rect = (usize, usize, usize, usize);

/// The shape of `text` as coverage values, one byte per pixel of a square
/// of `size` pixels: the largest size of `font` at which the text is no
/// larger than `fit` (width, height), centred in `within`.
fn shape(
    text: &str,
    size: usize,
    fit: (usize, usize),
    within: Rect,
    font: Font,
) -> Option<Vec<u8>> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let (width, height) = (size * 5, size * 4);
    let mut canvas = Canvas::new(width, height)?;
    let origin = i32::try_from(size).ok()?;
    let tallest = i32::try_from(size * 2).ok()?;
    for font_height in (4..=tallest).rev() {
        if !draw(&mut canvas, &units, font, font_height, origin, origin) {
            return None;
        }
        let pixels = canvas.pixels();
        let Some((left, top, ink_width, ink_height)) = ink_box(pixels, width) else {
            continue;
        };
        if ink_width > fit.0 || ink_height > fit.1 {
            continue;
        }
        // Where the icon's top-left corner falls on the canvas. The canvas
        // has `size` pixels of margin on every side of the text.
        let from_x = left.checked_sub(within.0 + within.2.saturating_sub(ink_width) / 2)?;
        let from_y = top.checked_sub(within.1 + within.3.saturating_sub(ink_height) / 2)?;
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

/// The digits of `percent`, with the fallback typeface when the wanted one
/// is not installed.
fn digits(percent: u8, size: usize, fit: (usize, usize), within: Rect) -> Option<Vec<u8>> {
    let text = percent.to_string();
    shape(&text, size, fit, within, DIGITS).or_else(|| shape(&text, size, fit, within, FALLBACK))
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

/// How the battery level is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// The number alone, as large as the icon allows.
    Number,
    /// The number alone, at three quarters of that.
    NumberSmall,
    /// A battery that empties, green when full and turning red.
    Gauge,
    /// A taller battery, all of it in the gauge's colour, deeper, with the
    /// number inside in white.
    GaugeNumber,
}

/// What the icon shows: a battery level, how, and whether the headset is
/// charging, which adds a lightning bolt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Badge {
    pub percent: u8,
    pub style: Style,
    pub charging: bool,
}

/// From this level down, a number alone is drawn in the warning colour.
const LOW_PERCENT: u8 = 20;
// Colours of a number alone and of the outline of the gauge: (normal, low)
// on a dark taskbar, then on a light one. The warning colours are the two
// oranges of the program icon.
const ON_DARK: ([u8; 3], [u8; 3]) = ([0xFF, 0xFF, 0xFF], [0xFF, 0x8A, 0x3D]);
const ON_LIGHT: ([u8; 3], [u8; 3]) = ([0x1B, 0x1B, 0x1B], [0xD8, 0x43, 0x0A]);
// Colours of the gauge when empty, a third full and full; every level in
// between is a blend of its two neighbours.
const GAUGE: [[u8; 3]; 3] = [[0xE5, 0x48, 0x4D], [0xF2, 0xC0, 0x37], [0x3D, 0xBF, 0x5F]];
// The same, deeper, behind white digits: light digits on a deep colour
// stay readable at sizes where dark digits on a bright one blur away.
const GAUGE_DEEP: [[u8; 3]; 3] = [[0xC4, 0x36, 0x2C], [0xB0, 0x76, 0x12], [0x23, 0x8B, 0x45]];
const WHITE: [u8; 3] = [0xFF, 0xFF, 0xFF];

/// Levels at which the gauge is exactly its middle colour and, from there
/// up, exactly its full colour: a battery two thirds full is still mostly
/// green.
const GAUGE_MIDDLE: u32 = 35;
const GAUGE_FULL: u32 = 80;

/// The colour of a gauge filled to `percent`.
fn gauge_colour(stops: [[u8; 3]; 3], percent: u8) -> [u8; 3] {
    let percent = u32::from(percent).min(GAUGE_FULL);
    let (from, to, part, span) = if percent < GAUGE_MIDDLE {
        (stops[0], stops[1], percent, GAUGE_MIDDLE)
    } else {
        (
            stops[1],
            stops[2],
            percent - GAUGE_MIDDLE,
            GAUGE_FULL - GAUGE_MIDDLE,
        )
    };
    std::array::from_fn(|channel| {
        let blend =
            (u32::from(from[channel]) * (span - part) + u32::from(to[channel]) * part) / span;
        u8::try_from(blend).unwrap_or(u8::MAX)
    })
}

/// Subdivisions of a pixel, each way, when drawing the gauge.
const SUB: i32 = 4;
/// Lengths below are in eighths of a pixel, so that half subdivisions can
/// be expressed in whole numbers.
const PX: i32 = 8;

/// The nearest whole pixel, in eighths.
fn snap(eighths: i32) -> i32 {
    (eighths + PX / 2) / PX * PX
}

/// A rectangle with rounded corners, in eighths of a pixel.
#[derive(Clone, Copy)]
struct Rounded {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    radius: i32,
}

impl Rounded {
    fn contains(self, x: i32, y: i32) -> bool {
        if x < self.left || x >= self.right || y < self.top || y >= self.bottom {
            return false;
        }
        let dx = (self.left + self.radius - x)
            .max(x - (self.right - self.radius))
            .max(0);
        let dy = (self.top + self.radius - y)
            .max(y - (self.bottom - self.radius))
            .max(0);
        dx * dx + dy * dy <= self.radius * self.radius
    }

    fn inset(self, by: i32) -> Self {
        Self {
            left: self.left + by,
            top: self.top + by,
            right: self.right - by,
            bottom: self.bottom - by,
            radius: (self.radius - by).max(0),
        }
    }
}

/// Fills a square of `size` pixels from `paint`, which says what colour, if
/// any, is at a point given in eighths of a pixel. Each pixel is the
/// average of its subdivisions. 4 bytes per pixel: red, green, blue, alpha.
fn rasterise(size: usize, paint: impl Fn(i32, i32) -> Option<[u8; 3]>) -> Vec<u8> {
    let step = PX / SUB;
    let samples = u32::try_from(SUB * SUB).unwrap_or(1);
    let side = i32::try_from(size).unwrap_or(0);
    let mut pixels = Vec::with_capacity(size * size * 4);
    for y in 0..side {
        for x in 0..side {
            let mut sum = [0u32; 3];
            let mut hits = 0u32;
            for sub_y in 0..SUB {
                for sub_x in 0..SUB {
                    let at_x = x * PX + sub_x * step + step / 2;
                    let at_y = y * PX + sub_y * step + step / 2;
                    if let Some(colour) = paint(at_x, at_y) {
                        hits += 1;
                        for (total, part) in sum.iter_mut().zip(colour) {
                            *total += u32::from(part);
                        }
                    }
                }
            }
            let channel = |total: u32| u8::try_from(total / hits.max(1)).unwrap_or(u8::MAX);
            pixels.extend_from_slice(&[
                channel(sum[0]),
                channel(sum[1]),
                channel(sum[2]),
                u8::try_from(hits * 255 / samples).unwrap_or(u8::MAX),
            ]);
        }
    }
    pixels
}

/// Lays `coverage` over `pixels` in the colour `rgb`.
fn overlay(pixels: &mut [u8], coverage: &[u8], rgb: [u8; 3]) {
    for (pixel, &cover) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(coverage) {
        let (cover, under) = (u32::from(cover), u32::from(pixel[3]));
        // What is left of the pixel below once the text is over it.
        let kept = under * (255 - cover) / 255;
        let alpha = cover + kept;
        if alpha == 0 {
            continue;
        }
        for (below, over) in pixel.iter_mut().zip(rgb) {
            let blend = (u32::from(over) * cover + u32::from(*below) * kept) / alpha;
            *below = u8::try_from(blend).unwrap_or(u8::MAX);
        }
        pixel[3] = u8::try_from(alpha).unwrap_or(u8::MAX);
    }
}

/// The battery drawn lying down, its tip to the right: an outline in the
/// colour `line`, and inside it a bar whose length and colour follow
/// `percent`.
fn gauge(size: usize, percent: u8, line: [u8; 3]) -> Vec<u8> {
    let side = i32::try_from(size).unwrap_or(0);
    // One sixteenth of the icon, in eighths of a pixel.
    let unit = side * PX / 16;
    let stroke = snap(unit).max(PX);
    let height = snap(unit * 9);
    let top = snap((side * PX - height) / 2);
    let body = Rounded {
        left: 0,
        top,
        right: snap(unit * 14),
        bottom: top + height,
        radius: unit * 2,
    };
    let hollow = body.inset(stroke);
    let tip_height = snap(unit * 4);
    let tip = Rounded {
        left: body.right,
        top: snap((side * PX - tip_height) / 2),
        right: (body.right + snap(unit * 3 / 2).max(PX)).min(side * PX),
        bottom: snap((side * PX - tip_height) / 2) + tip_height,
        radius: unit / 2,
    };
    let bar = hollow.inset(stroke);
    let length = bar.right - bar.left;
    // Whole pixels, and never empty-looking while some charge is left.
    let filled = snap(length * i32::from(percent.min(100)) / 100)
        .max(if percent > 0 { PX } else { 0 })
        .min(length);
    let colour = gauge_colour(GAUGE, percent);
    rasterise(size, |x, y| {
        if bar.contains(x, y) && x < bar.left + filled {
            Some(colour)
        } else if (body.contains(x, y) && !hollow.contains(x, y)) || tip.contains(x, y) {
            Some(line)
        } else {
            None
        }
    })
}

/// A battery tall enough for digits, its tip to the right, filled with
/// `colour`; and the rectangle left for the digits, a stroke away from its
/// edge.
fn battery_block(size: usize, colour: [u8; 3]) -> (Vec<u8>, Rect) {
    let side = i32::try_from(size).unwrap_or(0);
    let unit = side * PX / 16;
    let body = Rounded {
        left: 0,
        top: snap(unit * 2),
        right: snap(unit * 14),
        bottom: side * PX - snap(unit * 2),
        radius: unit * 5 / 2,
    };
    let tip_height = snap(unit * 5);
    let tip = Rounded {
        left: body.right,
        top: snap((side * PX - tip_height) / 2),
        right: (body.right + snap(unit * 3 / 2).max(PX)).min(side * PX),
        bottom: snap((side * PX - tip_height) / 2) + tip_height,
        radius: unit / 2,
    };
    let pixels = rasterise(size, |x, y| {
        (body.contains(x, y) || tip.contains(x, y)).then_some(colour)
    });
    let inner = body.inset(snap(unit).max(PX));
    let whole = |eighths: i32| usize::try_from(eighths / PX).unwrap_or(0);
    let within = (
        whole(inner.left),
        whole(inner.top),
        whole(inner.right - inner.left),
        whole(inner.bottom - inner.top),
    );
    (pixels, within)
}

/// Corners of the lightning bolt, in thousandths of the width and height
/// of its box, clockwise from the top left.
const BOLT: [(i32, i32); 7] = [
    (620, 0),
    (880, 0),
    (600, 400),
    (1000, 400),
    (300, 1000),
    (420, 580),
    (0, 580),
];
/// Colour of the bolt on a dark taskbar, then on a light one.
const BOLT_ON_DARK: [u8; 3] = [0xFF, 0xD2, 0x3F];
const BOLT_ON_LIGHT: [u8; 3] = [0xB8, 0x7A, 0x00];
/// Columns, in sixteenths of the icon, that the digits leave free on the
/// right for the bolt in the top right corner. Kept free whether charging
/// or not, so that the digits never change size.
const BOLT_ROOM: usize = 5;

/// A rectangle in eighths of a pixel: left, top, width, height.
type Rect8 = (i32, i32, i32, i32);

/// The bolt fitted in `frame`, as a polygon in eighths of a pixel.
fn bolt_outline(frame: Rect8) -> [(i32, i32); 7] {
    let (left, top, width, height) = frame;
    BOLT.map(|(x, y)| (left + x * width / 1000, top + y * height / 1000))
}

/// Whether a point is inside a polygon (even-odd rule).
fn inside(points: &[(i32, i32)], x: i32, y: i32) -> bool {
    let mut odd = false;
    let Some(&last) = points.last() else {
        return false;
    };
    let mut previous = last;
    for &point in points {
        let ((x1, y1), (x2, y2)) = (previous, point);
        if (y1 > y) != (y2 > y) {
            // Where the edge crosses the row of the point.
            let cross = i64::from(x1) + i64::from(x2 - x1) * i64::from(y - y1) / i64::from(y2 - y1);
            if i64::from(x) < cross {
                odd = !odd;
            }
        }
        previous = point;
    }
    odd
}

/// The alpha values of pixels of 4 bytes.
fn alpha(pixels: &[u8]) -> Vec<u8> {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| pixel[3])
        .collect()
}

/// Coverage grown by `by` pixels in every direction.
fn dilate(coverage: &[u8], size: usize, by: usize) -> Vec<u8> {
    let mut grown = vec![0u8; coverage.len()];
    for y in 0..size {
        for x in 0..size {
            let mut most = 0;
            for near_y in y.saturating_sub(by)..=(y + by).min(size - 1) {
                for near_x in x.saturating_sub(by)..=(x + by).min(size - 1) {
                    most = most.max(coverage[near_y * size + near_x]);
                }
            }
            grown[y * size + x] = most;
        }
    }
    grown
}

/// Draws the bolt in `frame` over `pixels`, in `colour`, after clearing
/// `gap` pixels around it so that it stands apart from what is below.
fn add_bolt(pixels: &mut [u8], size: usize, frame: Rect8, gap: usize, colour: [u8; 3]) {
    let points = bolt_outline(frame);
    let bolt = alpha(&rasterise(size, |x, y| {
        inside(&points, x, y).then_some(colour)
    }));
    let cleared = dilate(&bolt, size, gap);
    for (pixel, &clear) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(&cleared) {
        let kept = u32::from(pixel[3]) * (255 - u32::from(clear)) / 255;
        pixel[3] = u8::try_from(kept).unwrap_or(0);
    }
    overlay(pixels, &bolt, colour);
}

/// The pixels of the icon for `badge`: 4 bytes per pixel (red, green,
/// blue, alpha), top row first.
///
/// While charging, a bolt is added in the top right corner, and nothing
/// else changes size: the digits, which always leave room for it, slide
/// away from it; the gauge stays where it is, the bolt over its corner.
fn battery_pixels(badge: Badge, size: usize, light_taskbar: bool) -> Option<Vec<u8>> {
    let Badge {
        percent,
        style,
        charging,
    } = badge;
    let (normal, low) = if light_taskbar { ON_LIGHT } else { ON_DARK };
    let alone = if percent <= LOW_PERCENT { low } else { normal };
    let whole = (0, 0, size, size);
    let room = size * BOLT_ROOM / 16;
    let mut pixels = vec![0u8; size * size * 4];
    match style {
        Style::Number => {
            let area = if charging {
                (0, 0, size - room, size)
            } else {
                whole
            };
            let coverage = digits(percent, size, (size - room, size), area)?;
            overlay(&mut pixels, &coverage, alone);
        }
        Style::NumberSmall => {
            let small = (size * 3).div_ceil(4);
            // Down to the bottom left corner, which frees the top right one.
            let area = if charging {
                (0, size - small, small, small)
            } else {
                whole
            };
            overlay(
                &mut pixels,
                &digits(percent, size, (small, small), area)?,
                alone,
            );
        }
        Style::Gauge => pixels = gauge(size, percent, normal),
        Style::GaugeNumber => {
            let (frame, within) = battery_block(size, gauge_colour(GAUGE_DEEP, percent));
            pixels = frame;
            let narrower = within.2.saturating_sub(room / 2);
            let fit = (narrower.saturating_sub(1), within.3.saturating_sub(1));
            let within = if charging {
                (within.0, within.1, narrower, within.3)
            } else {
                within
            };
            let text = percent.to_string();
            let coverage = shape(&text, size, fit, within, DIGITS_IN_GAUGE)
                .or_else(|| shape(&text, size, fit, within, FALLBACK))?;
            overlay(&mut pixels, &coverage, WHITE);
        }
    }
    if charging {
        let unit = i32::try_from(size).ok()? * PX / 16;
        let frame = if style == Style::Gauge {
            (unit * 21 / 2, 0, unit * 11 / 2, unit * 9)
        } else {
            (unit * 23 / 2, 0, unit * 9 / 2, unit * 8)
        };
        let gap = (size / 16).max(1);
        let colour = if light_taskbar {
            BOLT_ON_LIGHT
        } else {
            BOLT_ON_DARK
        };
        add_bolt(&mut pixels, size, frame, gap, colour);
    }
    Some(pixels)
}

/// A square icon of `size` pixels showing `badge`, for a light or a dark
/// taskbar. `None` when Windows cannot draw it.
#[must_use]
pub fn battery_icon(badge: Badge, size: u16, light_taskbar: bool) -> Option<Icon> {
    let size = usize::from(size);
    if size == 0 {
        return None;
    }
    let source = battery_pixels(badge, size, light_taskbar)?;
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
        let source = source.as_chunks::<4>().0;
        for (pixel, from) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(source) {
            *pixel = [from[2], from[1], from[0], from[3]];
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
