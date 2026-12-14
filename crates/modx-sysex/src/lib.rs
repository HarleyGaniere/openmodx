//! The MODX's System Exclusive messages, as Yamaha's "MODX Data List"
//! lays them out in its "MIDI Data Format" section:
//!
//! ```text
//! Parameter change   F0 43 1n 7F 1C 07 ah am al dd ... F7
//! Parameter request  F0 43 3n 7F 1C 07 ah am al F7
//! Bulk dump          F0 43 0n 7F 1C bh bl 07 ah am al dd ... cc F7
//! Bulk request       F0 43 2n 7F 1C 07 ah am al F7
//! Identity request   F0 7E 7F 06 01 F7   (universal, any device)
//! ```
//!
//! `n` is the device number (Utility > Settings > MIDI), `7F 1C` the
//! Montage/MODX family group and `07` the MODX's model ID. `ah am al` is
//! the parameter address and `bh bl` the bulk dump's byte count.
//!
//! Some details here come from the Montage family's conventions and still
//! have to be checked against real traffic from the MODX; each is marked
//! **Unverified** where it's used. [`BulkDump::checksum_ok`] in particular
//! accepts the checksum computed over either span Yamaha has used, and
//! [`BulkDump::checksum_span`] says which one matched, so the first real
//! dump settles it.

pub mod stream;

pub use stream::SysexAssembler;

use std::fmt;

pub const YAMAHA: u8 = 0x43;
/// The Montage/MODX family's group bytes.
pub const GROUP: [u8; 2] = [0x7F, 0x1C];
/// The MODX's model ID. **Unverified** against MODX+ firmware.
pub const MODEL_MODX: u8 = 0x07;

/// A parameter address: `ah am al`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Address(pub [u8; 3]);

impl Address {
    pub const fn new(high: u8, mid: u8, low: u8) -> Self {
        Address([high & 0x7F, mid & 0x7F, low & 0x7F])
    }

    pub fn high(self) -> u8 {
        self.0[0]
    }
    pub fn mid(self) -> u8 {
        self.0[1]
    }
    pub fn low(self) -> u8 {
        self.0[2]
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02X} {:02X} {:02X}", self.0[0], self.0[1], self.0[2])
    }
}

impl std::str::FromStr for Address {
    type Err = String;

    /// `"0E 0F 00"`, `"0E0F00"` or `"0e,0f,00"`.
    fn from_str(s: &str) -> Result<Self, String> {
        let bytes = parse_hex(s)?;
        match bytes[..] {
            [h, m, l] if h < 0x80 && m < 0x80 && l < 0x80 => Ok(Address([h, m, l])),
            [_, _, _] => Err(format!("address bytes must be 00..7F: {s}")),
            _ => Err(format!("an address is three bytes: {s}")),
        }
    }
}

/// Which span of a bulk dump the checksum covered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChecksumSpan {
    /// Byte count, model ID, address and data: everything between the
    /// group bytes and the checksum.
    CountModelAddressData,
    /// Model ID, address and data.
    ModelAddressData,
    /// Address and data only.
    AddressData,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BulkDump {
    pub device: u8,
    pub model: u8,
    /// The byte count from the header, as sent.
    pub byte_count: u16,
    pub address: Address,
    pub data: Vec<u8>,
    pub checksum: u8,
}

impl BulkDump {
    /// The span whose checksum matches, if any.
    pub fn checksum_span(&self) -> Option<ChecksumSpan> {
        let count = [
            (self.byte_count >> 7) as u8 & 0x7F,
            self.byte_count as u8 & 0x7F,
        ];
        let addr_data = sum(&self.address.0) + sum(&self.data);
        let ok = |s: u32| (s + self.checksum as u32) & 0x7F == 0;
        if ok(sum(&count) + self.model as u32 + addr_data) {
            Some(ChecksumSpan::CountModelAddressData)
        } else if ok(self.model as u32 + addr_data) {
            Some(ChecksumSpan::ModelAddressData)
        } else if ok(addr_data) {
            Some(ChecksumSpan::AddressData)
        } else {
            None
        }
    }

    pub fn checksum_ok(&self) -> bool {
        self.checksum_span().is_some()
    }

