//! Preview sheet of the battery number icon: the same drawing code as the
//! program, at the sizes of the usual display scales, on a dark and on a
//! light taskbar.

use std::path::Path;

use omnivolume_win::badge::{self, Font};

/// Icon sizes at 100, 125, 150 and 200 % display scale.
const SIZES: [u16; 4] = [16, 20, 24, 32];
const TEXTS: [&str; 5] = ["70", "8", "100", "15", "41"];
const CELL: usize = 40;
/// (taskbar colour, digit colour).
const THEMES: [([u8; 3], [u8; 3]); 2] = [
    ([0x20, 0x20, 0x20], [0xFF, 0xFF, 0xFF]),
    ([0xF3, 0xF3, 0xF3], [0x1B, 0x1B, 0x1B]),
];

#[derive(Debug, thiserror::Error)]
pub enum BadgeError {
    #[error("the icon for `{0}` at {1} px could not be drawn")]
    Draw(String, u16),
    #[error(transparent)]
    Write(#[from] std::io::Error),
}

/// Writes the sheet as a 24-bit BMP file: one row per typeface and theme.
pub fn run(out: &Path, fonts: &[Font]) -> Result<(), BadgeError> {
    let width = SIZES.len() * TEXTS.len() * CELL;
    let height = fonts.len() * THEMES.len() * CELL;
    let mut sheet = vec![0u8; width * height * 3];
    for (theme_index, (background, colour)) in THEMES.iter().enumerate() {
        for (font_index, font) in fonts.iter().enumerate() {
            let top = (theme_index * fonts.len() + font_index) * CELL;
            for pixel in sheet[top * width * 3..(top + CELL) * width * 3]
                .as_chunks_mut::<3>()
                .0
            {
                *pixel = *background;
            }
            for (size_index, &size) in SIZES.iter().enumerate() {
                for (text_index, text) in TEXTS.iter().enumerate() {
                    let side = usize::from(size);
                    let left = (size_index * TEXTS.len() + text_index) * CELL + (CELL - side) / 2;
                    let icon = badge::number_icon(text, size, *colour, *font)
                        .ok_or_else(|| BadgeError::Draw((*text).to_owned(), size))?;
                    let pixels = badge::preview(&icon, size, *background)
                        .ok_or_else(|| BadgeError::Draw((*text).to_owned(), size))?;
                    for y in 0..side {
                        let to = ((top + (CELL - side) / 2 + y) * width + left) * 3;
                        sheet[to..to + side * 3]
                            .copy_from_slice(&pixels[y * side * 3..(y + 1) * side * 3]);
                    }
                }
            }
        }
    }
    std::fs::write(out, bmp(&sheet, width, height))?;
    Ok(())
}

/// A 24-bit BMP file from rows of red, green, blue bytes, top row first.
/// `width` must be a multiple of 4, so that rows need no padding.
fn bmp(rgb: &[u8], width: usize, height: usize) -> Vec<u8> {
    let data = width * height * 3;
    let le = |value: usize| u32::try_from(value).unwrap_or(0).to_le_bytes();
    let mut file = Vec::with_capacity(54 + data);
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&le(54 + data));
    file.extend_from_slice(&[0; 4]);
    file.extend_from_slice(&le(54));
    file.extend_from_slice(&le(40));
    file.extend_from_slice(&le(width));
    file.extend_from_slice(&le(height));
    file.extend_from_slice(&[1, 0, 24, 0]);
    file.extend_from_slice(&[0; 4]);
    file.extend_from_slice(&le(data));
    file.extend_from_slice(&[0; 16]);
    // BMP rows go bottom-up, pixels as blue, green, red.
    for row in rgb.chunks_exact(width * 3).rev() {
        for pixel in row.as_chunks::<3>().0 {
            file.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
        }
    }
    file
}
