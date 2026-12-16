//! `openmodx file`: look inside a MODX or Montage library file.

use std::path::Path;

use ysfc::wav::Sound;
use ysfc::wave::{key_name, Loop};
use ysfc::{File, Kind};

pub struct Options<'a> {
    pub path: &'a str,
    pub all: bool,
    pub check: bool,
    pub export: Option<&'a str>,
}

pub fn run(o: Options) -> Result<(), String> {
    let raw = std::fs::read(o.path).map_err(|e| format!("{}: {e}", o.path))?;
    let f = File::read(&raw).map_err(|e| format!("{}: {e}", o.path))?;
    println!(
        "{}: {} file, version {}, {} bytes",
        o.path,
        ysfc::instrument_of(Path::new(o.path)).unwrap_or(f.instrument()),
        f.version(),
        raw.len()
    );
    if o.check {
        if f.write() == raw {
            println!("Read and written again: the same bytes.");
        } else {
            return Err("written again, the file comes out different".into());
        }
        let perfs = f.data(Kind::Performance);
        let laid_out = perfs
            .iter()
            .filter(|d| ysfc::perf::Layout::of(d).is_some())
            .count();
        if laid_out == perfs.len() {
            println!("Every Performance's settings read as expected ({laid_out}).");
        } else {
            println!(
                "Only {laid_out} of {} Performances' settings read as expected.",
                perfs.len()
            );
        }
    }
    for kind in f.kinds() {
        let entries = f.entries(kind);
        println!("\n{} ({})", kind.name(), entries.len());
        if kind == Kind::Waveform || kind == Kind::Sound {
            continue;
        }
        let shown = if o.all {
            entries.len()
        } else {
            entries.len().min(10)
        };
        for e in &entries[..shown] {
            let at = place(e.program);
            let (name, also) = names(kind, e);
            if also.is_empty() {
                println!("  {at:>7}  {name}");
            } else {
                println!("  {at:>7}  {name}  ({also})");
            }
        }
        if shown < entries.len() {
            println!(
                "  ... and {} more (--all lists them)",
                entries.len() - shown
            );
        }
    }
    let waves = f.waveforms();
    let sounds = f.data(Kind::Sound);
    for (i, w) in waves.iter().enumerate() {
        let zones = w.zones();
        let bank = match w.bank() {
            1 => "User".to_string(),
            b => format!("Library {}", b.saturating_sub(1)),
        };
        println!(
            "\nWaveform {} {} \"{}\": {} keybanks, {} zones{}",
            bank,
            w.number(),
            w.name,
            w.keybanks.len(),
            zones.len(),
            if w.sounds.is_none() {
                " (its sound is damaged or missing)"
            } else {
                ""
            }
        );
        let shown = if o.all {
            zones.len()
        } else {
            zones.len().min(8)
        };
        for z in &zones[..shown] {
            let k = w.keybanks[z.keybanks[0]];
            let (lo, hi) = k.keys();
            let (vlo, vhi) = k.velocities();
            let looped = match k.looping() {
                Loop::Off => "no loop".to_string(),
                Loop::Forward => format!("loop {}..{}", k.loop_start(), k.end()),
                Loop::Backward => format!("backward loop {}..{}", k.loop_start(), k.end()),
                Loop::Other(v) => format!("loop mode {v}"),
            };
            println!(
                "  {:>4}..{:<4} vel {:>3}..{:<3} root {:<4} {} {} Hz, {:.2} s, {:+.1} dB, pan {:+}, {}{}",
                key_name(lo),
                key_name(hi),
                vlo,
                vhi,
                key_name(k.root()),
                if z.keybanks.len() == 2 { "stereo" } else { "mono  " },
                k.rate(),
                if k.rate() > 0 { k.length() as f32 / k.rate() as f32 } else { 0.0 },
                k.level_db(),
                k.pan(),
                looped,
                if k.plain() { "" } else { " (compressed: can't be read yet)" },
            );
        }
        if shown < zones.len() {
            println!(
                "  ... and {} more zones (--all lists them)",
                zones.len() - shown
            );
        }
        if let Some(dir) = o.export {
            let Some(sound) = sounds.get(i).copied() else {
                continue;
            };
            export(dir, w, sound)?;
        }
    }
    Ok(())
}

/// An entry's name and what else it says: for a Performance its title is
/// its name and the entry's name its main Part's.
fn names(kind: Kind, e: &ysfc::Entry) -> (String, String) {
    let title = ysfc::text(&e.title).trim().to_string();
    if kind == Kind::Performance && !title.is_empty() {
        let part = e.label();
        let also = if part == title {
            String::new()
        } else {
            format!("Part 1: {part}")
        };
        (title, also)
    } else {
        (e.label(), title)
    }
}

