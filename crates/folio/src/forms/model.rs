//! Form, free-text and signature models that do not depend on the window.

use std::io::Cursor;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use image::{ImageFormat, RgbaImage};
use rune::{Pixels, TextEdit};

/// The kinds of AcroForm fields Folio fills in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    Checkbox,
    Radio,
    Dropdown,
}

/// One fillable field as exposed to the agent (Part 5) and the UI.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldInfo {
    pub name: String,
    pub kind: FieldKind,
    pub label: String,
    pub value: String,
    pub options: Vec<String>,
    pub page: usize,
}

/// A rectangle in page points with its origin at the top-left of the page.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct Field {
    pub name: String,
    pub kind: FieldKind,
    pub label: String,
    pub page: usize,
    /// Widget rects in top-left page points. Text/checkbox/dropdown have one; radio has one
    /// per option, in the same order as `options`.
    pub widgets: Vec<Rect>,
    /// Checkbox "true"/"false", radio selected option, dropdown selected option. Text fields
    /// keep their value in `edit`.
    pub value: String,
    pub options: Vec<String>,
    pub editable: bool,
    pub edit: TextEdit,
}

impl Field {
    pub fn current_value(&self) -> String {
        match self.kind {
            FieldKind::Text => self.edit.text.clone(),
            _ => self.value.clone(),
        }
    }

    pub fn set_current_value(&mut self, value: &str) {
        match self.kind {
            FieldKind::Text => {
                if self.edit.text != value {
                    self.edit.replace_text(value);
                }
            }
            _ => self.value = value.to_owned(),
        }
    }

