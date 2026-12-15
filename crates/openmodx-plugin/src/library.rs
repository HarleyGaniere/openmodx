//! The librarian's data: what's known of the MODX's banks (kept on disk,
//! so a bank is read from the MODX once), and the Performance and MIDI
//! files in the OpenMODX folder.
//!
//! The folder is `~/OpenMODX`, with `Performances` (`.syx` files),
//! `MIDI` (`.mid` files) and `Backups` (what a User slot held before
//! something was stored over it). The bank cache is
//! `~/.cache/openmodx/banks.json`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use modx_sysex::performance::{Performance, Slot};
use modx_sysex::{BulkDump, Message, SysexAssembler};
use serde::{Deserialize, Serialize};

use crate::modx::Summary;

/// A bank of 128 Performances on the MODX.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Bank {
    Preset(u8),
    User(u8),
    Library(u8),
}

impl Bank {
    pub const PRESETS: u8 = 32;
    pub const USERS: u8 = 5;
    /// Library banks: 8 Libraries of 5 banks each.
    pub const LIBRARIES: u8 = 40;

    pub fn slot(self, number: u8) -> Slot {
        match self {
            Bank::Preset(b) => Slot::Preset(b, number),
            Bank::User(b) => Slot::User(b, number),
            Bank::Library(b) => Slot::Library(b, number),
        }
    }

    pub fn of(slot: Slot) -> Option<(Bank, u8)> {
        match slot {
            Slot::Preset(b, n) => Some((Bank::Preset(b), n)),
            Slot::User(b, n) => Some((Bank::User(b), n)),
            Slot::Library(b, n) => Some((Bank::Library(b), n)),
            _ => None,
        }
    }

    pub fn name(self) -> String {
        match self {
            Bank::Preset(b) => format!("Preset {b}"),
            Bank::User(b) => format!("User {b}"),
            Bank::Library(b) => {
                let (l, k) = modx_sysex::performance::library_bank(b);
                format!("Library {l}-{k}")
            }
        }
    }

    pub fn key(self) -> String {
        match self {
            Bank::Preset(b) => format!("PRE{b}"),
            Bank::User(b) => format!("USER{b}"),
            Bank::Library(b) => format!("LIB{b}"),
        }
    }

    fn of_key(k: &str) -> Option<Bank> {
        let num = |p: &str| k.strip_prefix(p)?.parse::<u8>().ok();
        num("PRE")
            .map(Bank::Preset)
            .or_else(|| num("USER").map(Bank::User))
            .or_else(|| num("LIB").map(Bank::Library))
    }

    /// Preset banks never change, so what was read of them stays good.
    pub fn fixed(self) -> bool {
        matches!(self, Bank::Preset(_))
    }
}

/// What a slot holds, as far as known.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Entry {
    #[default]
    Unread,
    /// The MODX didn't answer for it.
    Empty,
    Filled {
        name: String,
        parts: u8,
        /// Part 1's category, which is how the MODX files a Performance.
        category: String,
    },
}

impl Entry {
    pub fn of(summary: &Summary) -> Self {
        Entry::Filled {
            name: summary.name.clone(),
            parts: summary.parts.len() as u8,
            category: summary
                .parts
                .first()
                .map(|p| p.category.clone())
                .unwrap_or_default(),
        }
    }

    pub fn name(&self) -> Option<&str> {
        match self {
            Entry::Filled { name, .. } => Some(name),
            _ => None,
        }
    }
}

/// Every bank's slots, as far as they've been read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Banks {
    banks: BTreeMap<Bank, Vec<Entry>>,
}

impl Banks {
    pub fn get(&self, bank: Bank, number: u8) -> &Entry {
        static UNREAD: Entry = Entry::Unread;
        self.banks
            .get(&bank)
            .and_then(|v| v.get(number as usize - 1))
            .unwrap_or(&UNREAD)
    }

