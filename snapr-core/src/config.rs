use crate::types::Rgba;
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    pub cmd: bool,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub key: char,
}

impl Hotkey {
    /// Parses e.g. `cmd+shift+s`: case-insensitive, modifiers then exactly one single-char key.
    pub fn parse(s: &str) -> Option<Hotkey> {
        let lower = s.trim().to_lowercase();
        let parts: Vec<&str> = lower.split('+').map(str::trim).collect();
        let (key, mods) = parts.split_last()?;
        let mut chars = key.chars();
        let key = chars.next()?;
        if chars.next().is_some() {
            return None;
        }
        let mut h = Hotkey { cmd: false, shift: false, ctrl: false, alt: false, key };
        for m in mods {
            match *m {
                "cmd" => h.cmd = true,
                "shift" => h.shift = true,
                "ctrl" => h.ctrl = true,
                "alt" => h.alt = true,
                _ => return None,
            }
        }
        Some(h)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub hotkey: Hotkey,
    pub save_dir: PathBuf,
    pub default_color: Rgba,
    pub default_stroke: f32,
    pub launch_at_login: bool,
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

fn expand_tilde(s: &str) -> PathBuf {
    match s.strip_prefix("~/") {
        Some(rest) => home().join(rest),
        None if s == "~" => home(),
        None => PathBuf::from(s),
    }
}

#[derive(Deserialize, Default)]
struct RawConfig {
    hotkey: Option<String>,
    save_dir: Option<String>,
    default_color: Option<String>,
    default_stroke: Option<f32>,
    launch_at_login: Option<bool>,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            hotkey: Hotkey { cmd: true, shift: true, ctrl: false, alt: false, key: 's' },
            save_dir: home().join("Desktop"),
            default_color: Rgba(255, 59, 48, 255),
            default_stroke: 3.0,
            launch_at_login: false,
        }
    }
}

impl Config {
    /// `~/.config/snapr/config.toml`
    pub fn default_path() -> PathBuf {
        home().join(".config/snapr/config.toml")
    }

    /// Loads config, returning defaults for anything missing/invalid plus warnings.
    pub fn load(path: &Path) -> (Config, Vec<String>) {
        let mut cfg = Config::default();
        let mut warnings = Vec::new();
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (cfg, warnings),
            Err(e) => {
                warnings.push(format!("cannot read {}: {e}; using defaults", path.display()));
                return (cfg, warnings);
            }
        };
        let raw: RawConfig = match toml::from_str(&text) {
            Ok(r) => r,
            Err(e) => {
                warnings.push(format!("cannot parse {}: {e}; using defaults", path.display()));
                return (cfg, warnings);
            }
        };
        if let Some(s) = raw.hotkey {
            match Hotkey::parse(&s) {
                Some(h) => cfg.hotkey = h,
                None => warnings.push(format!("invalid hotkey {s:?}; using default")),
            }
        }
        if let Some(s) = raw.save_dir {
            cfg.save_dir = expand_tilde(&s);
        }
        if let Some(s) = raw.default_color {
            match Rgba::from_hex(&s) {
                Some(c) => cfg.default_color = c,
                None => warnings.push(format!("invalid default_color {s:?}; using default")),
            }
        }
        if let Some(v) = raw.default_stroke {
            if v.is_finite() && v > 0.0 {
                cfg.default_stroke = v;
            } else {
                warnings.push(format!("invalid default_stroke {v}; using default"));
            }
        }
        if let Some(b) = raw.launch_at_login {
            cfg.launch_at_login = b;
        }
        (cfg, warnings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Rgba;
    use std::path::Path;

    #[test]
    fn hotkey_parse_cmd_shift_s() {
        let h = Hotkey::parse("Cmd+Shift+S").unwrap();
        assert_eq!(
            h,
            Hotkey { cmd: true, shift: true, ctrl: false, alt: false, key: 's' }
        );
    }

    #[test]
    fn hotkey_parse_rejects_garbage() {
        assert_eq!(Hotkey::parse("cmd+"), None);
        assert_eq!(Hotkey::parse(""), None);
        assert_eq!(Hotkey::parse("foo"), None);
        assert_eq!(Hotkey::parse("cmd+ab"), None);
        assert_eq!(Hotkey::parse("cmd+s+t"), None);
    }

    #[test]
    fn config_missing_file_gives_defaults() {
        let (c, w) = Config::load(Path::new("/nonexistent/snapr/config.toml"));
        assert!(w.is_empty());
        assert_eq!(c, Config::default());
        assert_eq!(c.default_color, Rgba(255, 59, 48, 255));
        assert_eq!(c.default_stroke, 3.0);
        assert!(!c.launch_at_login);
    }

    fn write_tmp(name: &str, body: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("snapr-test-{}-{name}.toml", std::process::id()));
        std::fs::write(&p, body).unwrap();
        p
    }

    #[test]
    fn config_invalid_color_falls_back_with_warning() {
        let p = write_tmp("color", "default_color = \"nope\"\ndefault_stroke = 5.0\n");
        let (c, w) = Config::load(&p);
        assert_eq!(c.default_color, Rgba(255, 59, 48, 255));
        assert_eq!(c.default_stroke, 5.0);
        assert_eq!(w.len(), 1);
        assert!(w[0].contains("default_color"));
    }

    #[test]
    fn config_invalid_hotkey_and_unparseable_file() {
        let p = write_tmp("hk", "hotkey = \"zzz\"\n");
        let (c, w) = Config::load(&p);
        assert_eq!(c.hotkey, Config::default().hotkey);
        assert_eq!(w.len(), 1);
        assert!(w[0].contains("hotkey"));

        let p = write_tmp("bad", "this is = = not toml");
        let (c, w) = Config::load(&p);
        assert_eq!(c, Config::default());
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn config_expands_tilde_in_save_dir() {
        let home = std::env::var("HOME").unwrap();
        let p = write_tmp("tilde", "save_dir = \"~/Pictures/shots\"\nlaunch_at_login = true\n");
        let (c, w) = Config::load(&p);
        assert!(w.is_empty());
        assert_eq!(c.save_dir, Path::new(&home).join("Pictures/shots"));
        assert!(c.launch_at_login);
        assert_eq!(Config::default().save_dir, Path::new(&home).join("Desktop"));
    }

    #[test]
    fn default_path_is_under_dot_config() {
        let home = std::env::var("HOME").unwrap();
        assert_eq!(
            Config::default_path(),
            Path::new(&home).join(".config/snapr/config.toml")
        );
    }
}
