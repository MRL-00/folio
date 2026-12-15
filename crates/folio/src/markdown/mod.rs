//! Markdown reading and editing (Part 4): rune-kit's Markdown view with diagrams, math,
//! tables, syntax-highlighted code, task lists and relative images; rune-kit's code editor
//! for editing; save, external reload, outline, and the agent text/undo contract.

mod find;
#[cfg(target_os = "macos")]
mod html;
mod parse;
mod source;
mod table;
mod theme;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, SystemTime};

use rune::{
    Cursor, Cx, El, Image, ImageCache, KeyEvent, ScrollPos, ScrollSpec, TextEdit, TextHighlight, TextStyle, Tx, Waker, col,
    el, row, text as text_el,
};
use rune_kit::math;
use rune_kit::{CodeEditor, CodeLayoutHandle, Highlight, Markdown, MissingImage};

use crate::shared::tokens::typography;
use crate::shared::{AppState, DocumentKind, Layout, OpenDocument, ThemeMode, Tokens, icons, tokens};

use parse::Heading;

const LINE_HEIGHT: f32 = 20.0;
const CONTENT_WIDTH: f32 = 680.0;
const HIGHLIGHT_SECONDS: f64 = 1.8;
const WATCH_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MarkdownMode {
    #[default]
    Read,
    Edit,
    Split,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DiskStamp {
    modified: Option<SystemTime>,
    len: u64,
}

fn disk_stamp(path: &Path) -> Option<DiskStamp> {
    std::fs::metadata(path).ok().map(|m| DiskStamp { modified: m.modified().ok(), len: m.len() })
}

struct PendingReload {
    path: PathBuf,
    content: String,
    stamp: DiskStamp,
}

struct DiskWatch {
    waker: Waker,
    path: Option<PathBuf>,
    stamp: Option<DiskStamp>,
    generation: u64,
    allow_reload: bool,
    pending: Option<PendingReload>,
}

type WatchShared = Arc<Mutex<DiskWatch>>;

fn check_watch_once(shared: &WatchShared) {
    let (path, known_stamp, generation, waker) = {
        let Ok(guard) = shared.lock() else { return };
        if !guard.allow_reload {
            return;
        }
        let Some(path) = guard.path.clone() else { return };
        (path, guard.stamp.clone(), guard.generation, guard.waker.clone())
    };
    let Some(stamp) = disk_stamp(&path) else { return };
    if known_stamp.as_ref() == Some(&stamp) {
        return;
    }
    let Ok(content) = std::fs::read_to_string(&path) else { return };
    let accepted = {
        let Ok(mut guard) = shared.lock() else { return };
        if guard.generation != generation || guard.path.as_deref() != Some(path.as_path()) || !guard.allow_reload {
            return;
        }
        guard.stamp = Some(stamp.clone());
        guard.pending = Some(PendingReload { path, content, stamp });
        true
    };
    if accepted {
        waker();
    }
}

fn schedule_watch_tick(shared: Weak<Mutex<DiskWatch>>) {
    let _ = rune::task::spawn_after("folio-markdown-watch", WATCH_INTERVAL, move || {
        let Some(shared) = shared.upgrade() else { return };
        check_watch_once(&shared);
        schedule_watch_tick(Arc::downgrade(&shared));
    });
}

pub struct MarkdownState {
    pub mode: MarkdownMode,
    pub content: String,
    pub path: Option<PathBuf>,
    saved_text: String,
    language: &'static str,
    table: RefCell<table::Table>,
    #[cfg(target_os = "macos")]
    html: Option<html::Preview>,
    edit: TextEdit,
    edit_layout: CodeLayoutHandle,
    find: find::Find,
    math: math::Client,
    images: Option<Rc<ImageCache>>,
    disk: Option<DiskStamp>,
    watch: Option<WatchShared>,
    save_error: Option<String>,
    changed_ranges: Vec<Range<usize>>,
    changed_until: f64,
    read_scroll: Rc<Cell<f32>>,
    read_viewport_top: Cell<f32>,
    heading_layouts: RefCell<Vec<Option<f32>>>,
    image_handles: Rc<RefCell<HashMap<PathBuf, Image>>>,
    image_progress: Cell<usize>,
}

impl Default for MarkdownState {
    fn default() -> Self {
        Self {
            mode: MarkdownMode::Read,
            content: String::new(),
            path: None,
            saved_text: String::new(),
            language: "markdown",
            table: RefCell::default(),
            #[cfg(target_os = "macos")]
            html: None,
            edit: TextEdit::default(),
            edit_layout: CodeLayoutHandle::new(),
            find: find::Find::default(),
            math: math::Client::default(),
            images: None,
            disk: None,
            watch: None,
            save_error: None,
            changed_ranges: Vec::new(),
            changed_until: 0.0,
            read_scroll: Rc::new(Cell::new(0.0)),
            read_viewport_top: Cell::new(48.0),
            heading_layouts: RefCell::new(Vec::new()),
            image_handles: Rc::new(RefCell::new(HashMap::new())),
            image_progress: Cell::new(0),
        }
    }
}

impl MarkdownState {
    fn has_preview(&self) -> bool {
        matches!(self.language, "markdown" | "html" | "csv")
    }

    pub fn has_tools(&self) -> bool {
        self.has_preview() || self.language == "json"
    }

    fn is_dirty(&self) -> bool {
        self.content != self.saved_text
    }

    fn clear_changes(&mut self) {
        self.changed_ranges.clear();
        self.changed_until = 0.0;
    }

    fn set_changes(&mut self, ranges: Vec<Range<usize>>) {
        if ranges.is_empty() {
            self.changed_ranges.clear();
            self.changed_until = 0.0;
        } else {
            self.changed_ranges = ranges;
            self.changed_until = f64::INFINITY;
        }
    }

    fn start_watch(&mut self, waker: Waker) {
        let shared = Arc::new(Mutex::new(DiskWatch {
            waker,
            path: self.path.clone(),
            stamp: self.disk.clone(),
            generation: 1,
            allow_reload: self.path.is_some() && !self.is_dirty(),
            pending: None,
        }));
        self.watch = Some(shared.clone());
        schedule_watch_tick(Arc::downgrade(&shared));
    }

    fn refresh_watch(&self) {
        let Some(shared) = &self.watch else { return };
        let Ok(mut watch) = shared.lock() else { return };
        watch.path = self.path.clone();
        watch.stamp = self.disk.clone();
        watch.generation = watch.generation.wrapping_add(1);
        watch.allow_reload = self.path.is_some() && !self.is_dirty();
        watch.pending = None;
    }

    fn take_pending_reload(&self) -> Option<PendingReload> {
        let shared = self.watch.as_ref()?;
        let mut watch = shared.lock().ok()?;
        watch.pending.take()
    }
}

fn is_text_document(state: &AppState) -> bool {
    matches!(
        state.document.as_ref().map(|doc| doc.kind()),
        Some(DocumentKind::Markdown) | Some(DocumentKind::PlainText)
    )
}

fn is_markdown_document(state: &AppState) -> bool {
    matches!(state.document.as_ref().map(|doc| doc.kind()), Some(DocumentKind::Markdown))
}

pub fn open_file(state: &mut MarkdownState, path: &Path) -> std::io::Result<()> {
    let content = std::fs::read_to_string(path)?;
    state.language = OpenDocument::text_language(path).unwrap_or("text");
    #[cfg(target_os = "macos")]
    {
        state.html = (state.language == "html").then(html::Preview::default);
    }
    state.table = RefCell::default();
    state.path = Some(path.to_path_buf());
    state.mode = if state.has_preview() { MarkdownMode::Read } else { MarkdownMode::Edit };
    state.content = content.clone();
    state.saved_text = content.clone();
    let mut edit = TextEdit::new(content);
    edit.set_caret(0);
    state.edit = edit;
    state.edit_layout = CodeLayoutHandle::new();
    state.find = find::Find::default();
    state.disk = disk_stamp(path);
    state.save_error = None;
    state.clear_changes();
    state.read_scroll.set(0.0);
    state.heading_layouts.borrow_mut().clear();
    state.image_handles.borrow_mut().clear();
    state.image_progress.set(0);
    state.refresh_watch();
    Ok(())
}

/// Built at app startup: attaches background wakeups for math rendering and image decoding.
pub fn setup(state: &mut AppState, wake: Waker) {
    state.markdown.math.set_waker(wake.clone());
    state.markdown.images = Some(Rc::new(ImageCache::new(wake.clone())));
    state.markdown.start_watch(wake);
}

/// Polled each frame: math render completion, the brief change-highlight timer, and
/// reloading a clean document when its file changes on disk.
pub fn poll(state: &mut AppState, now: f64, _tx: &mut Tx) -> bool {
    let mut changed = state.markdown.math.changed();

    let image_progress = {
        let handles = state.markdown.image_handles.borrow();
        handles.values().filter(|img| img.is_ready() || img.error().is_some()).count()
    };
    if image_progress != state.markdown.image_progress.get() {
        state.markdown.image_progress.set(image_progress);
        changed = true;
    }

    if !state.markdown.changed_ranges.is_empty() {
        if state.markdown.changed_until.is_infinite() {
            state.markdown.changed_until = now + HIGHLIGHT_SECONDS;
            changed = true;
        } else if now >= state.markdown.changed_until {
            state.markdown.clear_changes();
            changed = true;
        }
    }

    if let Some(reload) = state.markdown.take_pending_reload() {
        let can_apply = is_text_document(state)
            && !state.markdown.is_dirty()
            && state.markdown.path.as_ref() == Some(&reload.path);
        if can_apply {
            state.markdown.disk = Some(reload.stamp);
            if reload.content != state.markdown.content {
                state.markdown.content = reload.content.clone();
                state.markdown.saved_text = reload.content.clone();
                let mut edit = TextEdit::new(reload.content);
                edit.set_caret(0);
                state.markdown.edit = edit;
                state.markdown.edit_layout = CodeLayoutHandle::new();
                state.markdown.save_error = None;
                state.markdown.clear_changes();
                state.markdown.heading_layouts.borrow_mut().clear();
                changed = true;
            }
            state.markdown.refresh_watch();
        }
    }
    #[cfg(target_os = "macos")]
    if !is_text_document(state) || state.markdown.mode == MarkdownMode::Edit {
        state.markdown.html = None;
    } else if state.markdown.language == "html" {
        let preview = state.markdown.html.get_or_insert_with(html::Preview::default);
        changed |= preview.update(&state.markdown.content, _tx);
    }
    changed
}

/// Keyboard commands owned by Part 4 (⌘E Read/Edit, ⇧⌘E split preview, ⌘S save).
pub fn on_key(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !state.shell.settings_open && is_text_document(state) && find::on_key(state, ev, tx) {
        return true;
    }
    if ev.is_command('e') {
        if !state.shell.settings_open && is_text_document(state) && state.markdown.has_preview() {
            if ev.mods.shift {
                let split = state.markdown.mode == MarkdownMode::Split;
                switch_mode(state, if split { MarkdownMode::Edit } else { MarkdownMode::Split }, tx);
            } else {
                toggle_mode(state, tx);
            }
            return true;
        }
        return false;
    }
    if ev.is_command('s') && !ev.mods.shift {
        if is_text_document(state) {
            save(state);
            return true;
        }
        return false;
    }
    false
}

/// Window-wide capture hook so ⌘E still reaches the toggle when the code editor has focus.
pub fn on_key_capture(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    on_key(state, ev, tx)
}

pub fn save(state: &mut AppState) -> bool {
    if !is_text_document(state) {
        return false;
    }
    let Some(path) = state.markdown.path.clone() else {
        state.markdown.save_error = Some("No file to save".to_owned());
        return false;
    };
    match std::fs::write(&path, state.markdown.content.as_bytes()) {
        Ok(()) => {
            state.markdown.saved_text = state.markdown.content.clone();
            state.markdown.save_error = None;
            state.markdown.disk = disk_stamp(&path);
            state.markdown.refresh_watch();
            true
        }
        Err(err) => {
            state.markdown.save_error = Some(format!("Couldn't save: {err}"));
            false
        }
    }
}

/// The current Markdown or plain-text document's source, for the agent panel (Part 5).
pub fn text(state: &AppState) -> Option<String> {
    if !is_text_document(state) {
        return None;
    }
    Some(state.markdown.content.clone())
}

/// Replaces the document text as one undo step and briefly highlights the changed blocks.
pub fn replace_text(state: &mut AppState, new_text: String) {
    if !is_text_document(state) {
        return;
    }
    if state.markdown.content == new_text {
        return;
    }
    let old = state.markdown.content.clone();
    state.markdown.edit.replace_text_recorded(new_text.clone());
    state.markdown.content = new_text;
    state.markdown.save_error = None;
    let ranges = parse::changed_ranges(&old, &state.markdown.content);
    state.markdown.set_changes(ranges);
    state.markdown.refresh_watch();
}

/// Undoes the most recent recorded change (editor typing, task toggle, or agent edit).
pub fn undo(state: &mut AppState) {
    if !is_text_document(state) {
        return;
    }
    let before = state.markdown.edit.text.clone();
    state.markdown.edit.undo();
    let after = state.markdown.edit.text.clone();
    if before == after {
        return;
    }
    state.markdown.content = after;
    state.markdown.save_error = None;
    let ranges = parse::changed_ranges(&before, &state.markdown.content);
    state.markdown.set_changes(ranges);
    state.markdown.refresh_watch();
}

fn set_programmatic_text(state: &mut AppState, new_text: String, highlight: bool) -> bool {
    if state.markdown.content == new_text {
        return false;
    }
    let old = state.markdown.content.clone();
    state.markdown.edit.replace_text_recorded(new_text.clone());
    state.markdown.content = new_text;
    state.markdown.save_error = None;
    if highlight {
        let ranges = parse::changed_ranges(&old, &state.markdown.content);
        state.markdown.set_changes(ranges);
    } else {
        state.markdown.clear_changes();
    }
    state.markdown.refresh_watch();
    true
}

fn toggle_task(state: &mut AppState, marker_offset: usize, checked: bool) {
    let mut new_text = state.markdown.content.clone();
    let pos = marker_offset.saturating_add(1);
    if pos >= new_text.len() {
        return;
    }
    if !matches!(new_text.as_bytes()[pos], b' ' | b'x' | b'X' | b'~') {
        return;
    }
    if !new_text.is_char_boundary(pos) || !new_text.is_char_boundary(pos + 1) {
        return;
    }
    new_text.replace_range(pos..pos + 1, if checked { "x" } else { " " });
    let was_dirty = state.markdown.is_dirty();
    if !set_programmatic_text(state, new_text, false) {
        return;
    }
    if !was_dirty && state.markdown.path.is_some() {
        save(state);
    }
}

fn switch_mode(state: &mut AppState, target: MarkdownMode, tx: &mut Tx) {
    if !is_text_document(state) || !state.markdown.has_preview() || state.markdown.mode == target {
        return;
    }
    let previous = state.markdown.mode;
    state.markdown.mode = target;
    if !is_markdown_document(state) {
        if target == MarkdownMode::Read {
            state.markdown.find = find::Find::default();
            tx.blur();
        } else {
            tx.focus_in("markdown-editor", "input", true);
        }
        return;
    }
    let headings = parse::headings(&state.markdown.content);
    match previous {
        MarkdownMode::Read => {
            let heading = current_read_heading(&state.markdown, &headings);
            let line = heading.as_ref().map(|h| h.line).unwrap_or(0);
            let offset = heading.as_ref().map(|h| h.offset).unwrap_or(0);
            if offset <= state.markdown.edit.text.len() && state.markdown.edit.text.is_char_boundary(offset) {
                state.markdown.edit.set_caret(offset);
            }
            let y = line as f32 * LINE_HEIGHT + 12.0;
            tx.scroll_to_y("markdown-editor/scroll-scroll-area/scroll", y);
        }
        MarkdownMode::Edit => {
            let top_line = state
                .markdown
                .edit_layout
                .read_anchor()
                .map(|anchor| anchor.line)
                .unwrap_or_else(|| (state.markdown.edit_layout.scroll_offset()[1] / LINE_HEIGHT).max(0.0) as usize);
            let heading_index = headings
                .iter()
                .enumerate()
                .rev()
                .find(|(_, h)| h.line <= top_line)
                .map(|(i, _)| i);
            if let Some(index) = heading_index.or_else(|| (!headings.is_empty()).then_some(0)) {
                tx.scroll_key_to(headings[index].key(index), 10.0);
            } else {
                tx.scroll_to_y("markdown-scroll", top_line as f32 * 22.0);
            }
        }
        MarkdownMode::Split => {}
    }
    if target != MarkdownMode::Read {
        tx.focus_in("markdown-editor", "input", true);
    }
}

pub fn toggle_mode(state: &mut AppState, tx: &mut Tx) {
    let target = if state.markdown.mode == MarkdownMode::Read { MarkdownMode::Edit } else { MarkdownMode::Read };
    switch_mode(state, target, tx);
}

/// Command palette action: jump to the next heading in the read view (wrapping around).
pub fn jump_to_heading(state: &mut AppState, tx: &mut Tx) -> bool {
    if !is_markdown_document(state) {
        return false;
    }
    if state.markdown.mode == MarkdownMode::Edit {
        switch_mode(state, MarkdownMode::Read, tx);
        return true;
    }
    let headings = parse::headings(&state.markdown.content);
    if headings.is_empty() {
        return false;
    }
    let current = current_read_heading(&state.markdown, &headings)
        .and_then(|heading| headings.iter().position(|candidate| candidate.offset == heading.offset));
    let next = match current {
        Some(index) if index + 1 < headings.len() => index + 1,
        _ => 0,
    };
    tx.scroll_key_to(headings[next].key(next), 10.0);
    true
}

fn current_read_heading(state: &MarkdownState, headings: &[Heading]) -> Option<Heading> {
    if headings.is_empty() {
        return None;
    }
    let scroll = state.read_scroll.get();
    let top = state.read_viewport_top.get();
    let probe = top + scroll + 40.0;
    let layouts = state.heading_layouts.borrow();
    let mut best: Option<usize> = None;
    for (index, layout) in layouts.iter().enumerate().take(headings.len()) {
        let Some(y) = layout else { continue };
        if *y <= probe {
            best = Some(index);
        } else if best.is_none() {
            return Some(headings[index].clone());
        }
    }
    if let Some(index) = best {
        return Some(headings[index].clone());
    }
    let estimated_line = (scroll / 22.0).max(0.0) as usize + 1;
    let index = headings.iter().rposition(|h| h.line <= estimated_line).unwrap_or(0);
    Some(headings[index].clone())
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let t = tokens(s.theme.is_dark());
    let matches = find::matches(&s.markdown);
    let page = match s.markdown.mode {
        MarkdownMode::Read => read_page(s, cx, t, &matches),
        MarkdownMode::Edit => edit_page(s, cx, t, &matches),
        MarkdownMode::Split => row()
            .key("markdown-split")
            .w_full()
            .h_full()
            .min_h(0.0)
            .child(edit_page(s, cx, t, &matches).w(0.0).min_w(0.0).grow(1.0))
            .child(el().w(1.0).h_full().fill(t.line))
            .child(read_page(s, cx, t, &matches).w(0.0).min_w(0.0).grow(1.0)),
    };
    col()
        .key("markdown-view")
        .w_full()
        .h_full()
        .min_h(0.0)
        .children(s.markdown.find.open.then(|| find::bar(s, matches.len(), t)))
        .child(page.h(0.0).grow(1.0))
}

fn available_width(s: &AppState, cx: &Cx<AppState>) -> f32 {
    let (win_w, _) = cx.window_size();
    let mut avail = win_w - match s.layout {
        Layout::Floating if s.shell.agent_open => 368.0,
        Layout::Floating => 0.0,
        Layout::Sidebar => 188.0 + 20.0 + if s.shell.agent_open { 280.0 } else { 0.0 },
        Layout::CommandBar if s.shell.agent_open && crate::agent::has_conversation(s) => 300.0,
        Layout::CommandBar => 20.0,
    };
    if s.markdown.mode == MarkdownMode::Split {
        avail = (avail - 1.0) / 2.0;
    }
    (avail - 20.0).clamp(0.0, CONTENT_WIDTH)
}

fn reserved_bottom(s: &AppState) -> f32 {
    if s.layout == Layout::Floating { 64.0 } else { 12.0 }
}

fn page_card() -> El {
    col()
        .key("markdown-page")
        .w_full()
        .min_w(0.0)
        .gap(0.0)
}

fn resolve_image_path(base_dir: &Path, src: &str) -> Option<PathBuf> {
    let src = src.trim();
    if src.is_empty() || src.starts_with("http://") || src.starts_with("https://") || src.starts_with("data:") {
        return None;
    }
    let src = src.strip_prefix("file://").unwrap_or(src);
    let src = src.split(['?', '#']).next().unwrap_or(src);
    let decoded = percent_decode(src);
    let path = Path::new(&decoded);
    Some(if path.is_absolute() { path.to_path_buf() } else { base_dir.join(path) })
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| -> Option<u8> {
                match b {
                    b'0'..=b'9' => Some(b - b'0'),
                    b'a'..=b'f' => Some(b - b'a' + 10),
                    b'A'..=b'F' => Some(b - b'A' + 10),
                    _ => None,
                }
            };
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}

fn handle_link(state: &mut AppState, url: &str, tx: &mut Tx) {
    let url = url.trim();
    if url.is_empty() {
        return;
    }
    if let Some(fragment) = url.strip_prefix('#') {
        let target = parse::slugify(fragment);
        let headings = parse::headings(&state.markdown.content);
        if let Some((index, heading)) = headings.iter().enumerate().find(|(_, h)| h.slug() == target || h.title.eq_ignore_ascii_case(fragment)) {
            if state.markdown.mode == MarkdownMode::Edit {
                state.markdown.mode = MarkdownMode::Read;
            }
            tx.scroll_key_to(heading.key(index), 10.0);
        }
        return;
    }
    if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") {
        if let Err(err) = tx.open_url(url) {
            state.shell.notice = Some(format!("Couldn't open link: {err}"));
        }
        return;
    }
    if let Some(base) = state.markdown.path.as_ref().and_then(|p| p.parent()) {
        let decoded = percent_decode(url);
        if let Some(path) = resolve_image_path(base, &decoded).filter(|path| path.is_file()) {
            if let Some(doc) = OpenDocument::from_path(&path) {
                crate::shell::present_document(state, doc, true);
                return;
            }
        }
    }
    if let Err(err) = tx.open_url(url) {
        state.shell.notice = Some(format!("Couldn't open link: {err}"));
    }
}

