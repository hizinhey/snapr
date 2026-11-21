//! Screen Recording permission (used by capture in a later task).
#![allow(dead_code)]

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

/// Whether Screen Recording access is already granted. Never prompts.
pub fn has_screen_capture_access() -> bool {
    // SAFETY: no arguments, no preconditions.
    unsafe { CGPreflightScreenCaptureAccess() }
}

/// Triggers the system permission prompt (first time only); returns current access.
pub fn request_screen_capture_access() -> bool {
    // SAFETY: no arguments, no preconditions.
    unsafe { CGRequestScreenCaptureAccess() }
}
