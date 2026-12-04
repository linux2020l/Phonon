//! Compact Ogg pages for voice messages (PROTOCOL 11.1: voice = Opus in Ogg).
//!
//! Android's MediaRecorder writes every 20 ms Opus packet into its own Ogg page (28
//! bytes of page header for ~10 bytes of speech). compact_ogg repacks the packets into
//! full pages (up to 255 lacing values): the standard Ogg Opus file any player reads
//! (tests/test_core_checks.py compares it with an independent Ogg writer).
//!
//! Ogg page: "OggS", version 0, flags (1 continued, 2 first, 4 last), granule (i64 LE),
//! serial, page number, CRC-32 (poly 0x04C11DB7, not reflected, init 0, over the page
//! with the CRC field zero), segment count, lacing values, data.

fn crc(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = (i as u32) << 24;
        for _ in 0..8 {
            c = if c & 0x8000_0000 != 0 { (c << 1) ^ 0x04C1_1DB7 } else { c << 1 };
        }
        *t = c;
    }
    data.iter().fold(0u32, |c, &b| (c << 8) ^ table[(((c >> 24) as u8) ^ b) as usize])
}

struct Page<'a> {
    granule: i64,
    serial: u32,
    /// (packet bytes, ends on this page)
    parts: Vec<(&'a [u8], bool)>,
}

fn pages(data: &[u8]) -> Vec<Page<'_>> {
    let mut out = vec![];
    let mut pos = 0;
    while pos + 27 <= data.len() && &data[pos..pos + 4] == b"OggS" {
        let granule = i64::from_le_bytes(data[pos + 6..pos + 14].try_into().unwrap());
        let serial = u32::from_le_bytes(data[pos + 14..pos + 18].try_into().unwrap());
        let nseg = data[pos + 26] as usize;
        let lacing = &data[(pos + 27).min(data.len())..(pos + 27 + nseg).min(data.len())];
        let body = pos + 27 + nseg;
        let slice = |a: usize, b: usize| &data[a.min(data.len())..b.min(data.len())];
        let (mut parts, mut start, mut size) = (vec![], body, 0usize);
        for &lv in lacing {
            size += lv as usize;
            if lv < 255 {
                parts.push((slice(start, start + size), true));
                start += size;
                size = 0;
            }
        }
        if size > 0 {
            parts.push((slice(start, start + size), false));
        }
        out.push(Page { granule, serial, parts });
        pos = body + lacing.iter().map(|&l| l as usize).sum::<usize>();
    }
    out
}

fn page(flags: u8, granule: i64, serial: u32, seq: u32, packets: &[&[u8]]) -> Vec<u8> {
    let mut lacing = vec![];
    for p in packets {
        lacing.extend(std::iter::repeat_n(255u8, p.len() / 255));
        lacing.push((p.len() % 255) as u8);
    }
    let mut out = b"OggS".to_vec();
    out.extend_from_slice(&[0, flags]);
    out.extend_from_slice(&granule.to_le_bytes());
    out.extend_from_slice(&serial.to_le_bytes());
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.push(lacing.len() as u8);
    out.extend_from_slice(&lacing);
    for p in packets {
        out.extend_from_slice(p);
    }
    let c = crc(&out);
    out[22..26].copy_from_slice(&c.to_le_bytes());
    out
}

/// Ogg Opus with one packet per page -> the same packets in full pages. Anything else
/// (already compact, not Ogg, packets spanning pages) is returned unchanged.
pub fn compact_ogg(data: &[u8]) -> Vec<u8> {
    let pg = pages(data);
    if pg.len() < 3 || pg.iter().any(|p| p.parts.iter().any(|&(_, done)| !done)) {
        return data.to_vec();
    }
    let packets: Vec<(&[u8], i64)> = pg.iter().flat_map(|p| p.parts.iter().map(move |&(d, _)| (d, p.granule))).collect();
    if packets.len() as f64 > 1.5 * pg.len() as f64 || packets.len() < 3 {
        return data.to_vec();
    }
    let serial = pg[0].serial;
    let mut out = page(2, 0, serial, 0, &[packets[0].0]); // OpusHead, alone (spec)
    out.extend(page(0, 0, serial, 1, &[packets[1].0])); // OpusTags
    let (mut seq, mut cur, mut segs, mut granule) = (2u32, Vec::<&[u8]>::new(), 0usize, 0i64);
    for &(p, g) in &packets[2..] {
        let n = p.len() / 255 + 1;
        if !cur.is_empty() && segs + n > 255 {
            out.extend(page(0, granule, serial, seq, &cur));
            seq += 1;
            cur.clear();
            segs = 0;
        }
        cur.push(p);
        segs += n;
        granule = g;
    }
    out.extend(page(4, granule, serial, seq, &cur)); // last page
    out
}