    pub fn info(&self) -> FieldInfo {
        FieldInfo {
            name: self.name.clone(),
            kind: self.kind,
            label: self.label.clone(),
            value: self.current_value(),
            options: self.options.clone(),
            page: self.page,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct FreeText {
    pub id: u64,
    pub page: usize,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub edit: TextEdit,
}

impl FreeText {
    /// Height of the text's box; the text sits vertically centred in it.
    pub fn height(&self) -> f32 {
        (self.size * 1.65).max(22.0)
    }
}

/// Ink lifted from a photo: transparent everywhere except the pen strokes.
#[derive(Clone)]
pub struct SignatureImage {
    pub(crate) ink: RgbaImage,
    pub(crate) pixels: Pixels,
}

impl SignatureImage {
    pub(crate) fn new(ink: RgbaImage) -> Self {
        let pixels = Pixels::from_rgba(ink.width(), ink.height(), ink.as_raw().clone());
        Self { ink, pixels }
    }

    pub(crate) fn aspect(&self) -> f32 {
        self.ink.width() as f32 / self.ink.height().max(1) as f32
    }

    fn encode(&self) -> Option<String> {
        let mut png = Cursor::new(Vec::new());
        self.ink.write_to(&mut png, ImageFormat::Png).ok()?;
        Some(BASE64.encode(png.into_inner()))
    }

    fn decode(raw: &str) -> Option<Self> {
        let png = BASE64.decode(raw).ok()?;
        let ink = image::load_from_memory_with_format(&png, ImageFormat::Png).ok()?;
        Some(Self::new(ink.into_rgba8()))
    }
}

impl PartialEq for SignatureImage {
    fn eq(&self, other: &Self) -> bool {
        self.ink == other.ink
    }
}

impl std::fmt::Debug for SignatureImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SignatureImage({}x{})", self.ink.width(), self.ink.height())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SignatureKind {
    /// Strokes normalised to 0..1 inside a box whose physical aspect is `aspect` (width /
    /// height).
    Drawn {
        strokes: Vec<Vec<[f32; 2]>>,
        aspect: f32,
    },
    /// A name typed in a handwriting-style font.
    Typed { text: String, font: String },
    /// Ink lifted from a photo of a handwritten signature.
    Photo(SignatureImage),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Signature {
    pub id: String,
    pub name: String,
    pub kind: SignatureKind,
}

impl Signature {
    pub fn aspect(&self) -> f32 {
        match &self.kind {
            SignatureKind::Drawn { aspect, .. } => (*aspect).clamp(0.6, 8.0),
            SignatureKind::Typed { text, .. } => {
                let chars = text.chars().count().max(1) as f32;
                (chars * 0.52).clamp(1.8, 6.0)
            }
            SignatureKind::Photo(image) => image.aspect(),
        }
    }

    pub fn default_size(&self) -> (f32, f32) {
        let w = 170.0;
        if let SignatureKind::Photo(image) = &self.kind {
            let h = (w / image.aspect()).min(95.0);
            return (h * image.aspect(), h);
        }
        let h = (w / self.aspect()).clamp(34.0, 95.0);
        (w, h)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Placement {
    pub id: u64,
    pub page: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub signature: Signature,
}

/// Crop raw pad strokes (points normalised to 0..1 of a `pad_aspect` panel) to their bounding
/// box so the signature fills its placed box, returning normalised strokes and the box aspect.
pub(crate) fn crop_drawn_strokes(
    raw: &[Vec<[f32; 2]>],
    pad_aspect: f32,
) -> Option<(Vec<Vec<[f32; 2]>>, f32)> {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut any = false;
    for stroke in raw {
        for &[x, y] in stroke {
            if !x.is_finite() || !y.is_finite() {
                continue;
            }
            any = true;
            let px = x * pad_aspect;
            min_x = min_x.min(px);
            max_x = max_x.max(px);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
    }
    if !any {
        return None;
    }
    let w = (max_x - min_x).max(0.06);
    let h = (max_y - min_y).max(0.06);
    let aspect = (w / h).clamp(0.6, 8.0);
    let strokes = raw
        .iter()
        .map(|stroke| {
            stroke
                .iter()
                .map(|&[x, y]| {
                    let px = x * pad_aspect;
                    [
                        ((px - min_x) / w).clamp(0.0, 1.0),
                        ((y - min_y) / h).clamp(0.0, 1.0),
                    ]
                })
                .collect::<Vec<_>>()
        })
        .filter(|stroke| !stroke.is_empty())
        .collect::<Vec<_>>();
    Some((strokes, aspect))
}

fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '%' => out.push_str("%25"),
            '\t' => out.push_str("%09"),
            '\n' => out.push_str("%0A"),
            '\r' => out.push_str("%0D"),
            '|' => out.push_str("%7C"),
            ';' => out.push_str("%3B"),
            ' ' => out.push_str("%20"),
            _ => out.push(ch),
        }
    }
    out
}

fn unescape(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = String::with_capacity(value.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&value[i + 1..i + 3], 16) {
                out.push(byte as char);
                i += 3;
                continue;
            }
        }
        let ch = value[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn fmt_f32(v: f32) -> String {
    format!("{v:.4}")
}

/// Encode saved signatures into a single line-oriented string for Rune preferences.
pub(crate) fn encode_signatures(signatures: &[Signature]) -> String {
    let mut lines = Vec::new();
    for sig in signatures {
        match &sig.kind {
            SignatureKind::Drawn { strokes, aspect } => {
                let encoded: Vec<String> = strokes
                    .iter()
                    .map(|stroke| {
                        stroke
                            .iter()
                            .map(|[x, y]| format!("{},{}", fmt_f32(*x), fmt_f32(*y)))
                            .collect::<Vec<_>>()
                            .join(";")
                    })
                    .collect();
                lines.push(format!(
                    "drawn\t{}\t{}\t{}\t{}",
                    escape(&sig.id),
                    escape(&sig.name),
                    fmt_f32(*aspect),
                    encoded.join("|")
                ));
            }
            SignatureKind::Typed { text, font } => {
                lines.push(format!(
                    "typed\t{}\t{}\t{}\t{}",
                    escape(&sig.id),
                    escape(&sig.name),
                    escape(text),
                    escape(font)
                ));
            }
            SignatureKind::Photo(image) => {
                if let Some(data) = image.encode() {
                    lines.push(format!("photo\t{}\t{}\t{data}", escape(&sig.id), escape(&sig.name)));
                }
            }
        }
    }
    lines.join("\n")
}

pub(crate) fn decode_signatures(raw: &str) -> Vec<Signature> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 4 {
            continue;
        }
        match parts[0] {
            "drawn" => {
                let id = unescape(parts[1]);
                let name = unescape(parts[2]);
                let aspect = parts[3].parse::<f32>().unwrap_or(3.0);
                let mut strokes = Vec::new();
                if let Some(data) = parts.get(4) {
                    for raw_stroke in data.split('|') {
                        if raw_stroke.trim().is_empty() {
                            continue;
                        }
                        let mut stroke = Vec::new();
                        for pair in raw_stroke.split(';') {
                            let mut xy = pair.split(',');
                            if let (Some(x), Some(y)) = (xy.next(), xy.next()) {
                                if let (Ok(x), Ok(y)) = (x.parse::<f32>(), y.parse::<f32>()) {
                                    stroke.push([x, y]);
                                }
                            }
                        }
                        if !stroke.is_empty() {
                            strokes.push(stroke);
                        }
                    }
                }
                if !id.is_empty() && !strokes.is_empty() {
                    out.push(Signature {
                        id,
                        name,
                        kind: SignatureKind::Drawn { strokes, aspect },
                    });
                }
            }
            "typed" => {
                let id = unescape(parts[1]);
                let name = unescape(parts[2]);
                let text = unescape(parts[3]);
                let font = parts.get(4).map(|v| unescape(v)).unwrap_or_default();
                if !id.is_empty() && !text.trim().is_empty() {
                    out.push(Signature {
                        id,
                        name,
                        kind: SignatureKind::Typed { text, font },
                    });
                }
            }
            "photo" => {
                if let Some(image) = SignatureImage::decode(parts[3]) {
                    out.push(Signature {
                        id: unescape(parts[1]),
                        name: unescape(parts[2]),
                        kind: SignatureKind::Photo(image),
                    });
                }
            }
            _ => {}
        }
    }
    out
}

pub(crate) fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" | "checked" => Some(true),
        "false" | "no" | "off" | "0" | "unchecked" | "" => Some(false),
        _ => None,
    }
}

