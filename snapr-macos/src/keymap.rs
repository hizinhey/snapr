//! Pure editor key mapping: `NSEvent` facts in, a command out. No AppKit here.

use snapr_core::Tool;

pub const KEY_ESCAPE: u16 = 53;
pub const KEY_DELETE: u16 = 51;
pub const KEY_FORWARD_DELETE: u16 = 117;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub cmd: bool,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyCommand {
    Copy,
    QuickSave,
    SaveAs,
    Undo,
    Redo,
    Cancel,
    CommitText,
    Delete,
    SelectTool(Tool),
}

/// Maps a key press to an editor command. `chars` is `charactersIgnoringModifiers`.
/// Returns `None` for keys the editor does not handle; while `editing_text`, plain keys
/// (letters, Delete/Backspace, Return) are left to the text input system.
pub fn map_key(chars: &str, key_code: u16, mods: Mods, editing_text: bool) -> Option<KeyCommand> {
    let lower = chars.to_ascii_lowercase();
    let only_cmd = mods.cmd && !mods.ctrl && !mods.alt;
    if only_cmd {
        return match (lower.as_str(), mods.shift) {
            ("c", false) => Some(KeyCommand::Copy),
            ("s", false) => Some(KeyCommand::QuickSave),
            ("s", true) => Some(KeyCommand::SaveAs),
            ("z", false) => Some(KeyCommand::Undo),
            ("z", true) => Some(KeyCommand::Redo),
            _ => None,
        };
    }
    if mods.ctrl && !mods.cmd && !mods.alt && !mods.shift {
        return (lower == "c").then_some(KeyCommand::Copy);
    }
    if mods.cmd || mods.ctrl || mods.alt {
        return None;
    }
    match key_code {
        KEY_ESCAPE if editing_text => return Some(KeyCommand::CommitText),
        KEY_ESCAPE => return Some(KeyCommand::Cancel),
        KEY_DELETE | KEY_FORWARD_DELETE if !editing_text => return Some(KeyCommand::Delete),
        KEY_DELETE | KEY_FORWARD_DELETE => return None,
        _ => {}
    }
    if editing_text || mods.shift {
        return None;
    }
    let tool = match chars {
        "a" => Tool::Arrow,
        "r" => Tool::Rect,
        "e" => Tool::Ellipse,
        "p" => Tool::Pen,
        "h" => Tool::Highlight,
        "t" => Tool::Text,
        "b" => Tool::Blur,
        "v" => Tool::Select,
        _ => return None,
    };
    Some(KeyCommand::SelectTool(tool))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods { cmd: false, shift: false, ctrl: false, alt: false };
    const CMD: Mods = Mods { cmd: true, ..NONE };
    const CMD_SHIFT: Mods = Mods { cmd: true, shift: true, ..NONE };
    const CTRL: Mods = Mods { ctrl: true, ..NONE };
    const SHIFT: Mods = Mods { shift: true, ..NONE };
    const CMD_ALT: Mods = Mods { cmd: true, alt: true, ..NONE };
    const ALT: Mods = Mods { alt: true, ..NONE };

    // ANSI key codes for the letters used below (only Esc/Delete codes matter to map_key).
    const KC_C: u16 = 8;
    const KC_S: u16 = 1;
    const KC_Z: u16 = 6;
    const KC_A: u16 = 0;

    fn both(chars: &str, code: u16, mods: Mods, want: Option<KeyCommand>) {
        for editing in [false, true] {
            assert_eq!(map_key(chars, code, mods, editing), want, "{chars:?} {mods:?} editing={editing}");
        }
    }

    #[test]
    fn copy_with_ctrl_c_and_cmd_c_in_both_states() {
        both("c", KC_C, CTRL, Some(KeyCommand::Copy));
        both("c", KC_C, CMD, Some(KeyCommand::Copy));
    }

    #[test]
    fn save_shortcuts_in_both_states() {
        both("s", KC_S, CMD, Some(KeyCommand::QuickSave));
        // charactersIgnoringModifiers keeps Shift, so Cmd+Shift+S may arrive as "S".
        both("S", KC_S, CMD_SHIFT, Some(KeyCommand::SaveAs));
        both("s", KC_S, CMD_SHIFT, Some(KeyCommand::SaveAs));
    }

    #[test]
    fn undo_redo_in_both_states() {
        both("z", KC_Z, CMD, Some(KeyCommand::Undo));
        both("Z", KC_Z, CMD_SHIFT, Some(KeyCommand::Redo));
        both("z", KC_Z, CMD_SHIFT, Some(KeyCommand::Redo));
    }

    #[test]
    fn modifier_variants_that_must_not_match() {
        both("s", KC_S, CMD_ALT, None);
        both("s", KC_S, CTRL, None);
        both("z", KC_Z, CTRL, None);
        both("c", KC_C, CMD_ALT, None);
        both("c", KC_C, Mods { ctrl: true, shift: true, ..NONE }, None);
        both("c", KC_C, Mods { cmd: true, ctrl: true, ..NONE }, None);
        both("C", KC_C, CMD_SHIFT, None);
        both("z", KC_Z, Mods { cmd: true, alt: true, ..NONE }, None);
    }

    #[test]
    fn escape_cancels_or_commits_text() {
        assert_eq!(map_key("\u{1b}", KEY_ESCAPE, NONE, false), Some(KeyCommand::Cancel));
        assert_eq!(map_key("\u{1b}", KEY_ESCAPE, NONE, true), Some(KeyCommand::CommitText));
        assert_eq!(map_key("\u{1b}", KEY_ESCAPE, CMD, false), None);
    }

    #[test]
    fn delete_keys_only_when_not_editing_text() {
        for code in [KEY_DELETE, KEY_FORWARD_DELETE] {
            assert_eq!(map_key("\u{7f}", code, NONE, false), Some(KeyCommand::Delete));
            assert_eq!(map_key("\u{7f}", code, NONE, true), None);
            assert_eq!(map_key("\u{7f}", code, CMD, false), None);
        }
    }

    #[test]
    fn tool_letters_only_when_not_editing_text() {
        let table = [
            ("a", Tool::Arrow),
            ("r", Tool::Rect),
            ("e", Tool::Ellipse),
            ("p", Tool::Pen),
            ("h", Tool::Highlight),
            ("t", Tool::Text),
            ("b", Tool::Blur),
            ("v", Tool::Select),
        ];
        for (ch, tool) in table {
            assert_eq!(map_key(ch, 0, NONE, false), Some(KeyCommand::SelectTool(tool)), "{ch}");
            assert_eq!(map_key(ch, 0, NONE, true), None, "{ch} while editing");
            assert_eq!(map_key(ch, 0, SHIFT, false), None, "shift+{ch}");
            assert_eq!(map_key(ch, 0, CMD, false), None, "cmd+{ch}");
            assert_eq!(map_key(ch, 0, ALT, false), None, "alt+{ch}");
            assert_eq!(map_key(ch, 0, CTRL, false), None, "ctrl+{ch}");
        }
    }

    #[test]
    fn plain_c_s_z_are_not_shortcuts() {
        both("c", KC_C, NONE, None);
        both("s", KC_S, NONE, None);
        both("z", KC_Z, NONE, None);
    }

    #[test]
    fn unknown_keys_map_to_none() {
        both("x", 7, NONE, None);
        both("q", 12, CMD, None);
        both("1", 18, NONE, None);
        both("", 122, NONE, None); // F1
        both("\r", 36, NONE, None); // Return is text input / ignored
        both("a", KC_A, Mods { cmd: true, ..NONE }, None);
    }
}
