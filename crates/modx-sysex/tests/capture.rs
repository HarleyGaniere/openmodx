//! Against the edit buffer of a real MODX, captured with `openmodx relay`
//! while it held "Init Normal (AWM2)".

use modx_sysex::performance::{Performance, EDIT_BUFFER};
use modx_sysex::{Message, SysexAssembler};

const DUMP: &[u8] = include_bytes!("data/edit-buffer.syx");

fn dumps() -> Vec<modx_sysex::BulkDump> {
    SysexAssembler::new()
        .push(DUMP)
        .iter()
        .map(|m| match Message::decode(m).unwrap() {
            Message::BulkDump(d) => d,
            other => panic!("not a bulk dump: {other}"),
        })
        .collect()
}

#[test]
fn every_block_checks_out() {
    let dumps = dumps();
    assert_eq!(dumps.len(), 130);
    assert_eq!(dumps[0].address, EDIT_BUFFER);
    for d in &dumps {
        assert!(d.checksum_ok(), "{}", d.address);
        assert!(d.byte_count_ok(), "{}", d.address);
    }
}

#[test]
fn encoding_gives_back_the_same_bytes() {
    let again: Vec<u8> = dumps()
        .into_iter()
        .flat_map(|d| Message::BulkDump(d).encode())
        .collect();
    assert_eq!(again, DUMP);
}

#[test]
fn new_dumps_match_the_units_checksums() {
    for d in dumps() {
        let made = modx_sysex::BulkDump::new(d.device, d.address, d.data.clone());
        assert_eq!(made, d);
    }
}

#[test]
fn reads_the_performance() {
    let p = Performance::from_dumps(&dumps()).unwrap();
    assert_eq!(p.name().as_deref(), Some("Init Normal (AWM2)"));
    assert_eq!(p.parts(), vec![0]);
    assert_eq!(p.part_name(0).as_deref(), Some("Init Normal (AWM2)"));
}

#[test]
fn every_general_parameter_is_in_the_dump() {
    let p = Performance::from_dumps(&dumps()).unwrap();
    for param in modx_sysex::params::PART_GENERAL {
        assert!(p.value(param.address(0)).is_some(), "{}", param.name);
    }
    let volume = modx_sysex::params::PART_GENERAL[1];
    assert_eq!(volume.name, "Volume");
}
