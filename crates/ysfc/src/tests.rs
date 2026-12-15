use super::*;
use crate::wav::Sound;
use crate::wave::{key_name, sound_item, Loop};

fn entry(name: &str, program: u32) -> Item {
    Item::Entry(Entry {
        size: 0,
        offset: 0,
        program,
        flags: [0; 6],
        id: 0,
        name: name.as_bytes().to_vec(),
        title: Vec::new(),
        extra: Vec::new(),
    })
}

/// A small MODX file with one Performance and one stereo waveform.
fn sample() -> File {
    let mut header = [0xFFu8; HEADER];
    header[..16].copy_from_slice(b"YAMAHA-YSFC\0\0\0\0\0");
    header[0x10..0x20].copy_from_slice(b"5.0.1\0\0\0\0\0\0\0\0\0\0\0");
    let mut left = Keybank::new(44100, 4, 60, 2);
    left.set_keys(0, 64);
    let mut right = left;
    right.set_pan(10);
    let mono = Keybank::new(48000, 3, 72, 1);
    let mut w = Waveform {
        name: "Gong.wav".into(),
        category: Some(256),
        program: 0x10001,
        head: [0, 0],
        keybanks: vec![left, right, mono],
        sounds: None,
    };
    w.keybanks[2].set_keys(65, 127);
    let sounds = sound_item(&[vec![1, 2, 3, 4], vec![-1, -2, -3, -4], vec![7, 8, 9]]);
    let ids = [b"EPFM", b"EWFM", b"EWIM", b"DPFM", b"DWFM", b"DWIM"];
    let mut f = File {
        header,
        catalogue: ids.iter().map(|i| **i).collect(),
        info: vec![0, 2, 1, 2, 0xFF, 0xFF],
        blocks: vec![
            Block {
                id: *b"EPFM",
                items: vec![entry("81:Seattle Cellos      ", 0x3f2000)],
            },
            Block {
                id: *b"EWFM",
                items: vec![entry("256:Gong.wav", 0x10001)],
            },
            Block {
                id: *b"EWIM",
                items: vec![entry("256:Gong.wav", 0x10001)],
            },
            Block {
                id: *b"DPFM",
                items: vec![Item::Data(vec![1, 2, 3])],
            },
            Block {
                id: *b"DWFM",
                items: vec![Item::Data(w.map())],
            },
            Block {
                id: *b"DWIM",
                items: vec![Item::Data(sounds)],
            },
        ],
    };
    f.fix_entries();
    // Through the writer once, so the header holds the sizes.
    File::read(&f.write()).unwrap()
}

#[test]
fn round_trips() {
    let f = sample();
    let bytes = f.write();
    let g = File::read(&bytes).unwrap();
    assert_eq!(g, f);
    assert_eq!(g.write(), bytes);
    assert_eq!(g.version(), "5.0.1");
    assert_eq!(g.instrument(), "MODX");
    // Entries point at their data, counted from the block's id.
    let e = g.entries(Kind::Waveform)[0].clone();
    assert_eq!(e.offset, 12);
    assert_eq!(e.size as usize, 4 + 3 * 64);
}

#[test]
fn keeps_the_catalogue_order() {
    let mut f = sample();
    f.catalogue.swap(0, 5);
    let g = File::read(&f.write()).unwrap();
    assert_eq!(g.catalogue, f.catalogue);
    assert_eq!(g.write(), f.write());
}

#[test]
fn lists_what_is_inside() {
    let f = sample();
    assert_eq!(
        f.kinds(),
        vec![Kind::Performance, Kind::Waveform, Kind::Sound]
    );
    let p = f.entries(Kind::Performance);
    assert_eq!(p[0].label(), "Seattle Cellos");
    assert_eq!(p[0].category(), Some(81));
    assert_eq!(p[0].number(), 0x2000);
}

#[test]
fn reads_waveforms() {
    let f = sample();
    let w = &f.waveforms()[0];
    assert_eq!(w.name, "Gong.wav");
    assert_eq!((w.bank(), w.number()), (1, 1));
    assert_eq!(w.zones().len(), 2);
    assert_eq!(w.zones()[0].keybanks, vec![0, 1]);
    let k = w.keybanks[0];
    assert_eq!(
        (k.keys(), k.velocities(), k.root()),
        ((0, 64), (1, 127), 60)
    );
    assert_eq!((k.rate(), k.length(), k.end()), (44100, 4, 3));
    assert_eq!(k.looping(), Loop::Off);
    assert_eq!(k.level_db(), 0.0);
    assert_eq!(w.keybanks[1].pan(), 10);
    let sound = f.data(Kind::Sound)[0];
    assert_eq!(w.samples(sound, 1).unwrap(), vec![-1, -2, -3, -4]);
    assert_eq!(w.samples(sound, 2).unwrap(), vec![7, 8, 9]);
    assert_eq!(key_name(60), "C3");
    assert_eq!(key_name(0), "C-2");
}

#[test]
fn keybank_fields() {
    let mut k = Keybank::new(44100, 1000, 60, 1);
    k.set_loop_start(123);
    assert_eq!(k.loop_start(), 123);
    assert_eq!((k.0[18], k.0[44]), (11, 7));
    k.set_level_db(-6.0);
    assert_eq!(k.level_db(), -6.0);
    k.set_coarse(-12);
    k.set_fine(5);
    assert_eq!((k.coarse(), k.fine()), (-12, 5));
    assert!(k.plain());
}

