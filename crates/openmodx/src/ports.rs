//! Finding the MODX among the system's MIDI ports, through `midir`
//! (the ALSA sequencer on Linux).

use midir::{
    Ignore, MidiInput, MidiInputConnection, MidiInputPort, MidiOutput, MidiOutputConnection,
    MidiOutputPort,
};

/// The port the MODX takes SysEx on. Its USB connection has three; the
/// first is the instrument itself.
pub const DEFAULT_PORT: &str = "MODX MIDI 1";

pub type Result<T> = std::result::Result<T, String>;

pub fn input(client: &str) -> Result<MidiInput> {
    let mut i = MidiInput::new(client).map_err(|e| format!("MIDI input: {e}"))?;
    // SysEx, clock and active sensing are all let through.
    i.ignore(Ignore::None);
    Ok(i)
}

pub fn output(client: &str) -> Result<MidiOutput> {
    MidiOutput::new(client).map_err(|e| format!("MIDI output: {e}"))
}

pub fn list() -> Result<(Vec<String>, Vec<String>)> {
    let i = input("openmodx")?;
    let o = output("openmodx")?;
    let ins = i
        .ports()
        .iter()
        .filter_map(|p| i.port_name(p).ok())
        .collect();
    let outs = o
        .ports()
        .iter()
        .filter_map(|p| o.port_name(p).ok())
        .collect();
    Ok((ins, outs))
}

/// The one port whose name contains `wanted`, ignoring case.
fn pick<P: Clone>(
    ports: Vec<P>,
    name: impl Fn(&P) -> Option<String>,
    wanted: &str,
    kind: &str,
) -> Result<P> {
    let w = wanted.to_lowercase();
    let named: Vec<(P, String)> = ports
        .into_iter()
        .filter_map(|p| name(&p).map(|n| (p, n)))
        .collect();
    let hits: Vec<&(P, String)> = named
        .iter()
        .filter(|(_, n)| n.to_lowercase().contains(&w))
        .collect();
    match hits[..] {
        [(p, _)] => Ok(p.clone()),
        [] => Err(format!(
            "no MIDI {kind} port matches \"{wanted}\"; there are:\n  {}",
            named
                .iter()
                .map(|(_, n)| n.as_str())
                .collect::<Vec<_>>()
                .join("\n  ")
        )),
        _ => Err(format!(
            "more than one MIDI {kind} port matches \"{wanted}\":\n  {}",
            hits.iter()
                .map(|(_, n)| n.as_str())
                .collect::<Vec<_>>()
                .join("\n  ")
        )),
    }
}

pub fn connect_out(client: &str, wanted: &str) -> Result<MidiOutputConnection> {
    let o = output(client)?;
    let port: MidiOutputPort = pick(o.ports(), |p| o.port_name(p).ok(), wanted, "output")?;
    o.connect(&port, "out")
        .map_err(|e| format!("connecting to {wanted}: {e}"))
}

pub fn connect_in<T: Send + 'static>(
    client: &str,
    wanted: &str,
    callback: impl FnMut(u64, &[u8], &mut T) + Send + 'static,
    data: T,
) -> Result<MidiInputConnection<T>> {
    let i = input(client)?;
    let port: MidiInputPort = pick(i.ports(), |p| i.port_name(p).ok(), wanted, "input")?;
    i.connect(&port, "in", callback, data)
        .map_err(|e| format!("connecting to {wanted}: {e}"))
}
