//! Whether the desktop prefers light or dark, kept up to date while the
//! plugin is open.
//!
//! - Linux: the XDG desktop portal's `org.freedesktop.appearance
//!   color-scheme`, which Plasma, GNOME and most other desktops provide,
//!   and which also answers from inside a Flatpak. Changes arrive as the
//!   portal's `SettingChanged` signal.
//! - Windows: the "app mode" setting (`AppsUseLightTheme`).
//! - macOS: the system appearance (`AppleInterfaceStyle`).
//!
//! One background thread does the asking for every plugin instance in the
//! process.

// The file chooser is for the librarian, which comes next.
#![allow(dead_code)]

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::theme::Theme;

const UNKNOWN: u8 = 0;
const DARK: u8 = 1;
const LIGHT: u8 = 2;
/// Asked, and the desktop had no answer.
const NONE: u8 = 3;

static PREFERENCE: AtomicU8 = AtomicU8::new(UNKNOWN);
static STARTED: OnceLock<()> = OnceLock::new();

/// The desktop's preference, or `None` if it has none or can't be asked.
///
/// The first call starts the watcher and waits briefly for its first
/// answer, so a window doesn't open in the wrong theme and then flip.
pub fn preference() -> Option<Theme> {
    STARTED.get_or_init(|| {
        let _ = std::thread::Builder::new()
            .name("desktop-theme".into())
            .spawn(watch);
        let deadline = Instant::now() + Duration::from_millis(300);
        while PREFERENCE.load(Ordering::Relaxed) == UNKNOWN && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    match PREFERENCE.load(Ordering::Relaxed) {
        DARK => Some(Theme::Dark),
        LIGHT => Some(Theme::Light),
        _ => None,
    }
}

fn set(theme: Option<Theme>) {
    let v = match theme {
        Some(Theme::Dark) => DARK,
        Some(Theme::Light) => LIGHT,
        None => NONE,
    };
    PREFERENCE.store(v, Ordering::Relaxed);
}

/// The portal's colour-scheme values: 1 prefers dark, 2 prefers light, 0 is
/// no preference, which on GNOME and Plasma means their default light look.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn from_portal(value: u32) -> Option<Theme> {
    match value {
        1 => Some(Theme::Dark),
        0 | 2 => Some(Theme::Light),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn watch() {
    if let Err(e) = portal::watch(set) {
        // No session bus or no portal: nothing to follow.
        nih_plug::nih_log!("Desktop theme unavailable: {e}");
        set(None);
    }
}

#[cfg(target_os = "linux")]
mod portal {
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::{OwnedValue, Value};

    use crate::theme::Theme;

    const NAMESPACE: &str = "org.freedesktop.appearance";
    const KEY: &str = "color-scheme";

    /// The u32 inside a value, however many variants it's wrapped in
    /// (the older `Read` method wraps it twice).
    fn unwrap_u32(v: &Value) -> Option<u32> {
        match v {
            Value::U32(n) => Some(*n),
            Value::Value(inner) => unwrap_u32(inner),
            _ => None,
        }
    }

    fn read(proxy: &Proxy) -> zbus::Result<Option<u32>> {
        let reply = proxy
            .call::<_, _, OwnedValue>("ReadOne", &(NAMESPACE, KEY))
            .or_else(|_| proxy.call::<_, _, OwnedValue>("Read", &(NAMESPACE, KEY)))?;
        Ok(unwrap_u32(&reply))
    }

    /// `org.freedesktop.portal.FileChooser.OpenFile`: the answer comes as
    /// a `Response` signal on a request object whose path we choose.
    /// A file of one type, or with `ext` empty, a folder.
    pub fn choose_file(
        title: &str,
        kind: &str,
        exts: &[&str],
    ) -> zbus::Result<Option<std::path::PathBuf>> {
        Ok(ask(title, kind, exts, false, None)?.into_iter().next())
    }

    /// The file chooser: `OpenFile`, for one file or with `multiple` any
    /// number, or with `save` (the name offered) `SaveFile`.
    pub fn ask(
        title: &str,
        kind: &str,
        exts: &[&str],
        multiple: bool,
        save: Option<&str>,
    ) -> zbus::Result<Vec<std::path::PathBuf>> {
        use std::collections::HashMap;
        use zbus::zvariant::ObjectPath;

        let conn = Connection::session()?;
        let sender = conn
            .unique_name()
            .map(|n| n.trim_start_matches(':').replace('.', "_"))
            .unwrap_or_default();
        let token = format!(
            "openmodx{}",
            std::process::id()
                ^ std::time::UNIX_EPOCH
                    .elapsed()
                    .map(|d| d.subsec_nanos())
                    .unwrap_or(0)
        );
        let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
        let request = Proxy::new(
            &conn,
            "org.freedesktop.portal.Desktop",
            ObjectPath::try_from(path.as_str())?,
            "org.freedesktop.portal.Request",
        )?;
        let mut answers = request.receive_signal("Response")?;

        let chooser = Proxy::new(
            &conn,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.FileChooser",
        )?;
        let filter: Vec<(String, Vec<(u32, String)>)> = vec![(
            kind.into(),
            exts.iter()
                .flat_map(|e| {
                    [
                        (0, format!("*.{}", e.to_lowercase())),
                        (0, format!("*.{}", e.to_uppercase())),
                    ]
                })
                .collect(),
        )];
        let mut options: HashMap<&str, Value> = HashMap::new();
        options.insert("handle_token", Value::from(token.as_str()));
        options.insert("modal", Value::from(true));
        if exts.is_empty() {
            options.insert("directory", Value::from(true));
        } else {
            options.insert("filters", Value::from(filter));
        }
        if multiple {
            options.insert("multiple", Value::from(true));
        }
        if let Some(name) = save {
            options.insert("current_name", Value::from(name));
        }
        let method = if save.is_some() {
            "SaveFile"
        } else {
            "OpenFile"
        };
        let _handle: zbus::zvariant::OwnedObjectPath =
            chooser.call(method, &("", title, options))?;

        let Some(msg) = answers.next() else {
            return Ok(Vec::new());
        };
        let (code, results) = msg
            .body()
            .deserialize::<(u32, HashMap<String, OwnedValue>)>()?;
        if code != 0 {
            return Ok(Vec::new());
        }
        let uris = results
            .get("uris")
            .and_then(|v| <Vec<String>>::try_from(v.clone()).ok())
            .unwrap_or_default();
        Ok(uris.iter().filter_map(|u| from_uri(u)).collect())
    }

    /// A local path from a `file://` URI.
    fn from_uri(uri: &str) -> Option<std::path::PathBuf> {
        let rest = uri.strip_prefix("file://")?;
        let mut bytes = Vec::new();
        let b = rest.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'%' && i + 2 < b.len() {
                if let Ok(v) = u8::from_str_radix(&rest[i + 1..i + 3], 16) {
                    bytes.push(v);
                    i += 3;
                    continue;
                }
            }
            bytes.push(b[i]);
            i += 1;
        }
        use std::os::unix::ffi::OsStringExt;
        Some(std::ffi::OsString::from_vec(bytes).into())
    }

    #[cfg(test)]
    #[test]
    fn uris_become_paths() {
        assert_eq!(
            from_uri("file:///home/a/My%20Click.wav").unwrap(),
            std::path::PathBuf::from("/home/a/My Click.wav")
        );
        assert!(from_uri("https://x").is_none());
    }

    pub fn watch(set: fn(Option<Theme>)) -> zbus::Result<()> {
        let conn = Connection::session()?;
        let proxy = Proxy::new(
            &conn,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
        )?;
        // Subscribe before reading, so a change in between isn't missed.
        let changes = proxy.receive_signal("SettingChanged")?;
        set(read(&proxy)?.and_then(super::from_portal));
        for msg in changes {
            let Ok((ns, key, value)) = msg.body().deserialize::<(String, String, OwnedValue)>()
            else {
                continue;
            };
            if ns == NAMESPACE && key == KEY {
                set(unwrap_u32(&value).and_then(super::from_portal));
            }
        }
        Ok(())
    }
}

/// Asks the desktop for a file to open, through the portal's file
/// chooser, showing files that end in `ext` (lower or upper case). Blocks
/// until the user picks one or cancels; `Err` when there's no portal to
/// ask.
#[cfg(target_os = "linux")]
pub fn choose_file(
    title: &str,
    kind: &str,
    ext: &str,
) -> Result<Option<std::path::PathBuf>, String> {
    choose_any(title, kind, &[ext])
}

/// Like [`choose_file`], for files ending in any of `exts`.
#[cfg(target_os = "linux")]
pub fn choose_any(
    title: &str,
    kind: &str,
    exts: &[&str],
) -> Result<Option<std::path::PathBuf>, String> {
    let exts: Vec<&str> = exts.iter().copied().filter(|e| !e.is_empty()).collect();
    portal::choose_file(title, kind, &exts).map_err(|e| e.to_string())
}

/// Asks the desktop for any number of files ending in `exts`.
#[cfg(target_os = "linux")]
pub fn choose_many(
    title: &str,
    kind: &str,
    exts: &[&str],
) -> Result<Vec<std::path::PathBuf>, String> {
    portal::ask(title, kind, exts, true, None).map_err(|e| e.to_string())
}

/// Asks the desktop where to save a file, offering `name`.
#[cfg(target_os = "linux")]
pub fn choose_save(
    title: &str,
    kind: &str,
    exts: &[&str],
    name: &str,
) -> Result<Option<std::path::PathBuf>, String> {
    portal::ask(title, kind, exts, false, Some(name))
        .map(|v| v.into_iter().next())
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "linux"))]
pub fn choose_many(_: &str, _: &str, _: &[&str]) -> Result<Vec<std::path::PathBuf>, String> {
    Err("No file chooser here yet.".into())
}

