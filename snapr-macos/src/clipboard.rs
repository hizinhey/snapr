//! System clipboard (`NSPasteboard`). Main thread only (the App calls from the main loop).

use objc2_app_kit::{NSPasteboard, NSPasteboardTypePNG};
use objc2_foundation::NSData;
use snapr_core::platform::PlatformError;

/// Replaces the clipboard contents with `png` (`public.png`).
pub fn set_png(png: &[u8]) -> Result<(), PlatformError> {
    if png.is_empty() {
        return Err(PlatformError::Other("clipboard write failed: empty image".into()));
    }
    let data = NSData::with_bytes(png);
    // SAFETY: `NSPasteboardTypePNG` is an immutable framework constant, valid for the
    // whole process lifetime once AppKit is linked.
    let ty = unsafe { NSPasteboardTypePNG };
    let pb = NSPasteboard::generalPasteboard();
    pb.clearContents();
    if pb.setData_forType(Some(&data), ty) {
        Ok(())
    } else {
        Err(PlatformError::Other("clipboard write failed".into()))
    }
}
