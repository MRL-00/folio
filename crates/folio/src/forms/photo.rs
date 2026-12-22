//! Turns a photo or scan of a handwritten signature into transparent ink.

use std::path::Path;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, Rgb, RgbImage, Rgba, RgbaImage};

use super::model::SignatureImage;

/// File types offered in the photo picker.
pub(crate) const PHOTO_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "heic", "heif", "tif", "tiff"];

const MAX_PHOTO_SIDE: u32 = 1600;
const MAX_INK_SIDE: u32 = 900;
/// How much darker than the paper the pen must be before the photo counts as signed.
const MIN_INK: f32 = 0.18;

pub(crate) fn read_signature_photo(path: &Path) -> Result<SignatureImage, String> {
    let photo = match decode(path) {
        Ok(photo) => photo,
        Err(_) => decode_with_macos(path)?,
    };
    let photo = if photo.width().max(photo.height()) > MAX_PHOTO_SIDE {
        photo.thumbnail(MAX_PHOTO_SIDE, MAX_PHOTO_SIDE)
    } else {
        photo
    };
    let ink = extract_ink(&on_white(&photo)).ok_or_else(|| {
        "Folio couldn't find a signature in that photo. Try dark ink on plain white paper.".to_owned()
    })?;
    let ink = if ink.width().max(ink.height()) > MAX_INK_SIDE {
        DynamicImage::ImageRgba8(ink).thumbnail(MAX_INK_SIDE, MAX_INK_SIDE).into_rgba8()
    } else {
        ink
    };
    Ok(SignatureImage::new(ink))
}

fn decode(path: &Path) -> image::ImageResult<DynamicImage> {
    let mut decoder = ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut photo = DynamicImage::from_decoder(decoder)?;
    photo.apply_orientation(orientation);
    Ok(photo)
}

/// iPhone photos are HEIC, which macOS can convert and the `image` crate can't read.
fn decode_with_macos(path: &Path) -> Result<DynamicImage, String> {
    let unreadable = || "Folio couldn't read that image. Try a JPEG, PNG or HEIC photo.".to_owned();
    let converted = std::env::temp_dir().join(format!("folio-signature-{}.jpg", std::process::id()));
    let ran = std::process::Command::new("/usr/bin/sips")
        .args(["-s", "format", "jpeg"])
        .arg(path)
        .arg("--out")
        .arg(&converted)
        .output();
    let photo = match ran {
        Ok(output) if output.status.success() => decode(&converted).map_err(|_| unreadable()),
        _ => Err(unreadable()),
    };
    let _ = std::fs::remove_file(&converted);
    photo
}

fn on_white(photo: &DynamicImage) -> RgbImage {
    let rgba = photo.to_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let Rgba([r, g, b, a]) = *rgba.get_pixel(x, y);
        let over = |c: u8| ((c as u32 * a as u32 + 255 * (255 - a as u32)) / 255) as u8;
        Rgb([over(r), over(g), over(b)])
    })
}

