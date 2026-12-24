//! `openmodx`: talk to the Yamaha MODX over MIDI from Linux.

mod libfile;
mod ports;
mod relay;

use std::sync::mpsc;
use std::time::{Duration, Instant};

use clap::{Parser, Subcommand};
use modx_sysex::params;
use modx_sysex::performance::{Performance, Slot};
use modx_sysex::{hex, parse_hex, Address, Message, SysexAssembler};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Part of the MIDI port's name, to pick the MODX's port.
    #[arg(long, global = true, default_value = ports::DEFAULT_PORT)]
    port: String,
    /// The MODX's device number, 0..F (Utility > Settings > MIDI shows 1..16).
    #[arg(long, global = true, default_value = "0", value_parser = parse_device)]
    device: u8,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List the system's MIDI ports.
    Ports,
    /// Ask the MODX who it is (universal identity request).
    Identify {
        #[arg(long, default_value = "1000")]
        wait_ms: u64,
    },
    /// Read the System settings (and with --performance, the Performance
    /// playing) over and over, printing each byte that changes: for
    /// finding where a setting on the panel lives. Only reads.
    Watch {
        /// Address ranges read with parameter requests, as "ADDRESS+COUNT".
        #[arg(default_values = ["00 00 00+60", "00 05 00+22"])]
        ranges: Vec<String>,
        /// Read the whole Performance playing too, as bulk dumps.
        #[arg(long)]
        performance: bool,
        /// Time between reads.
        #[arg(long, default_value = "1500")]
        every_ms: u64,
    },
    /// Print everything the MODX sends.
    Monitor {
        /// Show clock and active sensing too.
        #[arg(long)]
        all: bool,
    },
    /// Ask for a parameter's value, or with --bulk, a bulk dump.
    Request {
        /// The address, e.g. "0E 0F 00".
        address: Address,
        #[arg(long)]
        bulk: bool,
        #[arg(long, default_value = "2000")]
        wait_ms: u64,
        /// Save the replies to this .syx file.
        #[arg(long)]
        save: Option<String>,
    },
    /// Set a parameter.
    Set {
        address: Address,
        /// The value bytes, e.g. "40" or "00 7F".
        data: String,
    },
    /// Send raw bytes, e.g. "F0 7E 7F 06 01 F7", and print the replies.
    Send {
        bytes: String,
        #[arg(long, default_value = "1000")]
        wait_ms: u64,
    },
    /// Sit between another editor and the MODX and log what they say.
    Relay {
        /// The virtual port's name, which the editor connects to.
        #[arg(long, default_value = "OpenMODX Relay")]
        name: String,
        /// Write the log here as well.
        #[arg(long)]
        log: Option<String>,
        /// Show clock and active sensing too.
        #[arg(long)]
        all: bool,
    },
    /// Read the current Performance and show its name and Parts.
    Performance {
        /// Read it from a .syx file saved earlier, not the MODX.
        #[arg(long)]
        file: Option<String>,
        /// Which Performance to read: EDIT (the one being played, the
        /// default), PRE1:1 .. PRE32:128, USER1:1 .. USER5:128,
        /// LIB1-1:1 .. LIB8-5:128 (Library
        /// 1..8, bank 1..5), GM:1 .. GM:128 or GMDRUM.
        #[arg(long, default_value = "EDIT")]
        slot: Slot,
        /// Save what the MODX sends to this .syx file.
        #[arg(long)]
        save: Option<String>,
        #[arg(long, default_value = "5000")]
        wait_ms: u64,
        /// Show every mapped parameter too.
        #[arg(long)]
        all: bool,
    },
    /// Send a Performance saved with `performance --save` back into the
    /// MODX's edit buffer. Without --yes it only checks the file and says
    /// what it would send. With --yes it saves the current edit buffer to
    /// FILE.before.syx first, sends the file, then reads the edit buffer back
    /// and compares it.
    Write {
        file: String,
        /// Where to write it: EDIT (the default) or a User slot such as
        /// USER1:12, which stores it there in place of what the slot holds.
        #[arg(long, default_value = "EDIT")]
        slot: Slot,
        /// Rename it on the way: up to 20 plain ASCII characters.
        #[arg(long)]
        name: Option<String>,
        /// Really send it: this replaces the Performance being edited.
        #[arg(long)]
        yes: bool,
        /// Milliseconds between dumps.
        #[arg(long, default_value = "20")]
        gap_ms: u64,
        #[arg(long, default_value = "5000")]
        wait_ms: u64,
    },
    /// List the Performance names in a bank: PRE1 .. PRE32, USER1 .. USER5,
    /// LIB1-1 .. LIB8-5 (Library 1..8, bank 1..5) or GM. Read only.
    List {
        bank: String,
        #[arg(long, default_value = "3000")]
        wait_ms: u64,
    },
    /// Look inside a MODX or Montage library file (.X8U, .X8L, .X8A, .X7U,
    /// .X7L, .X7A): its Performances, Live Sets, waveforms and the rest.
    /// Read only: the file is never changed.
    File {
        path: String,
        /// List everything, not just the first few of each.
        #[arg(long)]
        all: bool,
        /// Check that writing the file again gives the very same bytes.
        #[arg(long)]
        check: bool,
        /// Save every waveform's zones as WAV files in this folder.
        #[arg(long)]
        export: Option<String>,
    },
    /// Make a waveform from WAV files and save it in a new file to load on
    /// the MODX (.X8U or .X8L) or Montage (.X7U or .X7L), or with --add-to
    /// in a copy of another file. Each WAV becomes a zone: its root key
    /// comes from the WAV's own sampler data, else a note in its name
    /// ("Piano C3.wav", C3 = 60), else C3, and the keys are shared out
    /// between the roots. A Performance that plays it comes too. Never
    /// overwrites a file.
    Make {
        /// The file to make.
        out: String,
        /// The waveform's name (up to 20 characters).
        #[arg(long)]
        name: String,
        /// Put it in a copy of this file, after its own waveforms.
        #[arg(long)]
        add_to: Option<String>,
        /// Leave out the Performance that plays it (one Part, the waveform
        /// in Element 1, named like the waveform).
        #[arg(long)]
        no_performance: bool,
        /// The WAV files.
        #[arg(required = true)]
        wavs: Vec<String>,
    },
    /// Make a copy of an older MODX file (format 5.0.0) or a Montage file
    /// (format 4.0.5 or 4.0.4) in format 5.0.1, the one the MODX saves today. Its
    /// Performances, waveforms and arpeggios come along; what can't is
    /// left out, and it says so. Never overwrites a file.
    Update {
        /// The 5.0.0, 4.0.5 or 4.0.4 file.
        old: String,
        /// The file to make.
        new: String,
    },
    /// Decode a .syx file, or with --hex a relay log or hex text.
    Decode {
        file: String,
        #[arg(long)]
        hex: bool,
    },
}

