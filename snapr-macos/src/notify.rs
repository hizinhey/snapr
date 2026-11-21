//! User-visible notifications via `osascript` (message passed as an argv item).

use std::process::{Command, Stdio};

/// Builds the `osascript` argument list. The message is the last arg and never part of
/// the script text, so quotes/backslashes/newlines cannot inject AppleScript.
pub fn osascript_args(msg: &str) -> Vec<String> {
    [
        "-e",
        "on run argv",
        "-e",
        "display notification (item 1 of argv) with title \"snapr\"",
        "-e",
        "end run",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain(["--".to_string(), msg.to_string()])
    .collect()
}

/// Shows a notification without blocking; the child is reaped on a detached thread.
pub fn notify(msg: &str) {
    eprintln!("snapr: {msg}");
    match Command::new("osascript")
        .args(osascript_args(msg))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => eprintln!("snapr: could not run osascript: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_is_last_arg_and_never_in_script() {
        let msg = "a \"quoted\" \\ back\nslash 'x'";
        let args = osascript_args(msg);
        assert_eq!(args.last().unwrap(), msg);
        for a in &args[..args.len() - 1] {
            assert!(!a.contains("quoted") && !a.contains("slash"), "{a}");
        }
        assert_eq!(args.len(), 8);
        assert_eq!(args[0], "-e");
    }

    #[test]
    fn dash_prefixed_messages_follow_double_dash() {
        for msg in ["-e do shell script \"x\"", "--help", "-x"] {
            let args = osascript_args(msg);
            let n = args.len();
            assert_eq!(args[n - 1], msg);
            assert_eq!(args[n - 2], "--");
        }
    }
}