    pub fn set(&mut self, bank: Bank, number: u8, entry: Entry) {
        let v = self
            .banks
            .entry(bank)
            .or_insert_with(|| vec![Entry::Unread; 128]);
        if let Some(e) = v.get_mut(number as usize - 1) {
            *e = entry;
        }
    }

    /// How many of a bank's slots have been read, and how many hold a
    /// Performance.
    pub fn count(&self, bank: Bank) -> (usize, usize) {
        let v = self.banks.get(&bank);
        let read = v.map_or(0, |v| v.iter().filter(|e| **e != Entry::Unread).count());
        let filled = v.map_or(0, |v| {
            v.iter()
                .filter(|e| matches!(e, Entry::Filled { .. }))
                .count()
        });
        (read, filled)
    }

    /// Every Performance whose name contains `text`, ignoring case.
    pub fn search(&self, text: &str) -> Vec<(Bank, u8, &Entry)> {
        let t = text.to_lowercase();
        let mut out = Vec::new();
        for (bank, v) in &self.banks {
            for (i, e) in v.iter().enumerate() {
                if let Entry::Filled { name, category, .. } = e {
                    if name.to_lowercase().contains(&t) || category.to_lowercase().contains(&t) {
                        out.push((*bank, i as u8 + 1, e));
                    }
                }
            }
        }
        out
    }

    pub fn to_json(&self) -> String {
        let keyed: BTreeMap<String, &Vec<Entry>> =
            self.banks.iter().map(|(b, v)| (b.key(), v)).collect();
        serde_json::to_string(&keyed).unwrap_or_default()
    }

    pub fn from_json(s: &str) -> Self {
        let keyed: BTreeMap<String, Vec<Entry>> = serde_json::from_str(s).unwrap_or_default();
        Banks {
            banks: keyed
                .into_iter()
                .filter_map(|(k, mut v)| {
                    v.resize(128, Entry::Unread);
                    Some((Bank::of_key(&k)?, v))
                })
                .collect(),
        }
    }

    pub fn load() -> Self {
        cache_file()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .map(|s| Self::from_json(&s))
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(f) = cache_file() {
            if let Some(dir) = f.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(f, self.to_json());
        }
    }
}

/// Names given to banks and Libraries in OpenMODX ("SFAM" for Library 7),
/// by key: a bank's (`LIB31`, `USER1`) or a Library's (`LIBRARY7`). The
/// MODX doesn't tell its Libraries' names, so they're given here. Kept in
/// `~/.config/openmodx/names.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Labels(BTreeMap<String, String>);

impl Labels {
    pub fn library_key(number: u8) -> String {
        format!("LIBRARY{number}")
    }

    /// The name given, or `otherwise`.
    pub fn get(&self, key: &str, otherwise: String) -> String {
        self.0.get(key).cloned().unwrap_or(otherwise)
    }

    pub fn given(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    /// Names it; an empty name goes back to the MODX's.
    pub fn set(&mut self, key: &str, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            self.0.remove(key);
        } else {
            self.0.insert(key.to_string(), name.to_string());
        }
    }

    /// A bank's name: what it was given, or the MODX's.
    pub fn bank(&self, bank: Bank) -> String {
        self.get(&bank.key(), bank.name())
    }

    pub fn load() -> Self {
        Self::load_from(names_file())
    }

    fn load_from(file: Option<PathBuf>) -> Self {
        file.and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(f) = names_file() {
            if let Some(dir) = f.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(f, serde_json::to_string_pretty(self).unwrap_or_default());
        }
    }
}

fn names_file() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".config")))?;
    Some(base.join("openmodx").join("names.json"))
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

fn cache_file() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".cache")))?;
    Some(base.join("openmodx").join("banks.json"))
}

/// The OpenMODX folder and the folders in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folders {
    pub root: PathBuf,
}

impl Default for Folders {
    fn default() -> Self {
        Folders {
            root: home()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("OpenMODX"),
        }
    }
}

