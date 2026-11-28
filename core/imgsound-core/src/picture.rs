//! The picture's geometry (python/imgsound/image_codec.py): sizes, tile borders, the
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
pub const PREVIEW_SCALE: u32 = 4;
pub const PREVIEW_QUALITY: u32 = 20;
pub const STRIP_HEIGHT: u32 = 64;

pub fn n_tiles(l: &Layout) -> usize {
    l.cols as usize * l.rows as usize
}

pub fn first_tile_obj(l: &Layout) -> usize {
    (l.mode == LAYOUT_PREVIEW) as usize
}

/// (left, top, right, bottom) of every tile, row-major.
pub fn tile_boxes(l: &Layout) -> Vec<(u32, u32, u32, u32)> {
    let (w, h, c, r) = (l.width as u32, l.height as u32, l.cols as u32, l.rows as u32);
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

/// The size Pillow's Image.thumbnail(fit_box(...)) gives a picture (image_codec._load):
/// never larger; the side that limits is the box's, the other the one of floor / ceil
/// that keeps the aspect best (PIL's round_aspect; a tie takes floor). None = unchanged.
pub fn thumbnail_size(image: (u32, u32), max: (u32, u32)) -> (u32, u32) {
    let (bx, by) = fit_box(image, max);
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
        let l = Layout { mode: LAYOUT_PREVIEW, width: 321, height: 240, cols: 2, rows: 2 };
        assert_eq!(tile_boxes(&l)[3], (161, 120, 321, 240));
        assert_eq!(preview_size(&l), (81, 60));
        assert_eq!(object_label(Some(&l), 4), "tile 2,2");
    }
}
