//! Which packets belong together, and when a picture is whole (PROTOCOL 8, DECISIONS D7).
//!
//! The receiver keeps the packets of an unfinished picture under its image_id, so the next
//! transmission of the same picture adds to them. Not everything that comes under one image_id
//! fits together: a repeat with another FEC cuts the same object into symbols of another
//! size, a file may be cut into other objects, and a stranger's transmission can carry the
//! same 16 bits. Hence:
//!
//!   sets       the packets of an object are kept in sets (same codec, object length, symbol
//!              size: rx::ObjectState). A packet goes into its own set and never deletes or
//!              changes another one. The set in FRONT (RxState::objects) is the one this
//!              transmission feeds; the rest wait beside it (RxState::others)
//!   whole      every object of the header's layout is solved AND the CRC-32 of the objects
//!              joined, & 0xFFFF, is the image_id. Else the picture is not complete and not
//!              forgotten, and the next repeat is heard
//!   joining    sets of one object with other symbol sizes are the same bytes: the source
//!              symbols one knows fill the holes of another. Valid only through the check
//!   a failed   some packets are wrong. This transmission's packets alone are tried first, so a
//!   check      clean repeat always completes, whatever was kept before it; at the end of a
//!              transmission also each heard segment left out in turn, the smallest first
//!
//! The usual case (one set of each object, all of it right) costs one CRC over the finished
//! picture. The rest runs only after a failed check or when a join may succeed, and again only
//! with 5 % more packets.

use crate::crc::crc32_update;
use crate::packet::Packet;
use crate::rx::{Event, MemoryNote, ObjectState, RxState};

/// Sets kept beside the front one, per object: the three LDPC rates and M-FSK's own symbol
/// size are four ways to cut one object.
const MAX_BESIDE: usize = 3;
/// Combinations of solved sets compared with the image_id in one search. Each is a chance of
/// 1 in 65 536 to pass by accident, so they are few; honest receptions need one to three.
const MAX_TRIES: usize = 64;
/// Segments left out, one at a time, at the end of a transmission.
const MAX_LEFT_OUT: usize = 8;

/// Where a solved object comes from.
#[derive(Clone)]
enum Place {
    Front,
    /// this index of RxState::others
    Beside(usize),
    /// put together for the search: a set without some packets, or several sets joined
    Built(Box<ObjectState>),
}

/// One solved version of an object.
struct Solved {
    place: Place,
    data: Vec<u8>,
}

impl ObjectState {
    /// How much of the object this set has: 1 = all of it.
    fn share(&self) -> f64 {
        self.decoder.rank() as f64 / self.k() as f64
    }

    /// `crc` continued over the object's bytes (a solved set).
    fn crc(&self, mut crc: u32) -> u32 {
        let mut left = self.first.obj_len as usize;
        for s in self.solved.iter().flat_map(|(source, _)| source) {
            let n = s.len().min(left); // (the last symbol is padded)
            crc = crc32_update(crc, &s[..n]);
            left -= n;
        }
        crc
    }

    /// This set with only the packets whose segment `keep` accepts; of a number heard with two
    /// contents the first one accepted.
    fn only(&self, keep: &dyn Fn(u32) -> bool) -> Option<ObjectState> {
        let mut o = ObjectState::new(self.first.clone(), self.symbol_size)?;
        let own = self.decoder.symbols().iter().map(|(&e, d)| (e, self.tags.get(&e).copied().unwrap_or(0), d));
        for (esi, tag, d) in own.chain(self.alts.iter().map(|(&e, (t, d))| (e, *t, d))) {
            if keep(tag) {
                o.put(esi, d, tag);
            }
        }
        o.try_solve();
        Some(o)
    }

    /// The same bytes, cut into symbols of another size?
    fn same_object(&self, other: &ObjectState) -> bool {
        self.first.codec == other.first.codec && self.first.obj_len == other.first.obj_len
    }

