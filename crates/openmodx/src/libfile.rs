//! `openmodx file`: look inside a MODX or Montage library file.

use std::path::Path;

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
            let title = ysfc::text(&e.title);
            let at = place(e.program);
            if title.trim().is_empty() {
                println!("  {at:>7}  {}", e.label());
            } else {
                println!("  {at:>7}  {}  ({})", e.label(), title.trim());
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
