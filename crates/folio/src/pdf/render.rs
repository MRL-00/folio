//! PDFium document reading, text geometry, off-thread page rendering, and the bounded image cache.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use pdfium_render::prelude::{PdfDocument, PdfPage, PdfRenderConfig, PdfiumError};
use rune::{Pixels, PositionedText, Waker};

use super::{
    CacheKey, PageContent, PageSize, PdfState, RenderResult, RenderTask, RenderedImage, TextResult,
};
use crate::shared::pdfium::{pdfium_wanted, with_pdfium, with_pdfium_background};

/// The decoded RGBA budget for page and thumbnail images, counted in pixel bytes.
pub(super) const CACHE_BUDGET_BYTES: usize = 96 * 1024 * 1024;
const MAX_PAGE_PIXELS: f32 = 4096.0;

static PDFIUM_WAKER: OnceLock<Mutex<Option<Waker>>> = OnceLock::new();

pub fn setup(_state: &mut crate::shared::AppState, waker: Waker) {
    let cell = PDFIUM_WAKER.get_or_init(|| Mutex::new(None));
    *cell.lock().unwrap_or_else(|e| e.into_inner()) = Some(waker);
    // Load the PDFium library now rather than in the frame that opens the first PDF.
    let _ = rune::task::spawn("folio pdfium load", || {
        let _ = with_pdfium_background(|_| Ok(()));
    });
}

pub(crate) fn wake() {
    if let Some(waker) = PDFIUM_WAKER
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .cloned()
    {
        waker();
    }
}

/// Read every page's size without loading page content or text geometry. This is cheap enough to
/// run while opening the document so the first frame can lay out page placeholders immediately.
pub(super) fn read_page_sizes(path: &Path) -> Result<Vec<PageSize>, String> {
    with_pdfium(|pdfium| {
        let document = pdfium.load_pdf_from_file(path, None)?;
        let count = document.pages().len() as usize;
        let mut pages = Vec::with_capacity(count);
        for index in 0..count {
            let size = document.pages().page_size(index as i32)?;
            pages.push(PageSize {
                width_pt: size.width().value.max(1.0),
                height_pt: size.height().value.max(1.0),
            });
        }
        Ok(pages)
    })
    .map_err(|message| format!("{}: {message}", path.display()))
}

/// Extract every page's text and character geometry off the UI thread, delivering one result for
/// the document revision that requested it.
pub(super) fn spawn_text_extraction(state: &mut PdfState) {
    let Some(path) = state.path.clone() else {
        state.text_pending = false;
        return;
    };
    let count = state.pages.len();
    if count == 0 {
        state.text_pending = false;
        return;
    }
    state.text_pending = true;
    let revision = state.revision;
    state.shared.revision.store(revision, Ordering::Release);
    let shared = Arc::clone(&state.shared);
    if rune::task::spawn("folio pdf text", move || {
        extract_text_worker(path, revision, count, shared);
    })
    .is_err()
    {
        state.text_pending = false;
    }
}

fn extract_text_worker(
    path: PathBuf,
    revision: u64,
    count: usize,
    shared: Arc<super::RenderShared>,
) {
    let mut texts = Vec::with_capacity(count);
    let mut start = 0;
    while start < count {
        if shared.revision.load(Ordering::Acquire) != revision {
            return;
        }
        let chunk = with_pdfium_background(|pdfium| {
            let document = pdfium.load_pdf_from_file(&path, None)?;
            let mut chunk = Vec::new();
            let mut cancelled = false;
            for index in start..count {
                if !chunk.is_empty() && pdfium_wanted() {
                    break;
                }
                if shared.revision.load(Ordering::Acquire) != revision {
                    cancelled = true;
                    break;
                }
                let page = document.pages().get(index as i32)?;
                let width = page.width().value.max(1.0);
                let height = page.height().value.max(1.0);
                chunk.push(extract_page_content(&page, width, height)?);
            }
            Ok((chunk, cancelled))
        });
        match chunk {
            Ok((_, true)) => return,
            Ok((chunk, false)) => {
                start += chunk.len();
                texts.extend(chunk);
            }
            Err(message) => {
                shared
                    .text_results
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(TextResult { revision, result: Err(message) });
                wake();
                return;
            }
        }
    }
    if shared.revision.load(Ordering::Acquire) != revision {
        return;
    }
    shared
        .text_results
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(TextResult { revision, result: Ok(texts) });
    wake();
}

