//! What a stranger's sound can make the receiver keep (audit a2-12): measured by counting every byte
//! allocated. Each number in these packets is within its own cap (PROTOCOL 16.3).

use std::alloc::{GlobalAlloc, Layout as Block, System};
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};

use phonon_core as ic;
use ic::header::Layout;
use ic::receiver::{make_result, PartParams, Sync};
use ic::rx::{BlockParams, RxMemory};

struct Counting;
static NOW: AtomicIsize = AtomicIsize::new(0);
static MOST: AtomicIsize = AtomicIsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Block) -> *mut u8 {
        let now = NOW.fetch_add(l.size() as isize, Relaxed) + l.size() as isize;
        MOST.fetch_max(now, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Block) {
        NOW.fetch_sub(l.size() as isize, Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

fn mb(v: &AtomicIsize) -> isize {
    v.load(Relaxed) >> 20
}

/// Transmissions of 256 packets (11 s of sound at air-256qam), each packet for another object, each
/// object said to be of the largest size: 530 MB were kept after the first, 4 GB after eight.
#[test]
fn packets_that_promise_much_keep_little() {
    let mut p = BlockParams { fec: ic::ldpc::name_of("ldpc").unwrap(), depth: 1, rv: 0, contents: ic::packet::Contents::NONE, row: 0 };
    let size = p.symbol_size();
    p.contents = ic::packet::Contents { codec: ic::packet::CODEC_FILE, first: None, n: 256, rest: (256 * ic::packet::MAX_K * size) as u32 };
    let layout = Layout { mode: ic::picture::LAYOUT_FILE, width: 255, height: 0, cols: 1, rows: 1 };
    let main = PartParams { modem: "air-256qam".into(), fec: "ldpc".into(), block: p, live: false, kind: ic::header::Kind::Short };
    let anchor = Sync { start: 0, score: 1.0, freq_offset_hz: 0.0, fast_header: None, span: None, short: false };
    let mut memory = RxMemory::default();
    let before = mb(&NOW);
    for id in 1..=12u16 {
        let (st, _) = memory.state(id, Some(255), false);
        let mut st = st.lock();
        st.tag = st.new_tag();
        for obj in 0..=255u8 {
            let packet = ic::packet::build_packet(ic::packet::CODEC_FILE, id, obj, (ic::packet::MAX_K * size) as u32, 8000, &vec![obj; size]).unwrap();
            assert!(st.add_codeword(Some(&packet), 0, &p, id, 0));
        }
        let r = make_result(&mut st, &layout, id, 1, 1, &anchor, &main);
        assert!(!r.ok() && r.symbols_received == 255);
        drop(r);
        assert!(mb(&NOW) - before < 100, "{} MB kept after {id} transmissions", mb(&NOW) - before);
    }
    eprintln!("12 transmissions: {} MB kept, at most {} MB", mb(&NOW) - before, mb(&MOST) - before);
    assert!(mb(&MOST) - before < 200, "{} MB at the peak", mb(&MOST) - before);
    // the newest pictures are the ones kept
    assert!(memory.packets(12) == 256 && memory.packets(1) == 0);
}