/// Compares every pixel with the paper around it, so shadows and uneven light drop out, and
/// returns the ink cropped to its bounds in one even colour.
fn extract_ink(photo: &RgbImage) -> Option<RgbaImage> {
    let (w, h) = (photo.width() as usize, photo.height() as usize);
    if w == 0 || h == 0 {
        return None;
    }
    let luma: Vec<f32> = photo
        .pixels()
        .map(|Rgb([r, g, b])| 0.299 * *r as f32 + 0.587 * *g as f32 + 0.114 * *b as f32)
        .collect();
    let paper = Paper::measure(&luma, w, h);
    let dark: Vec<f32> = luma
        .iter()
        .enumerate()
        .map(|(i, value)| {
            let (x, y) = (i % w, i / w);
            if paper.covers(x, y) { (1.0 - value / paper.at(x, y)).max(0.0) } else { 0.0 }
        })
        .collect();

    let mut sorted: Vec<f32> = (0..dark.len())
        .filter(|i| paper.covers(i % w, i / w))
        .map(|i| dark[i])
        .collect();
    if sorted.is_empty() {
        return None;
    }
    let rank = (sorted.len() - 1) * 999 / 1000;
    let ink = *sorted.select_nth_unstable_by(rank, f32::total_cmp).1;
    if ink < MIN_INK {
        return None;
    }
    let (faint, solid) = (ink * 0.3, ink * 0.7);
    let alpha: Vec<f32> =
        dark.iter().map(|d| ((d - faint) / (solid - faint)).clamp(0.0, 1.0)).collect();

    let kept = signature_pixels(&alpha, w, h);
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
    for (i, _) in kept.iter().enumerate().filter(|(_, kept)| **kept) {
        let (x, y) = (i % w, i / w);
        (left, right) = (left.min(x), right.max(x));
        (top, bottom) = (top.min(y), bottom.max(y));
    }
    if left > right {
        return None;
    }
    // Judge the pen by its darkest pixels, against the paper's own tint under this light.
    let average = |wanted: &dyn Fn(usize) -> bool| -> Option<[f32; 3]> {
        let (mut sum, mut count) = ([0.0_f64; 3], 0.0);
        for i in (0..dark.len()).filter(|i| wanted(*i)) {
            let (x, y) = (i % w, i / w);
            let light = paper.at(x, y) as f64;
            for (sum, channel) in sum.iter_mut().zip(photo.get_pixel(x as u32, y as u32).0) {
                *sum += channel as f64 / light;
            }
            count += 1.0;
        }
        (count > 0.0).then(|| sum.map(|sum| (sum / count) as f32))
    };
    let pen = average(&|i| kept[i] && dark[i] >= ink * 0.85)?;
    let blank = average(&|i| paper.covers(i % w, i / w) && alpha[i] <= 0.0)?;
    let [r, g, b] =
        [0, 1, 2].map(|c| (pen[c] / blank[c].max(0.01) * 255.0).round().clamp(0.0, 255.0) as u8);
    let size = ((right - left + 1) as u32, (bottom - top + 1) as u32);
    Some(RgbaImage::from_fn(size.0, size.1, |x, y| {
        let i = (y as usize + top) * w + x as usize + left;
        let a = if kept[i] { (alpha[i] * 255.0).round() as u8 } else { 0 };
        Rgba([r, g, b, a])
    }))
}

/// Paper brightness on a coarse grid, read between grid points, and which cells are paper.
struct Paper {
    cell: usize,
    cols: usize,
    rows: usize,
    levels: Vec<f32>,
    sheet: Vec<bool>,
}

impl Paper {
    fn measure(luma: &[f32], w: usize, h: usize) -> Self {
        let cell = (w.max(h) / 24).max(8);
        let (cols, rows) = (w.div_ceil(cell), h.div_ceil(cell));
        let mut levels = Vec::with_capacity(cols * rows);
        for row in 0..rows {
            for col in 0..cols {
                let mut values = Vec::with_capacity(cell * cell);
                for y in row * cell..((row + 1) * cell).min(h) {
                    values.extend_from_slice(&luma[y * w + col * cell..y * w + ((col + 1) * cell).min(w)]);
                }
                // Ink covers a small part of each cell, so a high percentile is still paper.
                let rank = (values.len() - 1) * 4 / 5;
                levels.push((*values.select_nth_unstable_by(rank, f32::total_cmp).1).max(1.0));
            }
        }
        let sheet = Self::sheet(&levels, cols, rows);
        Self { cell, cols, rows, levels, sheet }
    }

    /// The largest area whose brightness changes gradually. A desk beside the paper starts with
    /// a jump, so it is left out along with the cells that straddle the paper's edge.
    fn sheet(levels: &[f32], cols: usize, rows: usize) -> Vec<bool> {
        let around = |i: usize| {
            let (x, y) = (i % cols, i / cols);
            (y.saturating_sub(1)..=(y + 1).min(rows - 1))
                .flat_map(move |ny| (x.saturating_sub(1)..=(x + 1).min(cols - 1)).map(move |nx| ny * cols + nx))
        };
        let mut area = vec![usize::MAX; levels.len()];
        let mut largest = (0, 0);
        for start in 0..levels.len() {
            if area[start] != usize::MAX {
                continue;
            }
            area[start] = start;
            let mut cells = vec![start];
            let mut next = 0;
            while let Some(&i) = cells.get(next) {
                next += 1;
                for n in around(i) {
                    let ratio = levels[n].min(levels[i]) / levels[n].max(levels[i]);
                    if area[n] == usize::MAX && ratio > 0.8 {
                        area[n] = start;
                        cells.push(n);
                    }
                }
            }
            largest = largest.max((cells.len(), start));
        }
        (0..levels.len()).map(|i| around(i).all(|n| area[n] == largest.1)).collect()
    }

    fn covers(&self, x: usize, y: usize) -> bool {
        self.sheet[y / self.cell * self.cols + x / self.cell]
    }

