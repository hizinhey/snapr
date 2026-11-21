//! Single-instance lock and `snapr capture` CLI channel over a Unix domain socket.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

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

/// Max bytes of a command line; anything longer is rejected.
const MAX_LINE: usize = 64;
/// Total time a client gets to deliver its command line.
pub const READ_DEADLINE: Duration = Duration::from_secs(2);

/// Held for the process lifetime: the lockfile (flock) and the bound socket.
pub struct Instance {
    listener: UnixListener,
    _lock: File,
}

pub enum Claim {
    Listener(Instance),
    AlreadyRunning,
}

extern "C" {
    fn flock(fd: i32, op: i32) -> i32;
}
const LOCK_EX: i32 = 2;
const LOCK_NB: i32 = 4;

/// Takes an exclusive non-blocking flock on `path`; `Ok(None)` if someone else holds it.
/// The lock lives as long as the returned `File`.
pub fn acquire_lock(path: &Path) -> io::Result<Option<File>> {
    let f = OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(path)?;
    // SAFETY: valid open fd.
    if unsafe { flock(f.as_raw_fd(), LOCK_EX | LOCK_NB) } == 0 {
        Ok(Some(f))
    } else {
        let e = io::Error::last_os_error();
        if e.kind() == io::ErrorKind::WouldBlock {
            Ok(None)
        } else {
            Err(e)
        }
    }
}

fn lock_path(sock: &Path) -> PathBuf {
    let mut s = sock.as_os_str().to_owned();
    s.push(".lock");
    PathBuf::from(s)
}

/// Becomes the single instance. The lockfile is taken first, so two racing launches cannot
/// both remove/bind; then a live socket answering means another instance. A stale socket
/// file is removed and the socket bound (mode 0600).
pub fn claim(path: &Path) -> io::Result<Claim> {
    let Some(lock) = acquire_lock(&lock_path(path))? else {
        return Ok(Claim::AlreadyRunning);
    };
    if UnixStream::connect(path).is_ok() {
        return Ok(Claim::AlreadyRunning);
    }
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(Claim::Listener(Instance { listener, _lock: lock }))
}

/// Reads one command line of at most `MAX_LINE` bytes, giving up after `deadline` in total.
fn read_command(mut conn: UnixStream, deadline: Duration) -> Option<Command> {
    let start = Instant::now();
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let remaining = deadline.checked_sub(start.elapsed())?;
        // Can fail with EINVAL on macOS once the peer has closed; the read then returns at once.
        let _ = conn.set_read_timeout(Some(remaining.max(Duration::from_millis(1))));
        match conn.read(&mut byte) {
            Ok(1) => {
                if byte[0] == b'\n' {
                    break;
                }
                line.push(byte[0]);
                if line.len() > MAX_LINE {
                    return None;
                }
            }
            Ok(_) => break, // EOF
            Err(_) => return None,
        }
    }
    parse_command(std::str::from_utf8(&line).ok()?)
}

/// Serves connections on a background thread (which owns the instance lock); `on_capture`
/// runs on that thread, so it must hop to the main thread itself. Each client has
/// `deadline` in total to send its line, so a stalled client cannot block others for long.
pub fn listen(inst: Instance, deadline: Duration, on_capture: Box<dyn Fn() + Send>) {
    std::thread::spawn(move || {
        let inst = inst; // capture whole struct so the lock lives as long as the thread
        for conn in inst.listener.incoming() {
            let Ok(conn) = conn else { continue };
            if let Some(Command::Capture) = read_command(conn, deadline) {
                on_capture();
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

    fn temp_sock(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("snapr-{tag}-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(lock_path(&p));
        p
    }

    fn serve(path: &Path, deadline: Duration) -> mpsc::Receiver<()> {
        let Claim::Listener(l) = claim(path).unwrap() else { panic!("expected listener") };
        let (tx, rx) = mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        listen(l, deadline, Box::new(move || tx.lock().unwrap().send(()).unwrap()));
        rx
    }

    #[test]
    fn round_trip_claim_send_and_already_running() {
        let path = temp_sock("rt");
        drop(UnixListener::bind(&path).unwrap()); // stale socket from a dead instance
        let rx = serve(&path, READ_DEADLINE);
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        send_capture_to(&path).unwrap();
        rx.recv_timeout(Duration::from_secs(3)).expect("capture delivered");
        assert!(matches!(claim(&path).unwrap(), Claim::AlreadyRunning));
        let _ = std::fs::remove_file(&path);
        assert!(send_capture_to(&path).is_err());
        let _ = std::fs::remove_file(lock_path(&path));
    }

    #[test]
    fn lock_is_exclusive_until_dropped() {
        let p = std::env::temp_dir().join(format!("snapr-lock-{}.lock", std::process::id()));
        let first = acquire_lock(&p).unwrap().expect("first acquires");
        assert!(acquire_lock(&p).unwrap().is_none(), "second must fail while held");
        drop(first);
        assert!(acquire_lock(&p).unwrap().is_some(), "free after drop");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn claim_refuses_when_lock_held_even_without_live_socket() {
        let path = temp_sock("race");
        let _held = acquire_lock(&lock_path(&path)).unwrap().unwrap();
        assert!(matches!(claim(&path).unwrap(), Claim::AlreadyRunning));
        assert!(!path.exists(), "must not touch the socket path");
        let _ = std::fs::remove_file(lock_path(&path));
    }

    #[test]
    fn client_that_never_sends_newline_does_not_block_others() {
        let path = temp_sock("stall");
        let rx = serve(&path, Duration::from_millis(200));
        let mut stalled = UnixStream::connect(&path).unwrap();
        stalled.write_all(b"capt").unwrap();
        send_capture_to(&path).unwrap();
        rx.recv_timeout(Duration::from_secs(2)).expect("served after the deadline");
        drop(stalled);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(lock_path(&path));
    }

    #[test]
    fn trickling_client_hits_total_deadline() {
        let path = temp_sock("trickle");
        let rx = serve(&path, Duration::from_millis(200));
        let p2 = path.clone();
        let t = std::thread::spawn(move || {
            let mut c = UnixStream::connect(&p2).unwrap();
            for _ in 0..40 {
                if c.write_all(b"x").is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        std::thread::sleep(Duration::from_millis(50));
        send_capture_to(&path).unwrap();
        rx.recv_timeout(Duration::from_millis(1200)).expect("trickler cut off by deadline");
        t.join().unwrap();
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(lock_path(&path));
    }

    #[test]
    fn oversized_line_is_rejected() {
        let path = temp_sock("big");
        let rx = serve(&path, Duration::from_secs(2));
        let mut c = UnixStream::connect(&path).unwrap();
        let mut big = vec![b'a'; 1000];
        big.extend_from_slice(b"capture\n");
        let _ = c.write_all(&big);
        drop(c);
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
        send_capture_to(&path).unwrap();
        rx.recv_timeout(Duration::from_secs(2)).expect("next client served");
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(lock_path(&path));
    }
}
