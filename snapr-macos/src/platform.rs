//! `Platform` implementation for macOS. Capture/overlay/editor/clipboard/dialogs are stubs.

use std::path::PathBuf;

use snapr_core::platform::{Platform, PlatformError};
use snapr_core::{Hotkey, Image, Rect};

pub struct MacPlatform;

impl Platform for MacPlatform {
    fn register_hotkey(&self, h: Hotkey) -> Result<(), PlatformError> {
        let r = crate::hotkey::register(h);
        crate::menubar::set_warning(r.is_err());
        r
    }

    // TASK 7: real ScreenCaptureKit capture.
    fn capture_screen(&self) -> Result<(Image, f32), PlatformError> {
        Err(PlatformError::Other("capture not implemented yet".into()))
    }

    // TASK 8: selection overlay.
    fn begin_selection(&self, _frozen: &Image) {}

    // TASK 9: editor window.
    fn open_editor(&self, _region_on_screen: Rect) {}

    // TASK 8/9: close overlay and editor windows.
    fn close_all_windows(&self) {}

    // TASK 9: NSPasteboard PNG.
    fn set_clipboard_png(&self, _png: &[u8]) -> Result<(), PlatformError> {
        Err(PlatformError::Other("not implemented yet".into()))
    }

    // TASK 9: NSSavePanel.
    fn save_dialog(&self, _suggested_name: &str) -> Option<PathBuf> {
        None
    }

    fn notify(&self, msg: &str) {
        crate::notify::notify(msg);
    }

    fn open_permission_settings(&self) {
        crate::menubar::open_url(
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
        );
    }
}
