use fontdue::{Font, FontSettings};
use std::sync::OnceLock;
use tiny_skia::Pixmap;

use crate::types::Rgba;

static FONT_BYTES: &[u8] = include_bytes!("../assets/font.ttf");
static FONT: OnceLock<Option<Font>> = OnceLock::new();

fn font() -> Option<&'static Font> {
    FONT.get_or_init(|| Font::from_bytes(FONT_BYTES, FontSettings::default()).ok()).as_ref()
}

/// Draws `text` with its top-left at (`x`, `y`) pixels. `size_px` is the font
/// size; lines are `1.2 * size_px` apart and `\n` starts a new line. Glyph
/// coverage is multiplied by the colour alpha and blended onto the pixmap.
pub fn draw_text(pixmap: &mut Pixmap, x: f32, y: f32, text: &str, size_px: f32, color: Rgba) {
    let Some(font) = font() else { return };
    if size_px <= 0.0 || !size_px.is_finite() {
        return;
    }
    let ascent = font.horizontal_line_metrics(size_px).map(|m| m.ascent).unwrap_or(size_px);
    let line_h = 1.2 * size_px;
    let (pw, ph) = (pixmap.width() as i32, pixmap.height() as i32);
    let data = pixmap.data_mut();
    for (n, line) in text.split('\n').enumerate() {
        let baseline = y + n as f32 * line_h + ascent;
        let mut pen = x;
        for ch in line.chars().filter(|c| !c.is_control()) {
            // Missing glyphs map to index 0 (notdef) inside fontdue.
            let (m, bitmap) = font.rasterize(ch, size_px);
            let gx = (pen + m.xmin as f32).round() as i32;
            let gy = (baseline - m.height as f32 - m.ymin as f32).round() as i32;
            for row in 0..m.height {
                for col in 0..m.width {
                    let (px, py) = (gx + col as i32, gy + row as i32);
                    if px < 0 || py < 0 || px >= pw || py >= ph {
                        continue;
                    }
                    let cov = bitmap[row * m.width + col] as u32;
                    let a = (cov * color.3 as u32 + 127) / 255; // source alpha 0..=255
                    if a == 0 {
                        continue;
                    }
                    let i = (py as usize * pw as usize + px as usize) * 4;
                    let inv = 255 - a;
                    for (c, v) in [color.0, color.1, color.2].into_iter().enumerate() {
                        let src = (v as u32 * a + 127) / 255; // premultiplied
                        data[i + c] = (src + (data[i + c] as u32 * inv + 127) / 255).min(255) as u8;
                    }
                    data[i + 3] = (a + (data[i + 3] as u32 * inv + 127) / 255).min(255) as u8;
                }
            }
            pen += m.advance_width;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_has_real_vietnamese_glyphs_not_notdef() {
        let f = font().expect("font parses");
        assert_eq!(f.lookup_glyph_index('\u{E000}'), 0, "private-use char must be missing");
        let notdef = f.rasterize('\u{E000}', 24.0);
        for c in "ếệơưđ".chars().chain("Tiếng Việt ơ ư đ".chars().filter(|c| !c.is_whitespace())) {
            assert_ne!(f.lookup_glyph_index(c), 0, "{c:?} missing from font");
            let g = f.rasterize(c, 24.0);
            assert!(g.1.iter().any(|&v| v > 0), "{c:?} rasterised blank");
            assert!(g.0.width != notdef.0.width || g.1 != notdef.1, "{c:?} drew the notdef box");
        }
    }
}