impl Folders {
    pub fn performances(&self) -> PathBuf {
        self.root.join("Performances")
    }
    pub fn midi(&self) -> PathBuf {
        self.root.join("MIDI")
    }
    pub fn backups(&self) -> PathBuf {
        self.root.join("Backups")
    }
    /// A project's folder.
    pub fn project(&self, name: &str) -> PathBuf {
        self.root.join("Projects").join(safe_name(name, "Project"))
    }
    /// Audio takes rendered from MIDI files through the MODX.
    pub fn renders(&self) -> PathBuf {
        self.root.join("Renders")
    }

    /// Makes the folders if they aren't there yet.
    pub fn make(&self) -> std::io::Result<()> {
        for d in [
            self.performances(),
            self.midi(),
            self.backups(),
            self.renders(),
        ] {
            std::fs::create_dir_all(d)?;
        }
        Ok(())
    }

    /// A new file in `dir` named after `name`, not overwriting one there.
    pub fn new_file(dir: &Path, name: &str, ext: &str) -> PathBuf {
        let base = safe_name(name, "Performance");
        let mut path = dir.join(format!("{base}.{ext}"));
        let mut n = 2;
        while path.exists() {
            path = dir.join(format!("{base} {n}.{ext}"));
            n += 1;
        }
        path
    }
}

/// `name` with only characters safe in a file name, or `otherwise`.
pub fn safe_name(name: &str, otherwise: &str) -> String {
    let base: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_+&().".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let base = base.trim().trim_start_matches('.').to_string();
    if base.is_empty() {
        otherwise.to_string()
    } else {
        base
    }
}

/// A path to show, with the home folder as `~`.
pub fn short(path: &Path) -> String {
    match home().and_then(|h| path.strip_prefix(h).ok().map(Path::to_path_buf)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// A Performance file in the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PerformanceFile {
    pub path: PathBuf,
    pub summary: Summary,
    pub modified: Option<SystemTime>,
}

/// A MIDI file in the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MidiFile {
    pub path: PathBuf,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// The bulk dumps in `.syx` bytes.
pub fn dumps_of(bytes: &[u8]) -> Vec<BulkDump> {
    SysexAssembler::new()
        .push(bytes)
        .iter()
        .filter_map(|m| match Message::decode(m) {
            Ok(Message::BulkDump(d)) => Some(d),
            _ => None,
        })
        .collect()
}

/// A Performance file's Performance and its blocks' order.
pub fn read_file(path: &Path) -> Result<(Performance, Vec<modx_sysex::Address>), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let dumps = dumps_of(&bytes);
    let p = Performance::from_dumps(&dumps).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((p, dumps.iter().map(|d| d.address).collect()))
}

fn files_in(dir: &Path, ext: &str) -> Vec<(PathBuf, std::fs::Metadata)> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<_> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case(ext))
        })
        .filter_map(|p| std::fs::metadata(&p).ok().map(|m| (p, m)))
        .collect();
    out.sort_by_key(|(p, _)| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    out
}

/// The Performance files in `dir`; ones that aren't a whole Performance
/// are left out.
pub fn performance_files(dir: &Path) -> Vec<PerformanceFile> {
    files_in(dir, "syx")
        .into_iter()
        .filter_map(|(path, meta)| {
            let (p, _) = read_file(&path).ok()?;
            Some(PerformanceFile {
                path,
                summary: Summary::of(&p),
                modified: meta.modified().ok(),
            })
        })
        .collect()
}

/// The takes in the Renders folder, newest last.
pub fn takes(dir: &Path) -> Vec<crate::render::Take> {
    let mut v: Vec<_> = files_in(dir, "wav");
    v.sort_by_key(|(_, m)| m.modified().ok());
    v.into_iter()
        .filter_map(|(p, _)| crate::render::read_take(&p).ok())
        .collect()
}

pub fn midi_files(dir: &Path) -> Vec<MidiFile> {
    let mut v: Vec<_> = files_in(dir, "mid");
    v.extend(files_in(dir, "midi"));
    v.into_iter()
        .map(|(path, meta)| MidiFile {
            path,
            size: meta.len(),
            modified: meta.modified().ok(),
        })
        .collect()
}