    /// This set and the source symbols that `others` (sets of the same object) know in full,
    /// solved; None: not enough together.
    fn joined(&self, others: &[&ObjectState]) -> Option<ObjectState> {
        let (k, size, len) = (self.k(), self.symbol_size, self.first.obj_len as usize);
        let mut j = self.clone();
        j.solved = None;
        for o in others {
            let (data, known) = o.masked(false);
            for i in 0..k {
                let (a, b) = (i * size, ((i + 1) * size).min(len));
                if a < b && !self.decoder.symbols().contains_key(&(i as u16)) && known[a..b].iter().all(|&x| x) {
                    j.decoder.add(i as u16, &data[a..b]);
                }
            }
        }
        j.try_solve().then_some(j)
    }
}

impl RxState {
    /// Every set kept, with its object's number, the front ones first.
    pub(crate) fn sets(&self) -> impl Iterator<Item = (u8, &ObjectState)> {
        self.objects.iter().map(|(&o, s)| (o, s)).chain(self.others.iter().map(|(o, s)| (*o, s)))
    }

    /// A number for the next segment heard: its packets remember it, so that a segment that
    /// turns out wrong can be left out.
    pub fn new_tag(&mut self) -> u32 {
        self.n_tags += 1;
        self.n_tags
    }

    /// Another transmission of the picture begins in the same recording (the batch receiver;
    /// between recordings RxMemory::state does it): what came until now is "before".
    pub fn next_transmission(&mut self) {
        self.tx_from = self.n_tags + 1;
        self.objects.values_mut().chain(self.others.iter_mut().map(|(_, o)| o)).for_each(|o| o.heard = 0);
    }

    /// The layout is known: `n` objects. Sets of objects it does not have (a file cut
    /// otherwise by an earlier transmission) wait beside, and an object with nothing in front
    /// gets its fullest set there.
    pub fn begin(&mut self, n: usize) {
        if self.expect == Some(n) {
            return;
        }
        self.expect = Some(n);
        let beyond: Vec<u8> = self.objects.keys().copied().filter(|&o| o as usize >= n).collect();
        for o in beyond {
            let set = self.objects.remove(&o).expect("listed");
            self.others.push((o, set));
        }
        for o in 0..n.min(256) {
            if self.objects.contains_key(&(o as u8)) {
                continue;
            }
            if let Some(i) = self.fullest_beside(o as u8) {
                let (o, set) = self.others.remove(i);
                self.objects.insert(o, set);
            }
        }
        // solved before the layout was known (M-FSK), so nobody was told
        if self.listening {
            for o in self.objects.iter().filter(|(_, s)| s.complete()).map(|(&o, _)| o).collect::<Vec<_>>() {
                if self.reported.len() + 1 < n {
                    self.tell(o);
                }
            }
        }
    }

    /// What the front sets have (of object `only`): the "memory" event's contents.
    pub(crate) fn fronts(&self, only: Option<u8>) -> MemoryNote {
        let fronts = || self.objects.iter().filter(move |(&o, _)| only.is_none_or(|x| x == o));
        let known: Vec<(u8, u16)> = fronts().flat_map(|(&o, s)| s.decoder.symbols().keys().map(move |&e| (o, e))).collect();
        MemoryNote { packets: known.len(), known, k: fronts().map(|(&o, s)| (o, s.k())).collect() }
    }

    fn fullest_beside(&self, obj: u8) -> Option<usize> {
        self.others.iter().enumerate().filter(|(_, (o, _))| *o == obj)
            .max_by(|a, b| a.1.1.share().total_cmp(&b.1.1.share())).map(|(i, _)| i)
    }