fn extract_page_content(
    page: &PdfPage<'_>,
    page_width: f32,
    page_height: f32,
) -> Result<PageContent, PdfiumError> {
    let text_page = page.text()?;
    let mut raw: Vec<(char, [f32; 4])> = Vec::new();
    for item in text_page.chars().iter() {
        let Some(ch) = item.unicode_char() else { continue; };
        let bounds = item.loose_bounds().or_else(|_| item.tight_bounds()).ok();
        let rect = bounds.map_or([0.0; 4], |rect| {
            let width = rect.width().value.max(0.0);
            let height = rect.height().value.max(0.0);
            let x = rect.left().value;
            let top = (page_height - rect.top().value).clamp(0.0, page_height);
            [x, top, width, height]
        });
        raw.push((ch, rect));
    }

    let font_fallback = 8.0;
    let mut text = String::with_capacity(raw.len());
    let mut rects: Vec<[f32; 4]> = Vec::with_capacity(raw.len());
    let mut index = 0;
    while index < raw.len() {
        let (mut ch, mut rect) = raw[index];
        if ch == '\0' || ch == '\u{FEFF}' {
            index += 1;
            continue;
        }
        if ch == '\r' {
            if raw.get(index + 1).is_some_and(|(next, _)| *next == '\n') {
                index += 1;
                continue;
            }
            ch = '\n';
        }
        if ch == '\n' {
            rect = [0.0; 4];
        } else {
            if rect[2] <= 0.0 {
                let width = if ch.is_whitespace() {
                    font_fallback * 0.28
                } else {
                    0.0
                };
                rect[2] = width;
            }
            if rect[3] <= 0.0 && !ch.is_whitespace() {
                rect[3] = font_fallback;
            }
        }
        text.push(ch);
        rects.push(rect);
        index += 1;
    }

    let positioned = PositionedText::new(text.clone(), rects).view_box(page_width, page_height);
    Ok(PageContent { text, positioned })
}

pub(super) fn scale_bucket(scale: f32) -> u32 {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    (scale * 100_000.0).round().clamp(5000.0, 4_000_000.0) as u32
}

pub(super) fn render_scale(bucket: u32) -> f32 {
    bucket as f32 / 100_000.0
}

pub(super) fn page_pixel_size(page: &PageSize, scale: f32) -> (i32, i32) {
    let mut scale = scale.max(0.01);
    let max_side = page.width_pt.max(page.height_pt).max(1.0);
    if max_side * scale > MAX_PAGE_PIXELS {
        scale = MAX_PAGE_PIXELS / max_side;
    }
    let width = (page.width_pt * scale).round().clamp(1.0, MAX_PAGE_PIXELS) as i32;
    let height = (page.height_pt * scale).round().clamp(1.0, MAX_PAGE_PIXELS) as i32;
    (width, height)
}

pub(super) fn spawn_batch(state: &mut PdfState, tasks: Vec<RenderTask>) {
    if tasks.is_empty() {
        return;
    }
    let Some(path) = state.path.clone() else { return; };
    let shared = Arc::clone(&state.shared);
    let drawn = state.drawn.clone();
    let keys: Vec<CacheKey> = tasks.iter().map(|task| task.key).collect();
    let name = "folio pdf render";
    if rune::task::spawn(name, move || render_batch(path, drawn, tasks, shared)).is_err() {
        let mut pending = state.shared.pending.lock().unwrap_or_else(|e| e.into_inner());
        for key in keys {
            pending.remove(&key);
        }
    }
}

fn render_batch(
    path: PathBuf,
    drawn: Option<Arc<Vec<u8>>>,
    tasks: Vec<RenderTask>,
    shared: Arc<super::RenderShared>,
) {
    let mut wanted_count = 0;
    {
        let wanted = shared.wanted.lock().unwrap_or_else(|e| e.into_inner());
        for task in &tasks {
            if wanted.contains(&task.key) {
                wanted_count += 1;
            }
        }
    }
    if wanted_count == 0 {
        let mut pending = shared.pending.lock().unwrap_or_else(|e| e.into_inner());
        for task in tasks {
            pending.remove(&task.key);
        }
        return;
    }

    let mut delivered = vec![false; tasks.len()];
    let result = with_pdfium(|pdfium| {
        let document = match &drawn {
            Some(bytes) => pdfium.load_pdf_from_byte_slice(bytes, None)?,
            None => pdfium.load_pdf_from_file(&path, None)?,
        };
        for (index, task) in tasks.iter().enumerate() {
            let wanted = {
                let wanted = shared.wanted.lock().unwrap_or_else(|e| e.into_inner());
                wanted.contains(&task.key)
            };
            if !wanted {
                shared.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&task.key);
                delivered[index] = true;
                continue;
            }
            let rendered = render_one(&document, task);
            delivered[index] = true;
            deliver(&shared, task.key, rendered);
        }
        Ok(())
    });

    if let Err(message) = result {
        let mut pending = shared.pending.lock().unwrap_or_else(|e| e.into_inner());
        for (index, task) in tasks.iter().enumerate() {
            if !delivered[index] {
                pending.remove(&task.key);
                shared
                    .results
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(RenderResult { key: task.key, result: Err(message.clone()) });
            }
        }
        drop(pending);
        wake();
    }
}