#[test]
fn damaged_sounds_are_kept() {
    let mut f = sample();
    if let Item::Data(d) = &mut f.block_mut(b"DWIM").unwrap().items[0] {
        d[4..8].copy_from_slice(&0u32.to_be_bytes());
    }
    let bytes = f.write();
    let g = File::read(&bytes).unwrap();
    assert_eq!(g.waveforms()[0].sounds, None);
    assert_eq!(g.write(), bytes);
}

#[test]
fn refuses_other_files() {
    assert!(File::read(b"RIFF....WAVE").is_err());
    let mut b = sample().write();
    b.push(0);
    assert!(File::read(&b).is_err());
}

#[test]
fn wav_round_trip() {
    let s = Sound {
        rate: 44100,
        channels: vec![vec![0, 100, -100], vec![5, 6, 7]],
        root: Some(48),
        looped: Some((1, 2)),
    };
    let t = Sound::read(&s.write()).unwrap();
    assert_eq!(t, s);
    let plain = Sound {
        root: None,
        looped: None,
        ..s
    };
    assert_eq!(Sound::read(&plain.write()).unwrap(), plain);
}

#[test]
fn builds_a_new_file() {
    use crate::build::MODX_VERSION;
    use crate::import::{spread, Take};
    let mut f = File::new(MODX_VERSION);
    let wav = |root| Sound {
        rate: 44100,
        channels: vec![vec![1, 2, 3], vec![4, 5, 6]],
        root: Some(root),
        looped: None,
    };
    let mut takes = vec![
        Take::new("Low.wav", wav(48)),
        Take::new("High.wav", wav(72)),
    ];
    spread(&mut takes);
    let mut keybanks = Vec::new();
    let mut sounds = Vec::new();
    for t in &takes {
        keybanks.extend(t.keybanks(f.next_sample_number() + keybanks.len() as u32));
        sounds.extend(t.sound.channels.clone());
    }
    assert_eq!(
        f.add_waveform("A really long waveform name", 256, &keybanks, &sounds),
        1
    );
    assert_eq!(
        f.add_waveform("Second", 256, &keybanks[..2], &sounds[..2]),
        2
    );

    let bytes = f.write();
    let g = File::read(&bytes).unwrap();
    assert_eq!(g.write(), bytes);
    assert_eq!(g.version(), "5.0.1");
    assert_eq!(g.info.len(), 81);
    let w = g.waveforms();
    assert_eq!(w.len(), 2);
    assert_eq!(w[0].name, "A really long wavefo");
    assert_eq!((w[0].bank(), w[0].number(), w[1].number()), (1, 1, 2));
    assert_eq!(w[0].zones().len(), 2);
    assert_eq!(w[0].keybanks[2].keys(), (61, 127));
    assert_eq!(
        w[0].samples(g.data(Kind::Sound)[0], 3).unwrap(),
        vec![4, 5, 6]
    );
    let ids: Vec<u32> = g
        .entries(Kind::Waveform)
        .iter()
        .chain(g.entries(Kind::Sound).iter())
        .map(|e| e.id)
        .collect();
    assert_eq!(ids, vec![10001, 10003, 10002, 10004]);
    assert_eq!(g.next_sample_number(), 5);

    let mut h = g.clone();
    h.rename_waveform(1, "Two");
    let mut k = h.waveforms()[0].keybanks.clone();
    k[0].set_root(30);
    assert!(h.set_keybanks(0, &k));
    h.remove_waveform(0);
    let h = File::read(&h.write()).unwrap();
    let w = h.waveforms();
    assert_eq!(w.len(), 1);
    assert_eq!(w[0].name, "Two");
    assert_eq!(h.data(Kind::Sound)[0].len(), 4 + 2 * (4 + 6));
    assert_eq!(h.entries(Kind::Waveform)[0].offset, 12);
}

#[test]
fn a_trimmed_sound_reads_back() {
    use crate::build::MODX_VERSION;
    use crate::wave::Keybank;
    let mut f = File::new(MODX_VERSION);
    let mut k = Keybank::new(44100, 100, 60, 1);
    k.set_start(20);
    k.set_end(59);
    let sound: Vec<i16> = (0..100).collect();
    f.add_waveform("Trim me", 256, &[k], std::slice::from_ref(&sound));
    let mut ks = vec![k];
    let mut chs = vec![sound];
    assert!(crate::shape::trim(&mut ks, &mut chs));
    assert!(f.set_waveform(0, &ks, &chs));
    let g = File::read(&f.write()).unwrap();
    let w = &g.waveforms()[0];
    assert_eq!(w.keybanks[0].length(), 40);
    assert_eq!((w.keybanks[0].start(), w.keybanks[0].end()), (0, 39));
    let sound = g.block(b"DWIM").and_then(|b| {
        b.items.iter().find_map(|i| match i {
            crate::Item::Data(d) => Some(d.clone()),
            _ => None,
        })
    });
    let s = w.samples(&sound.unwrap(), 0).unwrap();
    assert_eq!(s.first(), Some(&20));
    assert_eq!(s.last(), Some(&59));
}