    /// Makes sure the packet's own set exists. It comes to the front once this transmission
    /// has fed it more than the one there: at once after a repeat with another FEC began, not
    /// for a stray packet in the middle. false: no such object can be (K over the limit).
    pub(crate) fn own_set(&mut self, pkt: &Packet, symbol_size: usize) -> bool {
        let obj = pkt.obj;
        let fits = |o: &ObjectState| o.fits(pkt.codec, pkt.obj_len, symbol_size);
        if self.objects.get(&obj).is_some_and(fits) {
            return true;
        }
        let i = match self.others.iter().position(|(o, s)| *o == obj && fits(s)) {
            Some(i) => i,
            None => {
                let Some(set) = ObjectState::new(pkt.clone(), symbol_size) else { return false };
                self.others.push((obj, set));
                self.drop_smallest(obj);
                self.others.len() - 1
            }
        };
        let in_layout = self.expect.is_none_or(|n| (obj as usize) < n);
        let front = self.objects.get(&obj).map(|o| o.heard);
        if in_layout && front.is_none_or(|h| self.others[i].1.heard + 1 > h) {
            self.to_front(i);
        }
        true
    }

    /// Over MAX_BESIDE sets of this object: the one with the fewest packets goes, never the
    /// newest (else a new set could never grow).
    fn drop_smallest(&mut self, obj: u8) {
        while self.others.iter().filter(|(o, _)| *o == obj).count() > MAX_BESIDE {
            let older = &self.others[..self.others.len() - 1];
            let Some((i, _)) = older.iter().enumerate().filter(|(_, (o, _))| *o == obj)
                .min_by_key(|(_, (_, s))| s.decoder.n_received()) else { return };
            self.others.remove(i);
        }
    }

    /// Set number `i` of `others` changes places with its object's front one. The displays
    /// count the front set: they are told what it has (Event::Memory of this object).
    fn to_front(&mut self, i: usize) {
        let (obj, set) = self.others.remove(i);
        let new = set.decoder.n_received() == 0;
        let image_id = set.first.image_id;
        let old = self.objects.insert(obj, set);
        self.reported.remove(&obj);
        if self.listening && (old.is_some() || !new) {
            let note = self.fronts(Some(obj));
            self.events.push(Event::Memory { image_id, note });
        }
        if let Some(old) = old {
            self.others.push((obj, old));
        }
    }

    /// The whole picture is here (the module's comment): asked after every piece of audio.
    /// true: `objects` holds exactly its objects, each solved.
    pub fn all_complete(&mut self, n_objects: usize) -> bool {
        self.check(n_objects, false)
    }

    /// The same at the end of a transmission, trying everything. Not whole: the fullest set of
    /// each object comes to the front, for the result.
    pub fn settle(&mut self, n_objects: usize) -> bool {
        if self.check(n_objects, true) {
            return true;
        }
        for o in 0..n_objects.min(256) {
            let Some(front) = self.objects.get(&(o as u8)).map(|s| s.share()) else { continue };
            if let Some(i) = self.fullest_beside(o as u8).filter(|&i| self.others[i].1.share() > front) {
                self.to_front(i);
            }
        }
        false
    }

    fn check(&mut self, n: usize, last: bool) -> bool {
        if n == 0 || n > 256 {
            return false; // (an object's number is one byte)
        }
        for o in 0..n as u8 {
            // (nearly every call ends here: something is still missing)
            let Some(front) = self.objects.get_mut(&o) else { return false };
            let mut solved = front.try_solve();
            for (_, s) in self.others.iter_mut().filter(|(m, _)| *m == o) {
                solved |= s.try_solve();
            }
            if !solved && !self.may_join(o) {
                return false;
            }
        }
        let id = self.objects[&0].first.image_id;
        // the usual case: the front sets are the picture
        if self.front_failed != Some(self.version) && (0..n as u8).all(|o| self.objects[&o].complete()) {
            let crc = (0..n as u8).fold(0, |crc, o| self.objects[&o].crc(crc));
            if self.unchecked || (crc & 0xFFFF) as u16 == id {
                self.tell_all();
                return true;
            }
            self.front_failed = Some(self.version);
        }
        let due = match self.search_failed {
            None => true,
            Some((v, thorough)) if last => v != self.version || !thorough,
            Some((v, _)) => self.version >= v + (self.packets() as u64 / 20).max(8),
        };
        if !due || self.unchecked {
            return false;
        }
        match self.search(n, id, last) {
            Some(places) => {
                self.accept(places);
                true
            }
            None => {
                self.search_failed = Some((self.version, last));
                false
            }
        }
    }

