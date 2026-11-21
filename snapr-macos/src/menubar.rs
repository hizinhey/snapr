//! Status item and its menu.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSWorkspace};
use objc2_foundation::{ns_string, NSObject, NSString, NSURL};
#[cfg(test)]
use snapr_core::Config;

const TITLE_OK: &str = "◉";
const TITLE_WARN: &str = "⚠︎";

const DEFAULT_CONFIG: &str = "\
# snapr configuration. Run \"Reload Config\" from the menu bar after editing.

# Capture hotkey: modifiers (cmd, shift, ctrl, alt) joined with '+', then one key (a-z, 0-9).
hotkey = \"cmd+shift+s\"

# Where quick-saved screenshots go.
save_dir = \"~/Desktop\"

# Default annotation colour (hex) and stroke width.
default_color = \"#FF3B30\"
default_stroke = 3.0

launch_at_login = false
";

thread_local! {
    static STATUS_ITEM: RefCell<Option<Retained<NSStatusItem>>> = const { RefCell::new(None) };
    // NSMenuItem targets are weak; keep the target alive here.
    static TARGET: RefCell<Option<Retained<MenuTarget>>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SnaprMenuTarget"]
    struct MenuTarget;

    impl MenuTarget {
        #[unsafe(method(capture:))]
        fn capture(&self, _sender: Option<&AnyObject>) {
            crate::trigger_capture();
        }

        #[unsafe(method(openConfig:))]
        fn open_config(&self, _sender: Option<&AnyObject>) {
            open_config();
        }

        #[unsafe(method(reloadConfig:))]
        fn reload_config(&self, _sender: Option<&AnyObject>) {
            crate::reload_config();
        }

        #[unsafe(method(quit:))]
        fn quit(&self, _sender: Option<&AnyObject>) {
            if let Some(mtm) = MainThreadMarker::new() {
                NSApplication::sharedApplication(mtm).terminate(None);
            }
        }
    }
);

impl MenuTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

fn add_item(
    mtm: MainThreadMarker,
    menu: &NSMenu,
    target: &MenuTarget,
    title: &NSString,
    action: objc2::runtime::Sel,
) {
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc(),
            title,
            Some(action),
            ns_string!(""),
        )
    };
    unsafe { item.setTarget(Some(target)) };
    menu.addItem(&item);
}

/// Creates the status item and menu. Main thread only.
pub fn install(mtm: MainThreadMarker) {
    let target = MenuTarget::new(mtm);
    let menu = NSMenu::new(mtm);
    add_item(mtm, &menu, &target, ns_string!("Capture"), sel!(capture:));
    add_item(mtm, &menu, &target, ns_string!("Open Config"), sel!(openConfig:));
    add_item(mtm, &menu, &target, ns_string!("Reload Config"), sel!(reloadConfig:));
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_item(mtm, &menu, &target, ns_string!("Quit"), sel!(quit:));

    let item = NSStatusBar::systemStatusBar().statusItemWithLength(-1.0);
    if let Some(button) = item.button(mtm) {
        button.setTitle(&NSString::from_str(TITLE_OK));
    }
    item.setMenu(Some(&menu));
    STATUS_ITEM.with(|s| *s.borrow_mut() = Some(item));
    TARGET.with(|t| *t.borrow_mut() = Some(target));
}

/// Shows or clears the warning glyph on the status item (no-op off the main thread).
pub fn set_warning(on: bool) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    STATUS_ITEM.with(|s| {
        if let Some(item) = s.borrow().as_ref() {
            if let Some(button) = item.button(mtm) {
                button.setTitle(&NSString::from_str(if on { TITLE_WARN } else { TITLE_OK }));
            }
        }
    });
}

pub fn open_url(url: &str) {
    if let Some(u) = NSURL::URLWithString(&NSString::from_str(url)) {
        NSWorkspace::sharedWorkspace().openURL(&u);
    }
}

fn open_config() {
    let path = crate::config_path();
    if !path.exists() {
        if let Some(dir) = path.parent() {
            if let Err(e) = std::fs::create_dir_all(dir) {
                crate::notify::notify(&format!("Could not create {}: {e}", dir.display()));
                return;
            }
        }
        if let Err(e) = std::fs::write(&path, DEFAULT_CONFIG) {
            crate::notify::notify(&format!("Could not write {}: {e}", path.display()));
            return;
        }
    }
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSWorkspace::sharedWorkspace().openURL(&url);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_text_parses_to_defaults() {
        let p = std::env::temp_dir().join(format!("snapr-defcfg-{}.toml", std::process::id()));
        std::fs::write(&p, DEFAULT_CONFIG).unwrap();
        let (cfg, warnings) = Config::load(&p);
        let _ = std::fs::remove_file(&p);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(cfg, Config::default());
    }
}
