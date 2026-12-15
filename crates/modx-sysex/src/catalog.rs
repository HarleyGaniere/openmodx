//! Yamaha's preset catalogs, from the MODX Data List (firmware 2.50):
//! the Waveform List, the Arpeggio Type List and the Effect Preset List.
//! The lists are kept as text in `data/` and read on first use.

use std::sync::OnceLock;

const WAVES: &str = include_str!("../data/waves.tsv");
const ARPS: &str = include_str!("../data/arps.tsv");
const PRESETS: &str = include_str!("../data/presets.tsv");

/// A preset Waveform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wave {
    pub number: u16,
    pub name: &'static str,
    /// The short category names the instrument shows (Piano, Keys, Strng, ...).
    pub main: &'static str,
    pub sub: &'static str,
}

fn numbered(text: &'static str) -> Vec<Vec<&'static str>> {
    text.lines().map(|l| l.split('\t').collect()).collect()
}

fn waves() -> &'static [Vec<&'static str>] {
    static W: OnceLock<Vec<Vec<&'static str>>> = OnceLock::new();
    W.get_or_init(|| numbered(WAVES))
}

fn arps() -> &'static [Vec<&'static str>] {
    static A: OnceLock<Vec<Vec<&'static str>>> = OnceLock::new();
    A.get_or_init(|| numbered(ARPS))
}

/// Preset Waveform `number` (1..6347), for Wave Bank Preset.
pub fn wave(number: u16) -> Option<Wave> {
    let row = waves().get((number as usize).checked_sub(1)?)?;
    match row.as_slice() {
        [n, name, main, sub] if n.parse() == Ok(number) => Some(Wave {
            number,
            name,
            main,
            sub,
        }),
        _ => None,
    }
}

/// How many preset Waveforms there are.
pub fn wave_count() -> usize {
    waves().len()
}

/// The name of preset Arpeggio Type `number` (1..10239).
pub fn arp(number: u16) -> Option<&'static str> {
    let row = arps().get((number as usize).checked_sub(1)?)?;
    match row.as_slice() {
        [n, name] if n.parse() == Ok(number) => Some(name),
        _ => None,
    }
}

/// How many preset Arpeggio Types there are.
pub fn arp_count() -> usize {
    arps().len()
}

/// An Arp Number as the instrument shows it: 0 is Off, then the presets,
/// then User 001..256 (10240..) and Library 1..8 001..256 (10496..).
pub fn arp_number(v: u16) -> String {
    match v {
        0 => "Off".into(),
        1..=10239 => arp(v).map_or_else(|| format!("#{v}"), |n| n.to_string()),
        10240..=10495 => format!("User {:03}", v - 10239),
        10496..=12543 => {
            let i = v - 10496;
            format!("Library{} {:03}", i / 256 + 1, i % 256 + 1)
        }
        _ => format!("#{v}"),
    }
}

fn key(name: &str) -> String {
    // The Preset List shortens this one Type's name.
    let name = if name == "Beat Repeat (evn+tri.)" {
        "BEAT REPEAT EVEN+TRIPLET"
    } else {
        name
    };
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect()
}

fn presets() -> &'static [(String, Vec<&'static str>)] {
    static P: OnceLock<Vec<(String, Vec<&'static str>)>> = OnceLock::new();
    P.get_or_init(|| {
        PRESETS
            .lines()
            .filter_map(|l| {
                let mut f = l.split('\t');
                let t = f.next()?;
                Some((key(t), f.collect()))
            })
            .collect()
    })
}

/// The Presets of the effect Type named `type_name` (as in `effects::TYPES`),
/// in the order the Preset parameter counts them.
pub fn effect_presets(type_name: &str) -> Option<&'static [&'static str]> {
    let k = key(type_name);
    presets()
        .iter()
        .find(|(t, _)| *t == k)
        .map(|(_, p)| p.as_slice())
}

/// How many effect Types have Presets in the list.
pub fn preset_type_count() -> usize {
    presets().len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_whole() {
        assert_eq!(wave_count(), 6347);
        assert_eq!(arp_count(), 10239);
        assert_eq!(preset_type_count(), 97);
        for n in 1..=6347 {
            assert!(wave(n).is_some(), "wave {n}");
        }
        for n in 1..=10239 {
            assert!(arp(n).is_some(), "arp {n}");
        }
    }

    #[test]
    fn names() {
        assert_eq!(wave(156).unwrap().name, "CFX ffff St");
        assert_eq!(wave(1).unwrap().main, "Piano");
        assert_eq!(wave(0), None);
        assert_eq!(arp_number(0), "Off");
        assert_eq!(arp_number(1), "MA_70s Rock _N");
        assert_eq!(arp_number(10239), "Mute 12/8");
        assert_eq!(arp_number(10240), "User 001");
        assert_eq!(arp_number(10496 + 256), "Library2 001");
        assert_eq!(effect_presets("REV-X HALL").unwrap()[3], "Church");
    }

    #[test]
    fn every_listed_type_is_an_effect_type() {
        for (k, _) in presets() {
            assert!(
                crate::effects::TYPES.iter().any(|t| key(t.name) == *k),
                "{k} is not in effects::TYPES"
            );
        }
    }
}
