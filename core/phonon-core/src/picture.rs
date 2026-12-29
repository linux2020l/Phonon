//! The picture's geometry (PROTOCOL 10): sizes, tile borders, the
//! preview size, object labels. The pixels themselves (scaling, WebP, composing the
//! received tiles) are the app's job (Android: Bitmap; PC: Pillow); the numbers that the
//! receiver must agree on come from here.
//!
//! Tile borders (normative, PROTOCOL 10): x edge i = (2 i width + cols) div (2 cols),
//! y likewise. Preview: ceil(width / 4) x ceil(height / 4).

use crate::header::Layout;

pub const LAYOUT_RAW: u8 = 0;
pub const LAYOUT_IMAGE: u8 = 1;
pub const LAYOUT_PREVIEW: u8 = 2;
pub const LAYOUT_FILE: u8 = 3;
/// A picture as one stream of strips (codec 3 or 4, PROTOCOL 10.1, 10.3): grid = (objects << 4) | strips.
pub const LAYOUT_STREAM: u8 = 4;
/// A piece of live video (live.rs, PROTOCOL 10.5): width - 1 its number, height - 1 the stream's.
pub const LAYOUT_LIVE: u8 = 6;
/// The same with a preview (PROTOCOL 10.2): object 0 = the preview's stream, objects
/// 1 ..= cols = the picture's stream; grid as layout 4.
pub const LAYOUT_STREAM_PREVIEW: u8 = 5;

/// Layout 4 or 5: a picture stream of strips (codec 3; layout 4 also codec 4).
pub fn is_stream(mode: u8) -> bool {
    mode == LAYOUT_STREAM || mode == LAYOUT_STREAM_PREVIEW
}
/// Layout 5 with 0 objects of stream (EXPERIMENT, the two-way link): ONE object, the caption's length (1 byte, 0: none),
/// the caption (UTF-8), the preview's length (2 bytes, big endian), the preview, the stream. A burst of the link carries
/// one object, and its packets go in order: the words and the preview come first by themselves.
pub fn is_joined(l: &Layout) -> bool {
    l.mode == LAYOUT_STREAM_PREVIEW && l.cols == 0
}

/// Bytes a caption can have.
pub const CAPTION_MAX: usize = 255;

/// None: the caption is too long.
pub fn join_preview(caption: &str, preview: &[u8], stream: &[u8]) -> Option<Vec<u8>> {
    let n = u8::try_from(caption.len()).ok()?;
    Some([&[n], caption.as_bytes(), &(preview.len() as u16).to_be_bytes()[..], preview, stream].concat())
}

/// Where the preview and the stream are in such an object: (the preview's first byte, the stream's); None: the bytes that
/// say it are not known yet. The stream's can lie past the end of a damaged object.
pub fn joined_at(d: &[u8], known: &[bool]) -> Option<(usize, usize)> {
    let at = |i: usize| known.get(i).copied().unwrap_or(false).then(|| d.get(i).copied()).flatten();
    let preview = 3 + at(0)? as usize;
    Some((preview, preview + u16::from_be_bytes([at(preview - 2)?, at(preview - 1)?]) as usize))
}

/// The caption, once it is all here ("": there is none). It came over the air: no control characters.
pub fn joined_caption(d: &[u8], known: &[bool]) -> Option<String> {
    let n = 1 + *d.first()? as usize;
    if d.len() < n || known.len() < n || !known[..n].iter().all(|k| *k) { return None; }
    Some(String::from_utf8_lossy(&d[1..n]).chars().filter(|c| !c.is_control() || *c == '\n').collect())
}

pub const PREVIEW_SCALE: u32 = 4;
pub const PREVIEW_QUALITY: u32 = 20;
pub const STRIP_HEIGHT: u32 = 64;

pub fn n_tiles(l: &Layout) -> usize {
    l.cols.max(1) as usize * l.rows as usize
}

pub fn first_tile_obj(l: &Layout) -> usize {
    (l.mode == LAYOUT_PREVIEW) as usize
}