    /// A dump to send, with its count and checksum worked out over
    /// [`ChecksumSpan::CountModelAddressData`]. **Unverified:** the count
    /// is taken to cover model ID, address and data, as on the Montage.
    pub fn new(device: u8, address: Address, data: Vec<u8>) -> Self {
        let byte_count = (1 + 3 + data.len()) as u16;
        let count = [(byte_count >> 7) as u8 & 0x7F, byte_count as u8 & 0x7F];
        let s = sum(&count) + MODEL_MODX as u32 + sum(&address.0) + sum(&data);
        BulkDump {
            device,
            model: MODEL_MODX,
            byte_count,
            address,
            data,
            checksum: ((128 - (s & 0x7F)) & 0x7F) as u8,
        }
    }
}

/// Everything the MODX sends or understands, as far as decoded so far.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    ParameterChange {
        device: u8,
        model: u8,
        address: Address,
        data: Vec<u8>,
    },
    ParameterRequest {
        device: u8,
        model: u8,
        address: Address,
    },
    BulkDump(BulkDump),
    BulkRequest {
        device: u8,
        model: u8,
        address: Address,
    },
    IdentityRequest {
        device: u8,
    },
    IdentityReply {
        device: u8,
        manufacturer: Vec<u8>,
        family: [u8; 2],
        member: [u8; 2],
        version: [u8; 4],
    },
    /// SysEx from Yamaha that isn't one of the above.
    OtherYamaha(Vec<u8>),
    /// Any other SysEx.
    OtherSysex(Vec<u8>),
    /// A channel or system message, not SysEx.
    Short(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecodeError {
    Empty,
    /// SysEx without the closing F7.
    Unterminated,
    /// A data byte with the top bit set inside SysEx.
    BadDataByte {
        index: usize,
        byte: u8,
    },
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Empty => write!(f, "empty message"),
            DecodeError::Unterminated => write!(f, "SysEx without F7"),
            DecodeError::BadDataByte { index, byte } => {
                write!(f, "byte {index} is {byte:02X}, not a data byte")
            }
        }
    }
}

impl std::error::Error for DecodeError {}

impl Message {
    /// Decode one complete MIDI message.
    pub fn decode(bytes: &[u8]) -> Result<Message, DecodeError> {
        let Some(&first) = bytes.first() else {
            return Err(DecodeError::Empty);
        };
        if first != 0xF0 {
            return Ok(Message::Short(bytes.to_vec()));
        }
        if bytes.last() != Some(&0xF7) || bytes.len() < 2 {
            return Err(DecodeError::Unterminated);
        }
        let body = &bytes[1..bytes.len() - 1];
        if let Some(index) = body.iter().position(|&b| b >= 0x80) {
            return Err(DecodeError::BadDataByte {
                index: index + 1,
                byte: body[index],
            });
        }
        Ok(decode_body(body).unwrap_or_else(|| {
            if body.first() == Some(&YAMAHA) {
                Message::OtherYamaha(bytes.to_vec())
            } else {
                Message::OtherSysex(bytes.to_vec())
            }
        }))
    }

    /// The message's bytes, F0 to F7.
    pub fn encode(&self) -> Vec<u8> {
        let head =
            |kind: u8, device: u8| vec![0xF0, YAMAHA, kind | (device & 0x0F), GROUP[0], GROUP[1]];
        match self {
            Message::ParameterChange {
                device,
                model,
                address,
                data,
            } => {
                let mut m = head(0x10, *device);
                m.push(*model);
                m.extend_from_slice(&address.0);
                m.extend_from_slice(data);
                m.push(0xF7);
                m
            }
            Message::ParameterRequest {
                device,
                model,
                address,
            } => {
                let mut m = head(0x30, *device);
                m.push(*model);
                m.extend_from_slice(&address.0);
                m.push(0xF7);
                m
            }
            Message::BulkRequest {
                device,
                model,
                address,
            } => {
                let mut m = head(0x20, *device);
                m.push(*model);
                m.extend_from_slice(&address.0);
                m.push(0xF7);
                m
            }
            Message::BulkDump(d) => {
                let mut m = head(0x00, d.device);
                m.push((d.byte_count >> 7) as u8 & 0x7F);
                m.push(d.byte_count as u8 & 0x7F);
                m.push(d.model);
                m.extend_from_slice(&d.address.0);
                m.extend_from_slice(&d.data);
                m.push(d.checksum);
                m.push(0xF7);
                m
            }
            Message::IdentityRequest { device } => vec![0xF0, 0x7E, *device, 0x06, 0x01, 0xF7],
            Message::IdentityReply {
                device,
                manufacturer,
                family,
                member,
                version,
            } => {
                let mut m = vec![0xF0, 0x7E, *device, 0x06, 0x02];
                m.extend_from_slice(manufacturer);
                m.extend_from_slice(family);
                m.extend_from_slice(member);
                m.extend_from_slice(version);
                m.push(0xF7);
                m
            }
            Message::OtherYamaha(b) | Message::OtherSysex(b) | Message::Short(b) => b.clone(),
        }
    }