#[cfg(not(target_os = "linux"))]
pub fn choose_save(
    _: &str,
    _: &str,
    _: &[&str],
    _: &str,
) -> Result<Option<std::path::PathBuf>, String> {
    Err("No file chooser here yet.".into())
}

/// Drags `path` from the window to wherever the pointer lets go of it,
/// such as a DAW's track; what happened, to show.
#[cfg(target_os = "linux")]
pub fn drag_out(path: &std::path::Path) -> Option<String> {
    match xdnd_drag::drag(&[path.to_path_buf()]) {
        Ok(xdnd_drag::Outcome::Dropped) => Some(format!(
            "Dropped {}.",
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        )),
        Ok(xdnd_drag::Outcome::Cancelled) => None,
        Ok(xdnd_drag::Outcome::TimedOut) => Some("The drop never finished.".into()),
        Err(e) => Some(format!("Couldn't drag it out: {e}")),
    }
}

#[cfg(not(target_os = "linux"))]
pub fn drag_out(_: &std::path::Path) -> Option<String> {
    Some("Dragging out is Linux-only so far.".into())
}

/// Asks the desktop for a folder.
pub fn choose_folder(title: &str) -> Result<Option<std::path::PathBuf>, String> {
    choose_file(title, "", "")
}

#[cfg(not(target_os = "linux"))]
pub fn choose_file(
    _title: &str,
    _kind: &str,
    _ext: &str,
) -> Result<Option<std::path::PathBuf>, String> {
    Err("No file chooser here yet; type the file's path instead.".into())
}