/// (left, top, right, bottom) of every tile, row-major.
pub fn tile_boxes(l: &Layout) -> Vec<(u32, u32, u32, u32)> {
    // (is_joined: no column of its own, the picture is one)
    let (w, h, c, r) = (l.width as u32, l.height as u32, l.cols.max(1) as u32, l.rows as u32);
    let xs: Vec<u32> = (0..=c).map(|i| (2 * i * w + c) / (2 * c)).collect();
    let ys: Vec<u32> = (0..=r).map(|j| (2 * j * h + r) / (2 * r)).collect();
    let mut out = Vec::with_capacity((c * r) as usize);
    for j in 0..r as usize {
        for i in 0..c as usize {
            out.push((xs[i], ys[j], xs[i + 1], ys[j + 1]));
        }
    }
    out
}

pub fn preview_size(l: &Layout) -> (u32, u32) {
    ((l.width as u32).div_ceil(PREVIEW_SCALE), (l.height as u32).div_ceil(PREVIEW_SCALE))
}

/// The size limit turned to the picture's orientation (fit_box).
pub fn fit_box(image: (u32, u32), max: (u32, u32)) -> (u32, u32) {
    if (image.1 > image.0) == (max.1 > max.0) { max } else { (max.1, max.0) }
}

/// Size limits named like video resolutions (image_codec.SIZE_PRESETS): (name, short name,
/// box). "Np" = a box of N*16/9 x N, turned to the picture's orientation by fit_box.
pub const SIZE_PRESETS: [(&str, &str, (u32, u32)); 9] = [
    ("144p", "", (256, 144)), ("240p", "", (426, 240)), ("360p", "", (640, 360)),
    ("480p", "", (854, 480)), ("720p", "", (1280, 720)), ("1080p", "", (1920, 1080)),
    ("1440p", "2K", (2560, 1440)), ("2160p", "4K", (3840, 2160)), ("4320p", "8K", (7680, 4320)),
];
/// 480p: the 640 x 480 test card goes at its own size (the author, 2026-12-15; was 240p).
pub const DEFAULT_SIZE: &str = "480p";
/// "original size": only the header's limits apply (limit_box).
pub const ORIGINAL_SIZE: (u32, u32) = (crate::header::MAX_SIDE, crate::header::MAX_SIDE);

/// The name a received picture of w x h is shown with: the smallest preset whose box (turned
/// to the picture) holds it, by its short name if it has one ("4K"), else "720p"; None
/// above 8K (image_codec.size_name).
pub fn size_name(w: u32, h: u32) -> Option<&'static str> {
    SIZE_PRESETS.iter().find(|(_, _, b)| { let (bx, by) = fit_box((w, h), *b); w <= bx && h <= by })
        .map(|(n, short, _)| if short.is_empty() { *n } else { *short })
}

/// fit_box within what the header carries (each side <= MAX_SIDE, width x height <=
/// MAX_PIXELS); the cap only changes the box when it binds (image_codec.limit_box).
pub fn limit_box(image: (u32, u32), max: (u32, u32)) -> (u32, u32) {
    use crate::header::{MAX_PIXELS, MAX_SIDE};
    let (bx, by) = fit_box(image, max);
    let (bx, by) = (bx.min(MAX_SIDE), by.min(MAX_SIDE));
    let (w, h) = (image.0 as f64, image.1 as f64);
    let s = 1f64.min(bx as f64 / w).min(by as f64 / h);
    if w * h * s * s > MAX_PIXELS as f64 {
        let k = (MAX_PIXELS as f64 / (w * h)).sqrt();
        return (((w * k).floor() as u32).max(1), ((h * k).floor() as u32).max(1));
    }
    (bx, by)
}