fn read_page(s: &AppState, cx: &mut Cx<AppState>, t: Tokens, matches: &[find::Match]) -> El {
    if s.markdown.language == "csv" {
        return table::view(s, cx, t);
    }
    #[cfg(target_os = "macos")]
    if let Some(preview) = &s.markdown.html {
        return preview.view(s, t);
    }
    let dark = s.theme.is_dark();
    let k = theme::kit(t, dark);
    let width = available_width(s, cx);
    let padding = if s.markdown.mode == MarkdownMode::Split { 16.0 } else { 40.0 };
    let text_width = (width - 2.0 * padding).max(100.0);
    let style = theme::markdown_style(t, dark, text_width);
    let headings = parse::headings(&s.markdown.content);
    let (_, win_h) = cx.window_size();
    let bottom_pad = if s.layout == Layout::Floating { 88.0 } else { 28.0 };
    let card_min_h = (win_h - 40.0 - 8.0 - bottom_pad).max(320.0);

    // Cache heading positions in unscrolled layout coordinates for Read -> Edit scroll sync.
    if let Some(rect) = cx.layout("markdown-scroll") {
        s.markdown.read_viewport_top.set(rect[1]);
    }
    {
        let mut layouts = s.markdown.heading_layouts.borrow_mut();
        layouts.resize(headings.len(), None);
        for (index, heading) in headings.iter().enumerate() {
            if let Some(rect) = cx.layout(&heading.key(index)) {
                layouts[index] = Some(rect[1]);
            }
        }
    }

    let block_keys: Vec<(usize, String)> =
        headings.iter().enumerate().map(|(index, h)| (h.offset, h.key(index))).collect();

    let mut highlight_items: Vec<(Range<usize>, Highlight)> = Vec::new();
    for (index, ranges) in matches.iter().enumerate() {
        for (part, range) in ranges.iter().enumerate() {
            let mark = Highlight::new().bg(s.markdown.find.color(index, t)).radius(3.0)
                .key(format!("md-hit-{index}-{part}"));
            highlight_items.push((range.clone(), mark));
        }
    }
    for range in &s.markdown.changed_ranges {
        highlight_items.push((
            range.clone(),
            Highlight::new().bg(t.accent_soft).ring(t.accent.alpha(0.55), 1.0).pad(2.0).radius(3.0),
        ));
    }

    let images = s.markdown.images.clone();
    let image_handles = s.markdown.image_handles.clone();
    let base_dir = s.markdown.path.as_ref().and_then(|p| p.parent().map(Path::to_path_buf));
    let scale = cx.env().scale.max(1.0);
    let image_fn = move |src: &str| -> Option<Image> {
        let cache = images.as_ref()?;
        let base = base_dir.as_ref()?;
        let path = resolve_image_path(base, src)?;
        let mut handles = image_handles.borrow_mut();
        if let Some(image) = handles.get(&path) {
            return Some(image.clone());
        }
        let image = cache.file(&path, text_width, scale);
        handles.insert(path, image.clone());
        Some(image)
    };

    let md = Markdown::new(s.markdown.content.clone())
        .key("md-doc")
        .style(style)
        .selectable(true)
        .wrap_anywhere(true)
        .scroll_wide(true)
        .windowed(matches.is_empty())
        .missing_image(MissingImage::AltText)
        .block_keys(block_keys)
        .highlights(highlight_items)
        .images(image_fn)
        .on_link_tx(|s: &mut AppState, url, tx| handle_link(s, url, tx))
        .on_task_tx(|s: &mut AppState, _key, marker, checked, _tx| toggle_task(s, marker, checked))
        .build(&k);

    let scroll_cell = s.markdown.read_scroll.clone();
    let content = col()
        .key("markdown-scroll-content")
        .w_full()
        .items_center()
        .px(10.0)
        .pt(0.0)
        .pb(bottom_pad)
        .child(
            page_card()
                .max_w(CONTENT_WIDTH)
                .min_h(card_min_h)
                .px(padding)
                .pt(22.0)
                .pb(40.0)
                .child(md),
        );

    col()
        .key("markdown-scroll")
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .on_scroll_offset(move |pos: ScrollPos| {
            scroll_cell.set(pos.offset[1]);
        })
        .child(content)
}