/// Today's date as YYYY-MM-DD (UTC), for backup names.
pub fn today() -> String {
    date(SystemTime::now())
}

/// The local date and time as `2026-12-15 14.03`, for names.
pub fn now() -> String {
    let secs = SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let offset = utc_offset(secs);
    let local = secs + offset;
    let (y, m, d) = civil(local.div_euclid(86_400));
    let s = local.rem_euclid(86_400);
    format!("{y:04}-{m:02}-{d:02} {:02}.{:02}", s / 3600, s / 60 % 60)
}

/// Seconds the local time is ahead of UTC at `secs`.
#[cfg(target_os = "linux")]
fn utc_offset(secs: i64) -> i64 {
    // SAFETY: localtime_r only writes the tm it's given.
    unsafe {
        let t = secs as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            0
        } else {
            tm.tm_gmtoff
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn utc_offset(_: i64) -> i64 {
    0
}

/// A time's date as YYYY-MM-DD (UTC).
pub fn date(t: SystemTime) -> String {
    let days = t
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or(0) as i64;
    let (y, m, d) = civil(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The calendar date `days` after 1970-01-01 (Howard Hinnant's method).
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_437), (2025, 12, 15));
        assert_eq!(civil(11_016), (2000, 2, 29));
    }

    #[test]
    fn banks_round_trip_through_json() {
        let mut b = Banks::default();
        b.set(
            Bank::Preset(1),
            1,
            Entry::Filled {
                name: "CFX + FM EP".into(),
                parts: 5,
                category: "Piano / Acoustic".into(),
            },
        );
        b.set(Bank::User(1), 9, Entry::Empty);
        let back = Banks::from_json(&b.to_json());
        assert_eq!(back, b);
        assert_eq!(back.count(Bank::Preset(1)), (1, 1));
        assert_eq!(back.count(Bank::User(1)), (1, 0));
        assert_eq!(back.get(Bank::Library(3), 5), &Entry::Unread);
        assert_eq!(back.search("fm ep").len(), 1);
        assert_eq!(back.search("piano").len(), 1);
        assert!(back.search("organ").is_empty());
    }

    #[test]
    fn labels() {
        let mut l = Labels::default();
        assert_eq!(l.bank(Bank::Library(31)), "Library 7-1");
        l.set("LIB31", " Leads ");
        l.set(&Labels::library_key(7), "SFAM");
        assert_eq!(l.bank(Bank::Library(31)), "Leads");
        assert_eq!(l.get("LIBRARY7", "Library 7".into()), "SFAM");
        let back: Labels = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        assert_eq!(back, l);
        l.set("LIB31", "");
        assert_eq!(l.bank(Bank::Library(31)), "Library 7-1");
        assert_eq!(Labels::load_from(None), Labels::default());
    }

    #[test]
    fn slots_and_banks() {
        assert_eq!(Bank::User(2).slot(5), Slot::User(2, 5));
        assert_eq!(Bank::of(Slot::Library(3, 7)), Some((Bank::Library(3), 7)));
        assert_eq!(Bank::of(Slot::Edit), None);
        assert_eq!(Bank::of_key("LIB12"), Some(Bank::Library(12)));
    }

    #[test]
    fn new_files_dont_overwrite() {
        let dir = std::env::temp_dir().join(format!("openmodx-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = Folders::new_file(&dir, "CFX + FM EP", "syx");
        assert_eq!(a.file_name().unwrap(), "CFX + FM EP.syx");
        std::fs::write(&a, b"").unwrap();
        let b = Folders::new_file(&dir, "CFX + FM EP", "syx");
        assert_eq!(b.file_name().unwrap(), "CFX + FM EP 2.syx");
        assert_eq!(
            Folders::new_file(&dir, "a/b", "syx").file_name().unwrap(),
            "a_b.syx"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
