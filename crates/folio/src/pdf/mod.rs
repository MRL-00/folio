//! PDF viewer (Part 2): PDFium page rendering into Rune images, virtualized scrolling, zoom,
//! thumbnails, text selection and search.

mod render;
mod view;

use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

use rune::{Pixels, PositionedText, TextEdit, Tx};

use crate::shared::{AppState, OpenDocument};

pub(crate) use render::wake;
pub use render::setup;
pub use view::{
    pill_controls, scene_dark, scene_dark_zoom_150, scene_scrolled, scene_search,
    scene_zoom_150, scene_zoom_75, thumbnails, view,
};

use render::{scale_bucket, ImageCache, ScrollProbe};

pub(super) const MIN_ZOOM: f32 = 0.25;
pub(super) const MAX_ZOOM: f32 = 4.0;
pub(super) const ROW_PAD_TOP: f32 = 14.0;
pub(super) const ROW_PAD_BOTTOM: f32 = 20.0;
/// Space kept clear under the last page so the floating toolbar never sits on it.
pub(super) const TOOLBAR_CLEARANCE: f32 = 72.0;
/// Widest a page gets at Fit Width, so wide windows keep a comfortable reading measure.
pub(super) const READING_WIDTH: f32 = 680.0;
/// Canvas left on each side of a page at Fit Width.
pub(super) const SIDE_MARGIN: f32 = 40.0;
pub(super) const ROW_EXTRA: f32 = ROW_PAD_TOP + ROW_PAD_BOTTOM;
pub(super) const THUMB_WIDTH: f32 = 128.0;
pub(super) const THUMB_FOOTER: f32 = 26.0;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PdfStatus {
    #[default]
    Unloaded,
    Loaded { page_count: usize },
    Error(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ZoomMode {
    #[default]
    Manual,
    FitWidth,
    /// The whole current page fits the viewport above the floating toolbar.
    FitPage,
}

impl ZoomMode {
    pub(super) fn follows_viewport(self) -> bool {
        matches!(self, ZoomMode::FitWidth | ZoomMode::FitPage)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PageSize {
    pub(super) width_pt: f32,
    pub(super) height_pt: f32,
}

pub(super) struct PageContent {
    pub(super) text: String,
    pub(super) positioned: PositionedText,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SearchMatch {
    pub(super) page: usize,
    pub(super) range: Range<usize>,
}

pub(super) struct SearchState {
    pub(super) open: bool,
    pub(super) query: TextEdit,
    pub(super) matches: Vec<SearchMatch>,
    pub(super) current: usize,
}

impl Default for SearchState {
    fn default() -> Self {
        Self {
            open: false,
            query: TextEdit::new(""),
            matches: Vec::new(),
            current: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum CacheKey {
    Page { page: usize, scale: u32 },
    Thumb { page: usize, scale: u32 },
}

pub(super) struct RenderTask {
    pub(super) key: CacheKey,
    pub(super) page: usize,
    pub(super) px_w: i32,
    pub(super) px_h: i32,
}

pub(super) struct RenderedImage {
    pub(super) pixels: Pixels,
    pub(super) bytes: usize,
}

pub(super) struct RenderResult {
    pub(super) key: CacheKey,
    pub(super) result: Result<RenderedImage, String>,
}

pub(super) struct TextResult {
    pub(super) revision: u64,
    pub(super) result: Result<Vec<PageContent>, String>,
}

#[derive(Default)]
pub(super) struct RenderShared {
    pub(super) results: Mutex<Vec<RenderResult>>,
    pub(super) text_results: Mutex<Vec<TextResult>>,
    pub(super) pending: Mutex<HashSet<CacheKey>>,
    pub(super) wanted: Mutex<HashSet<CacheKey>>,
    pub(super) revision: AtomicU64,
}

pub struct PdfState {
    pub status: PdfStatus,
    pub current_page: usize,
    pub zoom_percent: u32,
    pub(super) zoom: f32,
    pub(super) zoom_mode: ZoomMode,
    pub(super) thumbs_open: bool,
    pub(super) path: Option<PathBuf>,
    /// Bytes the pages are drawn from in place of the file, see [`reload`].
    pub(super) drawn: Option<Arc<Vec<u8>>>,
    pub(super) pages: Vec<PageSize>,
    pub(super) texts: Vec<PageContent>,
    pub(super) text_pending: bool,
    cache: ImageCache,
    pub(super) shared: Arc<RenderShared>,
    probe: Arc<ScrollProbe>,
    pub(super) viewport: (f32, f32),
    pub(super) device_scale: f32,
    pub(super) revision: u64,
    pub(super) visible_pages: Range<usize>,
    pub(super) thumb_visible: Range<usize>,
    pub(super) pending_scroll: Option<usize>,
    pub(super) search: SearchState,
}

impl Default for PdfState {
    fn default() -> Self {
        Self {
            status: PdfStatus::Unloaded,
            current_page: 1,
            zoom_percent: 100,
            zoom: 1.0,
            zoom_mode: ZoomMode::Manual,
            thumbs_open: false,
            path: None,
            drawn: None,
            pages: Vec::new(),
            texts: Vec::new(),
            text_pending: false,
            cache: ImageCache::default(),
            shared: Arc::new(RenderShared::default()),
            probe: Arc::new(ScrollProbe::default()),
            viewport: (760.0, 600.0),
            device_scale: 1.0,
            revision: 0,
            visible_pages: 0..0,
            thumb_visible: 0..0,
            pending_scroll: None,
            search: SearchState::default(),
        }
    }
}

impl PdfState {
    pub fn page_count(&self) -> Option<usize> {
        match self.status {
            PdfStatus::Loaded { page_count } => Some(page_count),
            _ => None,
        }
    }

    pub(super) fn page_row_height(&self, index: usize) -> f32 {
        self.pages
            .get(index)
            .map(|page| page.height_pt * self.zoom + ROW_EXTRA)
            .unwrap_or(0.0)
    }

    pub(super) fn page_offset(&self, index: usize) -> f32 {
        let count = index.min(self.pages.len());
        (0..count).map(|i| self.page_row_height(i)).sum()
    }

    pub(super) fn page_at_scroll_y(&self, y: f32) -> Option<usize> {
        if self.pages.is_empty() {
            return None;
        }
        let y = y.max(0.0);
        let mut top = 0.0;
        for (index, _) in self.pages.iter().enumerate() {
            let height = self.page_row_height(index);
            if y < top + height {
                return Some(index);
            }
            top += height;
        }
        Some(self.pages.len() - 1)
    }

    pub(super) fn current_page_from_probe(&self) -> Option<usize> {
        let offset = self.probe.offset_y().max(0.0);
        let viewport = self.probe.viewport_h();
        let line = offset + if viewport > 0.0 { viewport * 0.5 } else { 0.0 };
        self.page_at_scroll_y(line).map(|index| index + 1)
    }

    pub(super) fn max_page_width(&self) -> f32 {
        self.pages
            .iter()
            .map(|page| page.width_pt)
            .fold(612.0, f32::max)
    }

    pub(super) fn page_scale(&self) -> u32 {
        scale_bucket(self.zoom * self.device_scale.max(0.01))
    }

    pub(super) fn thumb_scale(&self) -> u32 {
        scale_bucket(self.device_scale.max(0.01))
    }

    pub(super) fn thumbs_shown(&self, state: &AppState) -> bool {
        state.layout == crate::shared::Layout::Sidebar || self.thumbs_open
    }
}

/// Open a PDF path with PDFium, reading its page sizes and text geometry. Called whenever a PDF
/// is routed to the viewer (from the scene setup, Open dialog, Finder open-with, or drag and drop).
pub fn open_file(state: &mut PdfState, path: &Path) {
    state.path = Some(path.to_path_buf());
    state.drawn = None;
    state.current_page = 1;
    state.zoom_mode = ZoomMode::FitWidth;
    state.search.open = false;
    state.search.query = TextEdit::new("");
    state.search.matches.clear();
    state.search.current = 0;
    state.cache.clear();
    state.pending_scroll = None;
    state.thumb_visible = 0..0;
    state.revision = state.revision.wrapping_add(1);
    state.texts.clear();
    state.text_pending = false;
    state.shared.revision.store(state.revision, std::sync::atomic::Ordering::Release);
    {
        let mut pending = state.shared.pending.lock().unwrap_or_else(|e| e.into_inner());
        pending.clear();
        state.shared.results.lock().unwrap_or_else(|e| e.into_inner()).clear();
        state.shared.text_results.lock().unwrap_or_else(|e| e.into_inner()).clear();
        state.shared.wanted.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
    match render::read_page_sizes(path) {
        Ok(pages) => {
            let page_count = pages.len();
            state.pages = pages;
            state.status = PdfStatus::Loaded { page_count };
            state.visible_pages = 0..page_count.min(1);
            render::spawn_text_extraction(state);
            let label = if page_count == 1 { "page" } else { "pages" };
            eprintln!("folio: opened PDF {} ({page_count} {label})", path.display());
        }
        Err(message) => {
            state.pages.clear();
            state.texts.clear();
            state.visible_pages = 0..0;
            state.status = PdfStatus::Error(message.clone());
            eprintln!("folio: could not open PDF {}: {message}", path.display());
        }
    }
}

/// Re-render after Part 3 (forms) changes the document, preserving zoom and page position.
/// `drawn` replaces the file as what the pages are drawn from.
pub fn reload(state: &mut AppState, drawn: Option<Vec<u8>>) {
    let Some(OpenDocument::Pdf(file)) = &state.document else { return; };
    let path = file.path.clone();
    let page = state.pdf.current_page;
    let zoom = state.pdf.zoom;
    let zoom_mode = state.pdf.zoom_mode;
    let thumbs_open = state.pdf.thumbs_open;
    let search_open = state.pdf.search.open;
    let query = state.pdf.search.query.text.clone();
    let revision = state.pdf.revision;

    state.pdf.cache.clear();
    state.pdf.texts.clear();
    state.pdf.text_pending = false;
    state.pdf.thumb_visible = 0..0;
    state.pdf.path = Some(path.clone());
    state.pdf.drawn = drawn.map(Arc::new);
    state.pdf.revision = revision.wrapping_add(1);
    state
        .pdf
        .shared
        .revision
        .store(state.pdf.revision, std::sync::atomic::Ordering::Release);
    {
        let mut pending = state.pdf.shared.pending.lock().unwrap_or_else(|e| e.into_inner());
        pending.clear();
        state.pdf.shared.results.lock().unwrap_or_else(|e| e.into_inner()).clear();
        state.pdf.shared.text_results.lock().unwrap_or_else(|e| e.into_inner()).clear();
        state.pdf.shared.wanted.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
    match render::read_page_sizes(&path) {
        Ok(pages) => {
            let page_count = pages.len();
            state.pdf.pages = pages;
            state.pdf.status = PdfStatus::Loaded { page_count };
            state.pdf.current_page = page.min(page_count.max(1)).max(1);
            state.pdf.visible_pages =
                (state.pdf.current_page - 1)..page_count.min(state.pdf.current_page);
            render::spawn_text_extraction(&mut state.pdf);
        }
        Err(message) => {
            state.pdf.status = PdfStatus::Error(message);
            state.pdf.pages.clear();
        }
    }
    state.pdf.zoom = zoom;
    state.pdf.zoom_percent = (zoom * 100.0).round() as u32;
    state.pdf.zoom_mode = zoom_mode;
    state.pdf.thumbs_open = thumbs_open;
    state.pdf.search.open = search_open;
    state.pdf.search.query = TextEdit::new(query);
    state.pdf.search.current = 0;
    state.pdf.search.matches.clear();
    request_visible_pages(state);
}

/// All page text, one string per page, for the Part 5 agent panel. Page strings are empty until
/// the background text extraction has landed.
pub fn page_text(state: &AppState) -> Vec<String> {
    if state.pdf.texts.len() == state.pdf.pages.len() {
        state
            .pdf
            .texts
            .iter()
            .map(|content| content.text.clone())
            .collect()
    } else {
        vec![String::new(); state.pdf.pages.len()]
    }
}

pub(super) fn update_search_matches(pdf: &mut PdfState, scroll_to_first: bool) {
    let query = pdf.search.query.text.clone();
    let mut matches = Vec::new();
    if !query.trim().is_empty() {
        for (page, content) in pdf.texts.iter().enumerate() {
            for range in find_matches_ci(&content.text, &query) {
                matches.push(SearchMatch { page, range });
            }
        }
    }
    pdf.search.matches = matches;
    pdf.search.current = 0;
    if scroll_to_first && !pdf.search.matches.is_empty() {
        let first = pdf.search.matches[0].clone();
        pdf.current_page = first.page + 1;
    }
}

pub(super) fn find_matches_ci(text: &str, query: &str) -> Vec<Range<usize>> {
    let query_lower: String = query.chars().flat_map(char::to_lowercase).collect();
    if query_lower.is_empty() {
        return Vec::new();
    }
    let lower = text.to_lowercase();
    if lower.len() == text.len() {
        return lower
            .match_indices(&query_lower)
            .map(|(start, matched)| start..start + matched.len())
            .collect();
    }
    let chars: Vec<(char, usize, usize)> = text
        .char_indices()
        .map(|(start, ch)| (ch, start, start + ch.len_utf8()))
        .collect();
    let query_chars: Vec<char> = query_lower.chars().collect();
    let mut out = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let mut matched = 0;
        let mut cursor = index;
        while cursor < chars.len() && matched < query_chars.len() {
            let (ch, _, _) = chars[cursor];
            let mut progress = 0;
            let mut ok = true;
            for lower_ch in ch.to_lowercase() {
                if matched + progress >= query_chars.len()
                    || query_chars[matched + progress] != lower_ch
                {
                    ok = false;
                    break;
                }
                progress += 1;
            }
            if !ok || progress == 0 {
                break;
            }
            matched += progress;
            cursor += 1;
        }
        if matched == query_chars.len() && cursor > index {
            let start = chars[index].1;
            let end = chars[cursor - 1].2;
            out.push(start..end);
            index = cursor;
        } else {
            index += 1;
        }
    }
    out
}

pub(super) fn desired_keys(pdf: &PdfState) -> Vec<(CacheKey, usize, bool)> {
    let count = pdf.pages.len();
    if count == 0 {
        return Vec::new();
    }
    let mut keys = Vec::new();
    let page_scale = pdf.page_scale();
    let page_range = if pdf.visible_pages.is_empty() {
        0..count.min(1)
    } else {
        pdf.visible_pages.clone()
    };
    for page in page_range {
        if page < count {
            keys.push((CacheKey::Page { page, scale: page_scale }, page, false));
        }
    }
    if pdf.thumb_visible.start < pdf.thumb_visible.end {
        let thumb_scale = pdf.thumb_scale();
        for page in pdf.thumb_visible.clone() {
            if page < count {
                keys.push((CacheKey::Thumb { page, scale: thumb_scale }, page, true));
            }
        }
    }
    keys
}

/// The page after the visible ones, then the page before, so turning a page shows it at once.
/// Empty when they would not fit in the cache beside the visible pages.
fn neighbour_keys(pdf: &PdfState) -> Vec<(CacheKey, usize, bool)> {
    let scale = pdf.page_scale();
    let visible = &pdf.visible_pages;
    if visible.is_empty() {
        return Vec::new();
    }
    let neighbours: Vec<usize> = [Some(visible.end), visible.start.checked_sub(1)]
        .into_iter()
        .flatten()
        .filter(|page| *page < pdf.pages.len())
        .collect();
    let bytes: usize = visible
        .clone()
        .chain(neighbours.iter().copied())
        .filter_map(|page| pdf.pages.get(page))
        .map(|size| {
            let (w, h) = render::page_pixel_size(size, render::render_scale(scale));
            w as usize * h as usize * 4
        })
        .sum();
    if bytes > render::CACHE_BUDGET_BYTES * 3 / 4 {
        return Vec::new();
    }
    neighbours
        .into_iter()
        .map(|page| (CacheKey::Page { page, scale }, page, false))
        .collect()
}

pub(super) fn request_visible_pages(state: &mut AppState) {
    let mut desired = desired_keys(&state.pdf);
    for (key, _, _) in &desired {
        state.pdf.cache.touch(key);
    }
    // One neighbour at a time, and only once everything visible is drawn, so a page the reader
    // scrolls to never waits behind more than one of them.
    if desired.iter().all(|(key, _, _)| state.pdf.cache.has_or_failed(key)) {
        let neighbours = neighbour_keys(&state.pdf);
        for (key, _, _) in &neighbours {
            state.pdf.cache.touch(key);
        }
        desired.extend(
            neighbours.into_iter().find(|(key, _, _)| !state.pdf.cache.has_or_failed(key)),
        );
    }
    {
        let mut wanted = state.pdf.shared.wanted.lock().unwrap_or_else(|e| e.into_inner());
        wanted.clear();
        for (key, _, _) in &desired {
            wanted.insert(*key);
        }
    }
    let mut tasks = Vec::new();
    {
        let mut pending = state.pdf.shared.pending.lock().unwrap_or_else(|e| e.into_inner());
        for (key, page, thumb) in desired {
            if state.pdf.cache.has_or_failed(&key) || pending.contains(&key) {
                continue;
            }
            let Some(size) = state.pdf.pages.get(page) else { continue; };
            let (px_w, px_h) = if thumb {
                let display_w = THUMB_WIDTH;
                let display_h = (size.height_pt / size.width_pt.max(1.0)).max(0.01) * display_w;
                let scale = render::render_scale(match key {
                    CacheKey::Page { scale, .. } | CacheKey::Thumb { scale, .. } => scale,
                });
                (
                    (display_w * scale).round().clamp(1.0, 1024.0) as i32,
                    (display_h * scale).round().clamp(1.0, 1024.0) as i32,
                )
            } else {
                let scale = match key {
                    CacheKey::Page { scale, .. } | CacheKey::Thumb { scale, .. } => scale,
                };
                render::page_pixel_size(size, render::render_scale(scale))
            };
            pending.insert(key);
            tasks.push(RenderTask { key, page, px_w, px_h });
        }
    }
    if !tasks.is_empty() {
        render::spawn_batch(&mut state.pdf, tasks);
    }
}

pub(super) fn apply_zoom(state: &mut AppState, zoom: f32, mode: ZoomMode) {
    let zoom = if zoom.is_finite() { zoom.clamp(MIN_ZOOM, MAX_ZOOM) } else { 1.0 };
    state.pdf.zoom = zoom;
    state.pdf.zoom_percent = (zoom * 100.0).round().clamp(1.0, 10000.0) as u32;
    state.pdf.zoom_mode = mode;
    request_visible_pages(state);
}

pub(super) fn zoom_in(state: &mut AppState) {
    let next = state.pdf.zoom * 1.1;
    apply_zoom(state, next, ZoomMode::Manual);
}

pub(super) fn zoom_out(state: &mut AppState) {
    let next = state.pdf.zoom / 1.1;
    apply_zoom(state, next, ZoomMode::Manual);
}

pub(super) fn actual_size(state: &mut AppState) {
    apply_zoom(state, 1.0, ZoomMode::Manual);
}

pub(super) fn fit_zoom_for(pdf: &PdfState, page_index: usize) -> f32 {
    fit_zoom(pdf, page_index, ZoomMode::FitWidth)
}

/// The zoom a fit mode wants for one page at the current viewport. `Manual` keeps the zoom.
pub(super) fn fit_zoom(pdf: &PdfState, page_index: usize, mode: ZoomMode) -> f32 {
    let (width, height) = pdf
        .pages
        .get(page_index)
        .map(|page| (page.width_pt, page.height_pt))
        .unwrap_or_else(|| (pdf.max_page_width(), pdf.max_page_width() * 1.414));
    let by_width = (pdf.viewport.0 - 2.0 * SIDE_MARGIN).clamp(120.0, READING_WIDTH) / width.max(1.0);
    let zoom = match mode {
        ZoomMode::Manual => pdf.zoom,
        ZoomMode::FitWidth => by_width,
        ZoomMode::FitPage => {
            let room = pdf.viewport.1 - ROW_PAD_TOP - TOOLBAR_CLEARANCE;
            by_width.min(room.max(120.0) / height.max(1.0))
        }
    };
    zoom.clamp(MIN_ZOOM, MAX_ZOOM)
}

pub(super) fn fit_width(state: &mut AppState) {
    let zoom = fit_zoom_for(&state.pdf, state.pdf.current_page.saturating_sub(1));
    apply_zoom(state, zoom, ZoomMode::FitWidth);
}

pub(super) fn fit_page(state: &mut AppState) {
    let zoom = fit_zoom(&state.pdf, state.pdf.current_page.saturating_sub(1), ZoomMode::FitPage);
    apply_zoom(state, zoom, ZoomMode::FitPage);
}

pub(super) fn go_to_page(state: &mut AppState, page_index: usize, tx: &mut Tx) {
    let count = state.pdf.pages.len();
    if count == 0 {
        return;
    }
    let page = page_index.min(count - 1);
    state.pdf.current_page = page + 1;
    state.pdf.pending_scroll = None;
    let y = state.pdf.page_offset(page);
    tx.scroll_to_instant("pdf-pages", 0.0, y);
}

/// Shell `poll` registration: drains render completions, updates the current page and schedules any
/// needed page/thumbnail renders.
pub fn poll(state: &mut AppState, _now: f64, tx: &mut Tx) -> bool {
    if !matches!(state.document, Some(OpenDocument::Pdf(_))) {
        return false;
    }
    let mut changed = false;
    let scale = tx.scale();
    if scale.is_finite() && scale > 0.0 && (state.pdf.device_scale - scale).abs() > 0.001 {
        state.pdf.device_scale = scale;
        changed = true;
    }

    let results = {
        let mut results = state.pdf.shared.results.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *results)
    };
    if !results.is_empty() {
        for result in results {
            state
                .pdf
                .shared
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&result.key);
            match result.result {
                Ok(image) => state.pdf.cache.insert(result.key, image.pixels, image.bytes),
                Err(_) => state.pdf.cache.mark_failed(result.key),
            }
        }
        changed = true;
    }

    let text_results = {
        let mut queued = state
            .pdf
            .shared
            .text_results
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *queued)
    };
    if !text_results.is_empty() {
        for result in text_results {
            if result.revision != state.pdf.revision {
                continue;
            }
            state.pdf.text_pending = false;
            match result.result {
                Ok(texts) => {
                    state.pdf.texts = texts;
                    if !state.pdf.search.query.text.trim().is_empty() {
                        update_search_matches(&mut state.pdf, false);
                        if state.pdf.search.open
                            && let Some(first) = state.pdf.search.matches.first().cloned()
                        {
                            state.pdf.current_page = first.page + 1;
                            view::scroll_to_match(state, 0, tx);
                        }
                    }
                }
                Err(message) => {
                    state.pdf.texts.clear();
                    eprintln!("folio: could not extract PDF text: {message}");
                }
            }
            changed = true;
        }
    }

    if matches!(state.document, Some(OpenDocument::Pdf(_))) {
        if let Some(page) = state.pdf.current_page_from_probe() {
            if page != state.pdf.current_page {
                state.pdf.current_page = page;
                if state.pdf.zoom_mode.follows_viewport() {
                    let zoom = fit_zoom(&state.pdf, page.saturating_sub(1), state.pdf.zoom_mode);
                    state.pdf.zoom = zoom;
                    state.pdf.zoom_percent = (zoom * 100.0).round().clamp(1.0, 10000.0) as u32;
                }
                changed = true;
            }
        }
        if !state.pdf.thumbs_shown(state) {
            state.pdf.thumb_visible = 0..0;
        }
        request_visible_pages(state);
    }
    changed
}

pub fn settle_ready(state: &AppState) -> bool {
    if !matches!(state.document, Some(OpenDocument::Pdf(_))) {
        return true;
    }
    if !matches!(state.pdf.status, PdfStatus::Loaded { .. }) {
        return true;
    }
    if state.pdf.text_pending {
        return false;
    }
    if !state
        .pdf
        .shared
        .text_results
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_empty()
    {
        return false;
    }
    let desired: Vec<CacheKey> = desired_keys(&state.pdf).into_iter().map(|(key, _, _)| key).collect();
    if desired.is_empty() {
        return true;
    }
    if !state
        .pdf
        .shared
        .results
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_empty()
    {
        return false;
    }
    let pending = state.pdf.shared.pending.lock().unwrap_or_else(|e| e.into_inner());
    if desired.iter().any(|key| pending.contains(key)) {
        return false;
    }
    desired
        .iter()
        .all(|key| state.pdf.cache.get(key).is_some() || state.pdf.cache.failed(key))
}

/// Key handler registered from the shell's `on_key`: zoom shortcuts, search, and match navigation.
pub fn on_key(state: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if !matches!(state.document, Some(OpenDocument::Pdf(_))) {
        return false;
    }
    let key = &ev.key;
    if ev.is_command('f') {
        state.pdf.search.open = true;
        update_search_matches(&mut state.pdf, false);
        if let Some(first) = state.pdf.search.matches.first().cloned() {
            state.pdf.current_page = first.page + 1;
            view::scroll_to_match(state, 0, tx);
        }
        tx.focus("pdf-search-input", true);
        return true;
    }
    if ev.is_command('g') {
        if ev.mods.shift {
            view::previous_match(state, tx);
        } else {
            view::next_match(state, tx);
        }
        return true;
    }
    match key {
        rune::Key::Command('+') | rune::Key::Command('=') => {
            zoom_in(state);
            true
        }
        rune::Key::Command('-') => {
            zoom_out(state);
            true
        }
        rune::Key::Command('0') => {
            actual_size(state);
            true
        }
        rune::Key::Command('9') => {
            fit_width(state);
            true
        }
        rune::Key::Escape if state.pdf.search.open => {
            state.pdf.search.open = false;
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use rune::{
        App, AppSpec, Env, Key, KeyEvent, MagnifyEvent, Mods, Runtime,
    };

    use super::*;
    use crate::shared::Layout;
    use crate::shell;

    fn test_spec() -> AppSpec<AppState> {
        AppSpec::<AppState> {
            min_size: Some((760.0, 520.0)),
            scenes: &[],
            setup: Some(setup),
            on_key: Some(shell::on_key),
            poll: Some(shell::poll),
            ..AppSpec::new("Folio test", (1080.0, 720.0), AppState::default, shell::view)
        }
    }

    fn runtime_with_state(state: AppState) -> Runtime<AppState> {
        App::new(test_spec())
            .with_state(state)
            .headless_runtime((1080.0, 720.0), Env::new(false, 2.0))
    }

    fn runtime_with_scene(scene: fn(&mut AppState)) -> Runtime<AppState> {
        let mut state = AppState::default();
        scene(&mut state);
        runtime_with_state(state)
    }

    fn pump_until(rt: &mut Runtime<AppState>, mut ready: impl FnMut(&AppState) -> bool) {
        for _ in 0..300 {
            rt.frame(1.0 / 60.0);
            if ready(&rt.state) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("timed out waiting for PDF state");
    }

    fn pump_settle(rt: &mut Runtime<AppState>) {
        pump_until(rt, settle_ready);
        rt.frame(1.0 / 60.0);
    }

    fn cmd_mods() -> Mods {
        Mods { cmd: true, logo: true, ..Mods::default() }
    }

    fn click(rt: &mut Runtime<AppState>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| {
            let keys: Vec<String> = rt
                .elements()
                .into_iter()
                .filter_map(|element| element.key)
                .filter(|key| key.contains("thumb") || key.contains("pdf-"))
                .collect();
            panic!("missing {key}; keys={keys:?}")
        });
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn pdf_document_loads_page_sizes_immediately_and_extracts_text_off_thread() {
        let state = AppState::default();
        assert_eq!(state.pdf.page_count(), Some(3));
        assert_eq!(state.pdf.pages.len(), 3);
        assert!(state.pdf.pages[0].width_pt > 500.0);
        assert!(state.pdf.pages[0].height_pt > 700.0);
        assert!(state.pdf.text_pending, "text extraction must start in the background");
        assert!(state.pdf.texts.is_empty(), "open must not wait for text geometry");
        assert_eq!(page_text(&state), vec![String::new(); 3]);

        let mut rt = runtime_with_state(state);
        rt.frame(0.0);
        pump_until(&mut rt, |s| !s.pdf.text_pending && s.pdf.texts.len() == 3);
        let texts = page_text(&rt.state);
        assert_eq!(texts.len(), 3);
        assert!(
            texts[0].contains("Independent Contractor Agreement"),
            "unexpected page 1 text: {:?}",
            texts[0]
        );
        assert!(texts[0].contains("page 1 of 3"), "{:?}", texts[0]);
        assert!(texts[0].lines().count() >= 2);
        assert_eq!(rt.state.pdf.texts[0].text, texts[0]);
        assert!(!rt.state.pdf.texts[0].positioned.is_empty());
    }

    #[test]
    fn fit_width_renders_one_texel_per_screen_pixel() {
        let page = PageSize { width_pt: 612.0, height_pt: 792.0 };
        for width in [846, 1692, 1701] {
            let bucket = scale_bucket(width as f32 / page.width_pt);
            assert_eq!(render::page_pixel_size(&page, render::render_scale(bucket)).0, width);
        }
    }

    #[test]
    fn pages_render_off_thread_crisp_at_retina_zoom_and_cache_stays_bounded() {
        let mut rt = runtime_with_scene(scene_zoom_150);
        rt.frame(0.0);
        let scale = scale_bucket(1.5 * 2.0);
        let key = CacheKey::Page { page: 0, scale };
        assert!(
            rt.state.pdf.cache.get(&key).is_none(),
            "page must not be rendered synchronously on the UI thread"
        );
        pump_until(&mut rt, |s| s.pdf.cache.get(&key).is_some());
        rt.frame(1.0 / 60.0);
        assert!(rt.find("pdf-image-0").is_some());

        let pixels = rt.state.pdf.cache.get(&key).unwrap();
        let expected = render::page_pixel_size(&rt.state.pdf.pages[0], render::render_scale(scale));
        assert_eq!(pixels.size(), (expected.0 as u32, expected.1 as u32));
        assert!(
            expected.0 >= 1800 && expected.1 >= 2300,
            "150% on a 2x display should render ~3x PDF points: {expected:?}"
        );
        assert!(rt.state.pdf.cache.total_bytes() <= render::CACHE_BUDGET_BYTES);
        assert_eq!(
            rt.state.pdf.cache.total_bytes(),
            expected.0 as usize * expected.1 as usize * 4
        );
    }

    #[test]
    fn cache_evicts_least_recently_used_pixel_bytes_above_budget() {
        let mut cache = ImageCache::default();
        let bytes = render::CACHE_BUDGET_BYTES * 6 / 10;
        for page in 0..3 {
            let pixels = Pixels::from_rgba(1, 1, vec![255, 255, 255, 255]);
            cache.insert(CacheKey::Page { page, scale: 100 }, pixels, bytes);
        }
        assert!(cache.total_bytes() <= render::CACHE_BUDGET_BYTES);
        assert_eq!(cache.entry_count(), 1);
        assert!(cache.get(&CacheKey::Page { page: 0, scale: 100 }).is_none());
        assert!(cache.get(&CacheKey::Page { page: 2, scale: 100 }).is_some());
    }

    #[test]
    fn zoom_shortcuts_actual_size_fit_width_and_pinch_work() {
        let mut rt = runtime_with_scene(|s| {
            s.layout = Layout::Floating;
        });
        rt.frame(0.0);
        pump_settle(&mut rt);
        // A new PDF opens at a reading width: margins on each side, capped on wide windows.
        assert_eq!(rt.state.pdf.zoom_mode, ZoomMode::FitWidth);
        let first = rt.state.pdf.pages[0];
        let want = (rt.state.pdf.viewport.0 - 2.0 * SIDE_MARGIN).min(READING_WIDTH);
        assert!((first.width_pt * rt.state.pdf.zoom - want).abs() < 0.5);
        rt.key(KeyEvent { key: Key::Command('0'), mods: cmd_mods() });
        rt.frame(1.0 / 60.0);

        rt.key(KeyEvent { key: Key::Command('+'), mods: cmd_mods() });
        rt.frame(1.0 / 60.0);
        assert!((rt.state.pdf.zoom - 1.1).abs() < 0.01);
        assert_eq!(rt.state.pdf.zoom_mode, ZoomMode::Manual);
        let crisp = CacheKey::Page { page: 0, scale: scale_bucket(rt.state.pdf.zoom * 2.0) };
        pump_until(&mut rt, |s| s.pdf.cache.get(&crisp).is_some());

        rt.key(KeyEvent { key: Key::Command('-'), mods: cmd_mods() });
        rt.frame(1.0 / 60.0);
        assert!((rt.state.pdf.zoom - 1.0).abs() < 0.01);

        rt.key(KeyEvent { key: Key::Command('9'), mods: cmd_mods() });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.pdf.zoom_mode, ZoomMode::FitWidth);
        assert!(rt.state.pdf.zoom > 0.5 && rt.state.pdf.zoom < 2.0);

        rt.key(KeyEvent { key: Key::Command('0'), mods: cmd_mods() });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.pdf.zoom, 1.0);
        assert_eq!(rt.state.pdf.zoom_percent, 100);

        let (x, y) = rt.find("pdf-pages").unwrap();
        rt.magnify_event(MagnifyEvent::new(0.25).at(x, y));
        rt.frame(1.0 / 60.0);
        assert!(rt.state.pdf.zoom > 1.2);
        assert_eq!(rt.state.pdf.zoom_mode, ZoomMode::Manual);

        click(&mut rt, "pdf-fit-page");
        assert_eq!(rt.state.pdf.zoom_mode, ZoomMode::FitPage);
        let room = rt.state.pdf.viewport.1 - ROW_PAD_TOP - TOOLBAR_CLEARANCE;
        assert!(first.height_pt * rt.state.pdf.zoom <= room + 0.5);
        click(&mut rt, "pdf-fit-page");
        assert_eq!(rt.state.pdf.zoom_mode, ZoomMode::FitWidth);
    }

    #[test]
    fn search_shortcut_typing_highlights_and_next_previous() {
        let mut rt = runtime_with_scene(|s| {
            s.layout = Layout::Floating;
            s.pdf.thumbs_open = false;
        });
        rt.frame(0.0);
        pump_settle(&mut rt);

        rt.key(KeyEvent { key: Key::Command('f'), mods: cmd_mods() });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.pdf.search.open);
        assert!(rt.find("pdf-search-input").is_some());

        rt.paste("Agreement");
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.pdf.search.query.text, "Agreement");
        let total = rt.state.pdf.search.matches.len();
        assert!(total >= 2, "expected multiple Agreement matches, got {total}");
        assert_eq!(rt.state.pdf.search.current, 0);
        assert!(rt.state.pdf.cache.get(&CacheKey::Page {
            page: 0,
            scale: scale_bucket(rt.state.pdf.zoom * 2.0),
        }).is_some() || rt.state.pdf.shared.pending.lock().unwrap().len() > 0);

        rt.key(KeyEvent { key: Key::Command('g'), mods: cmd_mods() });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.pdf.search.current, 1);
        rt.key(KeyEvent {
            key: Key::Command('g'),
            mods: Mods { shift: true, ..cmd_mods() },
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.pdf.search.current, 0);

        click(&mut rt, "pdf-search-next");
        assert_eq!(rt.state.pdf.search.current, 1);
        click(&mut rt, "pdf-search-prev");
        assert_eq!(rt.state.pdf.search.current, 0);

        // Step to a match on a later page and confirm the viewport scrolls there.
        let mut later_page = None;
        for _ in 0..total {
            let matched = rt.state.pdf.search.matches[rt.state.pdf.search.current].clone();
            if matched.page > 0 {
                later_page = Some(matched.page);
                break;
            }
            rt.key(KeyEvent { key: Key::Command('g'), mods: cmd_mods() });
            rt.frame(1.0 / 60.0);
        }
        let later_page = later_page.expect("a match beyond page 1");
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.pdf.current_page, later_page + 1);
        assert!(rt.state.pdf.probe.offset_y() > 100.0);

        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.pdf.search.open);
        assert!(rt.find("pdf-search-bar").is_none());
    }

    #[test]
    fn positioned_text_selection_copies_through_the_clipboard() {
        let mut rt = runtime_with_scene(|s| {
            s.layout = Layout::Floating;
        });
        rt.frame(0.0);
        pump_settle(&mut rt);
        let board = rune::clipboard::memory();
        rt.use_clipboard(&board);
        let first_line = "Independent Contractor Agreement";
        let len = first_line.len();

        // Drag across the real repositioned text boxes over the rendered bitmap.
        let rect = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("pdf-text-0"))
            .expect("page text layer")
            .rect;
        let mut start = None;
        let mut end = None;
        'scan: for y in (0..240).step_by(2) {
            for x in (0..600).step_by(3) {
                let wx = rect[0] + x as f32;
                let wy = rect[1] + y as f32;
                let Some(offset) = rt.text_offset_at("pdf-text-0", wx, wy) else {
                    continue;
                };
                if start.is_none() && offset <= 1 {
                    start = Some((wx + 0.5, wy));
                }
                if start.is_some() && offset >= len - 2 {
                    end = Some((wx, wy));
                    break 'scan;
                }
            }
        }
        let (sx, sy) = start.expect("start of title text");
        let (ex, ey) = end.expect("end of title text");
        rt.pointer_move(sx, sy);
        rt.pointer_down(sx, sy);
        rt.frame(1.0 / 60.0);
        rt.pointer_move(ex, ey);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(ex, ey);
        rt.frame(1.0 / 60.0);
        let dragged = rt.selected_text().expect("drag selection");
        assert!(
            dragged.contains("Independent") && dragged.contains("Contractor"),
            "unexpected dragged selection: {dragged:?}"
        );

        rt.update(|_, tx| tx.select_text("pdf-text-0", 0..len));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.selected_text().as_deref(), Some(first_line));
        rt.key(KeyEvent { key: Key::Command('c'), mods: cmd_mods() });
        rt.frame(1.0 / 60.0);
        assert_eq!(
            board.text().map(|text| text.to_string()).as_deref(),
            Some(first_line)
        );
    }

    #[test]
    fn wheel_scroll_updates_current_page_and_renders_the_new_visible_page() {
        let mut rt = runtime_with_scene(|s| {
            s.layout = Layout::Floating;
            s.shell.agent_open = false;
        });
        rt.frame(0.0);
        pump_settle(&mut rt);
        let (x, y) = rt.find("pdf-pages").unwrap();
        rt.wheel_event(rune::WheelEvent::new(0.0, -900.0).at(x, y));
        for _ in 0..80 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.pdf.current_page, 2);
        let key = CacheKey::Page {
            page: 1,
            scale: scale_bucket(rt.state.pdf.zoom * rt.state.pdf.device_scale),
        };
        pump_until(&mut rt, |s| s.pdf.cache.get(&key).is_some());
        rt.frame(1.0 / 60.0);
        assert!(rt.find("pdf-image-1").is_some());
    }

    #[test]
    fn sidebar_thumbnails_render_and_jump_to_pages() {
        let mut rt = runtime_with_scene(|s| {
            s.layout = Layout::Sidebar;
            s.shell.agent_open = false;
            s.pdf.thumbs_open = false;
        });
        rt.frame(0.0);
        pump_until(&mut rt, |s| {
            s.pdf.cache.get(&CacheKey::Thumb {
                page: 0,
                scale: scale_bucket(s.pdf.device_scale),
            }).is_some()
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.find("pdf-thumb-image-0").is_some());
        assert!(rt.find("pdf-image-0").is_some());

        click(&mut rt, "thumb-1");
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.pdf.current_page, 2);
        pump_until(&mut rt, |s| {
            s.pdf.cache.get(&CacheKey::Page {
                page: 1,
                scale: scale_bucket(s.pdf.zoom * s.pdf.device_scale),
            }).is_some()
        });
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.pdf.current_page, 2);
        assert!(rt.state.pdf.probe.offset_y() > 100.0);
        assert!(rt.find("pdf-image-1").is_some());
    }

    #[test]
    fn reload_preserves_zoom_and_page_and_page_text() {
        let mut rt = runtime_with_scene(|s| {
            s.pdf.zoom = 1.5;
            s.pdf.zoom_percent = 150;
            s.pdf.zoom_mode = ZoomMode::Manual;
            s.pdf.pending_scroll = Some(1);
        });
        rt.frame(0.0);
        pump_settle(&mut rt);
        assert_eq!(rt.state.pdf.current_page, 2);
        let before = page_text(&rt.state);
        assert!(before[0].contains("Independent Contractor Agreement"));

        let mut cache_after_reload = 1;
        rt.update(|s, _| {
            reload(s, None);
            cache_after_reload = s.pdf.cache.total_bytes();
        });
        assert_eq!(cache_after_reload, 0);
        assert_eq!(rt.state.pdf.status, PdfStatus::Loaded { page_count: 3 });
        assert!((rt.state.pdf.zoom - 1.5).abs() < 0.001);
        assert_eq!(rt.state.pdf.current_page, 2);
        assert!(rt.state.pdf.text_pending);
        pump_until(&mut rt, |s| !s.pdf.text_pending && s.pdf.texts.len() == 3);
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.pdf.current_page, 2);
        assert_eq!(page_text(&rt.state), before);
    }

    #[test]
    fn search_scene_populates_matches_after_background_text_arrives() {
        let mut rt = runtime_with_scene(scene_search);
        rt.frame(0.0);
        pump_settle(&mut rt);
        assert!(rt.state.pdf.search.open);
        assert_eq!(rt.state.pdf.search.query.text, "Agreement");
        assert!(rt.state.pdf.search.matches.len() >= 2);
        assert_eq!(rt.state.pdf.current_page, 1);
    }
}