fn edit_page(s: &AppState, cx: &mut Cx<AppState>, t: Tokens, matches: &[find::Match]) -> El {
    let dark = s.theme.is_dark();
    let k = theme::kit(t, dark);
    let (_, win_h) = cx.window_size();
    let find_h = if s.markdown.find.open { find::HEIGHT } else { 0.0 };
    let card_h = (win_h - 40.0 - 8.0 - reserved_bottom(s) - find_h).max(180.0);
    let show_header = s.markdown.mode != MarkdownMode::Split || s.markdown.save_error.is_some();
    let editor_h = (card_h - if show_header { 76.0 } else { 36.0 }).max(180.0);
    let mono = TextStyle::new(12.0, 450.0).mono().lh(LINE_HEIGHT);

    let mut editor = CodeEditor::new(&s.markdown.edit)
        .plain()
        .width(None)
        .height(editor_h)
        .style(mono)
        .padding(12.0, 10.0)
        .line_numbers(true)
        .highlight_active_line(true)
        .highlight_matching_brackets(true)
        .tab_width(2)
        .wrap(true)
        .wrap_anywhere(true)
        .scroll_bar(true)
        .layout_handle(&s.markdown.edit_layout)
        .on_edit(|s: &mut AppState| &mut s.markdown.edit)
        .on_change(|s: &mut AppState, _tx| {
            s.markdown.content = s.markdown.edit.text.clone();
            s.markdown.save_error = None;
            s.markdown.clear_changes();
            s.markdown.refresh_watch();
        })
        .on_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| crate::markdown::on_key(s, ev, tx))
        .placeholder(if s.markdown.language == "markdown" { "Start writing Markdown…" } else { "Empty file" });
    let mut change_highlights: Vec<TextHighlight> = s
        .markdown
        .changed_ranges
        .iter()
        .map(|range| TextHighlight::new(range.clone(), t.accent_soft).radius(3.0))
        .collect();
    for (index, ranges) in matches.iter().enumerate() {
        for range in ranges {
            change_highlights.push(TextHighlight::new(range.clone(), s.markdown.find.color(index, t)).radius(3.0));
        }
    }
    editor = editor.text_highlights(change_highlights);
    editor = source::syntax(editor, s.markdown.language);

    let editor_el = editor.build(&k).key("markdown-editor");
    let title = match s.markdown.language {
        "text" => "PLAIN TEXT".to_owned(),
        lang => format!("{} · SOURCE", lang.to_ascii_uppercase()),
    };

    let card = page_card()
        .key("markdown-source-page")
        .max_w(1040.0)
        .h(card_h)
        .px(24.0)
        .pt(if show_header { 18.0 } else { 0.0 })
        .pb(18.0)
        .children(show_header.then(|| {
            row()
                .w_full()
                .justify_between()
                .items_center()
                .mb(10.0)
                .child(text_el(title).font(typography::MICRO).color(t.muted))
                .children(s.markdown.save_error.as_ref().map(|err| {
                    text_el(err.as_str()).font(typography::SMALL).color(t.accent).truncate()
                }))
                .children((s.markdown.save_error.is_none()).then(|| {
                    text_el("Editing").font(typography::SMALL).color(t.accent)
                }))
        }))
        .child(editor_el);

    row()
        .key("markdown-edit-root")
        .w_full()
        .h_full()
        .min_h(0.0)
        .justify_center()
        .items_center()
        .child(card)
}