    fn at(&self, x: usize, y: usize) -> f32 {
        let grid = |v: usize, count: usize| {
            let v = ((v as f32 + 0.5) / self.cell as f32 - 0.5).clamp(0.0, (count - 1) as f32);
            let low = v as usize;
            (low, (low + 1).min(count - 1), v - low as f32)
        };
        let (x0, x1, fx) = grid(x, self.cols);
        let (y0, y1, fy) = grid(y, self.rows);
        let level = |x: usize, y: usize| self.levels[y * self.cols + x];
        let upper = level(x0, y0) * (1.0 - fx) + level(x1, y0) * fx;
        let lower = level(x0, y1) * (1.0 - fx) + level(x1, y1) * fx;
        upper * (1.0 - fy) + lower * fy
    }
}

/// Marks connected strokes, dropping specks and anything that runs off the photo's edge, such
/// as the edge of another sheet. A tightly cropped signature may touch the edge, so edge
/// strokes stay when there is little else.
fn signature_pixels(alpha: &[f32], w: usize, h: usize) -> Vec<bool> {
    struct Stroke {
        pixels: Vec<usize>,
        solid: usize,
        at_edge: bool,
    }
    let mut seen = vec![false; alpha.len()];
    let mut strokes = Vec::new();
    for start in 0..alpha.len() {
        if seen[start] || alpha[start] <= 0.0 {
            continue;
        }
        seen[start] = true;
        let mut stroke = Stroke { pixels: vec![start], solid: 0, at_edge: false };
        let mut next = 0;
        while let Some(&i) = stroke.pixels.get(next) {
            next += 1;
            let (x, y) = (i % w, i / w);
            stroke.solid += usize::from(alpha[i] >= 1.0);
            stroke.at_edge |= x == 0 || y == 0 || x == w - 1 || y == h - 1;
            for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let n = ny * w + nx;
                    if !seen[n] && alpha[n] > 0.0 {
                        seen[n] = true;
                        stroke.pixels.push(n);
                    }
                }
            }
        }
        strokes.push(stroke);
    }

    let solid = |at_edge: bool| -> usize {
        strokes.iter().filter(|s| s.at_edge == at_edge).map(|s| s.solid).sum()
    };
    let drop_edge = solid(false) * 10 >= solid(true);
    let largest = strokes
        .iter()
        .filter(|s| !(drop_edge && s.at_edge))
        .map(|s| s.solid)
        .max()
        .unwrap_or(0);
    let smallest = (largest / 200).max(4);
    let mut kept = vec![false; alpha.len()];
    for stroke in strokes {
        if stroke.solid >= smallest && !(drop_edge && stroke.at_edge) {
            for i in stroke.pixels {
                kept[i] = true;
            }
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Paper that falls from bright to shadowed left to right, with a dark grained desk on the right.
    fn photo(ink: Option<Rgb<u8>>) -> RgbImage {
        RgbImage::from_fn(800, 600, |x, y| {
            if x >= 600 {
                return if (x + y) % 40 < 12 { Rgb([70, 45, 30]) } else { Rgb([30, 18, 12]) };
            }
            let paper = 240 - (x / 8) as u8;
            let signed = (200..500).contains(&x) && (300..306).contains(&y)
                || (520..526).contains(&x) && (300..306).contains(&y);
            match ink {
                Some(ink) if signed => ink,
                _ => Rgb([paper, paper, paper]),
            }
        })
    }

    #[test]
    fn photo_keeps_only_the_ink_and_its_colour() {
        let ink = extract_ink(&photo(Some(Rgb([30, 40, 130])))).expect("signature");
        // The line and the separate dot survive; the paper, shadow and desk do not.
        assert!((320..=332).contains(&ink.width()), "width {}", ink.width());
        assert!((6..=12).contains(&ink.height()), "height {}", ink.height());
        let Rgba([r, _, b, a]) = *ink.get_pixel(100, ink.height() / 2);
        assert_eq!(a, 255);
        assert!(b > r + 60, "blue ink stays blue: r {r}, b {b}");
        assert_eq!(ink.get_pixel(310, ink.height() / 2).0[3], 0, "paper is transparent");
    }

    #[test]
    fn blank_paper_is_not_a_signature() {
        let blank = RgbImage::from_fn(400, 300, |x, _| Rgb([230 - (x / 8) as u8; 3]));
        assert!(extract_ink(&blank).is_none());
    }
}