    pub fn parameter_change(device: u8, address: Address, data: Vec<u8>) -> Self {
        Message::ParameterChange {
            device,
            model: MODEL_MODX,
            address,
            data,
        }
    }

    pub fn parameter_request(device: u8, address: Address) -> Self {
        Message::ParameterRequest {
            device,
            model: MODEL_MODX,
            address,
        }
    }

    pub fn bulk_request(device: u8, address: Address) -> Self {
        Message::BulkRequest {
            device,
            model: MODEL_MODX,
            address,
        }
    }

    /// Ask every device on the port who it is.
    pub fn identity_request() -> Self {
        Message::IdentityRequest { device: 0x7F }
    }
}

/// The body between F0 and F7, all data bytes.
fn decode_body(body: &[u8]) -> Option<Message> {
    match body {
        [0x7E, device, 0x06, 0x01] => Some(Message::IdentityRequest { device: *device }),
        [0x7E, device, 0x06, 0x02, rest @ ..] => {
            // A one-byte manufacturer ID, or 00 and two more.
            let man_len = if rest.first() == Some(&0) { 3 } else { 1 };
            if rest.len() != man_len + 8 {
                return None;
            }
            let (manufacturer, r) = rest.split_at(man_len);
            Some(Message::IdentityReply {
                device: *device,
                manufacturer: manufacturer.to_vec(),
                family: [r[0], r[1]],
                member: [r[2], r[3]],
                version: [r[4], r[5], r[6], r[7]],
            })
        }
        [YAMAHA, status, g0, g1, rest @ ..] if [*g0, *g1] == GROUP => {
            let device = status & 0x0F;
            match (status & 0xF0, rest) {
                (0x10, [model, ah, am, al, data @ ..]) if !data.is_empty() => {
                    Some(Message::ParameterChange {
                        device,
                        model: *model,
                        address: Address([*ah, *am, *al]),
                        data: data.to_vec(),
                    })
                }
                (0x30, [model, ah, am, al]) => Some(Message::ParameterRequest {
                    device,
                    model: *model,
                    address: Address([*ah, *am, *al]),
                }),
                (0x20, [model, ah, am, al]) => Some(Message::BulkRequest {
                    device,
                    model: *model,
                    address: Address([*ah, *am, *al]),
                }),
                (0x00, [bh, bl, model, ah, am, al, data @ .., checksum]) => {
                    Some(Message::BulkDump(BulkDump {
                        device,
                        model: *model,
                        byte_count: ((*bh as u16) << 7) | *bl as u16,
                        address: Address([*ah, *am, *al]),
                        data: data.to_vec(),
                        checksum: *checksum,
                    }))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let model = |m: u8| {
            if m == MODEL_MODX {
                String::new()
            } else {
                format!(" model {m:02X}")
            }
        };
        match self {
            Message::ParameterChange {
                device,
                model: m,
                address,
                data,
            } => {
                write!(
                    f,
                    "param change   dev {device:X}{} @ {address} = {}",
                    model(*m),
                    hex(data)
                )
            }
            Message::ParameterRequest {
                device,
                model: m,
                address,
            } => {
                write!(f, "param request  dev {device:X}{} @ {address}", model(*m))
            }
            Message::BulkRequest {
                device,
                model: m,
                address,
            } => {
                write!(f, "bulk request   dev {device:X}{} @ {address}", model(*m))
            }
            Message::BulkDump(d) => {
                let check = match d.checksum_span() {
                    Some(span) => format!("checksum ok ({span:?})"),
                    None => format!("checksum BAD ({:02X})", d.checksum),
                };
                write!(
                    f,
                    "bulk dump      dev {:X}{} @ {} count {} data {} bytes, {check}: {}",
                    d.device,
                    model(d.model),
                    d.address,
                    d.byte_count,
                    d.data.len(),
                    hex(&d.data)
                )
            }
            Message::IdentityRequest { device } => write!(f, "identity request dev {device:02X}"),
            Message::IdentityReply {
                device,
                manufacturer,
                family,
                member,
                version,
            } => write!(
                f,
                "identity reply dev {device:02X} manufacturer {} family {} member {} version {}",
                hex(manufacturer),
                hex(family),
                hex(member),
                hex(version)
            ),
            Message::OtherYamaha(b) => write!(f, "yamaha (unknown) {}", hex(b)),
            Message::OtherSysex(b) => write!(f, "sysex (other)  {}", hex(b)),
            Message::Short(b) => write!(f, "midi           {}", hex(b)),
        }
    }
}

fn sum(bytes: &[u8]) -> u32 {
    bytes.iter().map(|&b| b as u32).sum()
}

/// Bytes as `F0 43 ...`.
pub fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 3);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 {
            s.push(' ');
        }
        s.push_str(&format!("{b:02X}"));
    }
    s
}

