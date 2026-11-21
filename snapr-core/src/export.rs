//! PNG/JPEG encoding and save-path helpers.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::types::Image;

/// Human-readable export failure (suitable for a notification).
#[derive(Debug)]
pub struct ExportError {
    message: String,
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ExportError {}

/// Encodes RGBA8 (straight alpha) as PNG. A 0x0 image yields a valid 1x1
/// transparent PNG (PNG forbids zero dimensions).
pub fn encode_png(img: &Image) -> Vec<u8> {
    let (w, h, data): (u32, u32, &[u8]) = if img.width == 0 || img.height == 0 {
        (1, 1, &[0, 0, 0, 0])
    } else {
        (img.width, img.height, &img.rgba)
    };
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().expect("png header into Vec");
        writer.write_image_data(data).expect("png data into Vec");
    }
    out
}

/// Encodes as JPEG, compositing onto white. Quality is clamped to 1..=100.
pub fn encode_jpg(img: &Image, quality: u8) -> Result<Vec<u8>, ExportError> {
    let err = |m: String| ExportError { message: m };
    if img.width > u16::MAX as u32 || img.height > u16::MAX as u32 {
        return Err(err(format!(
            "Image is {}x{}; JPEG supports at most {}x{} pixels",
            img.width,
            img.height,
            u16::MAX,
            u16::MAX
        )));
    }
    if img.width == 0 || img.height == 0 {
        return Err(err("Cannot encode an empty image as JPEG".to_string()));
    }
    let mut rgb = Vec::with_capacity(img.rgba.len() / 4 * 3);
    for px in img.rgba.as_chunks::<4>().0 {
        let a = px[3] as u32;
        for &c in &px[..3] {
            rgb.push(((c as u32 * a + 255 * (255 - a) + 127) / 255) as u8);
        }
    }
    let mut out = Vec::new();
    let enc = jpeg_encoder::Encoder::new(&mut out, quality.clamp(1, 100));
    enc.encode(&rgb, img.width as u16, img.height as u16, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| err(format!("JPEG encoding failed: {e}")))?;
    Ok(out)
}

/// `snapr-YYYY-MM-DD-HH.MM.SS.png` in `dir`, with `-1`, `-2`, ... if taken.
pub fn quick_save_path(dir: &Path, now: chrono::NaiveDateTime) -> PathBuf {
    let stem = format!("snapr-{}", now.format("%Y-%m-%d-%H.%M.%S"));
    let first = dir.join(format!("{stem}.png"));
    if !first.exists() {
        return first;
    }
    (1u32..)
        .map(|n| dir.join(format!("{stem}-{n}.png")))
        .find(|p| !p.exists())
        .expect("free file name")
}

