#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    /// Builds a rect from two corners, normalising reverse drags.
    pub fn from_points(a: Point, b: Point) -> Rect {
        Rect {
            x: a.x.min(b.x),
            y: a.y.min(b.y),
            w: (a.x - b.x).abs(),
            h: (a.y - b.y).abs(),
        }
    }

    /// Intersection with `bounds`; empty (zero-size) if disjoint.
    pub fn clamp_to(&self, bounds: Rect) -> Rect {
        let x0 = self.x.max(bounds.x);
        let y0 = self.y.max(bounds.y);
        let x1 = (self.x + self.w).min(bounds.x + bounds.w);
        let y1 = (self.y + self.h).min(bounds.y + bounds.h);
        Rect { x: x0, y: y0, w: (x1 - x0).max(0.0), h: (y1 - y0).max(0.0) }
    }

    pub fn scaled(&self, s: f32) -> Rect {
        Rect { x: self.x * s, y: self.y * s, w: self.w * s, h: self.h * s }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    /// Parses `#RRGGBB` or `#RRGGBBAA` (leading `#` optional).
    pub fn from_hex(s: &str) -> Option<Rgba> {
        let s = s.strip_prefix('#').unwrap_or(s);
        if !s.is_ascii() || (s.len() != 6 && s.len() != 8) {
            return None;
        }
        let b = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
        let a = if s.len() == 8 { b(6)? } else { 255 };
        Some(Rgba(b(0)?, b(2)?, b(4)?, a))
    }
}

/// RGBA8 pixels, straight (non-premultiplied) alpha.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Image {
    /// Crops to a pixel rect, clamped to the image bounds.
    pub fn crop(&self, r: Rect) -> Image {
        let bounds = Rect { x: 0.0, y: 0.0, w: self.width as f32, h: self.height as f32 };
        let c = r.clamp_to(bounds);
        if c.w <= 0.0 || c.h <= 0.0 {
            return Image { width: 0, height: 0, rgba: Vec::new() };
        }
        let (iw, ih) = (self.width as usize, self.height as usize);
        let x0 = (c.x.round() as usize).min(iw);
        let y0 = (c.y.round() as usize).min(ih);
        let x1 = ((c.x + c.w).round() as usize).min(iw);
        let y1 = ((c.y + c.h).round() as usize).min(ih);
        let (w, h) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
        let mut rgba = Vec::with_capacity(w * h * 4);
        for row in y0..y0 + h {
            let start = (row * iw + x0) * 4;
            rgba.extend_from_slice(&self.rgba[start..start + w * 4]);
        }
        let (w, h) = (w as u32, h as u32);
        Image { width: w, height: h, rgba }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_from_points_normalises_reverse_drag() {
        let r = Rect::from_points(Point { x: 10.0, y: 10.0 }, Point { x: 2.0, y: 4.0 });
        assert_eq!((r.x, r.y, r.w, r.h), (2.0, 4.0, 8.0, 6.0));
    }

    #[test]
    fn rect_clamp_to_display() {
        let bounds = Rect { x: 0.0, y: 0.0, w: 100.0, h: 50.0 };
        let r = Rect { x: 90.0, y: -10.0, w: 30.0, h: 40.0 }.clamp_to(bounds);
        assert_eq!((r.x, r.y, r.w, r.h), (90.0, 0.0, 10.0, 30.0));
    }

    #[test]
    fn rect_scaled_multiplies_all_fields() {
        let r = Rect { x: 1.0, y: 2.0, w: 3.0, h: 4.0 }.scaled(2.0);
        assert_eq!((r.x, r.y, r.w, r.h), (2.0, 4.0, 6.0, 8.0));
    }

    #[test]
    fn rgba_from_hex_ff3b30() {
        assert_eq!(Rgba::from_hex("#FF3B30"), Some(Rgba(255, 59, 48, 255)));
        assert_eq!(Rgba::from_hex("zz"), None);
    }

    #[test]
    fn image_crop_extracts_pixels_and_clamps() {
        // 4x2 image, pixel i has red channel = i
        let mut rgba = Vec::new();
        for i in 0..8u8 {
            rgba.extend_from_slice(&[i, 0, 0, 255]);
        }
        let img = Image { width: 4, height: 2, rgba };
        let c = img.crop(Rect { x: 1.0, y: 1.0, w: 2.0, h: 1.0 });
        assert_eq!((c.width, c.height), (2, 1));
        assert_eq!(c.rgba, vec![5, 0, 0, 255, 6, 0, 0, 255]);
        let c = img.crop(Rect { x: 3.0, y: 0.0, w: 10.0, h: 10.0 });
        assert_eq!((c.width, c.height), (1, 2));
        assert_eq!(c.rgba, vec![3, 0, 0, 255, 7, 0, 0, 255]);
    }

    #[test]
    fn image_crop_disjoint_rect_is_empty_not_panic() {
        let img = Image { width: 4, height: 2, rgba: vec![9; 32] };
        for r in [
            Rect { x: 10.0, y: 0.0, w: 5.0, h: 2.0 },  // right of image
            Rect { x: 0.0, y: 10.0, w: 4.0, h: 5.0 },  // below image
            Rect { x: -9.0, y: 0.0, w: 5.0, h: 2.0 },  // left of image
            Rect { x: 10.0, y: 10.0, w: 5.0, h: 5.0 }, // diagonal
        ] {
            let c = img.crop(r);
            assert!(c.width == 0 || c.height == 0);
            assert!(c.rgba.is_empty());
        }
    }
}