/// Hex bytes, separated by spaces or commas or not at all.
pub fn parse_hex(s: &str) -> Result<Vec<u8>, String> {
    let digits: String = s
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',')
        .collect::<String>()
        .replace("0x", "")
        .replace("0X", "");
    if !digits.len().is_multiple_of(2) {
        return Err(format!("odd number of hex digits: {s}"));
    }
    (0..digits.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&digits[i..i + 2], 16).map_err(|_| format!("not hex: {s}")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameter_change_round_trips() {
        let m = Message::parameter_change(0, Address::new(0x30, 0x00, 0x2C), vec![0x40]);
        let bytes = m.encode();
        assert_eq!(
            bytes,
            parse_hex("F0 43 10 7F 1C 07 30 00 2C 40 F7").unwrap()
        );
        assert_eq!(Message::decode(&bytes).unwrap(), m);
    }

    #[test]
    fn requests_round_trip() {
        for m in [
            Message::parameter_request(3, Address::new(0x10, 0x20, 0x30)),
            Message::bulk_request(0, Address::new(0x0E, 0x0F, 0x00)),
        ] {
            assert_eq!(Message::decode(&m.encode()).unwrap(), m);
        }
    }

    #[test]
    fn bulk_dump_checksum() {
        let d = BulkDump::new(
            0,
            Address::new(0x30, 0x00, 0x00),
            vec![0x10, 0x7F, 0x00, 0x22],
        );
        assert_eq!(d.checksum_span(), Some(ChecksumSpan::CountModelAddressData));
        let bytes = Message::BulkDump(d.clone()).encode();
        assert_eq!(
            Message::decode(&bytes).unwrap(),
            Message::BulkDump(d.clone())
        );

        let mut bad = d;
        bad.checksum ^= 1;
        assert!(!bad.checksum_ok());
    }

    #[test]
    fn identity_reply() {
        let bytes = parse_hex("F0 7E 00 06 02 43 00 41 52 06 00 00 00 7F F7").unwrap();
        match Message::decode(&bytes).unwrap() {
            Message::IdentityReply {
                manufacturer,
                family,
                member,
                ..
            } => {
                assert_eq!(manufacturer, vec![0x43]);
                assert_eq!(family, [0x00, 0x41]);
                assert_eq!(member, [0x52, 0x06]);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(Message::decode(&bytes).unwrap().encode(), bytes);
    }

    #[test]
    fn rejects_bad_bytes() {
        assert_eq!(
            Message::decode(&[0xF0, 0x43, 0x10]),
            Err(DecodeError::Unterminated)
        );
        assert!(matches!(
            Message::decode(&[0xF0, 0x43, 0x90, 0xF7]),
            Err(DecodeError::BadDataByte { .. })
        ));
        assert_eq!(
            Message::decode(&[0x90, 0x3C, 0x64]).unwrap(),
            Message::Short(vec![0x90, 0x3C, 0x64])
        );
    }

    #[test]
    fn addresses_parse() {
        assert_eq!(
            "0E 0F 00".parse::<Address>().unwrap(),
            Address::new(0x0E, 0x0F, 0)
        );
        assert_eq!(
            "0e0f00".parse::<Address>().unwrap(),
            Address::new(0x0E, 0x0F, 0)
        );
        assert!("0E 0F".parse::<Address>().is_err());
        assert!("80 00 00".parse::<Address>().is_err());
    }
}
