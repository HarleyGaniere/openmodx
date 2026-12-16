//! MIDI In: what the DAW sends this plugin's track (a controller such as a
//! KeyStep, or a MIDI item) goes on to the MODX, routed channel by channel.
//!
//! The audio thread only copies each message into a ring buffer; a thread
//! of its own routes it and sends it, over its own connection to the
//! MODX's port, as the song player does.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// Where one input channel's messages go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Route {
    /// Nowhere.
    Off,
    /// On the channel they came on.
    AsPlayed,
    /// On one channel, 0..16.
    Channel(u8),
    /// To these Parts, bit p for Part p + 1: a copy on each one's channel.
    Parts(u16),
}

impl Route {
    pub const ALL_PARTS: Route = Route::Parts(0xFFFF);
}

/// The routing, kept with the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Routing {
    /// Whether anything is sent at all.
    pub on: bool,
    /// By input channel.
    pub channels: [Route; 16],
}

impl Default for Routing {
    fn default() -> Self {
        Routing {
            on: true,
            channels: [Route::AsPlayed; 16],
        }
    }
}

/// The length of a channel message with status byte `s`; 0 for any other.
fn length(s: u8) -> usize {
    match s & 0xF0 {
        0x80 | 0x90 | 0xA0 | 0xB0 | 0xE0 => 3,
        0xC0 | 0xD0 => 2,
        _ => 0,
    }
}

/// Sends `m`, a channel message, where `r` routes it.
pub fn route(r: &Routing, m: &[u8], out: &mut dyn FnMut(&[u8])) {
    let Some(&s) = m.first() else { return };
    let n = length(s);
    if !r.on || n == 0 || m.len() < n {
        return;
    }
    let mut on = |c: u8| {
        let mut b = [0u8; 3];
        b[..n].copy_from_slice(&m[..n]);
        b[0] = (s & 0xF0) | (c & 0x0F);
        out(&b[..n]);
    };
    match r.channels[(s & 0x0F) as usize] {
        Route::Off => {}
        Route::AsPlayed => on(s & 0x0F),
        Route::Channel(c) => on(c),
        Route::Parts(mask) => {
            for p in 0..16u8 {
                if mask & (1 << p) != 0 {
                    on(p);
                }
            }
        }
    }
}

/// What ends every sounding note: Sustain off and All Notes Off on every
/// channel.
fn silence(out: &mut dyn FnMut(&[u8])) {
    for c in 0..16u8 {
        out(&[0xB0 | c, 64, 0]);
        out(&[0xB0 | c, 123, 0]);
    }
}

/// Opens a connection of its own to a port.
pub type Open = Box<dyn Fn(&str) -> Result<crate::song::Out, String> + Send>;

/// The messages the audio thread hands on.
pub type Sender = rtrb::Producer<[u8; 3]>;

/// The thread that sends on to the MODX; stops when dropped.
pub struct Thru {
    stop: Arc<AtomicBool>,
}

impl Thru {
    /// Starts the thread. `port` gives the MODX's port while it's
    /// connected, `open` a connection of its own to it.
    pub fn start(
        routing: Arc<RwLock<Routing>>,
        port: Box<dyn Fn() -> Option<String> + Send>,
        open: Open,
    ) -> (Thru, Sender) {
        let (tx, mut rx) = rtrb::RingBuffer::<[u8; 3]>::new(4096);
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let _ = std::thread::Builder::new()
            .name("openmodx-midi-in".into())
            .spawn(move || {
                let mut current: Option<String> = None;
                let mut out: Option<crate::song::Out> = None;
                let mut looked: Option<Instant> = None;
                let mut last = routing.read().unwrap().clone();
                while !stopped.load(Ordering::Relaxed) {
                    if looked.is_none_or(|t| t.elapsed() >= Duration::from_millis(500)) {
                        looked = Some(Instant::now());
                        let p = port();
                        if p != current || out.is_none() {
                            out = p.as_deref().and_then(|p| open(p).ok());
                            current = p;
                        }
                    }
                    let now = routing.read().unwrap().clone();
                    if now != last {
                        // Notes held through the change would hang.
                        if let Some(o) = out.as_mut() {
                            silence(&mut |m| o(m));
                        }
                        last = now;
                    }
                    let mut any = false;
                    while let Ok(m) = rx.pop() {
                        any = true;
                        if let Some(o) = out.as_mut() {
                            route(&last, &m, &mut |b| o(b));
                        }
                    }
                    if !any {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
                if let Some(o) = out.as_mut() {
                    silence(&mut |m| o(m));
                }
            });
        (Thru { stop }, tx)
    }
}

impl Drop for Thru {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(r: &Routing, m: &[u8]) -> Vec<Vec<u8>> {
        let mut v = Vec::new();
        route(r, m, &mut |b| v.push(b.to_vec()));
        v
    }

    #[test]
    fn notes_go_where_their_channel_is_routed() {
        let mut r = Routing::default();
        assert_eq!(sent(&r, &[0x93, 60, 100]), vec![vec![0x93, 60, 100]]);
        r.channels[3] = Route::Channel(0);
        assert_eq!(sent(&r, &[0x83, 60, 0]), vec![vec![0x80, 60, 0]]);
        r.channels[3] = Route::Off;
        assert!(sent(&r, &[0x93, 60, 100]).is_empty());
        r.on = false;
        r.channels[3] = Route::AsPlayed;
        assert!(sent(&r, &[0x93, 60, 100]).is_empty());
    }

    #[test]
    fn all_parts_get_a_copy_each() {
        let mut r = Routing::default();
        r.channels[0] = Route::ALL_PARTS;
        let v = sent(&r, &[0xE0, 0, 64]);
        assert_eq!(v.len(), 16);
        assert_eq!(v[15], vec![0xEF, 0, 64]);
        r.channels[0] = Route::Parts(0b101);
        assert_eq!(sent(&r, &[0xC0, 5, 0]), vec![vec![0xC0, 5], vec![0xC2, 5]]);
    }

    #[test]
    fn only_channel_messages_are_sent() {
        let r = Routing::default();
        assert!(sent(&r, &[0xF8, 0, 0]).is_empty());
        assert!(sent(&r, &[0x90, 60]).is_empty());
        assert!(sent(&r, &[]).is_empty());
    }

    #[test]
    fn silence_ends_every_channel() {
        let mut v = Vec::new();
        silence(&mut |b| v.push(b.to_vec()));
        assert_eq!(v.len(), 32);
        assert!(v.contains(&vec![0xBF, 123, 0]));
    }
}