static SPLIT: rune::Icon = rune::Icon {
    name: "folio-split",
    view: 20.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.5"><rect x="2.5" y="3.5" width="15" height="13" rx="2"/><path d="M10 4v12"/></g>"#,
};

pub fn toolbar(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let t = tokens(s.theme.is_dark());
    if s.markdown.language == "json" {
        return crate::shared::ui::tool_button("format-json", &icons::CODE, "Format JSON", false, t)
            .on_press(source::format_json);
    }
    if !s.markdown.has_preview() || s.document.is_none() {
        return row();
    }
    let label = match s.markdown.language {
        "html" => "Preview",
        "csv" => "Table",
        _ => "Read",
    };
    row()
        .key("markdown-toolbar")
        .gap(2.0)
        .items_center()
        .child(
            crate::shared::ui::tool_button("md-read", &icons::EYE, label, s.markdown.mode == MarkdownMode::Read, t)
                .on_press(|s: &mut AppState, tx: &mut Tx| switch_mode(s, MarkdownMode::Read, tx)),
        )
        .child(
            crate::shared::ui::tool_button("md-edit", &icons::CODE, "Edit", s.markdown.mode == MarkdownMode::Edit, t)
                .on_press(|s: &mut AppState, tx: &mut Tx| switch_mode(s, MarkdownMode::Edit, tx)),
        )
        .child(
            crate::shared::ui::tool_button("md-split", &SPLIT, "Split", s.markdown.mode == MarkdownMode::Split, t)
                .on_press(|s: &mut AppState, tx: &mut Tx| switch_mode(s, MarkdownMode::Split, tx)),
        )
}

