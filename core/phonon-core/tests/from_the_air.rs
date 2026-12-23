//! What anybody can send (audit of 2026-12, a2 and a3-3): transmissions our transmitter never makes,
//! with every check sum right, as sound into the live receiver. After each an honest text must
//! still be received, and nothing may panic (a panic fails the test).

use phonon_core as ic;
use ic::header::{modulate_coded, Header, Layout};
use ic::rx::Event;
use ic::stream::{Done, StreamEvent, StreamReceiver};

const FILE: Layout = Layout { mode: 3, width: 1, height: 0, cols: 1, rows: 1 };

fn signal(objects: &[&[u8]], l: Layout, codec: u8, modem: &str) -> Vec<f64> {
    let p = ic::tx::TxParams::new(modem, None, None, None).unwrap();
    let mut x = ic::tx::transmit_objects(objects, &l, codec, &p, 0, ic::tx::MORE_FRACTION).unwrap().0;
    x.extend(vec![0.0; 96_000]);
    x
}

/// The sounds one after another, in pieces of 100 ms as the apps give them: (the "newer version"
/// messages, the ends of the transmissions).
fn hear(sounds: &[Vec<f64>]) -> (Vec<String>, Vec<Done>) {
    let mut rx = StreamReceiver::new(true, false, None);
    let mut ev = vec![];
    for piece in sounds.concat().chunks(4800) {
        rx.feed(piece);
        ev.extend(rx.take_events());
    }
    rx.flush();
    ev.extend(rx.take_events());
    let newer = ev.iter().filter_map(|e| match e {
        StreamEvent::Rx(Event::Preamble { newer: Some(n), .. }) => Some(n.clone()),
        _ => None,
    }).collect();
    (newer, ev.into_iter().filter_map(|e| match e { StreamEvent::Done(d) => Some(d), _ => None }).collect())
}

const TEXT: &[u8] = b"an honest text after it";

fn honest() -> Vec<f64> {
    signal(&[&ic::filedata::wrap(TEXT, "message.txt", true, false, false)], FILE, ic::packet::CODEC_FILE, "air-16qam")
}

/// The last transmission heard is the honest text, whole.
fn text_came(done: &[Done], after: &str) {
    let r = done.last().and_then(|d| d.result.as_ref()).unwrap_or_else(|| panic!("{after}: nothing received after it"));
    let f = ic::filedata::unwrap(r.objects[&0].as_deref().unwrap_or(&[]), None);
    assert!(f.is_ok_and(|f| f.data == TEXT), "{after}: the text after it was not received");
}

/// An analog header of a picture without pixels, or of a file (audit a2-2): it stopped the receiver
/// until Stop, with an error at every piece of sound.
#[test]
fn an_analog_picture_of_no_size() {
    let modem = "air-analog";
    std::thread::scope(|s| [(0, 0, 0), (0, 16, 0), (0, 0, 16), (3, 5, 0)].map(|(mode, w, h)| s.spawn(move || {
        let (m, kind) = (ic::analog::modem(), ic::receiver::header_kind(modem));
        let header = Header { modem: modem.into(), fec: "ldpc12".into(), depth: 1, n_blocks: 1, first_block: 0, image_id: 5,
                              layout: Layout { mode, width: w, height: h, cols: 1, rows: 1 }, total_blocks: 0,
                              postamble: false, round: 0, rv: 0 };
        let (ng, kinds) = ic::analog::layout(w as usize, h as usize, true);
        let n = ic::analog::n_symbols(&m, ng.div_ceil(4).div_ceil(3) * kinds.len()).unwrap();
        let meta = ic::analog::Meta { grey: true, n_sym: n as u16, keep: 1, lam: [30; 18] };
        let mut x = vec![0.0; 12_000];
        x.extend(ic::signals::preamble(true));
        x.extend(vec![0.0; 960]);
        x.extend(ic::header::modulate(&header, kind).unwrap());
        x.extend(vec![0.0; 960]);
        x.extend(modulate_coded(&ic::analog::meta_coded(&meta), kind));
        x.extend(vec![0.0; 48_000 + (n + 3) * m.profile.symbol()]);
        let (_, done) = hear(&[x, honest()]);
        text_came(&done, &format!("layout {mode}, {w} x {h}"));
    })).map(|t| t.join().unwrap()));
}