#[cfg(not(target_os = "linux"))]
pub fn choose_any(
    _title: &str,
    _kind: &str,
    _exts: &[&str],
) -> Result<Option<std::path::PathBuf>, String> {
    Err("No file chooser here yet; type the file's path instead.".into())
}

#[cfg(target_os = "windows")]
fn watch() {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let read = || {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme"))
            .ok()
            .map(|v| if v == 0 { Theme::Dark } else { Theme::Light })
    };
    loop {
        set(read());
        std::thread::sleep(Duration::from_secs(2));
    }
}

#[cfg(target_os = "macos")]
fn watch() {
    // Prints "Dark" in dark mode; fails (the key is unset) in light mode.
    let read = || {
        let out = std::process::Command::new("defaults")
            .args(["read", "-g", "AppleInterfaceStyle"])
            .output()
            .ok()?;
        Some(if String::from_utf8_lossy(&out.stdout).trim() == "Dark" {
            Theme::Dark
        } else {
            Theme::Light
        })
    };
    loop {
        set(read());
        std::thread::sleep(Duration::from_secs(2));
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn watch() {
    set(None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_values() {
        assert_eq!(from_portal(1), Some(Theme::Dark));
        assert_eq!(from_portal(2), Some(Theme::Light));
        assert_eq!(from_portal(0), Some(Theme::Light));
        assert_eq!(from_portal(7), None);
    }
}