/// Unsaved-changes dot shown beside the document title.
pub fn title_dot(s: &AppState, t: Tokens) -> Option<El> {
    if !is_text_document(s) || !s.markdown.is_dirty() {
        return None;
    }
    Some(
        el()
            .key("unsaved-dot")
            .role("status")
            .label("Unsaved changes")
            .size(6.0, 6.0)
            .radius(3.0)
            .fill(t.accent)
            .ml(5.0)
            .mr(2.0),
    )
}

/// Clickable heading outline for the sidebar layout.
pub fn outline(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let t = tokens(s.theme.is_dark());
    let headings = parse::headings(&s.markdown.content);
    let mut out = col().key("markdown-outline").w_full().gap(1.0);
    if headings.is_empty() {
        return out.child(text_el("No headings").font(typography::SMALL).color(t.muted).px(8.0).py(4.0));
    }
    for (index, heading) in headings.into_iter().enumerate() {
        let key = heading.key(index);
        let indent = 8.0 + (heading.level.saturating_sub(1) as f32) * 10.0;
        let label = heading.title.clone();
        out = out.child(
            row()
                .key(format!("outline-{index}"))
                .role("button")
                .label(format!("Jump to {label}"))
                .focusable(true)
                .cursor(Cursor::Pointer)
                .w_full()
                .pl(indent)
                .pr(8.0)
                .py(4.0)
                .radius(6.0)
                .items_center()
                .hover(t.hover)
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    if s.markdown.mode == MarkdownMode::Edit {
                        s.markdown.mode = MarkdownMode::Read;
                    }
                    tx.scroll_key_to(key.clone(), 10.0);
                })
                .child(
                    text_el(label)
                        .font(TextStyle::new(12.0, 450.0))
                        .color(if heading.level == 1 { t.fg } else { t.muted })
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                ),
        );
    }
    out
}

