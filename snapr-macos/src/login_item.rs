//! Launch at login via a per-user LaunchAgent plist.
//!
//! We deliberately do not call `launchctl`: the agent is picked up at the next login.

use std::path::{Path, PathBuf};

pub const LABEL: &str = "com.snapr.app";

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

const TEMPLATE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>@LABEL@</string>
    <key>ProgramArguments</key>
    <array>
        <string>@EXE@</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <dict>
        <key>SuccessfulExit</key>
        <false/>
    </dict>
</dict>
</plist>
"#;

pub fn plist_contents(exe: &Path) -> String {
    // KeepAlive only on a non-zero exit (crash): a plain `true` would respawn the app
    // right after the menu's Quit. `@LABEL@` is replaced first, so an exe path that
    // happens to contain "@LABEL@" cannot be re-expanded.
    TEMPLATE
        .replace("@LABEL@", LABEL)
        .replace("@EXE@", &xml_escape(&exe.to_string_lossy()))
}

pub fn plist_path(home: &Path) -> PathBuf {
    home.join("Library/LaunchAgents").join(format!("{LABEL}.plist"))
}

/// Writes (enabled) or removes (disabled) `<dir>/com.snapr.app.plist`.
pub fn apply_at(dir: &Path, enabled: bool, exe: &Path) -> Result<(), String> {
    let target = dir.join(format!("{LABEL}.plist"));
    if !enabled {
        return match std::fs::remove_file(&target) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Could not remove {}: {e}", target.display())),
        };
    }
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let tmp = dir.join(format!(".{LABEL}.plist.tmp{}", std::process::id()));
    let write = || -> std::io::Result<()> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o644)
            .open(&tmp)?;
        f.write_all(plist_contents(exe).as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, &target)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Could not write {}: {e}", target.display())
    })
}

/// Applies `launch_at_login` for the current user and executable.
pub fn apply(enabled: bool) -> Result<(), String> {
    let home = match std::env::var_os("HOME") {
        Some(h) if !h.is_empty() => PathBuf::from(h),
        _ => return Err("HOME is not set; cannot configure launch at login".to_string()),
    };
    let exe = std::env::current_exe()
        .map_err(|e| format!("Could not determine the snapr executable: {e}"))?;
    let path = plist_path(&home);
    match path.parent() {
        Some(dir) => apply_at(dir, enabled, &exe),
        None => Err("invalid LaunchAgents path".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn tmp(tag: &str) -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "snapr-login-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn balanced(xml: &str) -> bool {
        let mut stack: Vec<String> = Vec::new();
        let mut rest = xml;
        while let Some(i) = rest.find('<') {
            let Some(j) = rest[i..].find('>') else { return false };
            let tag = &rest[i + 1..i + j];
            rest = &rest[i + j + 1..];
            if tag.starts_with('?') || tag.starts_with('!') || tag.ends_with('/') {
                continue;
            }
            if let Some(name) = tag.strip_prefix('/') {
                if stack.pop().as_deref() != Some(name) {
                    return false;
                }
            } else {
                stack.push(tag.split_whitespace().next().unwrap_or("").to_string());
            }
        }
        stack.is_empty() && !rest.contains('>')
    }

    #[test]
    fn plist_has_label_exe_runatload_and_crash_only_keepalive() {
        let s = plist_contents(Path::new("/Applications/snapr"));
        assert!(s.contains("<key>Label</key>\n    <string>com.snapr.app</string>"));
        assert!(s.contains("<string>/Applications/snapr</string>"));
        assert!(s.contains("<key>RunAtLoad</key>\n    <true/>"));
        assert!(s.contains(
            "<key>KeepAlive</key>\n    <dict>\n        <key>SuccessfulExit</key>\n        <false/>\n    </dict>"
        ));
        assert!(!s.contains("StandardOutPath"));
        assert!(balanced(&s), "{s}");
    }

    #[test]
    fn plist_xml_escapes_exe_path() {
        let s = plist_contents(Path::new("/tmp/a&b<c>\"d'/snapr"));
        assert!(s.contains("<string>/tmp/a&amp;b&lt;c&gt;&quot;d&apos;/snapr</string>"), "{s}");
        assert!(!s.contains("a&b"));
        assert!(balanced(&s));
    }

    #[test]
    fn plist_path_is_under_launch_agents() {
        assert_eq!(
            plist_path(Path::new("/Users/x")),
            Path::new("/Users/x/Library/LaunchAgents/com.snapr.app.plist")
        );
    }

    #[test]
    fn apply_at_enabled_writes_file_with_label_and_exe() {
        let root = tmp("en");
        let dir = root.join("Library/LaunchAgents");
        apply_at(&dir, true, Path::new("/opt/snapr")).unwrap();
        let text = std::fs::read_to_string(dir.join("com.snapr.app.plist")).unwrap();
        assert!(text.contains("com.snapr.app") && text.contains("/opt/snapr"));
        let names: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert_eq!(names.len(), 1, "no temp file left behind");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn apply_at_disabled_removes_file_and_is_idempotent() {
        let root = tmp("dis");
        apply_at(&root, false, Path::new("/opt/snapr")).unwrap(); // absent: ok, no-op
        assert!(!root.join("com.snapr.app.plist").exists());
        apply_at(&root, true, Path::new("/opt/snapr")).unwrap();
        assert!(root.join("com.snapr.app.plist").exists());
        apply_at(&root, false, Path::new("/opt/snapr")).unwrap();
        apply_at(&root, false, Path::new("/opt/snapr")).unwrap();
        assert!(!root.join("com.snapr.app.plist").exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn apply_at_disabled_does_not_create_dir() {
        let root = tmp("nodir");
        let dir = root.join("missing");
        apply_at(&dir, false, Path::new("/opt/snapr")).unwrap();
        assert!(!dir.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn apply_at_enabled_twice_overwrites_without_error() {
        let root = tmp("twice");
        apply_at(&root, true, Path::new("/opt/one")).unwrap();
        apply_at(&root, true, Path::new("/opt/two")).unwrap();
        let text = std::fs::read_to_string(root.join("com.snapr.app.plist")).unwrap();
        assert!(text.contains("/opt/two") && !text.contains("/opt/one"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn apply_at_unwritable_dir_returns_err_not_panic() {
        let root = tmp("bad");
        let file = root.join("regular");
        std::fs::write(&file, b"x").unwrap();
        assert!(apply_at(&file.join("sub"), true, Path::new("/opt/snapr")).is_err());
        let _ = std::fs::remove_dir_all(root);
    }
}
