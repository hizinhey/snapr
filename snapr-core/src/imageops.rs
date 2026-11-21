use crate::types::{Image, Rect};

/// Clamps a pixel rect to the image; `None` if empty or fully outside.
fn pixel_bounds(img: &Image, r: Rect) -> Option<(usize, usize, usize, usize)> {
    let bounds = Rect { x: 0.0, y: 0.0, w: img.width as f32, h: img.height as f32 };
    let c = r.clamp_to(bounds);
    if c.w <= 0.0 || c.h <= 0.0 {
        return None;
    }
    let x0 = c.x.round() as usize;
    let y0 = c.y.round() as usize;
    let x1 = ((c.x + c.w).round() as usize).min(img.width as usize);
    let y1 = ((c.y + c.h).round() as usize).min(img.height as usize);
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1, y1))
}

/// Replaces each `block`x`block` cell (anchored at the rect's top-left) with
/// its average colour. Rects are in pixels and clamped to the image.
pub fn pixelate(img: &mut Image, r: Rect, block: u32) {
    let Some((x0, y0, x1, y1)) = pixel_bounds(img, r) else { return };
    let block = block.max(1) as usize;
    let stride = img.width as usize * 4;
    let mut by = y0;
    while by < y1 {
        let bh = block.min(y1 - by);
        let mut bx = x0;
        while bx < x1 {
            let bw = block.min(x1 - bx);
            let mut sum = [0u32; 4];
            for y in by..by + bh {
                for x in bx..bx + bw {
                    let i = y * stride + x * 4;
                    for (c, s) in sum.iter_mut().enumerate() {
                        *s += img.rgba[i + c] as u32;
                    }
                }
            }
            let n = (bw * bh) as u32;
            let avg = sum.map(|s| ((s + n / 2) / n) as u8);
            for y in by..by + bh {
                for x in bx..bx + bw {
                    let i = y * stride + x * 4;
                    img.rgba[i..i + 4].copy_from_slice(&avg);
                }
            }
            bx += block;
        }
        by += block;
    }
}

/// Three-pass box blur of radius `radius` inside the rect (pixels, clamped).
/// Edge pixels are replicated; pixels outside the rect are never read-modified.
pub fn blur(img: &mut Image, r: Rect, radius: u32) {
    let Some((x0, y0, x1, y1)) = pixel_bounds(img, r) else { return };
    if radius == 0 {
        return;
    }
    let (w, h) = (x1 - x0, y1 - y0);
    let stride = img.width as usize * 4;
    let mut buf = vec![0u8; w * h * 4];
    for y in 0..h {
        let s = (y0 + y) * stride + x0 * 4;
        buf[y * w * 4..(y + 1) * w * 4].copy_from_slice(&img.rgba[s..s + w * 4]);
    }
    for _ in 0..3 {
        box_pass(&mut buf, w, h, radius as usize, true);
        box_pass(&mut buf, w, h, radius as usize, false);
    }
    for y in 0..h {
        let s = (y0 + y) * stride + x0 * 4;
        img.rgba[s..s + w * 4].copy_from_slice(&buf[y * w * 4..(y + 1) * w * 4]);
    }
}

