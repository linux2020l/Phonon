//! Picture sizes and layouts for the shells: they scale, cut and compress the picture
//! themselves (pixels stay in the shell), from the sizes and tile borders given here.

use phonon_core as ic;
use ic::header::Layout;
use serde::Serialize;

use crate::Result;

/// A layout as the shells read it: the tiles' boxes and labels, the preview's size.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LayoutInfo {
    pub mode: u8,
    pub width: u16,
    pub height: u16,
    pub cols: u8,
    pub rows: u8,
    pub first_tile: usize,
    pub n_objects: usize,
    /// per tile: [x0, y0, x1, y1]
    pub boxes: Vec<[u32; 4]>,
    pub preview: [u32; 2],
    pub labels: Vec<String>,
}

impl LayoutInfo {
    pub fn of(l: &Layout) -> LayoutInfo {
        use ic::picture as p;
        let n = ic::receiver::n_objects(l);
        let (pw, ph) = p::preview_size(l);
        LayoutInfo { mode: l.mode, width: l.width, height: l.height, cols: l.cols, rows: l.rows,
                     first_tile: p::first_tile_obj(l), n_objects: n,
                     boxes: p::tile_boxes(l).iter().map(|b| [b.0, b.1, b.2, b.3]).collect(),
                     preview: [pw, ph],
                     labels: (0..n).map(|o| p::object_label(Some(l), o)).collect() }
    }
}

/// What picture_plan gives: the sent size and the layout encode_layers would make.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PicturePlan {
    pub sent: [u32; 2],
    pub layout: LayoutInfo,
    pub preview_quality: u32,
}

/// The sent size and layout of a picture of image_w x image_h in this mode, limited to
/// max_w x max_h. grid None: the mode's own grid (tiles 2x2, hybrid 1x1, strips about
/// STRIP_HEIGHT rows each); "whole" has none.
pub fn picture_plan(image: (u32, u32), mode: &str, grid: Option<(u32, u32)>, max: (u32, u32)) -> Result<PicturePlan> {
    let grid = if mode == "whole" { None } else { grid };
    let (w, h) = ic::picture::thumbnail_size(image, max);
    let l = ic::picture::plan(mode, w, h, grid)?;
    Ok(PicturePlan { sent: [w, h], layout: LayoutInfo::of(&l), preview_quality: ic::picture::PREVIEW_QUALITY })
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SizePreset {
    pub name: String,
    /// "2160p (4K)"
    pub label: String,
    /// the limit: [width, height]
    #[serde(rename = "box")]
    pub limit: [u32; 2],
}

/// The size limits to offer, smallest first, then "original".
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SizePresets {
    pub default: String,
    pub sizes: Vec<SizePreset>,
}

pub fn size_presets() -> SizePresets {
    let mut sizes: Vec<SizePreset> = ic::picture::SIZE_PRESETS.iter().map(|(n, short, b)| SizePreset {
        name: n.to_string(), label: if short.is_empty() { n.to_string() } else { format!("{n} ({short})") },
        limit: [b.0, b.1] }).collect();
    let o = ic::picture::ORIGINAL_SIZE;
    sizes.push(SizePreset { name: "original".into(), label: "original size".into(), limit: [o.0, o.1] });
    SizePresets { default: ic::picture::DEFAULT_SIZE.to_string(), sizes }
}