fn parse_device(s: &str) -> Result<u8, String> {
    u8::from_str_radix(s.trim_start_matches("0x"), 16)
        .ok()
        .filter(|d| *d < 16)
        .ok_or_else(|| format!("a device number is 0..F: {s}"))
}

fn main() {
    let cli = Cli::parse();
    if let Err(e) = run(cli) {
        eprintln!("openmodx: {e}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> ports::Result<()> {
    match cli.command {
        Command::Ports => {
            let (ins, outs) = ports::list()?;
            println!("Inputs:");
            ins.iter().for_each(|p| println!("  {p}"));
            println!("Outputs:");
            outs.iter().for_each(|p| println!("  {p}"));
            Ok(())
        }
        Command::Identify { wait_ms } => exchange(
            &cli.port,
            &Message::identity_request(cli.device).encode(),
            wait_ms,
            None,
        ),
        Command::Monitor { all } => monitor(&cli.port, all),
        Command::Watch {
            ranges,
            performance,
            every_ms,
        } => watch(&cli.port, cli.device, &ranges, performance, every_ms),
        Command::Write {
            file,
            slot,
            name,
            yes,
            gap_ms,
            wait_ms,
        } => write(
            &cli.port,
            cli.device,
            &file,
            slot,
            name.as_deref(),
            yes,
            gap_ms,
            wait_ms,
        ),
        Command::List { bank, wait_ms } => list(&cli.port, cli.device, &bank, wait_ms),
        Command::Request {
            address,
            bulk,
            wait_ms,
            save,
        } => {
            let m = if bulk {
                Message::bulk_request(cli.device, address)
            } else {
                Message::parameter_request(cli.device, address)
            };
            exchange(&cli.port, &m.encode(), wait_ms, save.as_deref())
        }
        Command::Set { address, data } => {
            let m = Message::parameter_change(cli.device, address, parse_hex(&data)?);
            let bytes = m.encode();
            ports::connect_out("openmodx", &cli.port)?
                .send(&bytes)
                .map_err(|e| e.to_string())?;
            println!("> {}\n# {m}", hex(&bytes));
            Ok(())
        }
        Command::Send { bytes, wait_ms } => exchange(&cli.port, &parse_hex(&bytes)?, wait_ms, None),
        Command::Relay { name, log, all } => relay::run(relay::Options {
            name,
            modx_port: cli.port,
            log,
            quiet: !all,
        }),
        Command::Performance {
            file,
            slot,
            save,
            wait_ms,
            all,
        } => performance(
            &cli.port,
            cli.device,
            slot,
            file.as_deref(),
            save.as_deref(),
            wait_ms,
            all,
        ),
        Command::Decode { file, hex } => decode(&file, hex),
        Command::Update { old, new } => libfile::update(&old, &new),
        Command::Make {
            out,
            name,
            add_to,
            no_performance,
            wavs,
        } => libfile::make(&out, &name, add_to.as_deref(), &wavs, !no_performance),
        Command::File {
            path,
            all,
            check,
            export,
        } => libfile::run(libfile::Options {
            path: &path,
            all,
            check,
            export: export.as_deref(),
        }),
    }
}

fn print_message(bytes: &[u8]) {
    match Message::decode(bytes) {
        Ok(m) => println!("# {m}"),
        Err(e) => println!("# undecodable: {e}"),
    }
    println!("< {}", hex(bytes));
}

/// Listen to the MODX, in whole messages.
fn listen(
    port: &str,
) -> ports::Result<(
    midir::MidiInputConnection<SysexAssembler>,
    mpsc::Receiver<Vec<u8>>,
)> {
    let (tx, rx) = mpsc::channel();
    let conn = ports::connect_in(
        "openmodx",
        port,
        move |_, bytes, asm: &mut SysexAssembler| {
            for m in asm.push(bytes) {
                let _ = tx.send(m);
            }
        },
        SysexAssembler::new(),
    )?;
    Ok((conn, rx))
}

/// Send, then print what comes back for a while.
fn exchange(port: &str, bytes: &[u8], wait_ms: u64, save: Option<&str>) -> ports::Result<()> {
    let (_conn, rx) = listen(port)?;
    let mut out = ports::connect_out("openmodx", port)?;
    if let Ok(m) = Message::decode(bytes) {
        println!("# {m}");
    }
    println!("> {}", hex(bytes));
    out.send(bytes).map_err(|e| e.to_string())?;

    let mut saved = Vec::new();
    let deadline = Instant::now() + Duration::from_millis(wait_ms);
    let mut replies = 0;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        let Ok(msg) = rx.recv_timeout(left) else {
            break;
        };
        if matches!(msg[..], [0xF8] | [0xFE]) {
            continue;
        }
        replies += 1;
        print_message(&msg);
        if msg.first() == Some(&0xF0) {
            saved.extend_from_slice(&msg);
        }
    }
    if replies == 0 {
        eprintln!("No reply in {wait_ms} ms.");
    }
    if let Some(path) = save {
        std::fs::write(path, &saved).map_err(|e| format!("{path}: {e}"))?;
        eprintln!("Saved {} bytes to {path}.", saved.len());
    }
    Ok(())
}

/// Address ranges as "ADDRESS+COUNT", e.g. "00 00 00+60".
fn parse_ranges(ranges: &[String]) -> ports::Result<Vec<Address>> {
    let mut out = Vec::new();
    for r in ranges {
        let (a, n) = r.split_once('+').unwrap_or((r.as_str(), "1"));
        let a: Address = a.trim().parse().map_err(|e| format!("{r}: {e}"))?;
        let n: u16 = n.trim().parse().map_err(|e| format!("{r}: {e}"))?;
        for i in 0..n {
            let low = a.0[2] as u16 + i;
            if low > 0x7F {
                break;
            }
            out.push(Address::new(a.0[0], a.0[1], low as u8));
        }
    }
    Ok(out)
}

/// Each address's bytes, as last read: a parameter's by its address, a
/// bulk block's byte by the block's address and its place in it.
type Seen = std::collections::BTreeMap<([u8; 3], Option<usize>), Vec<u8>>;

fn watch(
    port: &str,
    device: u8,
    ranges: &[String],
    performance: bool,
    every_ms: u64,
) -> ports::Result<()> {
    let addresses = parse_ranges(ranges)?;
    let (_conn, rx) = listen(port)?;
    let mut out = ports::connect_out("openmodx", port)?;
    let mut seen = Seen::new();
    let mut first = true;
    eprintln!(
        "Reading {} addresses{} every {every_ms} ms. Change a setting on the MODX, wait for \
         the next read, and note what it was. Ctrl+C to stop.",
        addresses.len(),
        if performance {
            " and the Performance playing"
        } else {
            ""
        }
    );
    let started = Instant::now();
    loop {
        let mut now = Seen::new();
        let take = |msg: &[u8], now: &mut Seen| match Message::decode(msg) {
            Ok(Message::ParameterChange { address, data, .. }) => {
                now.insert((address.0, None), data);
            }
            Ok(Message::BulkDump(b)) => {
                for (i, v) in b.data.iter().enumerate() {
                    now.insert((b.address.0, Some(i)), vec![*v]);
                }
            }
            _ => {}
        };
        for a in &addresses {
            out.send(&Message::parameter_request(device, *a).encode())
                .map_err(|e| e.to_string())?;
            std::thread::sleep(Duration::from_millis(4));
        }
        if performance {
            out.send(&Message::bulk_request(device, Address::new(0x0E, 0x25, 0x00)).encode())
                .map_err(|e| e.to_string())?;
        }
        // Replies, until none come for a while.
        while let Ok(msg) =
            rx.recv_timeout(Duration::from_millis(if performance { 400 } else { 150 }))
        {
            take(&msg, &mut now);
        }
        if first {
            eprintln!("Read {} values. Watching…", now.len());
            first = false;
        } else {
            let t = started.elapsed().as_secs_f32();
            for (key, v) in &now {
                let (a, at) = key;
                let place = match at {
                    Some(i) => format!("{} byte {i}", hex(a)),
                    None => hex(a),
                };
                match seen.get(key) {
                    Some(old) if old != v => {
                        let name = modx_sysex::system::SYSTEM
                            .iter()
                            .chain(modx_sysex::system::SEQUENCER)
                            .find(|p| at.is_none() && p.address == Address(*a))
                            .map(|p| p.name)
                            .unwrap_or("");
                        println!("{t:7.1}s  {place}: {} -> {}  {name}", hex(old), hex(v));
                    }
                    None if !seen.is_empty() => {
                        println!("{t:7.1}s  {place}: (new) {}", hex(v));
                    }
                    _ => {}
                }
            }
        }
        // A missed reply isn't taken as a change.
        for (a, v) in now {
            seen.insert(a, v);
        }
        std::thread::sleep(Duration::from_millis(every_ms));
    }
}

fn monitor(port: &str, all: bool) -> ports::Result<()> {
    let (_conn, rx) = listen(port)?;
    eprintln!("Listening to {port}, Ctrl+C to stop.");
    for msg in rx {
        if !all && matches!(msg[..], [0xF8] | [0xFE]) {
            continue;
        }
        print_message(&msg);
    }
    Ok(())
}

fn decode(path: &str, text: bool) -> ports::Result<()> {
    let raw = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let mut asm = SysexAssembler::new();
    let mut messages = Vec::new();
    if text {
        let text = String::from_utf8_lossy(&raw);
        for line in text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
        {
            // A relay log line is "time direction | bytes".
            let bytes = line.rsplit('|').next().unwrap_or(line);
            messages.extend(asm.push(&parse_hex(bytes)?));
        }
    } else {
        messages = asm.push(&raw);
    }
    for m in &messages {
        print_message(m);
    }
    eprintln!("{} messages.", messages.len());
    Ok(())
}

fn dumps_of(messages: &[Vec<u8>]) -> Vec<modx_sysex::BulkDump> {
    messages
        .iter()
        .filter_map(|m| match Message::decode(m) {
            Ok(Message::BulkDump(d)) => Some(d),
            _ => None,
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn write(
    port: &str,
    device: u8,
    path: &str,
    slot: Slot,
    name: Option<&str>,
    yes: bool,
    gap_ms: u64,
    wait_ms: u64,
) -> ports::Result<()> {
    if !slot.writable() {
        return Err(format!(
            "{slot} can't be written: only EDIT and USER1:1 .. USER5:128 can"
        ));
    }
    let raw = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let dumps = dumps_of(&SysexAssembler::new().push(&raw));
    let mut sent = Performance::from_dumps(&dumps).map_err(|e| format!("{path}: {e}"))?;
    let from = sent.slot.expect("from_dumps found a header");
    let old_name = sent.name().unwrap_or_default();
    if let Some(name) = name {
        sent.set_name(name)?;
    }
    // Every block in the file's order, between this slot's header and footer.
    let order: Vec<_> = dumps.iter().map(|d| d.address).collect();
    let out_dumps = sent.dumps(device, slot, &order);
    let renamed = match name {
        Some(_) => format!(" as \"{}\"", sent.name().unwrap_or_default()),
        None => String::new(),
    };
    println!(
        "{path}: \"{old_name}\" (from {from}), {} blocks, {} Parts; to {slot}{renamed}.",
        sent.blocks.len(),
        sent.parts().len()
    );
    if !yes {
        println!("Nothing sent. Add --yes to replace what {slot} holds with it.");
        return Ok(());
    }

    let backup = format!("{path}.before.syx");
    match read_slot(port, device, slot, wait_ms) {
        Ok(before) => {
            std::fs::write(&backup, before.concat()).map_err(|e| format!("{backup}: {e}"))?;
            let old = Performance::from_dumps(&dumps_of(&before)).ok();
            eprintln!(
                "Saved what {slot} held (\"{}\") to {backup}.",
                old.and_then(|p| p.name()).unwrap_or_default()
            );
        }
        Err(e) if e == EMPTY => eprintln!("{slot} is empty: nothing to save first."),
        Err(e) => return Err(e),
    }

    let mut out = ports::connect_out("openmodx", port)?;
    for d in out_dumps {
        out.send(&Message::BulkDump(d).encode())
            .map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(gap_ms));
    }
    drop(out);
    eprintln!("Sent {} blocks; reading {slot} back.", sent.blocks.len());
    std::thread::sleep(Duration::from_millis(500));

    let back = Performance::from_dumps(&dumps_of(&read_slot(port, device, slot, wait_ms)?))
        .map_err(|e| e.to_string())?;
    let mut differ = 0;
    for (a, data) in &sent.blocks {
        match back.blocks.get(a) {
            Some(b) if b == data => {}
            Some(b) => {
                differ += 1;
                let at: Vec<_> = data
                    .iter()
                    .zip(b)
                    .enumerate()
                    .filter(|(_, (x, y))| x != y)
                    .map(|(i, (x, y))| format!("{i:02X}: {x:02X}->{y:02X}"))
                    .take(8)
                    .collect();
                println!("  {a} differs: {}", at.join(", "));
            }
            None => {
                differ += 1;
                println!("  {a} did not come back");
            }
        }
    }
    println!(
        "Read back {slot} \"{}\": {} of {} blocks the same.",
        back.name().unwrap_or_default(),
        sent.blocks.len() - differ,
        sent.blocks.len()
    );
    Ok(())
}

fn list(port: &str, device: u8, bank: &str, wait_ms: u64) -> ports::Result<()> {
    for n in 1..=128u8 {
        let slot: Slot = format!("{bank}:{n}").parse()?;
        match read_slot(port, device, slot, wait_ms) {
            Ok(m) => {
                let p = Performance::from_dumps(&dumps_of(&m)).map_err(|e| e.to_string())?;
                println!(
                    "{slot:12} {:20} {} Parts",
                    p.name().unwrap_or_default(),
                    p.parts().len()
                );
            }
            Err(e) if e == EMPTY => println!("{slot:12} (empty)"),
            Err(e) => println!("{slot:12} ({e})"),
        }
    }
    Ok(())
}

/// What `read_slot` says when nothing at all came back: the MODX
/// doesn't answer for an empty User or Library slot.
const EMPTY: &str = "the slot is empty";

/// Ask for the Performance in `slot` and wait for its footer.
fn read_slot(port: &str, device: u8, slot: Slot, wait_ms: u64) -> ports::Result<Vec<Vec<u8>>> {
    let (_conn, rx) = listen(port)?;
    let mut out = ports::connect_out("openmodx", port)?;
    let request = Message::bulk_request(device, slot.header()).encode();
    out.send(&request).map_err(|e| e.to_string())?;

    let mut got = Vec::new();
    let start = Instant::now();
    let deadline = start + Duration::from_millis(wait_ms);
    // An empty slot gets no answer at all, so don't wait the whole time
    // for its first block.
    let first = start + Duration::from_millis(wait_ms.min(1000));
    loop {
        let until = if got.is_empty() { first } else { deadline };
        let Some(left) = until.checked_duration_since(Instant::now()) else {
            break;
        };
        let Ok(msg) = rx.recv_timeout(left) else {
            break;
        };
        if let Ok(Message::BulkDump(d)) = Message::decode(&msg) {
            let end = d.address == slot.footer();
            got.push(msg);
            if end {
                return Ok(got);
            }
        }
    }
    if got.is_empty() {
        return Err(EMPTY.to_string());
    }
    Err(format!(
        "the Performance didn't arrive whole in {wait_ms} ms ({} blocks came)",
        got.len()
    ))
}

fn performance(
    port: &str,
    device: u8,
    slot: Slot,
    file: Option<&str>,
    save: Option<&str>,
    wait_ms: u64,
    all: bool,
) -> ports::Result<()> {
    let messages = match file {
        Some(path) => {
            let raw = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
            SysexAssembler::new().push(&raw)
        }
        None => read_slot(port, device, slot, wait_ms)?,
    };
    if let Some(path) = save {
        std::fs::write(path, messages.concat()).map_err(|e| format!("{path}: {e}"))?;
        eprintln!("Saved to {path}.");
    }
    let dumps: Vec<_> = messages
        .iter()
        .filter_map(|m| match Message::decode(m) {
            Ok(Message::BulkDump(d)) => Some(d),
            _ => None,
        })
        .collect();
    let p = Performance::from_dumps(&dumps).map_err(|e| e.to_string())?;
    match p.slot {
        Some(s) if s != Slot::Edit => println!("Performance {s}: {}", p.name().unwrap_or_default()),
        _ => println!("Performance: {}", p.name().unwrap_or_default()),
    }
    if all {
        for param in params::PERFORMANCE.iter().chain(params::EFFECTS) {
            if let Some(v) = p.param(param, 0) {
                println!("  {:32} {}", param.name, p.show(param, 0, v));
            }
        }
    }
    for part in p.parts() {
        println!(
            "  Part {:2}: {}",
            part + 1,
            p.part_name(part).unwrap_or_default()
        );
        if all {
            for param in params::PART
                .iter()
                .chain(params::FMX)
                .chain(params::AWM2)
                .chain(params::INSERTION)
                .chain(params::SCENE_MIXING)
            {
                if let Some(v) = p.param(param, part) {
                    println!("      {:28} {}", param.name, p.show(param, part, v));
                }
            }
        }
    }
    println!("{} blocks.", p.blocks.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_read_as_addresses() {
        let a = parse_ranges(&["00 00 3E+4".into(), "00 05 00".into()]).unwrap();
        let low: Vec<u8> = a.iter().map(|a| a.0[2]).collect();
        assert_eq!(low, vec![0x3E, 0x3F, 0x40, 0x41, 0x00]);
        assert!(parse_ranges(&["00 00+2".into()]).is_err());
    }
}