    /// The sets that together are the picture, one place per object; None: no such.
    fn search(&self, n: usize, id: u16, last: bool) -> Option<Vec<Place>> {
        let mut tries = MAX_TRIES;
        let all: Vec<Vec<Solved>> = (0..n).map(|o| self.solved(o as u8, None)).collect();
        if let Some(p) = matching(&all.iter().map(|v| v.as_slice()).collect::<Vec<_>>(), id, &mut tries) {
            return Some(p);
        }
        // some packets are wrong: this transmission alone (nothing kept before it counts)
        let from = self.tx_from;
        if self.sets().any(|(_, s)| s.tags.values().any(|&t| t < from)) {
            let alone: Vec<Vec<Solved>> = (0..n).map(|o| self.solved(o as u8, Some(&|t| t >= from))).collect();
            if let Some(p) = matching(&alone.iter().map(|v| v.as_slice()).collect::<Vec<_>>(), id, &mut tries) {
                return Some(p);
            }
        }
        if !last {
            return None; // (the rest takes longer: only once a transmission)
        }
        // ... then everything but one segment, those that brought the fewest packets first
        let mut packets = std::collections::BTreeMap::<u32, usize>::new();
        for (_, s) in self.sets() {
            s.tags.values().for_each(|&t| *packets.entry(t).or_default() += 1);
        }
        let mut order: Vec<(usize, u32)> = packets.into_iter().map(|(tag, count)| (count, tag)).collect();
        order.sort_unstable();
        for &(_, left_out) in order.iter().take(MAX_LEFT_OUT) {
            // (only the objects this segment brought something of are solved again)
            let again: Vec<Option<Vec<Solved>>> = (0..n as u16).map(|o| {
                let touched = self.sets().any(|(m, s)| m as u16 == o && s.tags.values().any(|&t| t == left_out));
                touched.then(|| self.solved(o as u8, Some(&|t| t != left_out)))
            }).collect();
            let ways: Vec<&[Solved]> = again.iter().zip(&all).map(|(a, b)| a.as_ref().unwrap_or(b).as_slice()).collect();
            if let Some(p) = matching(&ways, id, &mut tries) {
                return Some(p);
            }
        }
        None
    }

    /// The solved versions of one object (equal bytes once) from the packets whose segment
    /// `keep` accepts; none by itself: one joined from several sets, if they are enough.
    fn solved(&self, obj: u8, keep: Option<&dyn Fn(u32) -> bool>) -> Vec<Solved> {
        let front = self.objects.get(&obj).map(|s| (Place::Front, s));
        let beside = self.others.iter().enumerate().filter(|(_, (o, _))| *o == obj).map(|(i, (_, s))| (Place::Beside(i), s));
        let kept: Vec<(Place, &ObjectState)> = front.into_iter().chain(beside).collect();
        let built: Vec<ObjectState> = keep.map_or(vec![], |keep| kept.iter().filter_map(|(_, s)| s.only(keep)).collect());
        // (a built set is moved into its place only once it is solved)
        let sets: Vec<(Option<Place>, &ObjectState)> = match keep {
            None => kept.into_iter().map(|(p, s)| (Some(p), s)).collect(),
            Some(_) => built.iter().map(|s| (None, s)).collect(),
        };
        let mut out: Vec<Solved> = vec![];
        for (place, s) in &sets {
            let Some(data) = s.data() else { continue };
            if out.iter().all(|x| x.data != data) {
                let place = place.clone().unwrap_or_else(|| Place::Built(Box::new((*s).clone())));
                out.push(Solved { place, data });
            }
        }
        if out.is_empty() {
            for (i, (_, s)) in sets.iter().enumerate() {
                let rest: Vec<&ObjectState> = sets.iter().enumerate().filter(|(j, (_, t))| *j != i && s.same_object(t))
                    .map(|(_, (_, t))| *t).collect();
                if rest.is_empty() {
                    continue;
                }
                if let Some((j, data)) = s.joined(&rest).and_then(|j| j.data().map(|d| (j, d))) {
                    out.push(Solved { place: Place::Built(Box::new(j)), data });
                    break;
                }
            }
        }
        out
    }

