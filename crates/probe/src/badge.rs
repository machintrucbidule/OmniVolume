//! Preview sheet of the battery icon: the same drawing code as the program,
//! in every style, at the sizes of the usual display scales, on a dark and
//! on a light taskbar.

use std::path::Path;

use omnivolume_win::badge::{self, Badge, Style};

/// Icon sizes at 100, 125, 150 and 200 % display scale.
const SIZES: [u16; 4] = [16, 20, 24, 32];
const LEVELS: [u8; 6] = [100, 67, 41, 20, 8, 0];
/// Each style, on battery then charging.
const STYLES: [(Style, bool); 8] = [
    (Style::Number, false),
    (Style::Number, true),
    (Style::NumberSmall, false),
    (Style::NumberSmall, true),
    (Style::Gauge, false),
    (Style::Gauge, true),
    (Style::GaugeNumber, false),
    (Style::GaugeNumber, true),
];
const CELL: usize = 40;
/// (taskbar colour, whether it counts as light).
const THEMES: [([u8; 3], bool); 2] = [([0x20, 0x20, 0x20], false), ([0xF3, 0xF3, 0xF3], true)];

#[derive(Debug, thiserror::Error)]
pub enum BadgeError {
    #[error("the icon for {0} % at {1} px could not be drawn")]
    Draw(u8, u16),
    #[error(transparent)]
    Write(#[from] std::io::Error),
}

/// Writes the sheet as a 24-bit BMP file: one row per style and theme.
pub fn run(out: &Path) -> Result<(), BadgeError> {
    let width = SIZES.len() * LEVELS.len() * CELL;
    let height = STYLES.len() * THEMES.len() * CELL;
    let mut sheet = vec![0u8; width * height * 3];
    for (theme_index, (background, light)) in THEMES.iter().enumerate() {
        for (style_index, &(style, charging)) in STYLES.iter().enumerate() {
            let top = (theme_index * STYLES.len() + style_index) * CELL;
            for pixel in sheet[top * width * 3..(top + CELL) * width * 3]
                .as_chunks_mut::<3>()
                .0
            {
                *pixel = *background;
            }
            for (size_index, &size) in SIZES.iter().enumerate() {
                for (level_index, &level) in LEVELS.iter().enumerate() {
                    let side = usize::from(size);
                    let left = (size_index * LEVELS.len() + level_index) * CELL + (CELL - side) / 2;
                    let shown = Badge {
                        percent: level,
                        style,
                        charging,
                    };
                    let icon = badge::battery_icon(shown, size, *light)
                        .ok_or(BadgeError::Draw(level, size))?;
                    let pixels = badge::preview(&icon, size, *background)
                        .ok_or(BadgeError::Draw(level, size))?;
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
