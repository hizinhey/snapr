//! Single-instance lock and `snapr capture` CLI channel over a Unix domain socket.

use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Capture,
}

pub fn parse_command(line: &str) -> Option<Command> {
    match line.trim_end_matches(['\n', '\r']) {
        "capture" => Some(Command::Capture),
        _ => None,
    }
}

pub fn socket_path_from(tmpdir: Option<&str>) -> PathBuf {
    let dir = match tmpdir {
        Some(d) if !d.is_empty() => d,
        _ => "/tmp",
    };
    Path::new(dir).join("snapr.sock")
}

pub fn socket_path() -> PathBuf {
    socket_path_from(std::env::var("TMPDIR").ok().as_deref())
}

/// Sends `capture\n` to the running instance at `path`.
pub fn send_capture_to(path: &Path) -> io::Result<()> {
    let mut s = UnixStream::connect(path)?;
    s.write_all(b"capture\n")?;
    s.flush()
}

pub fn send_capture() -> io::Result<()> {
    send_capture_to(&socket_path())
}

pub enum Claim {
    Listener(UnixListener),
    AlreadyRunning,
}

/// Becomes the single instance: if something answers on `path` another instance is running;
/// otherwise removes any stale socket file and binds (mode 0600).
pub fn claim(path: &Path) -> io::Result<Claim> {
    if UnixStream::connect(path).is_ok() {
        return Ok(Claim::AlreadyRunning);
    }
    let _ = std::fs::remove_file(path);
    let l = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(Claim::Listener(l))
}

/// Serves connections on a background thread; `on_capture` runs on that thread, so it
/// must hop to the main thread itself.
pub fn listen(listener: UnixListener, on_capture: Box<dyn Fn() + Send>) {
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(conn) = conn else { continue };
            let _ = conn.set_read_timeout(Some(Duration::from_secs(2)));
            let mut line = String::new();
            if BufReader::new(conn).read_line(&mut line).is_ok() {
                if let Some(Command::Capture) = parse_command(&line) {
                    on_capture();
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn parses_commands() {
        assert_eq!(parse_command("capture\n"), Some(Command::Capture));
        assert_eq!(parse_command("capture"), Some(Command::Capture));
        assert_eq!(parse_command("quit\n"), None);
        assert_eq!(parse_command(""), None);
    }

    #[test]
    fn socket_path_uses_tmpdir_or_falls_back() {
        assert_eq!(socket_path_from(Some("/var/x/T/")), PathBuf::from("/var/x/T/snapr.sock"));
        assert_eq!(socket_path_from(None), PathBuf::from("/tmp/snapr.sock"));
        assert_eq!(socket_path_from(Some("")), PathBuf::from("/tmp/snapr.sock"));
    }

    #[test]
    fn round_trip_claim_send_and_already_running() {
        let path = std::env::temp_dir().join(format!("snapr-test-{}.sock", std::process::id()));
        // stale file from a dead instance is replaced
        let _ = std::fs::remove_file(&path);
        drop(UnixListener::bind(&path).unwrap());
        let Claim::Listener(l) = claim(&path).unwrap() else { panic!("expected listener") };
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let (tx, rx) = mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        listen(l, Box::new(move || tx.lock().unwrap().send(()).unwrap()));
        send_capture_to(&path).unwrap();
        rx.recv_timeout(Duration::from_secs(3)).expect("capture delivered");
        assert!(matches!(claim(&path).unwrap(), Claim::AlreadyRunning));
        let _ = std::fs::remove_file(&path);
        assert!(send_capture_to(&path).is_err());
    }
}