/// Writes `bytes` to `path`, creating the parent directory if missing.
pub fn write_file(path: &Path, bytes: &[u8]) -> Result<(), ExportError> {
    let fail = |e: std::io::Error| ExportError {
        message: format!("Could not save {}: {}", path.display(), e),
    };
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(fail)?;
        }
    }
    std::fs::write(path, bytes).map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir() -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let d = std::env::temp_dir().join(format!("snapr-export-test-{}-{}", std::process::id(), n));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn img(w: u32, h: u32, rgba: Vec<u8>) -> Image {
        Image { width: w, height: h, rgba }
    }

    fn now() -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 11, 22).unwrap().and_hms_opt(14, 30, 5).unwrap()
    }

    #[test]
    fn png_roundtrip_preserves_pixels() {
        let px = vec![255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, 10, 20, 30, 40];
        let bytes = encode_png(&img(2, 2, px.clone()));
        let dec = png::Decoder::new(std::io::Cursor::new(bytes));
        let mut reader = dec.read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!((info.width, info.height), (2, 2));
        assert_eq!(info.color_type, png::ColorType::Rgba);
        assert_eq!(&buf[..info.buffer_size()], &px[..]);
    }

    #[test]
    fn png_zero_size_is_valid_minimal_png() {
        let bytes = encode_png(&img(0, 0, vec![]));
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!((info.width, info.height), (1, 1));
        assert_eq!(&buf[..4], &[0, 0, 0, 0]);
    }

    #[test]
    fn jpg_decodes_with_same_dimensions() {
        let px: Vec<u8> = (0..5 * 3).flat_map(|i| [i as u8 * 10, 100, 200, 255]).collect();
        let bytes = encode_jpg(&img(5, 3, px), 90).unwrap();
        assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
        let (w, h) = jpeg_dims(&bytes);
        assert_eq!((w, h), (5, 3));
    }

    /// Reads dimensions from the SOF0 marker.
    fn jpeg_dims(b: &[u8]) -> (u16, u16) {
        let mut i = 2;
        while i + 9 < b.len() {
            assert_eq!(b[i], 0xFF);
            let m = b[i + 1];
            let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
            if m == 0xC0 || m == 0xC2 {
                return (
                    u16::from_be_bytes([b[i + 7], b[i + 8]]),
                    u16::from_be_bytes([b[i + 5], b[i + 6]]),
                );
            }
            i += 2 + len;
        }
        panic!("no SOF marker");
    }

    #[test]
    fn jpg_transparent_pixel_becomes_white() {
        // Colour data is black but fully transparent: must composite to white.
        let bytes = encode_jpg(&img(8, 8, [0, 0, 0, 0].repeat(64)), 100).unwrap();
        // No JPEG decoder dependency: transparent pixels must encode byte-for-byte
        // like opaque white (and white differs from black, so this is meaningful).
        let white = encode_jpg(&img(8, 8, [255, 255, 255, 255].repeat(64)), 100).unwrap();
        let black = encode_jpg(&img(8, 8, [0, 0, 0, 255].repeat(64)), 100).unwrap();
        assert_eq!(bytes, white);
        assert_ne!(bytes, black);
    }

    #[test]
    fn jpg_rejects_oversized_image() {
        let w = 65536u32;
        let err = encode_jpg(&img(w, 1, vec![0; w as usize * 4]), 80).unwrap_err();
        assert!(err.to_string().contains("65536"), "{err}");
    }

    #[test]
    fn jpg_quality_is_clamped() {
        let i = img(8, 8, (0..64).flat_map(|n| [n as u8 * 4, 50, 255 - n as u8 * 4, 255]).collect());
        assert_eq!(encode_jpg(&i, 0).unwrap(), encode_jpg(&i, 1).unwrap());
        assert_eq!(encode_jpg(&i, 200).unwrap(), encode_jpg(&i, 100).unwrap());
        assert_ne!(encode_jpg(&i, 1).unwrap(), encode_jpg(&i, 100).unwrap());
    }

    #[test]
    fn quick_save_path_format() {
        let dir = temp_dir();
        let p = quick_save_path(&dir, now());
        assert_eq!(p, dir.join("snapr-2026-11-22-14.30.05.png"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn quick_save_path_adds_suffix_on_collision() {
        let dir = temp_dir();
        std::fs::write(dir.join("snapr-2026-11-22-14.30.05.png"), b"x").unwrap();
        let p1 = quick_save_path(&dir, now());
        assert_eq!(p1, dir.join("snapr-2026-11-22-14.30.05-1.png"));
        std::fs::write(&p1, b"x").unwrap();
        assert_eq!(quick_save_path(&dir, now()), dir.join("snapr-2026-11-22-14.30.05-2.png"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn write_file_creates_missing_dir() {
        let dir = temp_dir();
        let p = dir.join("a").join("b").join("out.png");
        write_file(&p, b"hello").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"hello");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn write_file_unwritable_dir_returns_error_not_panic() {
        let dir = temp_dir();
        let file = dir.join("plain");
        std::fs::write(&file, b"x").unwrap();
        let target = file.join("x").join("y.png");
        let err = write_file(&target, b"data").unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("y.png"), "{msg}");
        assert!(msg.len() > target.to_string_lossy().len(), "{msg}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
