//! A man in the middle between another editor and the MODX. It opens a
//! virtual port in the ALSA sequencer; the editor (under Wine, say) is
//! pointed at that instead of the MODX, and everything it sends and gets
//! back is passed on unchanged and written down, both ways, with times.

use std::fs::File;
use std::io::Write;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use midir::os::unix::{VirtualInput, VirtualOutput};
use midir::MidiOutputConnection;
use modx_sysex::{hex, Message, SysexAssembler};

use crate::ports;

#[derive(Clone, Copy)]
enum Dir {
    ToModx,
    FromModx,
}

impl Dir {
    fn label(self) -> &'static str {
        match self {
            Dir::ToModx => "editor>modx",
            Dir::FromModx => "modx>editor",
        }
    }
}

struct Leg {
    assembler: SysexAssembler,
    out: Arc<Mutex<MidiOutputConnection>>,
    log: mpsc::Sender<(Instant, Dir, Vec<u8>)>,
    dir: Dir,
}

/// Pass whole messages on, and to the log.
fn forward(_stamp: u64, bytes: &[u8], leg: &mut Leg) {
    for msg in leg.assembler.push(bytes) {
        if let Ok(mut out) = leg.out.lock() {
            let _ = out.send(&msg);
        }
        let _ = leg.log.send((Instant::now(), leg.dir, msg));
    }
}

pub struct Options {
    pub name: String,
    pub modx_port: String,
    pub log: Option<String>,
    /// Leave out clock and active sensing.
    pub quiet: bool,
}

pub fn run(opt: Options) -> ports::Result<()> {
    let (tx, rx) = mpsc::channel();

    // The editor reads what the MODX says from our virtual output...
    let to_editor = ports::output("openmodx relay")?
        .create_virtual(&opt.name)
        .map_err(|e| format!("creating the virtual port: {e}"))?;
    let to_editor = Arc::new(Mutex::new(to_editor));
    let to_modx = Arc::new(Mutex::new(ports::connect_out(
        "openmodx relay",
        &opt.modx_port,
    )?));

    // ...and writes to our virtual input, which goes on to the MODX.
    let _from_editor = ports::input("openmodx relay")?
        .create_virtual(
            &opt.name,
            forward,
            Leg {
                assembler: SysexAssembler::new(),
                out: to_modx,
                log: tx.clone(),
                dir: Dir::ToModx,
            },
        )
        .map_err(|e| format!("creating the virtual port: {e}"))?;
    let _from_modx = ports::connect_in(
        "openmodx relay",
        &opt.modx_port,
        forward,
        Leg {
            assembler: SysexAssembler::new(),
            out: to_editor,
            log: tx.clone(),
            dir: Dir::FromModx,
        },
    )?;

    let mut file = match &opt.log {
        Some(path) => Some(File::create(path).map_err(|e| format!("{path}: {e}"))?),
        None => None,
    };

    let stop = tx;
    ctrlc::set_handler(move || {
        // An empty message from nowhere ends the loop below.
        let _ = stop.send((Instant::now(), Dir::ToModx, Vec::new()));
    })
    .map_err(|e| e.to_string())?;

    eprintln!(
        "Relaying \"{}\" <-> {}. Point the editor at \"{}\" (start it after this), Ctrl+C to stop.",
        opt.name, opt.modx_port, opt.name
    );

    let start = Instant::now();
    let mut count = 0usize;
    for (when, dir, msg) in rx {
        if msg.is_empty() {
            break;
        }
        if opt.quiet && matches!(msg[..], [0xF8] | [0xFE]) {
            continue;
        }
        count += 1;
        let t = when.duration_since(start).as_secs_f64();
        let decoded = match Message::decode(&msg) {
            Ok(m) => m.to_string(),
            Err(e) => format!("undecodable: {e}"),
        };
        // `# ` lines are for people; `openmodx decode --hex` reads the rest.
        let lines = format!("# {decoded}\n{t:10.4} {} | {}\n", dir.label(), hex(&msg));
        print!("{lines}");
        if let Some(f) = file.as_mut() {
            let _ = f.write_all(lines.as_bytes());
        }
    }
    eprintln!("{count} messages.");
    Ok(())
}
