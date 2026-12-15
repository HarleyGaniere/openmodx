//! The Live Set banks as read from the MODX, kept on disk so they show
//! before being read again: `~/.cache/openmodx/livesets/N.syx`, N the
//! bank's number (0 Preset, 1..8 User, 9..16 Library), and `missing` for
//! the Libraries found to have no Live Set.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use modx_sysex::liveset::{Bank, LiveSet};
use modx_sysex::{BulkDump, Message, SysexAssembler};

/// Every Live Set bank read so far.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveSets {
    pub banks: BTreeMap<Bank, LiveSet>,
    /// Libraries with no Live Set.
    pub missing: BTreeSet<Bank>,
}

impl LiveSets {
    pub fn load() -> Self {
        let mut out = LiveSets::default();
        let Some(dir) = dir() else {
            return out;
        };
        for bank in Bank::all() {
            let path = dir.join(format!("{}.syx", bank.number()));
            if let Some(set) = std::fs::read(path).ok().and_then(|b| parse(&b)) {
                out.banks.insert(bank, set);
            }
        }
        if let Ok(s) = std::fs::read_to_string(dir.join("missing")) {
            out.missing = s
                .split_whitespace()
                .filter_map(|n| n.parse().ok().and_then(Bank::of_number))
                .collect();
        }
        out
    }

    pub fn save(&self) {
        let Some(dir) = dir() else {
            return;
        };
        let _ = std::fs::create_dir_all(&dir);
        for (bank, set) in &self.banks {
            let _ = std::fs::write(dir.join(format!("{}.syx", bank.number())), syx(set));
        }
        let missing: Vec<String> = self
            .missing
            .iter()
            .map(|b| b.number().to_string())
            .collect();
        let _ = std::fs::write(dir.join("missing"), missing.join(" "));
    }
}

/// A Live Set bank as the bytes of a `.syx` file.
pub fn syx(set: &LiveSet) -> Vec<u8> {
    set.dumps(0)
        .into_iter()
        .flat_map(|d| Message::BulkDump(d).encode())
        .collect()
}

pub fn parse(bytes: &[u8]) -> Option<LiveSet> {
    let dumps: Vec<BulkDump> = SysexAssembler::new()
        .push(bytes)
        .into_iter()
        .filter_map(|m| match Message::decode(&m) {
            Ok(Message::BulkDump(d)) => Some(d),
            _ => None,
        })
        .collect();
    LiveSet::from_dumps(&dumps).ok()
}

fn dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    Some(base.join("openmodx").join("livesets"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_bank_as_syx() {
        let mut set = LiveSet {
            name: "Test".into(),
            ..Default::default()
        };
        set.pages[3] = "Page four".into();
        set.slot_mut(2, 5).set_volume(90);
        assert_eq!(parse(&syx(&set)), Some(set));
    }
}