/// The size Pillow's Image.thumbnail(limit_box(...)) gives a picture (image_codec._load):
/// never larger; the side that limits is the box's, the other the one of floor / ceil
/// that keeps the aspect best (PIL's round_aspect; a tie takes floor). None = unchanged.
pub fn thumbnail_size(image: (u32, u32), max: (u32, u32)) -> (u32, u32) {
    let (bx, by) = limit_box(image, max);
    let (w, h) = (image.0 as f64, image.1 as f64);
    if bx as f64 >= w && by as f64 >= h {
        return image;
    }
    let aspect = w / h;
    let pick = |n: f64, cost: &dyn Fn(f64) -> f64| -> u32 {
        let (f, c) = (n.floor(), n.ceil());
        let best = if cost(c) < cost(f) { c } else { f };
        (best as u32).max(1)
    };
    let (x, y) = (bx as f64, by as f64);
    if x / y >= aspect {
        (pick(y * aspect, &|n| (aspect - n / y).abs()), by)
    } else {
        (bx, pick(x / aspect, &|n| if n == 0.0 { 0.0 } else { (aspect - x / n).abs() }))
    }
}

/// Strips for a picture of this height: about STRIP_HEIGHT rows each, 2 .. 15.
pub fn default_strips(height: u32) -> u32 {
    ((height + STRIP_HEIGHT / 2) / STRIP_HEIGHT).clamp(2, 15)
}

/// The layout encode_layers makes for mode "whole" | "tiles" | "strips" | "hybrid" at the
/// sent size (w, h). grid = (cols, rows) or None for the mode's default.
pub fn plan(mode: &str, w: u32, h: u32, grid: Option<(u32, u32)>) -> Result<Layout, String> {
    let (lm, cols, rows) = match mode {
        "whole" => (LAYOUT_IMAGE, 1, 1),
        "strips" => (LAYOUT_IMAGE, 1, grid.map_or(default_strips(h), |g| g.1)),
        "tiles" => { let g = grid.unwrap_or((2, 2)); (LAYOUT_IMAGE, g.0, g.1) }
        "hybrid" => { let g = grid.unwrap_or((1, 1)); (LAYOUT_PREVIEW, g.0, g.1) }
        _ => return Err("mode must be one of ('whole', 'tiles', 'strips', 'hybrid')".into()),
    };
    if !((1..=15).contains(&cols) && (1..=15).contains(&rows)) {
        return Err("grid must be 1..15 x 1..15".into());
    }
    Ok(Layout { mode: lm, width: w as u16, height: h as u16, cols: cols as u8, rows: rows as u8 })
}

/// What a part is called on screen (android_bridge.object_label).
pub fn object_label(l: Option<&Layout>, obj: usize) -> String {
    let Some(l) = l else { return format!("object {obj}") };
    if l.mode == LAYOUT_FILE {
        return if crate::receiver::n_objects(l) == 1 { "file".into() } else { format!("part {}", obj + 1) };
    }
    if is_stream(l.mode) {
        let first = usize::from(l.mode == LAYOUT_STREAM_PREVIEW && !is_joined(l));
        if obj < first {
            return "preview".into();
        }
        return if l.cols <= 1 { "picture".into() } else { format!("part {}", obj - first + 1) };
    }
    let mut obj = obj;
    if l.mode == LAYOUT_PREVIEW {
        if obj == 0 {
            return "preview".into();
        }
        obj -= 1;
    }
    if n_tiles(l) == 1 {
        return "picture".into();
    }
    let c = l.cols as usize;
    format!("tile {},{}", obj / c + 1, obj % c + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(thumbnail_size((1080, 2400), (320, 240)), (144, 320));
        assert_eq!(thumbnail_size((4000, 3000), (320, 240)), (320, 240));
        assert_eq!(thumbnail_size((100, 50), (320, 240)), (100, 50));
        assert_eq!(thumbnail_size((8160, 6120), (7680, 4320)), (5760, 4320));
        assert_eq!(thumbnail_size((8160, 6120), ORIGINAL_SIZE), (6688, 5016));
        assert_eq!(thumbnail_size((20000, 100), ORIGINAL_SIZE), (8192, 41));
        let l = Layout { mode: LAYOUT_PREVIEW, width: 321, height: 240, cols: 2, rows: 2 };
        assert_eq!(tile_boxes(&l)[3], (161, 120, 321, 240));
        assert_eq!(preview_size(&l), (81, 60));
        assert_eq!(object_label(Some(&l), 4), "tile 2,2");
    }
}