fn rich_scene(s: &mut AppState, theme: ThemeMode, mode: MarkdownMode) {
    s.layout = Layout::Sidebar;
    s.theme = theme;
    s.shell.appearance = Some(crate::shell::Appearance::from_theme(theme));
    s.shell.settings_open = false;
    s.shell.agent_open = false;
    s.shell.notice = None;
    s.forms.signed = false;
    if let Some(doc) = OpenDocument::from_path(&crate::shared::fixture("rich-markdown.md")) {
        crate::shell::present_document(s, doc, false);
    }
    s.markdown.mode = mode;
}

pub fn scene_rich_read_light(s: &mut AppState) {
    rich_scene(s, ThemeMode::Light, MarkdownMode::Read);
}
pub fn scene_rich_read_dark(s: &mut AppState) {
    rich_scene(s, ThemeMode::Dark, MarkdownMode::Read);
}
pub fn scene_rich_edit_light(s: &mut AppState) {
    rich_scene(s, ThemeMode::Light, MarkdownMode::Edit);
}
pub fn scene_rich_edit_dark(s: &mut AppState) {
    rich_scene(s, ThemeMode::Dark, MarkdownMode::Edit);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::fixture;
    use rune::Key;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_FILE: AtomicUsize = AtomicUsize::new(0);

    fn test_path(ext: &str) -> PathBuf {
        let n = TEST_FILE.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("folio-md-test-{}-{n}.{ext}", std::process::id()))
    }

    fn state_with_markdown(source: &str) -> AppState {
        let mut state = AppState::default();
        state.document = None;
        let path = test_path("md");
        std::fs::write(&path, source).unwrap();
        let doc = OpenDocument::from_path(&path).unwrap();
        crate::shell::present_document(&mut state, doc, false);
        state
    }

    #[test]
    fn text_formats_open_in_the_expected_view_and_keep_the_source() {
        let mut state = AppState::default();
        for (ext, language, preview) in [
            ("HTML", "html", true), ("htm", "html", true), ("csv", "csv", true),
            ("JSON", "json", false), ("YML", "yaml", false), ("yaml", "yaml", false),
            ("xml", "xml", false), ("log", "log", false),
        ] {
            let path = test_path(ext);
            std::fs::write(&path, "original").unwrap();
            let doc = OpenDocument::from_path(&path).unwrap();
            crate::shell::present_document(&mut state, doc, false);
            assert_eq!(state.markdown.language, language);
            assert_eq!(state.markdown.mode == MarkdownMode::Read, preview);
            switch_mode(&mut state, MarkdownMode::Split, &mut Tx::default());
            assert_eq!(state.markdown.mode == MarkdownMode::Split, preview);
            assert_eq!(state.markdown.content, "original");
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn text_contract_returns_markdown_source_and_none_for_pdf() {
        let mut state = AppState::default();
        assert_eq!(text(&state), None);
        let md = fixture("Meeting notes.md");
        let doc = OpenDocument::from_path(&md).unwrap();
        crate::shell::present_document(&mut state, doc, false);
        assert!(text(&state).unwrap().contains("# Meeting notes"));
    }

    #[test]
    fn replace_text_records_one_undo_step_and_highlights_changes() {
        let mut state = state_with_markdown("# Doc\n\nOriginal paragraph.\n");
        replace_text(&mut state, "# Doc\n\nUpdated paragraph.\n".to_owned());
        assert_eq!(state.markdown.content, "# Doc\n\nUpdated paragraph.\n");
        assert!(state.markdown.is_dirty());
        assert!(!state.markdown.changed_ranges.is_empty());
        assert_eq!(state.markdown.edit.history_len().0, 1);
        undo(&mut state);
        assert_eq!(state.markdown.content, "# Doc\n\nOriginal paragraph.\n");
        assert!(!state.markdown.is_dirty());
    }

    #[test]
    fn task_toggle_writes_back_to_the_file() {
        let mut state = state_with_markdown("- [ ] One\n- [x] Two\n");
        let marker = state.markdown.content.find("[x]").unwrap();
        toggle_task(&mut state, marker, false);
        assert!(state.markdown.content.contains("- [ ] Two"));
        let path = state.markdown.path.clone().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "- [ ] One\n- [ ] Two\n");
        assert!(!state.markdown.is_dirty());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn save_writes_and_clears_dirty_state() {
        let mut state = state_with_markdown("Before\n");
        replace_text(&mut state, "After\n".to_owned());
        assert!(state.markdown.is_dirty());
        assert!(save(&mut state));
        assert!(!state.markdown.is_dirty());
        let path = state.markdown.path.clone().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "After\n");
        let _ = std::fs::remove_file(path);
    }

    fn wait_for_content(rt: &mut rune::Runtime<AppState>, expected: &str) {
        let deadline = std::time::Instant::now() + Duration::from_millis(3_000);
        while std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
            rt.frame(1.0 / 60.0);
            if rt.state.markdown.content == expected {
                return;
            }
        }
        panic!("timed out waiting for {:?}, got {:?}", expected, rt.state.markdown.content);
    }

    #[test]
    fn watcher_stages_reload_off_thread_and_poll_applies_without_io() {
        let mut state = state_with_markdown("Initial\n");
        let path = state.markdown.path.clone().unwrap();
        let woke = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let woke_flag = Arc::clone(&woke);
        let waker: Waker = Arc::new(move || woke_flag.store(true, std::sync::atomic::Ordering::SeqCst));
        let shared = Arc::new(Mutex::new(DiskWatch {
            waker,
            path: Some(path.clone()),
            stamp: state.markdown.disk.clone(),
            generation: 1,
            allow_reload: true,
            pending: None,
        }));
        state.markdown.watch = Some(shared.clone());

        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&path, "Changed off thread\n").unwrap();
        check_watch_once(&shared);
        assert!(shared.lock().unwrap().pending.is_some());
        assert!(woke.load(std::sync::atomic::Ordering::SeqCst), "watcher wakes the app when content is ready");

        let mut tx = Tx::default();
        assert!(poll(&mut state, 0.0, &mut tx));
        assert_eq!(state.markdown.content, "Changed off thread\n");
        assert!(!state.markdown.is_dirty());
        assert!(!poll(&mut state, 1.0, &mut tx), "poll returns false when nothing changed");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn external_change_reloads_only_when_clean() {
        let state = state_with_markdown("Initial\n");
        let path = state.markdown.path.clone().unwrap();
        let mut rt = runtime_for(state);
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&path, "Changed on disk\n").unwrap();
        wait_for_content(&mut rt, "Changed on disk\n");
        assert_eq!(rt.state.markdown.content, "Changed on disk\n");

        replace_text(&mut rt.state, "Local edit\n".to_owned());
        let before = disk_stamp(&path);
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&path, "External while dirty\n").unwrap();
        let deadline = std::time::Instant::now() + Duration::from_millis(900);
        while std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(30));
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.markdown.content, "Local edit\n");
        assert_ne!(before, disk_stamp(&path));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn read_edit_toggle_and_plain_text_opens_in_editor() {
        let mut state = state_with_markdown("# Heading\n\nText\n");
        assert_eq!(state.markdown.mode, MarkdownMode::Read);
        let mut tx = Tx::default();
        toggle_mode(&mut state, &mut tx);
        assert_eq!(state.markdown.mode, MarkdownMode::Edit);
        toggle_mode(&mut state, &mut tx);
        assert_eq!(state.markdown.mode, MarkdownMode::Read);

        let txt = test_path("txt");
        std::fs::write(&txt, "hello plain text").unwrap();
        let doc = OpenDocument::from_path(&txt).unwrap();
        crate::shell::present_document(&mut state, doc, false);
        assert_eq!(state.markdown.mode, MarkdownMode::Edit);
        assert_eq!(text(&state).as_deref(), Some("hello plain text"));
        let _ = std::fs::remove_file(txt);
    }

    fn runtime_for_unframed(state: AppState) -> rune::Runtime<AppState> {
        let spec = rune::AppSpec::<AppState> {
            on_key: Some(crate::shell::on_key),
            poll: Some(crate::shell::poll),
            setup: Some(crate::markdown::setup),
            ..rune::AppSpec::new("Folio", (1080.0, 720.0), || AppState::default(), crate::shell::view)
        };
        rune::App::new(spec)
            .on_key_capture(crate::markdown::on_key_capture)
            .with_state(state)
            .headless_runtime((1080.0, 720.0), rune::Env::new(false, 2.0))
    }

    fn runtime_for(state: AppState) -> rune::Runtime<AppState> {
        let mut rt = runtime_for_unframed(state);
        rt.frame(0.0);
        rt
    }

    #[test]
    fn toolbar_find_navigates_rendered_text_and_closes_without_editing() {
        let source = format!("# Café **menu**\n\n{}CAFÉ MENU\n", "Paragraph\n\n".repeat(80));
        let mut state = state_with_markdown(&source);
        let path = state.markdown.path.clone().unwrap();
        state.layout = Layout::Floating;
        state.shell.agent_open = false;
        let mut rt = runtime_for(state);
        rt.click("top-search");
        rt.frame(0.016);
        assert!(rt.find("md-find").is_some());
        rt.key(KeyEvent { key: Key::Text("cafe menu".into()), mods: rune::Mods::default() });
        rt.frame(0.016);
        assert_eq!(find::matches(&rt.state.markdown).len(), 2);
        rt.key(KeyEvent { key: Key::Command('g'), mods: rune::Mods::default() });
        for _ in 0..3 {
            rt.frame(0.016);
        }
        assert!(rt.scroll_offset_f64("markdown-scroll").unwrap().1 > 500.0);
        rt.key(KeyEvent { key: Key::Escape, mods: rune::Mods::default() });
        rt.frame(0.016);
        assert!(rt.find("md-find").is_none());
        assert_eq!(rt.state.markdown.content, source);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn source_editor_is_centred_in_the_document_area() {
        let mut state = state_with_markdown("# Heading\n");
        let path = state.markdown.path.clone().unwrap();
        state.layout = Layout::Floating;
        state.shell.agent_open = false;
        state.markdown.mode = MarkdownMode::Edit;
        let rt = runtime_for(state);
        let (editor_x, _) = rt.find("markdown-editor").unwrap();
        let (canvas_x, _) = rt.find("markdown-edit-root").unwrap();
        assert!((editor_x - canvas_x).abs() < 1.0, "{editor_x} vs {canvas_x}");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn split_previews_unsaved_typing_and_keeps_task_changes_in_the_buffer() {
        let mut state = state_with_markdown("- [ ] One\n");
        state.layout = Layout::Floating;
        state.shell.agent_open = false;
        let path = state.markdown.path.clone().unwrap();
        let mut rt = runtime_for(state);
        rt.click("md-split");
        rt.frame(1.0 / 60.0);
        let (left, _) = rt.find("markdown-editor").unwrap();
        let (right, _) = rt.find("markdown-scroll").unwrap();
        assert!(left < 540.0 && right > 540.0);
        assert!(rt.find("md-heading-0").is_none());
        rt.key(KeyEvent { key: Key::Text("# Draft\n\n".into()), mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);
        assert!(rt.find("md-heading-0").is_some());
        let checkbox = rt.elements().into_iter().find(|e| e.role == "checkbox").unwrap();
        rt.click(&checkbox.path);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.markdown.edit.text, "# Draft\n\n- [x] One\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "- [ ] One\n");
        rt.key(KeyEvent { key: Key::Command('s'), mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# Draft\n\n- [x] One\n");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn clicking_a_task_writes_the_checked_state_back_to_disk() {
        let mut state = state_with_markdown("- [ ] One\n- [x] Two\n");
        state.layout = Layout::Sidebar;
        state.shell.agent_open = false;
        let path = state.markdown.path.clone().unwrap();
        let mut rt = runtime_for(state);
        let checkbox = rt.elements().into_iter().find(|e| e.role == "checkbox").expect("task checkbox");
        rt.click(&checkbox.path);
        rt.frame(1.0 / 60.0);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "- [x] One\n- [x] Two\n");
        assert!(!rt.state.markdown.is_dirty());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn clicking_a_link_opens_it_with_the_browser() {
        let state = state_with_markdown("Visit [Rune](https://example.com/rune).\n");
        let mut rt = runtime_for(state);
        rt.click("https://example.com/rune");
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.take_url_requests(), ["https://example.com/rune"]);
    }

    #[test]
    fn cmd_e_keeps_the_heading_position_across_read_and_edit() {
        let mut source = String::new();
        for section in 0..5 {
            source.push_str(&format!("# Section {section}\n\n"));
            for p in 0..10 {
                source.push_str(&format!("Paragraph {p} in section {section} with enough text to take a line.\n\n"));
            }
        }
        let mut state = state_with_markdown(&source);
        state.layout = Layout::Sidebar;
        state.shell.agent_open = false;
        let path = state.markdown.path.clone().unwrap();
        let headings = parse::headings(&source);
        let mut rt = runtime_for(state);
        rt.update(|_, tx| tx.scroll_key_to("md-heading-2", 10.0));
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert!(rt.scroll_offset_f64("markdown-scroll").unwrap().1 > 0.0);

        rt.key(KeyEvent { key: Key::Command('e'), mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.markdown.mode, MarkdownMode::Edit);
        let anchor = rt.state.markdown.edit_layout.read_anchor().expect("editor anchor");
        let target = headings[2].line;
        assert!(
            anchor.line <= target + 2 && anchor.line + 3 >= target,
            "edit view should open near heading line {target}, got {}",
            anchor.line
        );

        rt.key(KeyEvent { key: Key::Command('e'), mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.markdown.mode, MarkdownMode::Read);
        let heading = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("md-heading-2"))
            .expect("heading element");
        assert!(heading.rect[1] < 180.0, "heading should be near the top, y={}", heading.rect[1]);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn cmd_s_saves_and_clears_the_title_dot() {
        let mut state = state_with_markdown("Before\n");
        state.layout = Layout::Sidebar;
        state.shell.agent_open = false;
        let path = state.markdown.path.clone().unwrap();
        replace_text(&mut state, "After\n".to_owned());
        assert!(title_dot(&state, tokens(false)).is_some());
        let mut rt = runtime_for(state);
        assert!(rt.find("unsaved-dot").is_some());
        rt.key(KeyEvent { key: Key::Command('s'), mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "After\n");
        assert!(title_dot(&rt.state, tokens(false)).is_none());
        assert!(rt.find("unsaved-dot").is_none());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn changed_highlight_expires_after_a_moment() {
        let mut state = state_with_markdown("One\n");
        replace_text(&mut state, "Two\n".to_owned());
        let mut rt = runtime_for(state);
        assert!(rt.find("markdown-page").is_some(), "highlighted read view renders");
        let mut tx = Tx::default();
        poll(&mut rt.state, 0.0, &mut tx);
        assert!(!rt.state.markdown.changed_ranges.is_empty());
        poll(&mut rt.state, 1.0, &mut tx);
        assert!(!rt.state.markdown.changed_ranges.is_empty());
        poll(&mut rt.state, 2.0, &mut tx);
        assert!(rt.state.markdown.changed_ranges.is_empty());
    }

    #[test]
    fn five_thousand_line_markdown_opens_and_scrolls_quickly() {
        use std::time::Instant;
        let mut source = String::new();
        for section in 0..280 {
            source.push_str(&format!(
                "## Section {section}\n\nThis paragraph is line one of section {section}, with a little prose to shape.\nIt has a second line so the block is not tiny.\n\n- First item in section {section}\n- Second item in section {section}\n- [ ] Task for section {section}\n\n```rust\nfn section_{section}() -> usize {{ {section} }}\n```\n\n| Key | Value |\n| --- | --- |\n| section | {section} |\n| status | ready |\n\n"
            ));
        }
        assert!(source.lines().count() >= 5_000, "fixture is {} lines", source.lines().count());
        let mut state = state_with_markdown(&source);
        state.layout = Layout::Sidebar;
        state.shell.agent_open = false;
        let path = state.markdown.path.clone().unwrap();

        let mut rt = runtime_for_unframed(state);
        let started = Instant::now();
        rt.frame(0.0);
        let first = started.elapsed();
        let max_scroll = rt.scroll_max_f64("markdown-scroll").expect("read scroll").1;
        assert!(max_scroll > 10_000.0, "long document should be scrollable, max={max_scroll}");
        let mut worst = std::time::Duration::ZERO;
        let mut total = std::time::Duration::ZERO;
        for step in 1..=40 {
            let y = max_scroll * step as f64 / 40.0;
            let t = Instant::now();
            rt.update(|_, tx| {
                tx.instant();
                tx.scroll_to_y("markdown-scroll", y as f32);
            });
            rt.frame(1.0 / 60.0);
            let elapsed = t.elapsed();
            worst = worst.max(elapsed);
            total += elapsed;
        }
        assert!(
            rt.elements().iter().any(|e| e.key.as_deref() == Some("md-heading-279")),
            "scrolling to the end mounts the last section"
        );
        let edit_started = Instant::now();
        rt.key(KeyEvent { key: Key::Command('e'), mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        let edit_switch = edit_started.elapsed();
        assert_eq!(rt.state.markdown.mode, MarkdownMode::Edit);
        eprintln!(
            "5000-line check: open={:?} scroll_total={:?} worst_scroll={:?} edit_switch={:?}",
            first, total, worst, edit_switch
        );
        assert!(first.as_millis() < 3_000, "first frame took {first:?}");
        assert!(worst.as_millis() < 500, "worst scroll frame took {worst:?}");
        assert!(edit_switch.as_millis() < 3_000, "edit switch took {edit_switch:?}");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn fixture_image_file_decodes() {
        use std::sync::Arc;
        let path = fixture("rich-banner.png").canonicalize().unwrap();
        let cache = ImageCache::new(Arc::new(|| {}));
        let image = cache.file(&path, 540.0, 2.0);
        let result = image.wait();
        assert!(result.is_ok(), "image decode failed: {:?}", result);
    }

    #[test]
    fn heading_outline_ignores_code_fences() {
        let hs = parse::headings("# One\n\n```\n# Not\n```\n\n## Two\n");
        assert_eq!(hs.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), ["One", "Two"]);
    }
}
