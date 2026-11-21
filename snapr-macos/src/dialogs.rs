//! Save As dialog (`NSSavePanel`).

use std::path::{Path, PathBuf};

use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSFloatingWindowLevel, NSModalResponseOK, NSSavePanel,
};
use objc2_foundation::{NSArray, NSString, NSURL};
use objc2_uniform_type_identifiers::UTType;

/// Appends `.png` when the path has no extension at all; existing extensions are untouched.
pub fn ensure_extension(path: PathBuf) -> PathBuf {
    if path.extension().is_some() {
        return path;
    }
    let mut s = path.into_os_string();
    s.push(".png");
    PathBuf::from(s)
}

/// Shows a modal Save As panel above the (floating) editor. Returns the chosen path, or
/// `None` on cancel / failure. Main thread only.
///
/// This runs inside `App::on_action` while the `App` is mutably borrowed. The modal run
/// loop keeps dispatching events (hotkey, IPC capture, editor mouse events); all of those
/// paths use `try_borrow_mut` / skip-if-busy, so they are dropped or retried instead of
/// re-entering the `App`.
pub fn save_as(suggested_name: &str, dir: &Path) -> Option<PathBuf> {
    let mtm = MainThreadMarker::new()?;
    let app = NSApplication::sharedApplication(mtm);
    // Do not hide the app: the editor must be able to become key again afterwards.
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);

    let panel: Retained<NSSavePanel> = NSSavePanel::savePanel(mtm);
    panel.setNameFieldStringValue(&NSString::from_str(suggested_name));
    if dir.is_dir() {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&dir.to_string_lossy()));
        panel.setDirectoryURL(Some(&url));
    }
    let types: Vec<Retained<UTType>> = ["public.png", "public.jpeg"]
        .iter()
        .filter_map(|id| UTType::typeWithIdentifier(&NSString::from_str(id)))
        .collect();
    if !types.is_empty() {
        let refs: Vec<&UTType> = types.iter().map(|t| &**t).collect();
        panel.setAllowedContentTypes(&NSArray::from_slice(&refs));
    }
    panel.setAllowsOtherFileTypes(false);
    panel.setCanCreateDirectories(true);
    panel.setExtensionHidden(false);
    // Above the editor's floating level so the panel is never hidden behind it.
    panel.setLevel(NSFloatingWindowLevel + 1);

    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    let path = panel.URL()?.path()?;
    Some(PathBuf::from(path.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_extension_gets_png() {
        assert_eq!(ensure_extension(PathBuf::from("/a/shot")), PathBuf::from("/a/shot.png"));
    }

    #[test]
    fn existing_extensions_untouched() {
        for p in ["/a/s.png", "/a/s.jpg", "/a/s.JPEG", "/a/s.txt", "/a/dir.v2/s.jpg"] {
            assert_eq!(ensure_extension(PathBuf::from(p)), PathBuf::from(p));
        }
    }

    #[test]
    fn dotted_dir_without_file_extension_gets_png() {
        assert_eq!(ensure_extension(PathBuf::from("/a/dir.v2/s")), PathBuf::from("/a/dir.v2/s.png"));
    }

    #[test]
    fn trailing_dot_and_dotfiles() {
        // ".hidden" has no extension per std (file_stem), so it gets one appended.
        assert_eq!(ensure_extension(PathBuf::from("/a/.hidden")), PathBuf::from("/a/.hidden.png"));
    }
}