/// Where an entry sits: a Performance's bank and number (bank 1 is the
/// first User bank, or the first bank of a Library file), else its number.
fn place(program: u32) -> String {
    let (mm, nn) = ((program >> 8) & 0xFF, program & 0xFF);
    if program >> 16 == 0x3F && mm >= 0x20 {
        format!("{}:{}", mm - 0x20 + 1, nn + 1)
    } else {
        (program & 0xFFFF).to_string()
    }
}

fn export(dir: &str, w: &ysfc::Waveform, sound: &[u8]) -> Result<(), String> {
    let folder = Path::new(dir).join(format!(
        "{:04} {}",
        w.number(),
        w.zone_file_name(&ysfc::wave::Zone { keybanks: vec![] })
            .trim_end_matches(".wav")
    ));
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    for z in w.zones() {
        let Some(s) = w.zone_sound(sound, &z) else {
            continue;
        };
        let file = folder.join(w.zone_file_name(&z));
        std::fs::write(&file, s.write()).map_err(|e| format!("{}: {e}", file.display()))?;
        println!("  wrote {}", file.display());
    }
    Ok(())
}

/// `openmodx make`.
pub fn make(
    out: &str,
    name: &str,
    add_to: Option<&str>,
    wavs: &[String],
    performance: bool,
) -> Result<(), String> {
    use ysfc::build::{MODX_VERSION, MONTAGE_VERSION, NO_CATEGORY};
    use ysfc::import::{spread, Take};

    let out_path = Path::new(out);
    if out_path.exists() {
        return Err(format!("{out} is there already: pick another name"));
    }
    let mut f = match add_to {
        Some(p) => {
            let raw = std::fs::read(p).map_err(|e| format!("{p}: {e}"))?;
            File::read(&raw).map_err(|e| format!("{p}: {e}"))?
        }
        None => File::new(match ysfc::instrument_of(out_path) {
            Some("MODX") => MODX_VERSION,
            Some(_) => MONTAGE_VERSION,
            None => return Err("the file should end in .X8U, .X8L, .X7U or .X7L".into()),
        }),
    };
    let mut takes = Vec::new();
    for w in wavs {
        let raw = std::fs::read(w).map_err(|e| format!("{w}: {e}"))?;
        let sound = Sound::read(&raw).map_err(|e| format!("{w}: {e}"))?;
        let file_name = Path::new(w)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        takes.push(Take::new(&file_name, sound));
    }
    spread(&mut takes);
    let mut keybanks = Vec::new();
    let mut sounds = Vec::new();
    let first = f.next_sample_number();
    for t in &takes {
        keybanks.extend(t.keybanks(first + keybanks.len() as u32));
        sounds.extend(t.sound.channels.iter().cloned());
    }
    if keybanks.len() > ysfc::build::MAX_KEYBANKS {
        return Err(format!(
            "{} keybanks (one a channel) is more than a waveform holds ({})",
            keybanks.len(),
            ysfc::build::MAX_KEYBANKS
        ));
    }
    let n = f.add_waveform(name, NO_CATEGORY, &keybanks, &sounds);
    let perf = performance.then(|| f.add_performance(name, n));
    for t in &takes {
        println!(
            "  {}: {}..{}, velocity {}..{}, root {}, {} Hz",
            t.name,
            key_name(t.keys.0),
            key_name(t.keys.1),
            t.velocities.0,
            t.velocities.1,
            key_name(t.root),
            t.sound.rate
        );
    }
    let bytes = f.write();
    File::read(&bytes).map_err(|e| format!("the new file doesn't read back: {e}"))?;
    std::fs::write(out_path, &bytes).map_err(|e| format!("{out}: {e}"))?;
    println!(
        "Made {out}: waveform User {n} \"{name}\", {} zones.",
        takes.len()
    );
    if let Some((bank, slot)) = perf {
        println!("With a Performance \"{name}\" playing it, at {bank}:{slot}.");
    }
    Ok(())
}

/// Writes a 5.0.1 copy of a 5.0.0 file.
pub fn update(old: &str, new: &str) -> Result<(), String> {
    let raw = std::fs::read(old).map_err(|e| format!("{old}: {e}"))?;
    let f = File::read(&raw).map_err(|e| format!("{old}: {e}"))?;
    let (up, report) = ysfc::update::to_5_0_1(&f).map_err(|e| format!("{old}: {e}"))?;
    let bytes = up.write();
    // It must read back as the file it is.
    File::read(&bytes).map_err(|e| format!("the updated file doesn't read back: {e}"))?;
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(new)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => {
                format!("{new} is there already: pick another name")
            }
            _ => format!("{new}: {e}"),
        })?;
    std::io::Write::write_all(&mut out, &bytes).map_err(|e| format!("{new}: {e}"))?;
    println!(
        "Made {new}: format 5.0.1, {} Performances.",
        report.performances
    );
    if !report.left_out.is_empty() {
        println!(
            "Left out: {} (their newer format isn't known yet).",
            report.left_out.join(", ")
        );
    }
    Ok(())
}