fn render_one(
    document: &PdfDocument<'_>,
    task: &RenderTask,
) -> Result<RenderedImage, String> {
    let page = document
        .pages()
        .get(task.page as i32)
        .map_err(|e| format!("page {}: {e}", task.page + 1))?;
    let config = PdfRenderConfig::new()
        .set_fixed_size(task.px_w, task.px_h)
        .set_reverse_byte_order(true)
        .render_form_data(true);
    let bitmap = page
        .render_with_config(&config)
        .map_err(|e| format!("page {}: {e}", task.page + 1))?;
    let width = bitmap.width().max(1) as u32;
    let height = bitmap.height().max(1) as u32;
    let mut rgba = bitmap.as_rgba_bytes();
    let expected = width as usize * height as usize * 4;
    if rgba.len() != expected {
        rgba.resize(expected, 255);
    }
    let pixels = Pixels::from_rgba(width, height, rgba);
    Ok(RenderedImage { pixels, bytes: expected })
}

fn deliver(shared: &Arc<super::RenderShared>, key: CacheKey, result: Result<RenderedImage, String>) {
    shared
        .results
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(RenderResult { key, result });
    wake();
}

#[derive(Default)]
pub(super) struct ImageCache {
    entries: HashMap<CacheKey, CacheEntry>,
    failed: HashSet<CacheKey>,
    total_bytes: usize,
    tick: u64,
}

struct CacheEntry {
    pixels: Pixels,
    bytes: usize,
    last_used: u64,
}

impl ImageCache {
    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.failed.clear();
        self.total_bytes = 0;
    }

    pub(super) fn get(&self, key: &CacheKey) -> Option<&Pixels> {
        self.entries.get(key).map(|entry| &entry.pixels)
    }

    pub(super) fn has_or_failed(&self, key: &CacheKey) -> bool {
        self.entries.contains_key(key) || self.failed.contains(key)
    }

    pub(super) fn failed(&self, key: &CacheKey) -> bool {
        self.failed.contains(key)
    }

    pub(super) fn touch(&mut self, key: &CacheKey) {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        if let Some(entry) = self.entries.get_mut(key) {
            entry.last_used = tick;
        }
    }

    pub(super) fn best_for(&self, page: usize, want_scale: u32, thumb: bool) -> Option<Pixels> {
        let mut best: Option<(u32, u64, &Pixels)> = None;
        for (key, entry) in &self.entries {
            let (key_page, key_scale, key_thumb) = match *key {
                CacheKey::Page { page, scale } => (page, scale, false),
                CacheKey::Thumb { page, scale } => (page, scale, true),
            };
            if key_page != page || key_thumb != thumb {
                continue;
            }
            let distance = key_scale.abs_diff(want_scale);
            let better = match best {
                None => true,
                Some((best_distance, best_used, _)) => {
                    distance < best_distance
                        || (distance == best_distance && entry.last_used > best_used)
                }
            };
            if better {
                best = Some((distance, entry.last_used, &entry.pixels));
            }
        }
        best.map(|(_, _, pixels)| pixels.clone())
    }

    pub(super) fn insert(&mut self, key: CacheKey, pixels: Pixels, bytes: usize) {
        self.failed.remove(&key);
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        if let Some(old) = self.entries.insert(
            key,
            CacheEntry { pixels, bytes, last_used: tick },
        ) {
            self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
        }
        self.total_bytes = self.total_bytes.saturating_add(bytes);
        while self.total_bytes > CACHE_BUDGET_BYTES && self.entries.len() > 1 {
            let victim = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(key, _)| *key);
            let Some(victim) = victim else { break; };
            if victim == key {
                // Never evict the image that was just produced; evict the next oldest instead.
                let next_victim = self
                    .entries
                    .iter()
                    .filter(|(candidate, _)| **candidate != key)
                    .min_by_key(|(_, entry)| entry.last_used)
                    .map(|(key, _)| *key);
                if let Some(next_victim) = next_victim {
                    if let Some(removed) = self.entries.remove(&next_victim) {
                        self.total_bytes = self.total_bytes.saturating_sub(removed.bytes);
                    }
                } else {
                    break;
                }
            } else if let Some(removed) = self.entries.remove(&victim) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.bytes);
            }
        }
    }

    pub(super) fn mark_failed(&mut self, key: CacheKey) {
        self.failed.insert(key);
    }

    #[cfg(test)]
    pub(super) fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    #[cfg(test)]
    pub(super) fn entry_count(&self) -> usize {
        self.entries.len()
    }
}

#[derive(Default)]
pub(super) struct ScrollProbe {
    pub(super) offset_y: AtomicU32,
    pub(super) viewport_h: AtomicU32,
}

impl ScrollProbe {
    pub(super) fn set(&self, offset_y: f32, viewport_h: f32) {
        self.offset_y.store(offset_y.to_bits(), Ordering::Relaxed);
        self.viewport_h.store(viewport_h.to_bits(), Ordering::Relaxed);
    }

    pub(super) fn offset_y(&self) -> f32 {
        f32::from_bits(self.offset_y.load(Ordering::Relaxed))
    }

    pub(super) fn viewport_h(&self) -> f32 {
        f32::from_bits(self.viewport_h.load(Ordering::Relaxed))
    }
}