    /// Whether the sets of this object may be enough together (a bound, cheap to ask).
    fn may_join(&self, obj: u8) -> bool {
        let sets: Vec<&ObjectState> = self.sets().filter(|(o, _)| *o == obj).map(|(_, s)| s).collect();
        sets.len() > 1 && sets.iter().any(|a| {
            let same: Vec<f64> = sets.iter().filter(|b| a.same_object(b)).map(|b| b.share()).collect();
            same.len() > 1 && same.iter().sum::<f64>() >= 1.0
        })
    }

    /// The picture is whole: these are its objects. The other sets are not needed any more.
    fn accept(&mut self, places: Vec<Place>) {
        let mut others: Vec<Option<ObjectState>> = std::mem::take(&mut self.others).into_iter().map(|(_, s)| Some(s)).collect();
        for (o, place) in places.into_iter().enumerate() {
            let set = match place {
                Place::Front => continue,
                Place::Beside(i) => others[i].take().expect("a set belongs to one object"),
                Place::Built(s) => *s,
            };
            self.objects.insert(o as u8, set);
        }
        self.tell_all();
    }

    fn tell_all(&mut self) {
        if self.listening {
            let expect = self.expect.unwrap_or(256);
            for o in self.objects.keys().copied().filter(|&o| (o as usize) < expect).collect::<Vec<_>>() {
                self.tell(o);
            }
        }
    }

    /// The "object" event, once per object and transmission.
    fn tell(&mut self, obj: u8) {
        if let Some(data) = self.objects.get(&obj).and_then(|s| s.data()) {
            if self.reported.insert(obj) {
                self.events.push(Event::Object { obj, data });
            }
        }
    }
}