/// Three fsk16 blocks as PROTOCOL 19.3 says, with any description: one object of 300 bytes.
fn mfsk_blocks(l: &Layout, codec: u8, body: &[u8; 300]) -> Vec<f64> {
    use ic::mfsk::{build_message, description, modulate_block, Block, BlockHeader, SYMBOL_BYTES};
    let (desc, id) = (description(l, 3), ic::packet::make_image_id(&[body]));
    let mut x = vec![0.0; 24_000];
    for (i, data) in body.chunks(SYMBOL_BYTES).enumerate() {
        let h = BlockHeader { block_no: i as u16, last: i == 2, round: 0, part: [desc[2 * i], desc[2 * i + 1]] };
        let mut symbol = data.to_vec();
        symbol.resize(SYMBOL_BYTES, 0);
        let message = build_message(&h, codec, id, 0, 300, i as u32, &symbol).unwrap();
        x.extend(modulate_block(&message, 4, Block::Long).unwrap().iter().map(|v| 0.5 * v));
    }
    x.extend(vec![0.0; 96_000]);
    x
}

/// An M-FSK description with a layout that is newer, or no layout at all: checked as a header's. A
/// grid of 0 divided by zero; layout 6 was shown as a received picture.
#[test]
fn an_mfsk_description_is_checked() {
    let picture = |mode, cols, rows| Layout { mode, width: 64, height: 48, cols, rows };
    let (webp, av1) = (ic::packet::CODEC_WEBP, ic::packet::CODEC_AV1);
    let cases = [(picture(6, 1, 1), webp, true), (picture(200, 0, 0), webp, true), (picture(1, 0, 0), webp, false),
                 (picture(0, 0, 1), webp, false), (picture(4, 1, 0), av1, false), (picture(4, 1, 9), av1, false)];
    // (each on a thread of its own: 12 s of sound per case)
    std::thread::scope(|s| {
        for (l, codec, newer) in cases {
            s.spawn(move || {
                let (said, done) = hear(&[mfsk_blocks(&l, codec, &[7; 300]), honest()]);
                let what = format!("{l:?}");
                assert_eq!(said, if newer { vec![format!("picture layout {}", l.mode)] } else { vec![] }, "{what}");
                // (a grid of 0 is one tile, as in a header: that picture is received)
                let whole = done[0].result.as_ref().is_some_and(|r| r.ok());
                assert_eq!(whole, l.mode < 3, "{what}: {}", done[0].reason);
                text_came(&done, &what);
            });
        }
    });
}

/// The number of a file's objects from one part of the description alone (its first object is too
/// long to be the whole file): 1..255, as in a header (PROTOCOL 16.3).
#[test]
fn an_mfsk_files_objects_are_checked() {
    use ic::mfsk::{description, file_layout, Description, ONE_OBJECT_MAX_LEN};
    for (n, ok) in [(0, false), (1, true), (255, true), (256, false), (65535, false)] {
        let desc = description(&Layout { width: n, ..FILE }, 0);
        let mut d = Description::default();
        assert!(d.add(1, [desc[2], desc[3]]));
        let l = file_layout(&d, Some(ONE_OBJECT_MAX_LEN + 1));
        assert_eq!(l.map(|l| l.width), ok.then_some(n), "{n} objects");
    }
}

/// A signed file of 3 bytes (audit a2-6): a panic in the look at its name.
#[test]
fn a_signed_file_cut_to_its_first_bytes() {
    for n in 1..8 {
        let blob = &[0x83, 0, 0, 0, 0, 16, 65][..n];
        assert!(ic::filedata::peek_flags(blob).is_none() && ic::filedata::preview_text(blob).is_none());
    }
    let (_, done) = hear(&[signal(&[&[0x83, 0, 0]], FILE, ic::packet::CODEC_FILE, "air-16qam"), honest()]);
    text_came(&done, "3 bytes");
}
