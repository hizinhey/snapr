//! `snapr_core::Image` → `NSImage` (via `CGImage`) and flipped-aware drawing.

use objc2::rc::Retained;
use objc2::AllocAnyThread;
use objc2_app_kit::{NSCompositingOperation, NSImage};
use objc2_core_foundation::{CFData, CGRect, CGSize};
use objc2_core_graphics::{
    kCGColorSpaceSRGB, CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage,
    CGImageAlphaInfo, CGImageByteOrderInfo,
};
use snapr_core::Image;

/// Wraps RGBA (straight alpha) pixels in an `NSImage` of `size` points.
pub fn image_to_nsimage(image: &Image, size: CGSize) -> Result<Retained<NSImage>, String> {
    let (w, h) = (image.width as usize, image.height as usize);
    if w == 0 || h == 0 || image.rgba.len() != w * h * 4 {
        return Err("image has an invalid size".into());
    }
    // CFData copies the pixels; the copy is owned by the CGImage and freed with it.
    let data = CFData::from_bytes(&image.rgba);
    let provider = CGDataProvider::with_cf_data(Some(&data))
        .ok_or_else(|| "could not wrap the image".to_string())?;
    // SAFETY: an immutable CoreGraphics constant.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))
        .or_else(CGColorSpace::new_device_rgb)
        .ok_or_else(|| "could not create a color space".to_string())?;
    let info = CGBitmapInfo(CGImageAlphaInfo::Last.0 | CGImageByteOrderInfo::Order32Big.0);
    // SAFETY: the provider holds exactly w*h*4 bytes laid out as described; no decode array.
    let cg = unsafe {
        CGImage::new(
            w,
            h,
            8,
            32,
            w * 4,
            Some(&space),
            info,
            Some(&provider),
            std::ptr::null(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
    .ok_or_else(|| "could not create the image".to_string())?;
    Ok(NSImage::initWithCGImage_size(NSImage::alloc(), &cg, size))
}

/// Draws the whole `image` into `dst`, upright in flipped and unflipped views alike.
pub fn draw_image(image: &NSImage, dst: CGRect) {
    // SAFETY: valid image; a zero source rect means "the whole image"; no hints.
    unsafe {
        image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
            dst,
            CGRect::ZERO,
            NSCompositingOperation::SourceOver,
            1.0,
            true,
            None,
        )
    };
}