pub(crate) fn humanize_name(name: &str) -> String {
    let cleaned = name.replace(['_', '-'], " ");
    let mut out = String::new();
    let mut upper = true;
    for ch in cleaned.chars() {
        if ch.is_whitespace() {
            upper = true;
            if !out.ends_with(' ') {
                out.push(' ');
            }
        } else if upper {
            out.extend(ch.to_uppercase());
            upper = false;
        } else {
            out.push(ch);
        }
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures_round_trip_through_preference_encoding() {
        let sigs = vec![
            Signature {
                id: "sig-1".into(),
                name: "Drawn name\twith tab".into(),
                kind: SignatureKind::Drawn {
                    strokes: vec![vec![[0.0, 0.2], [0.5, 0.8], [1.0, 0.1]]],
                    aspect: 2.75,
                },
            },
            Signature {
                id: "sig-2".into(),
                name: "Matt List".into(),
                kind: SignatureKind::Typed {
                    text: "Matt List | NZ".into(),
                    font: "script".into(),
                },
            },
            Signature {
                id: "sig-3".into(),
                name: "Signature 3".into(),
                kind: SignatureKind::Photo(SignatureImage::new(RgbaImage::from_fn(3, 2, |x, y| {
                    image::Rgba([20, 30, 120, (x * 100 + y) as u8])
                }))),
            },
        ];
        let encoded = encode_signatures(&sigs);
        assert_eq!(decode_signatures(&encoded), sigs);
    }

    #[test]
    fn crop_drawn_strokes_fills_the_box_and_keeps_aspect() {
        let raw = vec![vec![[0.25, 0.25], [0.75, 0.25], [0.75, 0.75], [0.25, 0.75]]];
        let (strokes, aspect) = crop_drawn_strokes(&raw, 2.4).unwrap();
        assert!((aspect - 2.4).abs() < 0.01);
        assert_eq!(strokes[0][0], [0.0, 0.0]);
        assert_eq!(strokes[0][2], [1.0, 1.0]);
    }
}
