//! Turning a byte stream into whole messages. ALSA can hand a long SysEx
//! over in pieces, and a `.syx` file is many messages back to back.

/// Collects bytes and returns each message once it's complete. Real-time
/// bytes (F8..FF) are returned at once, even from inside a SysEx.
#[derive(Default)]
pub struct SysexAssembler {
    current: Vec<u8>,
    in_sysex: bool,
    running_status: Option<u8>,
}

impl SysexAssembler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed bytes; complete messages come back in order.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for &b in bytes {
            self.push_byte(b, &mut out);
        }
        out
    }

    /// Whether a SysEx has started and not yet ended.
    pub fn pending(&self) -> bool {
        self.in_sysex
    }

    fn push_byte(&mut self, b: u8, out: &mut Vec<Vec<u8>>) {
        if b >= 0xF8 {
            out.push(vec![b]);
            return;
        }
        if self.in_sysex {
            if b == 0xF7 {
                self.current.push(b);
                out.push(std::mem::take(&mut self.current));
                self.in_sysex = false;
                return;
            }
            if b < 0x80 {
                self.current.push(b);
                return;
            }
            // A status byte cuts the SysEx short: it's dropped.
            self.current.clear();
            self.in_sysex = false;
        }
        if b == 0xF0 {
            self.current = vec![b];
            self.in_sysex = true;
            self.running_status = None;
            return;
        }
        if b >= 0x80 {
            self.current = vec![b];
            self.running_status = if b < 0xF0 { Some(b) } else { None };
        } else if self.current.is_empty() {
            match self.running_status {
                Some(s) => self.current = vec![s, b],
                None => return, // a stray data byte
            }
        } else {
            self.current.push(b);
        }
        if self.current.len() >= short_len(self.current[0]) {
            out.push(std::mem::take(&mut self.current));
        }
    }
}

/// The length of a channel or system common message from its status.
fn short_len(status: u8) -> usize {
    match status {
        0x80..=0xBF | 0xE0..=0xEF | 0xF2 => 3,
        0xC0..=0xDF | 0xF1 | 0xF3 => 2,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_split_sysex() {
        let mut a = SysexAssembler::new();
        assert!(a.push(&[0xF0, 0x43, 0x10]).is_empty());
        assert!(a.pending());
        assert_eq!(a.push(&[0xF8]), vec![vec![0xF8]]);
        assert_eq!(
            a.push(&[0x7F, 0xF7, 0x90, 0x3C]),
            vec![vec![0xF0, 0x43, 0x10, 0x7F, 0xF7]]
        );
        assert_eq!(
            a.push(&[0x64, 0x3E, 0x00]),
            vec![vec![0x90, 0x3C, 0x64], vec![0x90, 0x3E, 0x00]]
        );
    }

    #[test]
    fn splits_a_syx_file() {
        let mut a = SysexAssembler::new();
        let out = a.push(&[0xF0, 0x01, 0xF7, 0xF0, 0x02, 0x03, 0xF7]);
        assert_eq!(
            out,
            vec![vec![0xF0, 0x01, 0xF7], vec![0xF0, 0x02, 0x03, 0xF7]]
        );
    }
}
