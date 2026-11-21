//! `Platform` implementation for macOS. Editor/clipboard/dialogs are still stubs.

use std::cell::RefCell;
use std::path::PathBuf;

use dispatch2::DispatchQueue;
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use snapr_core::platform::{Platform, PlatformError};
use snapr_core::{Hotkey, Image, Rect};

use crate::capture::{self, DisplayInfo};
use crate::overlay::Overlay;

pub struct MacPlatform {
    /// The display of the last capture, used to place the overlay (and later the editor).
    display: RefCell<Option<DisplayInfo>>,
    overlay: RefCell<Option<Overlay>>,
}

impl MacPlatform {
    pub fn new() -> Self {
        MacPlatform {
            display: RefCell::new(None),
            overlay: RefCell::new(None),
        }
    }
}

/// Hands a selection result to `App::on_selection`. Always called from a fresh main-queue
/// turn (never from inside an `App` method). If the `App` cell is unexpectedly busy, retry
/// once on the next main-queue turn, then give up with a log line.
fn deliver_selection(region: Option<Rect>, retry: bool) {
    if crate::try_with_app(|app| app.on_selection(region)) {
        return;
    }
    if retry {
        DispatchQueue::main().exec_async(move || deliver_selection(region, false));
    } else {
        eprintln!("snapr: app busy, selection result dropped");
    }
}

/// Reports `region` later, from the main queue (callers may be inside an `App` method).
fn deliver_selection_later(region: Option<Rect>) {
    DispatchQueue::main().exec_async(move || deliver_selection(region, true));
}

impl Platform for MacPlatform {
    fn register_hotkey(&self, h: Hotkey) -> Result<(), PlatformError> {
        let r = crate::hotkey::register(h);
        crate::menubar::set_warning(r.is_err());
        r
    }

    fn capture_screen(&self) -> Result<(Image, f32), PlatformError> {
        let (image, info) = capture::capture_display_under_cursor()?;
        *self.display.borrow_mut() = Some(info);
        Ok((image, info.scale))
    }

    fn begin_selection(&self, frozen: &Image) {
        // Called from inside `App::on_hotkey`: results must never be delivered synchronously.
        let Some(info) = *self.display.borrow() else {
            eprintln!("snapr: no captured display to select on");
            return deliver_selection_later(None);
        };
        let previous = self.overlay.borrow_mut().take();
        drop(previous); // closes any stale overlay without reporting
        match Overlay::show(frozen, info, Box::new(|r| deliver_selection(r, true))) {
            Ok(overlay) => *self.overlay.borrow_mut() = Some(overlay),
            Err(e) => {
                eprintln!("snapr: could not show the selection overlay: {e}");
                deliver_selection_later(None);
            }
        }
    }

    // TASK 9: editor window.
    fn open_editor(&self, _region_on_screen: Rect) {}

    fn close_all_windows(&self) {
        let overlay = self.overlay.borrow_mut().take();
        let had_overlay = overlay.is_some();
        // Dropping the overlay closes its window without reporting a result.
        drop(overlay);
        // TASK 8: also close the editor window here.
        *self.display.borrow_mut() = None;
        if had_overlay {
            // Back to idle with no windows: hand focus back to the previously active app.
            if let Some(mtm) = MainThreadMarker::new() {
                NSApplication::sharedApplication(mtm).hide(None);
            }
        }
    }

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