/// The first combination (one version of every object) whose joined bytes give the image_id.
fn matching(ways: &[&[Solved]], id: u16, tries: &mut usize) -> Option<Vec<Place>> {
    if ways.iter().any(|v| v.is_empty()) {
        return None;
    }
    let combinations = ways.iter().fold(1usize, |n, v| n.saturating_mul(v.len()));
    for c in 0..combinations {
        *tries = tries.checked_sub(1)?;
        // c written with one digit per object: which of its versions is taken
        let mut rest = c;
        let pick: Vec<&Solved> = ways.iter().map(|v| {
            let s = &v[rest % v.len()];
            rest /= v.len();
            s
        }).collect();
        if (pick.iter().fold(0, |crc, s| crc32_update(crc, &s.data)) & 0xFFFF) as u16 == id {
            return Some(pick.into_iter().map(|s| s.place.clone()).collect());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::Rng;
    use crate::fountain::{encode_symbol, split_source};
    use crate::packet::{build_packet, make_image_id, CODEC_FILE, CODEC_WEBP};
    use crate::rx::{BlockParams, RxMemory, SharedState};

    /// ... of a transmission of `n` objects cut evenly from `len` bytes.
    fn params(fec: &str, codec: u8, n: usize, len: usize) -> BlockParams {
        BlockParams { fec: crate::ldpc::name_of(fec).unwrap(), depth: 1, rv: 0,
                      contents: crate::packet::Contents { codec, first: None, n: n as u16, rest: len as u32 }, row: 0 }
    }

    fn noise(n: usize, seed: u64) -> Vec<u8> {
        let mut r = Rng::new(seed);
        (0..n).map(|_| (r.uniform() * 256.0) as u8).collect()
    }

    /// The packets `share` (of each object's K source symbols, from .. to; past 1 = repair) of
    /// `objects` sent with `fec`, 8 to a segment.
    fn hear(st: &SharedState, objects: &[&[u8]], codec: u8, fec: &str, share: std::ops::Range<f64>) {
        let p = params(fec, codec, objects.len(), objects.iter().map(|o| o.len()).sum());
        let id = make_image_id(objects);
        let mut s = st.lock();
        for (o, data) in objects.iter().enumerate() {
            let src = split_source(data, p.symbol_size());
            let at = |x: f64| (x * src.len() as f64).round() as u32;
            for esi in at(share.start)..at(share.end) {
                if esi % 8 == 0 || esi == at(share.start) {
                    s.tag = s.new_tag();
                }
                let pkt = build_packet(codec, id, o as u8, data.len() as u32, esi, &encode_symbol(&src, id, esi as u16)).unwrap();
                assert!(s.add_codeword(Some(&pkt), 0, &p, id, 0));
            }
        }
    }

    /// A segment of a stranger's packets under this image_id: wrong bytes, `len` long object.
    fn stranger(st: &SharedState, id: u16, codec: u8, fec: &str, len: usize, esis: impl Iterator<Item = u32>, seed: u64) {
        let p = params(fec, codec, 1, len);
        let mut s = st.lock();
        s.tag = s.new_tag();
        for esi in esis {
            let pkt = build_packet(codec, id, 0, len as u32, esi, &noise(p.symbol_size(), seed + esi as u64)).unwrap();
            assert!(s.add_codeword(Some(&pkt), 0, &p, id, 0));
        }
    }

    fn got(st: &SharedState) -> Vec<u8> {
        st.lock().objects.values().flat_map(|o| o.data().expect("solved")).collect()
    }

    /// The daily case (audit a3-R2): the first try failed, the sender takes a stronger code.
    /// Its first packet used to delete everything kept.
    #[test]
    fn a_repeat_with_another_code_keeps_what_was_heard() {
        let pic = noise(20_000, 1);
        let id = make_image_id(&[&pic]);
        let mut mem = RxMemory::default();
        let (st, _) = mem.state(id, Some(1), true);
        hear(&st, &[&pic], CODEC_WEBP, "ldpc23", 0.0..0.6);
        assert!(!st.lock().settle(1));
        let kept = mem.packets(id);
        let (st, note) = mem.state(id, Some(1), true);
        assert_eq!(note.unwrap().packets, kept);
        hear(&st, &[&pic], CODEC_WEBP, "ldpc12", 0.0..0.1);
        assert!(!st.lock().settle(1));
        assert!(mem.packets(id) > kept, "a packet of another code deleted the kept ones");
        // the first code again, its other end: both hearings of it together are enough
        let (st, note) = mem.state(id, Some(1), true);
        assert!(note.unwrap().packets > kept, "the words \"N packets kept\"");
        hear(&st, &[&pic], CODEC_WEBP, "ldpc23", 0.6..1.0);
        assert!(st.lock().all_complete(1));
        assert_eq!(got(&st), pic);
    }

    /// Two hearings with two codes, neither enough: the source symbols of one fill the other's
    /// holes, though their symbols have different sizes.
    #[test]
    fn two_codes_together_are_a_picture() {
        let pic = noise(20_000, 2);
        let mut mem = RxMemory::default();
        for (fec, share) in [("ldpc23", 0.0..0.6), ("ldpc12", 0.55..1.0)] {
            let (st, _) = mem.state(make_image_id(&[&pic]), Some(1), true);
            hear(&st, &[&pic], CODEC_WEBP, fec, share);
            if st.lock().settle(1) {
                assert_eq!((fec, got(&st)), ("ldpc12", pic));
                return;
            }
        }
        panic!("not complete");
    }

    /// A stranger's packets under the same 16 bits (audit a2-5), of another length or of the
    /// same: the picture completes right at the end of its transmission, never wrong.
    #[test]
    fn a_strangers_packets_neither_delete_nor_spoil() {
        let pic = noise(20_000, 3);
        let id = make_image_id(&[&pic]);
        for len in [19_000, 20_000] {
            let st = SharedState::default();
            hear(&st, &[&pic], CODEC_WEBP, "ldpc23", 0.0..0.5);
            stranger(&st, id, CODEC_WEBP, "ldpc23", len, [3, 100, 60_000].into_iter(), 50);
            for i in 5..12 {
                hear(&st, &[&pic], CODEC_WEBP, "ldpc23", i as f64 / 10.0..(i + 1) as f64 / 10.0);
                if st.lock().all_complete(1) {
                    assert_eq!(got(&st), pic, "length {len}: complete and wrong");
                }
            }
            assert!(st.lock().settle(1), "length {len}: not complete");
            assert_eq!(got(&st), pic);
        }
    }

    /// Any number of wrong packets kept from before, more than leaving one segment out can cure:
    /// a clean repeat completes by itself.
    #[test]
    fn a_clean_repeat_completes_whatever_was_kept() {
        let pic = noise(20_000, 4);
        let id = make_image_id(&[&pic]);
        let mut mem = RxMemory::default();
        let (st, _) = mem.state(id, Some(1), true);
        hear(&st, &[&pic], CODEC_WEBP, "ldpc23", 0.0..0.3);
        for i in 0..12 {
            stranger(&st, id, CODEC_WEBP, "ldpc23", pic.len(), (0..200).filter(|e| e % 12 == i), 1000);
        }
        assert!(!st.lock().settle(1), "wrong bytes passed for the picture");
        let (st, _) = mem.state(id, Some(1), true);
        hear(&st, &[&pic], CODEC_WEBP, "ldpc23", 0.0..1.1);
        assert!(st.lock().settle(1));
        assert_eq!(got(&st), pic);
    }

    /// A file sent again with another code is cut into other objects (audit a2-R1): the objects
    /// kept from the first cut must not pass for the whole of the second.
    #[test]
    fn a_file_cut_anew_is_not_complete_from_its_old_objects() {
        let file = noise(30_000, 5);
        let (three, two): (Vec<&[u8]>, Vec<&[u8]>) = (file.chunks(10_000).collect(), file.chunks(15_000).collect());
        let id = make_image_id(&three);
        assert_eq!(id, make_image_id(&two));
        let mut mem = RxMemory::default();
        let (st, _) = mem.state(id, Some(3), true);
        let p = params("ldpc12", CODEC_FILE, 3, file.len());
        for (o, data) in three[..2].iter().enumerate() {
            let src = split_source(data, p.symbol_size());
            for (esi, sym) in src.iter().enumerate() {
                let pkt = build_packet(CODEC_FILE, id, o as u8, data.len() as u32, esi as u32, sym).unwrap();
                st.lock().add_codeword(Some(&pkt), 0, &p, id, 0);
            }
        }
        assert!(!st.lock().settle(3), "the third object was not heard");
        let (st, _) = mem.state(id, Some(2), true);
        assert!(!st.lock().all_complete(2), "complete before a packet of the second cut");
        hear(&st, &two, CODEC_FILE, "ldpc23", 0.0..1.0);
        assert!(st.lock().all_complete(2));
        assert_eq!(got(&st), file);
    }

    /// All packets there, together not the picture: not complete, said as `damaged`, no bytes given.
    #[test]
    fn a_picture_that_fails_its_check_is_damaged() {
        let raw = crate::header::Layout { mode: crate::picture::LAYOUT_RAW, width: 0, height: 0, cols: 1, rows: 1 };
        let anchor = crate::receiver::Sync { start: 0, score: 1.0, freq_offset_hz: 0.0, fast_header: None, span: None, short: false };
        let main = crate::receiver::PartParams { live: false, kind: crate::header::Kind::Short, modem: "air-16qam".into(), fec: "ldpc23".into(), block: params("ldpc23", CODEC_WEBP, 1, 0) };
        let result = |st: &SharedState, id: u16| crate::receiver::make_result(&mut st.lock(), &raw, id, 1, 1, &anchor, &main);
        let st = SharedState::default();
        st.lock().listening = true;
        st.lock().begin(1);
        stranger(&st, 77, CODEC_WEBP, "ldpc23", 5_000, 0..60, 9);
        let r = result(&st, 77);
        assert!(r.damaged && !r.ok() && r.objects[&0].is_none());
        assert!(!st.lock().events.iter().any(|e| matches!(e, Event::Object { .. })), "announced before the check");
        // incomplete is not damaged; right is neither
        let pic = noise(5_000, 10);
        let st = SharedState::default();
        hear(&st, &[&pic], CODEC_WEBP, "ldpc23", 0.0..0.5);
        let r = result(&st, make_image_id(&[&pic]));
        assert!(!r.damaged && !r.ok());
        hear(&st, &[&pic], CODEC_WEBP, "ldpc23", 0.5..1.0);
        let r = result(&st, make_image_id(&[&pic]));
        assert!(!r.damaged && r.ok());
    }

    /// The same within one recording (the batch receiver): a wrong first transmission does not
    /// spoil the clean one after it, though all its segments are wrong.
    #[test]
    fn a_clean_repeat_in_the_same_recording_completes() {
        let pic = noise(20_000, 8);
        let id = make_image_id(&[&pic]);
        let st = SharedState::default();
        for i in 0..12 {
            stranger(&st, id, CODEC_WEBP, "ldpc23", pic.len(), (0..200).filter(|e| e % 12 == i), 1000);
        }
        assert!(!st.lock().settle(1));
        st.lock().next_transmission();
        hear(&st, &[&pic], CODEC_WEBP, "ldpc23", 0.0..1.1);
        assert!(st.lock().settle(1));
        assert_eq!(got(&st), pic);
    }

    /// Eight stray transmissions of one packet, each with its own image_id: the picture kept
    /// stays, the strays push each other out.
    #[test]
    fn eight_strays_do_not_push_a_picture_out() {
        let pic = noise(20_000, 6);
        let id = make_image_id(&[&pic]);
        let mut mem = RxMemory::default();
        let (st, _) = mem.state(id, Some(1), true);
        hear(&st, &[&pic], CODEC_WEBP, "ldpc23", 0.0..0.5);
        let kept = mem.packets(id);
        for i in 1..=9u16 {
            let other = id.wrapping_add(i);
            let (st, _) = mem.state(other, Some(1), true);
            stranger(&st, other, CODEC_WEBP, "ldpc23", 9_000, 5..6, 1);
        }
        assert_eq!(mem.packets(id), kept);
        assert_eq!(mem.packets(id.wrapping_add(9)), 1, "the newest is never the one that goes");
    }

    /// What a display is told: the row of an object follows the set in front, and starts again
    /// with what that set has when another one comes there; a stray packet does not change it.
    #[test]
    fn the_row_follows_the_set_that_is_heard() {
        let pic = noise(20_000, 7);
        let id = make_image_id(&[&pic]);
        let k = |fec| 20_000usize.div_ceil(params(fec, CODEC_WEBP, 1, 0).symbol_size());
        let mut mem = RxMemory::default();
        let (st, _) = mem.state(id, Some(1), true);
        let rows = |st: &SharedState| -> Vec<(usize, usize)> {
            std::mem::take(&mut st.lock().events).into_iter()
                .filter_map(|e| if let Event::Memory { note, .. } = e { Some((note.packets, note.k[0].1)) } else { None }).collect()
        };
        hear(&st, &[&pic], CODEC_WEBP, "ldpc23", 0.0..0.3);
        stranger(&st, id, CODEC_WEBP, "ldpc23", 9_000, 5..6, 1);
        hear(&st, &[&pic], CODEC_WEBP, "ldpc23", 0.3..0.5);
        assert_eq!(rows(&st), [], "a stray packet turned the row over");
        let first = st.lock().objects[&0].decoder.n_received();
        // another code: an empty row of its K; the first code again: what was kept of it
        let (st, _) = mem.state(id, Some(1), true);
        hear(&st, &[&pic], CODEC_WEBP, "ldpc12", 0.0..0.1);
        assert_eq!(rows(&st), [(0, k("ldpc12"))]);
        let (st, _) = mem.state(id, Some(1), true);
        hear(&st, &[&pic], CODEC_WEBP, "ldpc23", 0.5..0.6);
        assert_eq!(rows(&st), [(first, k("ldpc23"))]);
    }
}
