//! The OS abstraction the app state machine drives. No OS code lives in this crate.

use std::fmt;
use std::path::PathBuf;

use crate::config::Hotkey;
use crate::types::{Image, Rect};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatformError {
    PermissionDenied,
    HotkeyTaken,
    Other(String),
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlatformError::PermissionDenied => f.write_str("Permission denied"),
            PlatformError::HotkeyTaken => f.write_str("Hotkey is already taken"),
            PlatformError::Other(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for PlatformError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorAction {
    Copy,
    QuickSave,
    SaveAs,
    Cancel,
}

/// All methods take `&self`; implementations use interior mutability.
pub trait Platform {
    fn register_hotkey(&self, h: Hotkey) -> Result<(), PlatformError>;
    /// Returns the captured display and its scale (image pixel width / display width in points).
    fn capture_screen(&self) -> Result<(Image, f32), PlatformError>;
    fn begin_selection(&self, frozen: &Image);
    /// `region_on_screen` is in display-local points.
    fn open_editor(&self, region_on_screen: Rect);
    fn close_all_windows(&self);
    fn set_clipboard_png(&self, png: &[u8]) -> Result<(), PlatformError>;
    fn save_dialog(&self, suggested_name: &str) -> Option<PathBuf>;
    fn notify(&self, msg: &str);
    fn open_permission_settings(&self);
}