/// One horizontal or vertical box-filter pass with edge clamping.
fn box_pass(buf: &mut [u8], w: usize, h: usize, radius: usize, horizontal: bool) {
    let (len, lines) = if horizontal { (w, h) } else { (h, w) };
    let idx = |line: usize, pos: usize| {
        if horizontal { (line * w + pos) * 4 } else { (pos * w + line) * 4 }
    };
    let win = (2 * radius + 1) as u32;
    let mut out = vec![0u8; len * 4];
    for line in 0..lines {
        for c in 0..4 {
            let at = |p: isize| buf[idx(line, p.clamp(0, len as isize - 1) as usize) + c] as u32;
            let r = radius as isize;
            let mut sum: u32 = (-r..=r).map(at).sum();
            for p in 0..len {
                out[p * 4 + c] = ((sum + win / 2) / win) as u8;
                sum = sum + at(p as isize + r + 1) - at(p as isize - r);
            }
        }
        for p in 0..len {
            let i = idx(line, p);
            buf[i..i + 4].copy_from_slice(&out[p * 4..p * 4 + 4]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noisy(w: u32, h: u32) -> Image {
        let mut rgba = Vec::new();
        for i in 0..(w * h) {
            let v = (i * 37 % 251) as u8;
            rgba.extend_from_slice(&[v, v.wrapping_mul(3), 255 - v, 255]);
        }
        Image { width: w, height: h, rgba }
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn pixelate_makes_blocks_uniform() {
        let mut img = noisy(8, 8);
        let orig = img.clone();
        pixelate(&mut img, rect(0.0, 0.0, 8.0, 8.0), 4);
        for (bx, by) in [(0usize, 0usize), (4, 0), (0, 4), (4, 4)] {
            let px = |x: usize, y: usize| {
                let i = (y * 8 + x) * 4;
                img.rgba[i..i + 4].to_vec()
            };
            let first = px(bx, by);
            let mut sum = 0u32;
            for y in by..by + 4 {
                for x in bx..bx + 4 {
                    assert_eq!(px(x, y), first);
                    sum += orig.rgba[(y * 8 + x) * 4] as u32;
                }
            }
            assert_eq!(first[0] as u32, (sum + 8) / 16);
        }
        assert_ne!(img, orig);
    }

    #[test]
    fn pixelate_only_changes_inside_rect() {
        let mut img = noisy(10, 10);
        let orig = img.clone();
        pixelate(&mut img, rect(2.0, 2.0, 5.0, 5.0), 3);
        let mut changed_inside = false;
        for y in 0..10usize {
            for x in 0..10usize {
                let i = (y * 10 + x) * 4;
                let inside = (2..7).contains(&x) && (2..7).contains(&y);
                if inside {
                    changed_inside |= img.rgba[i..i + 4] != orig.rgba[i..i + 4];
                } else {
                    assert_eq!(img.rgba[i..i + 4], orig.rgba[i..i + 4], "({x},{y})");
                }
            }
        }
        assert!(changed_inside);
    }

    #[test]
    fn pixelate_and_blur_outside_rect_are_noops() {
        let mut img = noisy(10, 10);
        let orig = img.clone();
        for r in [rect(20.0, 0.0, 5.0, 5.0), rect(-9.0, -9.0, 4.0, 4.0), rect(0.0, 0.0, 0.0, 5.0)] {
            pixelate(&mut img, r, 4);
            blur(&mut img, r, 2);
        }
        assert_eq!(img, orig);
    }

    #[test]
    fn pixelate_rect_partially_outside_is_clamped() {
        let mut img = noisy(10, 10);
        pixelate(&mut img, rect(6.0, 6.0, 50.0, 50.0), 4);
        let i = (9 * 10 + 9) * 4;
        let j = (6 * 10 + 6) * 4;
        assert_eq!(img.rgba[i..i + 4], img.rgba[j..j + 4]);
    }

    #[test]
    fn blur_leaves_outside_rect_untouched() {
        let mut img = noisy(12, 12);
        let orig = img.clone();
        blur(&mut img, rect(3.0, 3.0, 6.0, 6.0), 2);
        let mut changed_inside = false;
        for y in 0..12usize {
            for x in 0..12usize {
                let i = (y * 12 + x) * 4;
                if (3..9).contains(&x) && (3..9).contains(&y) {
                    changed_inside |= img.rgba[i..i + 4] != orig.rgba[i..i + 4];
                } else {
                    assert_eq!(img.rgba[i..i + 4], orig.rgba[i..i + 4], "({x},{y})");
                }
            }
        }
        assert!(changed_inside);
    }

    #[test]
    fn blur_of_flat_region_stays_flat_and_smooths_edges() {
        let mut img = Image { width: 8, height: 1, rgba: vec![0; 32] };
        for x in 4..8 {
            img.rgba[x * 4..x * 4 + 4].copy_from_slice(&[255, 255, 255, 255]);
        }
        blur(&mut img, rect(0.0, 0.0, 8.0, 1.0), 1);
        assert_eq!(img.rgba[0], 0); // far left stays dark
        assert_eq!(img.rgba[7 * 4], 255); // far right stays bright
        let mid = img.rgba[3 * 4];
        assert!(mid > 0 && mid < 255, "edge smoothed, got {mid}");
    }
}
