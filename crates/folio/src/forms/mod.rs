//! PDF forms and signing (Part 3): real AcroForm fields read with PDFium, free text,
//! drawn, typed or photographed signatures saved in Rune prefs, save in place / Save As, and flattened
//! export. The overlay is returned by [`page_overlay`] for the PDF viewer (Part 2) to stack
//! over each rendered page.

mod model;
mod pdf;
mod photo;
mod ui;

use std::cell::{Ref, RefCell};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use rune::prefs::Prefs;
use rune::{FileDialogOptions, Key, KeyEvent, TextEdit, Tx};

use crate::shared::{AppState, DocumentFile, OpenDocument};

pub use model::{FieldInfo, FieldKind, Signature, SignatureImage, SignatureKind};
pub(crate) use model::{FreeText, Placement};
pub use ui::{page_overlay, share_menu, toolbar, tools, window_overlay};

pub(crate) const PAD_W: f32 = 360.0;
pub(crate) const PAD_H: f32 = 150.0;
pub(crate) const PAD_ASPECT: f32 = PAD_W / PAD_H;
const SIGNATURES_PREF_KEY: &str = "forms.signatures";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tool {
    #[default]
    Plain,
    Text,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PadMode {
    #[default]
    Draw,
    Type,
    Photo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DragKind {
    Move,
    Resize,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct DragState {
    pub id: u64,
    pub kind: DragKind,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub page_w: f32,
    pub page_h: f32,
}

pub(crate) struct Inner {
    pub doc_path: Option<PathBuf>,
    pub original: Vec<u8>,
    pub page_sizes: Vec<(f32, f32)>,
    pub fields: Vec<model::Field>,
    pub free_texts: Vec<FreeText>,
    pub placements: Vec<Placement>,
    pub signatures: Vec<Signature>,
    pub undo: Vec<Vec<(String, String)>>,
    pub next_id: u64,
    pub load_error: Option<String>,
    /// The document being read off the UI thread, until [`Inner::finish_load`] takes it.
    loading: Option<Receiver<LoadResult>>,
    /// [`Inner::edits`] as last written to disk, or as opened.
    pub saved_edits: String,
}

type LoadResult = Result<(Vec<u8>, pdf::LoadedPdf), String>;

fn load_document(path: &Path) -> LoadResult {
    let bytes = pdf::read_file(path)?;
    let loaded = pdf::load_pdf(&bytes)?;
    Ok((bytes, loaded))
}

impl Inner {
    /// Take the loaded document if it is ready, or wait for it. Returns whether it arrived.
    fn finish_load(&mut self, wait: bool) -> bool {
        let Some(loading) = &self.loading else { return false };
        let result = if wait {
            loading.recv().map_err(|_| TryRecvError::Disconnected)
        } else {
            loading.try_recv()
        };
        match result {
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                self.load_error = Some("the PDF could not be read".to_owned());
            }
            Ok(Err(message)) => self.load_error = Some(message),
            Ok(Ok((bytes, loaded))) => {
                self.original = bytes;
                self.page_sizes = loaded.page_sizes;
                self.fields = loaded.fields;
                self.saved_edits = self.edits();
            }
        }
        self.loading = None;
        true
    }

    fn new(signatures: Vec<Signature>) -> Self {
        Self {
            doc_path: None,
            original: Vec::new(),
            page_sizes: Vec::new(),
            fields: Vec::new(),
            free_texts: Vec::new(),
            placements: Vec::new(),
            signatures,
            undo: Vec::new(),
            next_id: 1,
            load_error: None,
            loading: None,
            saved_edits: String::new(),
        }
    }

    /// Everything Save would write, in a form that can be compared.
    fn edits(&self) -> String {
        use std::fmt::Write;
        let mut out = String::new();
        for field in &self.fields {
            let _ = writeln!(out, "{}={}", field.name, field.current_value());
        }
        for t in self.free_texts.iter().filter(|t| !t.edit.text.trim().is_empty()) {
            let _ = writeln!(out, "text {} {} {} {}", t.page, t.x, t.y, t.edit.text);
        }
        for p in &self.placements {
            let _ = writeln!(out, "sign {} {} {} {} {} {}", p.id, p.page, p.x, p.y, p.w, p.h);
        }
        out
    }

    pub fn has_unsaved_edits(&self) -> bool {
        self.edits() != self.saved_edits
    }

    pub fn next_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }
}

pub struct FormsState {
    /// Also flipped by the shell command palette's "Add signature"; mirrors whether a
    /// signature has been placed on the current document.
    pub signed: bool,
    pub(crate) tool: Tool,
    pub(crate) pad_open: bool,
    pub(crate) pad_mode: PadMode,
    pub(crate) pad_strokes: Vec<Vec<[f32; 2]>>,
    pub(crate) pad_typed: TextEdit,
    pub(crate) pad_photo: Option<SignatureImage>,
    pub(crate) placing_signature: Option<String>,
    pub(crate) selected_placement: Option<u64>,
    pub(crate) selected_free_text: Option<u64>,
    pub(crate) open_dropdown: Option<String>,
    pub(crate) drag: Option<DragState>,
    pub(crate) notice: Option<String>,
    pub(crate) inner: RefCell<Inner>,
}

impl Default for FormsState {
    fn default() -> Self {
        let signatures = load_signatures_prefs();
        Self {
            signed: false,
            tool: Tool::Plain,
            pad_open: false,
            pad_mode: PadMode::Draw,
            pad_strokes: Vec::new(),
            pad_typed: TextEdit::new(""),
            pad_photo: None,
            placing_signature: None,
            selected_placement: None,
            selected_free_text: None,
            open_dropdown: None,
            drag: None,
            notice: None,
            inner: RefCell::new(Inner::new(signatures)),
        }
    }
}

fn load_signatures_prefs() -> Vec<Signature> {
    let prefs = Prefs::open(crate::shell::APP_ID);
    prefs
        .get::<String>(SIGNATURES_PREF_KEY)
        .map(|raw| model::decode_signatures(&raw))
        .unwrap_or_default()
}

fn persist_signatures(inner: &Inner) {
    let mut prefs = Prefs::open(crate::shell::APP_ID);
    let encoded = model::encode_signatures(&inner.signatures);
    let _ = prefs.set(SIGNATURES_PREF_KEY, &encoded);
}

fn pdf_doc_path(state: &AppState) -> Option<PathBuf> {
    match &state.document {
        Some(OpenDocument::Pdf(file)) => Some(file.path.clone()),
        _ => None,
    }
}

fn sync_inner(inner: &mut Inner, path: Option<&Path>) {
    if inner.doc_path.as_deref() == path {
        return;
    }
    let signatures = inner.signatures.clone();
    *inner = Inner::new(signatures);
    inner.doc_path = path.map(Path::to_path_buf);
    let Some(path) = path else {
        return;
    };
    let (tx, rx) = channel();
    let file = path.to_path_buf();
    // When the thread cannot start, `tx` drops with it and `finish_load` reports the failure.
    let _ = rune::task::spawn("folio forms load", move || {
        let _ = tx.send(load_document(&file));
        crate::pdf::wake();
    });
    inner.loading = Some(rx);
}

/// The open document's forms and signing state for drawing. Form fields are missing until the
/// background load lands; [`inner_ref`] and [`inner_mut`] wait for it instead.
pub(crate) fn inner_view(state: &AppState) -> Ref<'_, Inner> {
    let path = pdf_doc_path(state);
    sync_inner(&mut state.forms.inner.borrow_mut(), path.as_deref());
    state.forms.inner.borrow()
}

pub(crate) fn inner_ref(state: &AppState) -> Ref<'_, Inner> {
    let path = pdf_doc_path(state);
    {
        let mut inner = state.forms.inner.borrow_mut();
        sync_inner(&mut inner, path.as_deref());
        inner.finish_load(true);
    }
    state.forms.inner.borrow()
}

/// Shell `poll` registration: shows the form fields once they have loaded.
pub fn poll(state: &mut AppState) -> bool {
    state.forms.inner.get_mut().finish_load(false)
}

/// Whether the open document's form fields have loaded, for `--settle`.
pub fn settle_ready(state: &AppState) -> bool {
    state.forms.inner.borrow().loading.is_none()
}

pub(crate) fn inner_mut(state: &mut AppState) -> &mut Inner {
    let path = pdf_doc_path(state);
    let inner = state.forms.inner.get_mut();
    sync_inner(inner, path.as_deref());
    inner.finish_load(true);
    inner
}

/// Describe every AcroForm field in the open PDF for the agent (Part 5).
pub fn fields(state: &AppState) -> Vec<FieldInfo> {
    inner_ref(state)
        .fields
        .iter()
        .map(|field| field.info())
        .collect()
}

/// Fill form fields by name and record one undo step. Unknown names and invalid option
/// values fail before anything changes.
pub fn apply_values(state: &mut AppState, values: &[(String, String)]) -> Result<usize, String> {
    let inner = inner_mut(state);
    if inner.doc_path.is_none() {
        return Err("no PDF is open".to_owned());
    }
    if inner.original.is_empty() {
        return Err(inner
            .load_error
            .clone()
            .unwrap_or_else(|| "the PDF could not be read".to_owned()));
    }
    let mut plan: Vec<(usize, String)> = Vec::new();
    for (name, raw) in values {
        let Some(field_index) = inner.fields.iter().position(|field| field.name == *name) else {
            return Err(format!("unknown field: {name}"));
        };
        let field = &inner.fields[field_index];
        let value = match field.kind {
            FieldKind::Text => raw.clone(),
            FieldKind::Checkbox => {
                let Some(on) = model::parse_bool(raw) else {
                    return Err(format!("invalid checkbox value for {name}: {raw}"));
                };
                if on {
                    "true".to_owned()
                } else {
                    "false".to_owned()
                }
            }
            FieldKind::Radio => {
                let Some(option) = match_option(&field.options, raw) else {
                    return Err(format!("invalid option for {name}: {raw}"));
                };
                option
            }
            FieldKind::Dropdown => {
                if let Some(option) = match_option(&field.options, raw) {
                    option
                } else if field.editable || field.options.is_empty() {
                    raw.clone()
                } else {
                    return Err(format!("invalid option for {name}: {raw}"));
                }
            }
        };
        plan.push((field_index, value));
    }
    if plan.is_empty() {
        return Ok(0);
    }
    let snapshot: Vec<(String, String)> = inner
        .fields
        .iter()
        .map(|field| (field.name.clone(), field.current_value()))
        .collect();
    inner.undo.push(snapshot);
    let count = plan.len();
    for (field_index, value) in plan {
        inner.fields[field_index].set_current_value(&value);
    }
    Ok(count)
}

fn match_option(options: &[String], raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    options
        .iter()
        .find(|option| option.as_str() == trimmed)
        .or_else(|| {
            options
                .iter()
                .find(|option| option.eq_ignore_ascii_case(trimmed))
        })
        .cloned()
}

/// Undo the last value change recorded by [`apply_values`].
pub fn undo(state: &mut AppState) {
    let inner = inner_mut(state);
    let Some(snapshot) = inner.undo.pop() else {
        return;
    };
    for (name, value) in snapshot {
        if let Some(field) = inner.fields.iter_mut().find(|field| field.name == name) {
            field.set_current_value(&value);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// User interactions on fields and page objects
// ---------------------------------------------------------------------------------------------

pub(crate) fn toggle_checkbox(state: &mut AppState, field_index: usize) {
    let inner = inner_mut(state);
    if let Some(field) = inner.fields.get_mut(field_index) {
        let on = field.value != "true";
        field.value = if on { "true".into() } else { "false".into() };
    }
}

pub(crate) fn select_option(state: &mut AppState, field_index: usize, option: String) {
    let inner = inner_mut(state);
    if let Some(field) = inner.fields.get_mut(field_index) {
        field.value = option;
    }
}

pub(crate) fn place_free_text(state: &mut AppState, page: usize, x: f32, y: f32) -> u64 {
    finish_free_text(state);
    let inner = inner_mut(state);
    let id = inner.next_id();
    inner.free_texts.push(FreeText {
        id,
        page,
        x: x.max(4.0),
        y: y.max(4.0),
        size: 14.0,
        edit: TextEdit::new(""),
    });
    state.forms.selected_free_text = Some(id);
    state.forms.selected_placement = None;
    state.forms.tool = Tool::Plain;
    id
}

/// Stop editing the selected text, discarding it when nothing was typed.
pub(crate) fn finish_free_text(state: &mut AppState) {
    if let Some(id) = state.forms.selected_free_text.take() {
        inner_mut(state)
            .free_texts
            .retain(|item| item.id != id || !item.edit.text.trim().is_empty());
    }
}

pub(crate) fn delete_free_text(state: &mut AppState, id: u64) {
    let inner = inner_mut(state);
    inner.free_texts.retain(|item| item.id != id);
    if state.forms.selected_free_text == Some(id) {
        state.forms.selected_free_text = None;
    }
}

pub(crate) fn close_pad(state: &mut AppState) {
    state.forms.pad_open = false;
    state.forms.pad_strokes.clear();
    state.forms.pad_photo = None;
    state.forms.notice = None;
}

/// Command palette action: toggle the signature pad open or closed.
pub fn toggle_signature(state: &mut AppState) {
    let open = !state.forms.pad_open;
    close_pad(state);
    finish_free_text(state);
    state.forms.tool = Tool::Plain;
    state.forms.open_dropdown = None;
    state.forms.selected_placement = None;
    state.forms.placing_signature = None;
    if open {
        state.forms.pad_open = true;
        state.forms.pad_mode = PadMode::Draw;
    }
}

/// Command palette action: toggle the free-text tool.
pub fn add_text(state: &mut AppState) {
    state.forms.tool = if state.forms.tool == Tool::Text {
        Tool::Plain
    } else {
        state.forms.open_dropdown = None;
        state.forms.placing_signature = None;
        state.forms.selected_placement = None;
        state.forms.notice = None;
        finish_free_text(state);
        Tool::Text
    };
}

pub(crate) fn save_drawn_signature(state: &mut AppState) {
    let Some((strokes, aspect)) = model::crop_drawn_strokes(&state.forms.pad_strokes, PAD_ASPECT)
    else {
        state.forms.notice = Some("Draw a signature first".to_owned());
        return;
    };
    add_signature(state, None, SignatureKind::Drawn { strokes, aspect });
}

pub(crate) fn save_typed_signature(state: &mut AppState) {
    let text = state.forms.pad_typed.text.trim().to_owned();
    if text.is_empty() {
        state.forms.notice = Some("Type your name first".to_owned());
        return;
    }
    state.forms.pad_typed.replace_text("");
    let kind = SignatureKind::Typed { text: text.clone(), font: "script".into() };
    add_signature(state, Some(text), kind);
}

pub(crate) fn save_photo_signature(state: &mut AppState) {
    if let Some(image) = state.forms.pad_photo.take() {
        add_signature(state, None, SignatureKind::Photo(image));
    }
}

pub(crate) fn photo_dialog(tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Choose a photo of your signature".into(),
        ..FileDialogOptions::new()
    }
    .filter("Photos", photo::PHOTO_EXTENSIONS);
    tx.open_file(options, |s: &mut AppState, result, _tx| match result {
        Ok(Some(path)) => match photo::read_signature_photo(&path) {
            Ok(image) => {
                s.forms.pad_photo = Some(image);
                s.forms.notice = None;
            }
            Err(message) => s.forms.notice = Some(message),
        },
        Ok(None) => {}
        Err(err) => s.forms.notice = Some(format!("Open dialog error: {err}")),
    });
}

/// Save a new signature for reuse and start placing it.
fn add_signature(state: &mut AppState, name: Option<String>, kind: SignatureKind) {
    let inner = inner_mut(state);
    let next = inner
        .signatures
        .iter()
        .filter_map(|sig| sig.id.strip_prefix("sig-")?.parse::<u32>().ok())
        .max()
        .unwrap_or(0)
        + 1;
    let id = format!("sig-{next}");
    inner.signatures.push(Signature {
        id: id.clone(),
        name: name.unwrap_or_else(|| format!("Signature {next}")),
        kind,
    });
    persist_signatures(inner);
    choose_saved_signature(state, &id);
}

pub(crate) fn choose_saved_signature(state: &mut AppState, id: &str) {
    close_pad(state);
    state.forms.placing_signature = Some(id.to_owned());
}

/// Forget a saved signature. Copies already placed on a page stay.
pub(crate) fn remove_signature(state: &mut AppState, id: &str) {
    let inner = inner_mut(state);
    inner.signatures.retain(|sig| sig.id != id);
    persist_signatures(inner);
}

pub(crate) fn place_signature(state: &mut AppState, page: usize, x: f32, y: f32) {
    let Some(id) = state.forms.placing_signature.clone() else {
        return;
    };
    let inner = inner_mut(state);
    let Some(signature) = inner.signatures.iter().find(|sig| sig.id == id).cloned() else {
        state.forms.placing_signature = None;
        return;
    };
    let (w, h) = signature.default_size();
    let page_w = inner.page_sizes.get(page).map(|s| s.0).unwrap_or(595.0);
    let page_h = inner.page_sizes.get(page).map(|s| s.1).unwrap_or(842.0);
    let placement_id = inner.next_id();
    let px = x.clamp(0.0, (page_w - w).max(0.0));
    let py = y.clamp(0.0, (page_h - h).max(0.0));
    inner.placements.push(Placement {
        id: placement_id,
        page,
        x: px,
        y: py,
        w,
        h,
        signature,
    });
    state.forms.placing_signature = None;
    state.forms.selected_placement = Some(placement_id);
    state.forms.selected_free_text = None;
    state.forms.signed = true;
    state.forms.notice = None;
}

pub(crate) fn start_drag(state: &mut AppState, id: u64, kind: DragKind, page_w: f32, page_h: f32) {
    finish_free_text(state);
    let inner = inner_mut(state);
    let Some(placement) = inner.placements.iter().find(|p| p.id == id) else {
        return;
    };
    state.forms.drag = Some(DragState {
        id,
        kind,
        x: placement.x,
        y: placement.y,
        w: placement.w,
        h: placement.h,
        page_w,
        page_h,
    });
    state.forms.selected_placement = Some(id);
    state.forms.selected_free_text = None;
}

/// Move added text by a drag from where it was when the drag began.
pub(crate) fn drag_free_text(state: &mut AppState, id: u64, start: [f32; 2], delta: [f32; 2]) {
    let inner = inner_mut(state);
    if let Some(item) = inner.free_texts.iter_mut().find(|item| item.id == id) {
        let (page_w, page_h) = inner.page_sizes.get(item.page).copied().unwrap_or((595.0, 842.0));
        item.x = (start[0] + delta[0]).clamp(0.0, (page_w - 24.0).max(0.0));
        item.y = (start[1] + delta[1]).clamp(0.0, (page_h - item.height()).max(0.0));
    }
}

pub(crate) fn drag_to(state: &mut AppState, dx: f32, dy: f32, scale: f32) {
    let Some(drag) = state.forms.drag else {
        return;
    };
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let inner = inner_mut(state);
    let Some(placement) = inner.placements.iter_mut().find(|p| p.id == drag.id) else {
        return;
    };
    match drag.kind {
        DragKind::Move => {
            placement.x = (drag.x + dx / scale).clamp(0.0, (drag.page_w - 24.0).max(0.0));
            placement.y = (drag.y + dy / scale).clamp(0.0, (drag.page_h - 16.0).max(0.0));
        }
        DragKind::Resize => {
            let aspect = (drag.w / drag.h.max(1.0)).max(0.1);
            let max_w = (drag.page_w - drag.x).max(40.0);
            let max_h = (drag.page_h - drag.y).max(20.0);
            let mut new_w = (drag.w + dx / scale).clamp(48.0, max_w);
            let mut new_h = new_w / aspect;
            if new_h > max_h {
                new_h = max_h;
                new_w = (new_h * aspect).min(max_w);
            }
            placement.w = new_w;
            placement.h = new_h;
        }
    }
}

pub(crate) fn end_drag(state: &mut AppState, cancelled: bool) {
    if let Some(drag) = state.forms.drag.take() {
        if cancelled {
            let inner = inner_mut(state);
            if let Some(placement) = inner.placements.iter_mut().find(|p| p.id == drag.id) {
                placement.x = drag.x;
                placement.y = drag.y;
                placement.w = drag.w;
                placement.h = drag.h;
            }
        }
    }
}

fn delete_selected(state: &mut AppState) -> bool {
    if let Some(id) = state.forms.selected_placement.take() {
        let inner = inner_mut(state);
        inner.placements.retain(|p| p.id != id);
        state.forms.signed = !inner.placements.is_empty();
        return true;
    }
    if let Some(id) = state.forms.selected_free_text.take() {
        let inner = inner_mut(state);
        inner.free_texts.retain(|f| f.id != id);
        return true;
    }
    false
}

fn close_transient(state: &mut AppState) -> bool {
    if state.forms.pad_open {
        close_pad(state);
        return true;
    }
    if state.forms.placing_signature.take().is_some() {
        state.forms.notice = None;
        return true;
    }
    if state.forms.open_dropdown.take().is_some() {
        return true;
    }
    if state.forms.tool != Tool::Plain {
        state.forms.tool = Tool::Plain;
        return true;
    }
    let editing_text = state.forms.selected_free_text.is_some();
    finish_free_text(state);
    state.forms.selected_placement.take().is_some() || editing_text
}

// ---------------------------------------------------------------------------------------------
// Saving, Save As and flattened export
// ---------------------------------------------------------------------------------------------

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document.pdf".to_owned());
    let tmp = parent.join(format!(".{name}.folio-{}.tmp", std::process::id()));
    if let Err(err) = std::fs::write(&tmp, bytes) {
        return Err(format!("could not write {}: {err}", path.display()));
    }
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("could not replace {}: {err}", path.display()));
    }
    Ok(())
}

pub(crate) fn build_current_pdf(state: &AppState, flatten: bool) -> Result<Vec<u8>, String> {
    let inner = inner_ref(state);
    if inner.doc_path.is_none() {
        return Err("no PDF is open".to_owned());
    }
    if inner.original.is_empty() {
        return Err(inner
            .load_error
            .clone()
            .unwrap_or_else(|| "the PDF could not be read".to_owned()));
    }
    pdf::build_saved_pdf(
        &inner.original,
        &inner.fields,
        &inner.free_texts,
        &inner.placements,
        flatten,
    )
}

/// Save the filled PDF in place (⌘S).
pub(crate) fn save_in_place(state: &mut AppState) -> Result<PathBuf, String> {
    let path = pdf_doc_path(state).ok_or_else(|| "no PDF is open".to_owned())?;
    let bytes = build_current_pdf(state, false)?;
    write_atomic(&path, &bytes)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    state.forms.notice = Some(format!("Saved {name}"));
    after_save(state);
    Ok(path)
}

/// Save a copy of the filled PDF and make it the open document.
pub(crate) fn save_as(state: &mut AppState, path: &Path) -> Result<(), String> {
    let bytes = build_current_pdf(state, false)?;
    write_atomic(path, &bytes)?;
    if let Some(OpenDocument::Pdf(file)) = &mut state.document {
        *file = DocumentFile::new(path);
    }
    {
        let inner = inner_mut(state);
        inner.doc_path = Some(path.to_path_buf());
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    state.forms.notice = Some(format!("Saved {name}"));
    after_save(state);
    Ok(())
}

/// Export a flattened copy: values and placements are page content and no form fields remain.
pub(crate) fn export_flattened_to(state: &mut AppState, path: &Path) -> Result<(), String> {
    let bytes = build_current_pdf(state, true)?;
    write_atomic(path, &bytes)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    state.forms.notice = Some(format!("Exported flattened copy to {name}"));
    Ok(())
}

/// Command palette action: open the native save dialog for a flattened copy.
pub fn export_flattened(state: &mut AppState, tx: &mut Tx) {
    export_dialog(state, tx);
}

fn ensure_pdf_extension(path: PathBuf) -> PathBuf {
    if path.extension().is_none() {
        let mut with_ext = path;
        with_ext.set_extension("pdf");
        with_ext
    } else {
        path
    }
}

pub(crate) fn save_as_dialog(state: &mut AppState, tx: &mut Tx) {
    let Some(OpenDocument::Pdf(file)) = &state.document else {
        state.forms.notice = Some("Open a PDF first".to_owned());
        return;
    };
    let directory = file.path.parent().map(Path::to_path_buf);
    let file_name = file.title.clone();
    let options = FileDialogOptions {
        title: "Save As".into(),
        directory,
        file_name: Some(file_name),
        confirm_label: Some("Save".into()),
        ..FileDialogOptions::new()
    }
    .filter("PDF", &["pdf"]);
    tx.save_file(options, |s: &mut AppState, result, tx| {
        match result {
            Ok(Some(path)) => {
                let path = ensure_pdf_extension(path);
                if let Err(err) = save_as(s, &path) {
                    s.forms.notice = Some(err);
                }
            }
            Ok(None) => {}
            Err(err) => s.forms.notice = Some(format!("Save dialog error: {err}")),
        }
        tx.instant();
    });
}

pub(crate) fn export_dialog(state: &mut AppState, tx: &mut Tx) {
    let Some(OpenDocument::Pdf(file)) = &state.document else {
        state.forms.notice = Some("Open a PDF first".to_owned());
        return;
    };
    let directory = file.path.parent().map(Path::to_path_buf);
    let stem = file.title.trim_end_matches(".pdf");
    let file_name = format!("{stem} - flattened.pdf");
    let options = FileDialogOptions {
        title: "Export flattened copy".into(),
        directory,
        file_name: Some(file_name),
        confirm_label: Some("Export".into()),
        ..FileDialogOptions::new()
    }
    .filter("PDF", &["pdf"]);
    tx.save_file(options, |s: &mut AppState, result, tx| {
        match result {
            Ok(Some(path)) => {
                let path = ensure_pdf_extension(path);
                if let Err(err) = export_flattened_to(s, &path) {
                    s.forms.notice = Some(err);
                }
            }
            Ok(None) => {}
            Err(err) => s.forms.notice = Some(format!("Export dialog error: {err}")),
        }
        tx.instant();
    });
}

/// Re-read the saved PDF through the viewer. Added text and signatures stay movable after a
/// save, so the viewer draws the page without them and the overlay draws them on top.
fn after_save(state: &mut AppState) {
    let inner = inner_mut(state);
    inner.saved_edits = inner.edits();
    let page = if inner.free_texts.is_empty() && inner.placements.is_empty() {
        None
    } else {
        pdf::patch_form_values(&inner.original, &inner.fields).ok()
    };
    crate::pdf::reload(state, page);
}

/// Global key hook registered by a one-line call in `shell::on_key`.
pub fn on_key(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.is_command('s') && matches!(state.document, Some(OpenDocument::Pdf(_))) {
        if ev.mods.shift {
            save_as_dialog(state, tx);
        } else if let Err(err) = save_in_place(state) {
            state.forms.notice = Some(err);
        }
        return true;
    }
    if ev.is_command('e') && ev.mods.shift && matches!(state.document, Some(OpenDocument::Pdf(_))) {
        export_dialog(state, tx);
        return true;
    }
    if ev.key == Key::Escape && close_transient(state) {
        return true;
    }
    if ev.key == Key::Delete && delete_selected(state) {
        return true;
    }
    false
}

// ---------------------------------------------------------------------------------------------
// Scenes for --snap checks (registered in main.rs)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Demo {
    Fill,
    Pad,
    PadType,
    Signed,
}

fn scene_enter(state: &mut AppState, dark: bool) -> &mut Inner {
    state.layout = crate::shared::Layout::Floating;
    state.theme = if dark {
        crate::shared::ThemeMode::Dark
    } else {
        crate::shared::ThemeMode::Light
    };
    state.shell.appearance = Some(crate::shell::Appearance::from_theme(state.theme));
    state.shell.settings_open = false;
    state.shell.agent_open = false;
    state.shell.notice = None;
    state.forms.signed = false;
    state.forms.tool = Tool::Plain;
    state.forms.pad_open = false;
    state.forms.pad_strokes.clear();
    state.forms.pad_photo = None;
    state.forms.placing_signature = None;
    state.forms.selected_placement = None;
    state.forms.selected_free_text = None;
    state.forms.open_dropdown = None;
    state.forms.notice = None;
    state.forms.pad_typed = TextEdit::new("");
    let path = crate::shared::fixture("Folio intake form.pdf");
    if state.document.as_ref().map(|d| d.path()) != Some(path.as_path()) {
        if let Some(document) = OpenDocument::from_path(&path) {
            crate::shell::present_document(state, document, false);
        }
    }
    state.pdf.zoom = 0.72;
    state.pdf.zoom_percent = 72;
    state.pdf.zoom_mode = crate::pdf::ZoomMode::Manual;
    let inner = inner_mut(state);
    let values = [
        ("full_name", "Matt List"),
        ("email", "matt@example.com"),
        ("ird_number", "123-456-789"),
        ("start_date", "15 Jan 2027"),
        ("hourly_rate", "$145 / hour"),
        ("role", "Employee"),
        ("payment_method", "Card"),
        ("agree_terms", "true"),
        ("declaration_name", "Matt List"),
        ("declaration_confirmed", "true"),
    ];
    for (name, value) in values {
        if let Some(field) = inner.fields.iter_mut().find(|field| field.name == name) {
            field.set_current_value(value);
        }
    }
    inner
}

fn demo_signature() -> Signature {
    Signature {
        id: "demo-signature".into(),
        name: "Matt List".into(),
        kind: SignatureKind::Drawn {
            strokes: vec![
                vec![
                    [0.02, 0.72],
                    [0.07, 0.28],
                    [0.14, 0.62],
                    [0.2, 0.34],
                    [0.27, 0.66],
                    [0.34, 0.42],
                    [0.38, 0.68],
                    [0.45, 0.58],
                ],
                vec![[0.3, 0.62], [0.48, 0.46], [0.66, 0.52], [0.58, 0.7]],
                vec![
                    [0.56, 0.32],
                    [0.7, 0.62],
                    [0.8, 0.36],
                    [0.9, 0.58],
                    [0.98, 0.44],
                ],
                vec![[0.12, 0.86], [0.66, 0.82], [0.96, 0.88]],
            ],
            aspect: 3.1,
        },
    }
}

fn demo_pad_strokes() -> Vec<Vec<[f32; 2]>> {
    vec![
        vec![
            [0.1, 0.65],
            [0.18, 0.3],
            [0.26, 0.64],
            [0.34, 0.34],
            [0.4, 0.58],
        ],
        vec![[0.36, 0.6], [0.56, 0.44], [0.72, 0.5], [0.64, 0.68]],
        vec![[0.6, 0.34], [0.74, 0.6], [0.84, 0.36], [0.93, 0.58]],
    ]
}

fn scene_apply(state: &mut AppState, dark: bool, demo: Demo) {
    let inner = scene_enter(state, dark);
    match demo {
        Demo::Fill => {}
        Demo::Pad | Demo::PadType => {
            if !inner.signatures.iter().any(|s| s.id == "demo-signature") {
                inner.signatures.push(demo_signature());
            }
            state.forms.pad_open = true;
            state.forms.pad_mode = if matches!(demo, Demo::PadType) {
                PadMode::Type
            } else {
                PadMode::Draw
            };
            state.forms.pad_strokes = demo_pad_strokes();
            state.forms.pad_typed = TextEdit::new(if matches!(demo, Demo::PadType) {
                "Matt List"
            } else {
                ""
            });
        }
        Demo::Signed => {
            let signature = demo_signature();
            if !inner.signatures.iter().any(|s| s.id == signature.id) {
                inner.signatures.push(signature.clone());
            }
            let sig_id = inner.next_id();
            inner.placements.push(Placement {
                id: sig_id,
                page: 0,
                x: 350.0,
                y: 710.0,
                w: 170.0,
                h: 170.0 / 3.1,
                signature,
            });
            let text_id = inner.next_id();
            inner.free_texts.push(FreeText {
                id: text_id,
                page: 0,
                x: 64.0,
                y: 716.0,
                size: 14.0,
                edit: TextEdit::new("Approved for contract · 14 Dec 2026"),
            });
            state.forms.selected_placement = Some(sig_id);
            state.forms.signed = true;
        }
    }
}

pub fn scene_fill_light(state: &mut AppState) {
    scene_apply(state, false, Demo::Fill);
}
pub fn scene_fill_dark(state: &mut AppState) {
    scene_apply(state, true, Demo::Fill);
}
pub fn scene_pad_light(state: &mut AppState) {
    scene_apply(state, false, Demo::Pad);
}
pub fn scene_pad_dark(state: &mut AppState) {
    scene_apply(state, true, Demo::Pad);
}
pub fn scene_type_light(state: &mut AppState) {
    scene_apply(state, false, Demo::PadType);
}
pub fn scene_type_dark(state: &mut AppState) {
    scene_apply(state, true, Demo::PadType);
}
pub fn scene_signed_light(state: &mut AppState) {
    scene_apply(state, false, Demo::Signed);
}
pub fn scene_signed_dark(state: &mut AppState) {
    scene_apply(state, true, Demo::Signed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::fixture;
    use crate::shared::pdfium::with_pdfium;
    use pdfium_render::prelude::*;

    fn fixture_copy(name: &str) -> PathBuf {
        let src = fixture("Folio intake form.pdf");
        let dir = std::env::temp_dir().join(format!(
            "folio-forms-test-{}-{}",
            std::process::id(),
            name.replace(['/', ' '], "_")
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let dst = dir.join(name);
        std::fs::copy(&src, &dst).unwrap();
        dst
    }

    fn open_pdf_state(path: &Path) -> AppState {
        let mut state = AppState::default();
        let doc = OpenDocument::from_path(path).unwrap();
        crate::shell::present_document(&mut state, doc, false);
        drop(inner_ref(&state));
        state
    }

    fn read_values(path: &Path) -> HashMap<String, String> {
        let mut out = HashMap::new();
        with_pdfium(|pdfium| {
            let doc = pdfium.load_pdf_from_file(path, None)?;
            for page in doc.pages().iter() {
                for annotation in page.annotations().iter() {
                    let Some(field) = annotation.as_form_field() else {
                        continue;
                    };
                    let name = field.name().unwrap_or_default();
                    let value = match field {
                        PdfFormField::Text(t) => t.value().unwrap_or_default(),
                        PdfFormField::Checkbox(c) => {
                            if c.is_checked().unwrap_or(false) {
                                "true".into()
                            } else {
                                "false".into()
                            }
                        }
                        PdfFormField::RadioButton(r) => {
                            if r.is_checked().unwrap_or(false) {
                                r.group_value().unwrap_or_default()
                            } else {
                                String::new()
                            }
                        }
                        PdfFormField::ComboBox(c) => c.value().unwrap_or_default(),
                        PdfFormField::ListBox(l) => l.value().unwrap_or_default(),
                        _ => String::new(),
                    };
                    if !value.is_empty() {
                        out.insert(name, value);
                    }
                }
            }
            Ok(())
        })
        .unwrap();
        out
    }

    fn field_count(path: &Path) -> usize {
        with_pdfium(|pdfium| {
            let doc = pdfium.load_pdf_from_file(path, None)?;
            let mut count = 0;
            for page in doc.pages().iter() {
                for annotation in page.annotations().iter() {
                    if annotation.as_form_field().is_some() {
                        count += 1;
                    }
                }
            }
            Ok(count)
        })
        .unwrap()
    }

    #[test]
    fn reads_the_fixture_fields_with_types_options_and_pages() {
        let path = fixture("Folio intake form.pdf");
        let state = open_pdf_state(&path);
        let fields = fields(&state);
        let names: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
        for expected in [
            "full_name",
            "email",
            "ird_number",
            "start_date",
            "hourly_rate",
            "role",
            "payment_method",
            "agree_terms",
            "declaration_name",
            "declaration_confirmed",
        ] {
            assert!(names.contains(&expected), "missing {expected}: {names:?}");
        }
        let role = fields.iter().find(|f| f.name == "role").unwrap();
        assert_eq!(role.kind, FieldKind::Dropdown);
        assert_eq!(role.options, ["Contractor", "Employee", "Intern"]);
        let payment = fields.iter().find(|f| f.name == "payment_method").unwrap();
        assert_eq!(payment.kind, FieldKind::Radio);
        assert_eq!(payment.options, ["Bank", "Card", "Cheque"]);
        assert_eq!(payment.page, 0);
        let email = fields.iter().find(|f| f.name == "email").unwrap();
        assert_eq!(email.label, "Email address");
        let declaration = fields
            .iter()
            .find(|f| f.name == "declaration_name")
            .unwrap();
        assert_eq!(declaration.page, 1);
    }

    #[test]
    fn apply_values_undo_and_field_validation() {
        let path = fixture("Folio intake form.pdf");
        let mut state = open_pdf_state(&path);
        let applied = apply_values(
            &mut state,
            &[
                ("full_name".into(), "Matt List".into()),
                ("email".into(), "matt@example.com".into()),
                ("ird_number".into(), "123-456-789".into()),
                ("start_date".into(), "15 Jan 2027".into()),
                ("hourly_rate".into(), "$145 / hour".into()),
                ("role".into(), "Employee".into()),
                ("payment_method".into(), "Card".into()),
                ("agree_terms".into(), "yes".into()),
            ],
        )
        .unwrap();
        assert_eq!(applied, 8);
        let current: HashMap<_, _> = fields(&state)
            .into_iter()
            .map(|f| (f.name, f.value))
            .collect();
        assert_eq!(current["full_name"], "Matt List");
        assert_eq!(current["role"], "Employee");
        assert_eq!(current["payment_method"], "Card");
        assert_eq!(current["agree_terms"], "true");
        assert!(apply_values(&mut state, &[("missing".into(), "x".into())]).is_err());
        assert!(apply_values(&mut state, &[("role".into(), "Astronaut".into())]).is_err());
        assert_eq!(
            fields(&state)
                .into_iter()
                .find(|f| f.name == "role")
                .unwrap()
                .value,
            "Employee"
        );
        undo(&mut state);
        let after: HashMap<_, _> = fields(&state)
            .into_iter()
            .map(|f| (f.name, f.value))
            .collect();
        assert_eq!(after["full_name"], "");
        assert_eq!(after["agree_terms"], "false");
    }

    #[test]
    fn save_in_place_reopens_with_pdfium_values() {
        let path = fixture_copy("saved.pdf");
        let mut state = open_pdf_state(&path);
        apply_values(
            &mut state,
            &[
                ("full_name".into(), "Matt List".into()),
                ("email".into(), "matt@example.com".into()),
                ("role".into(), "Employee".into()),
                ("payment_method".into(), "Card".into()),
                ("agree_terms".into(), "true".into()),
                ("declaration_name".into(), "Matt List".into()),
            ],
        )
        .unwrap();
        save_in_place(&mut state).unwrap();
        let values = read_values(&path);
        assert_eq!(
            values.get("full_name").map(String::as_str),
            Some("Matt List")
        );
        assert_eq!(
            values.get("email").map(String::as_str),
            Some("matt@example.com")
        );
        assert_eq!(values.get("role").map(String::as_str), Some("Employee"));
        assert_eq!(
            values.get("payment_method").map(String::as_str),
            Some("Card")
        );
        assert_eq!(values.get("agree_terms").map(String::as_str), Some("true"));
        assert_eq!(
            values.get("declaration_name").map(String::as_str),
            Some("Matt List")
        );
        let reopened = open_pdf_state(&path);
        let fields = fields(&reopened);
        assert_eq!(
            fields
                .iter()
                .find(|f| f.name == "payment_method")
                .unwrap()
                .value,
            "Card"
        );
        assert_eq!(
            fields.iter().find(|f| f.name == "role").unwrap().value,
            "Employee"
        );
    }

    fn field_appearance_content(path: &Path, name: &str) -> String {
        use lopdf::Object;
        let doc = lopdf::Document::load(path).expect("saved PDF parses");
        for object in doc.objects.values() {
            let Ok(dict) = object.as_dict() else {
                continue;
            };
            let Some(Object::String(field_name, _)) = dict.get(b"T").ok() else {
                continue;
            };
            if field_name.as_slice() != name.as_bytes() {
                continue;
            }
            let ap = dict
                .get(b"AP")
                .ok()
                .and_then(|obj| obj.as_dict().ok())
                .expect("field has an AP dictionary");
            let Object::Reference(ap_id) = ap.get(b"N").expect("AP/N") else {
                panic!("AP/N should reference a stream");
            };
            let Object::Stream(stream) = doc.get_object(*ap_id).expect("appearance stream") else {
                panic!("AP/N should be a stream");
            };
            return String::from_utf8_lossy(&stream.content).into_owned();
        }
        panic!("field {name} not found");
    }

    #[test]
    fn saved_text_appearance_is_vertically_centred() {
        let path = fixture_copy("centred-appearance.pdf");
        let mut state = open_pdf_state(&path);
        apply_values(
            &mut state,
            &[
                ("full_name".into(), "Matt List".into()),
                ("role".into(), "Employee".into()),
            ],
        )
        .unwrap();
        save_in_place(&mut state).unwrap();
        let content = field_appearance_content(&path, "full_name");
        assert!(content.contains("/Helv 11.04 Tf"), "appearance: {content}");
        assert!(content.contains(" 4 8.03 Td (Matt List) Tj"), "text should sit on the box's vertical midpoint: {content}");
        let role = field_appearance_content(&path, "role");
        assert!(role.contains("(Employee)"), "dropdown appearance: {role}");

        // PDFium renders the rewritten appearance with the glyphs centred in the 24 pt box
        // (top-left y 138..162 on this A4 page), not hugging its top edge.
        let (top, bottom) = with_pdfium(|pdfium| {
            let doc = pdfium.load_pdf_from_file(&path, None)?;
            let page = doc.pages().get(0)?;
            let config = PdfRenderConfig::new()
                .set_fixed_size(595, 842)
                .set_reverse_byte_order(true)
                .render_form_data(true);
            let bitmap = page.render_with_config(&config)?;
            let width = bitmap.width() as usize;
            let pixels = bitmap.as_rgba_bytes();
            let mut top = u32::MAX;
            let mut bottom = 0;
            for y in 138..162 {
                for x in 218..330 {
                    let i = (y as usize * width + x) * 4;
                    if pixels[i] < 90 && pixels[i + 1] < 90 && pixels[i + 2] < 90 {
                        top = top.min(y);
                        bottom = bottom.max(y);
                    }
                }
            }
            Ok((top, bottom))
        })
        .unwrap();
        assert!(
            top >= 145 && bottom <= 157 && bottom > top,
            "saved form text should occupy the box's middle band, got rows {top}..{bottom}"
        );
    }

    #[test]
    fn flattened_export_has_no_fields_left_and_keeps_a_visible_copy() {
        let path = fixture_copy("flat-src.pdf");
        let mut state = open_pdf_state(&path);
        apply_values(
            &mut state,
            &[
                ("full_name".into(), "Matt List".into()),
                ("email".into(), "matt@example.com".into()),
                ("role".into(), "Intern".into()),
                ("payment_method".into(), "Bank".into()),
                ("agree_terms".into(), "true".into()),
            ],
        )
        .unwrap();
        {
            let inner = inner_mut(&mut state);
            let id = inner.next_id();
            inner.placements.push(Placement {
                id,
                page: 0,
                x: 350.0,
                y: 710.0,
                w: 160.0,
                h: 52.0,
                signature: demo_signature(),
            });
        }
        let flat = std::env::temp_dir().join(format!("folio-flat-{}.pdf", std::process::id()));
        export_flattened_to(&mut state, &flat).unwrap();
        assert_eq!(field_count(&flat), 0);
        assert!(std::fs::metadata(&flat).unwrap().len() > 5000);
        let _ = std::fs::remove_file(&flat);
    }

    use std::collections::HashMap;

    fn test_view(s: &AppState, cx: &mut rune::Cx<AppState>) -> rune::El {
        use rune::col;
        let t = crate::shared::tokens(s.theme.is_dark());
        col()
            .key("forms-test-root")
            .w_full()
            .h_full()
            .fill(t.bg)
            .padding(20.0)
            .gap(12.0)
            .child(toolbar(s, cx))
            .child(crate::pdf::view(s, cx))
            .children(window_overlay(s))
    }

    fn click_key(rt: &mut rune::Runtime<AppState>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn ui_controls_fill_types_draws_places_moves_resizes_and_saves() {
        let path = fixture_copy("ui-flow.pdf");
        let state = open_pdf_state(&path);
        let mut rt = rune::Runtime::new(
            state,
            test_view,
            (1080.0, 720.0),
            rune::Env::new(false, 1.0),
        );
        rt.frame(0.0);

        click_key(&mut rt, "field-agree_terms");
        assert_eq!(
            fields(&rt.state)
                .into_iter()
                .find(|f| f.name == "agree_terms")
                .unwrap()
                .value,
            "true"
        );

        click_key(&mut rt, "field-role");
        assert!(rt.find("dropdown-option-Intern").is_some());
        click_key(&mut rt, "dropdown-option-Intern");
        assert_eq!(
            fields(&rt.state)
                .into_iter()
                .find(|f| f.name == "role")
                .unwrap()
                .value,
            "Intern"
        );

        click_key(&mut rt, "field-payment_method-1");
        assert_eq!(
            fields(&rt.state)
                .into_iter()
                .find(|f| f.name == "payment_method")
                .unwrap()
                .value,
            "Card"
        );

        click_key(&mut rt, "field-full_name");
        rt.key(KeyEvent::from(Key::Text("Matt List".into())));
        rt.frame(1.0 / 60.0);
        // Focusing the field may scroll the page smoothly; measure once it has settled.
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(
            fields(&rt.state)
                .into_iter()
                .find(|f| f.name == "full_name")
                .unwrap()
                .value,
            "Matt List"
        );
        let field = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("field-full_name"))
            .expect("full_name overlay");
        let caret = field.caret.expect("focused field draws a caret");
        let field_center = field.rect[1] + field.rect[3] / 2.0;
        let caret_center = caret[1] + caret[3] / 2.0;
        assert!(
            (field_center - caret_center).abs() < 1.5,
            "filled text should be vertically centred in its box: field centre {field_center}, caret centre {caret_center}"
        );

        // Draw and use a signature, place it, then move and resize it.
        click_key(&mut rt, "forms-sign");
        let (px, py) = rt.find("signature-pad").unwrap();
        rt.pointer_down(px - 80.0, py - 10.0);
        rt.pointer_move(px - 35.0, py + 25.0);
        rt.pointer_move(px + 25.0, py - 20.0);
        rt.pointer_move(px + 70.0, py + 8.0);
        rt.pointer_up(px + 70.0, py + 8.0);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.forms.pad_strokes.is_empty());
        click_key(&mut rt, "signature-use");
        assert!(rt.state.forms.placing_signature.is_some());
        assert!(!rt.state.forms.pad_open);
        // Drop near the top of the page so the resize handle stays inside the window.
        let layer = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("forms-sign-layer-0"))
            .expect("signature layer");
        let (lx, ly) = (layer.rect[0] + layer.rect[2] / 2.0, layer.rect[1].max(0.0) + 160.0);
        rt.pointer_down(lx, ly);
        rt.pointer_up(lx, ly);
        rt.frame(1.0 / 60.0);
        let placement_id = {
            let inner = inner_ref(&rt.state);
            assert_eq!(inner.placements.len(), 1);
            inner.placements[0].id
        };
        let (start_x, _start_y) = {
            let inner = inner_ref(&rt.state);
            (inner.placements[0].x, inner.placements[0].y)
        };
        let (mx, my) = rt.find(&format!("placement-{placement_id}")).unwrap();
        rt.pointer_down(mx, my);
        rt.pointer_move(mx + 40.0, my + 20.0);
        rt.pointer_up(mx + 40.0, my + 20.0);
        rt.frame(1.0 / 60.0);
        let (moved, w_before) = {
            let inner = inner_ref(&rt.state);
            (inner.placements[0].x > start_x, inner.placements[0].w)
        };
        assert!(moved, "signature moved");
        assert!(rt.state.forms.selected_placement == Some(placement_id));
        let (rx, ry) = rt
            .find(&format!("placement-resize-{placement_id}"))
            .unwrap();
        rt.pointer_down(rx, ry);
        rt.pointer_move(rx + 36.0, ry);
        rt.pointer_up(rx + 36.0, ry);
        rt.frame(1.0 / 60.0);
        let w_after = inner_ref(&rt.state).placements[0].w;
        assert!(
            w_after > w_before,
            "signature resized: {w_before} -> {w_after}"
        );

        // Add free text anywhere and type into it.
        click_key(&mut rt, "forms-add-text");
        click_key(&mut rt, "forms-text-layer-0");
        assert_eq!(inner_ref(&rt.state).free_texts.len(), 1);
        rt.key(KeyEvent::from(Key::Text("Hello".into())));
        rt.frame(1.0 / 60.0);
        assert!(
            inner_ref(&rt.state).free_texts[0]
                .edit
                .text
                .contains("Hello")
        );

        // Typed signature tab and persistence in Rune prefs.
        click_key(&mut rt, "forms-sign");
        click_key(&mut rt, "signature-tab-type");
        click_key(&mut rt, "signature-typed");
        rt.key(KeyEvent::from(Key::Text("Matt List".into())));
        rt.frame(1.0 / 60.0);
        click_key(&mut rt, "signature-use-typed");
        assert!(rt.state.forms.placing_signature.is_some());
        let has_typed = inner_ref(&rt.state).signatures.iter().any(
            |sig| matches!(&sig.kind, SignatureKind::Typed { text, .. } if text == "Matt List"),
        );
        assert!(has_typed);
        assert!(!FormsState::default().inner.borrow().signatures.is_empty());

        // Save in place from the toolbar and read the values back with PDFium.
        click_key(&mut rt, "forms-save");
        let values = read_values(&path);
        assert_eq!(
            values.get("full_name").map(String::as_str),
            Some("Matt List")
        );
        assert_eq!(values.get("role").map(String::as_str), Some("Intern"));
        assert_eq!(
            values.get("payment_method").map(String::as_str),
            Some("Card")
        );
        assert_eq!(values.get("agree_terms").map(String::as_str), Some("true"));
    }

    fn shell_runtime(state: AppState) -> rune::Runtime<AppState> {
        let spec = rune::AppSpec::<AppState> {
            on_key: Some(crate::shell::on_key),
            poll: Some(crate::shell::poll),
            ..rune::AppSpec::new(
                "Folio",
                (1080.0, 720.0),
                crate::shell::initial_state,
                crate::shell::view,
            )
        };
        let mut rt = rune::App::new(spec)
            .with_state(state)
            .headless_runtime((1080.0, 720.0), rune::Env::new(false, 1.0));
        for _ in 0..5 {
            rt.frame(1.0 / 60.0);
        }
        rt
    }

    fn page_text(path: &Path, page: i32) -> String {
        with_pdfium(|pdfium| {
            let doc = pdfium.load_pdf_from_file(path, None)?;
            let page = doc.pages().get(page)?;
            Ok(page.text()?.all())
        })
        .unwrap()
    }

    #[test]
    fn signing_works_away_from_the_first_page() {
        let mut state = open_pdf_state(&fixture("Contractor Agreement.pdf"));
        state.pdf.pending_scroll = Some(2);
        let mut rt = shell_runtime(state);
        assert_eq!(rt.state.pdf.current_page, 3);

        click_key(&mut rt, "forms-sign");
        let (px, py) = rt.find("signature-pad").expect("the pad opens on any page");
        assert!((0.0..720.0).contains(&py), "the pad is on screen, not at {py}");
        for x in [px - 60.0, px + 20.0] {
            rt.pointer_down(x, py);
            rt.pointer_move(x + 40.0, py + 20.0);
            rt.pointer_up(x + 40.0, py + 20.0);
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.forms.pad_strokes.len(), 2, "a second stroke keeps the first");
        click_key(&mut rt, "signature-use");
        click_key(&mut rt, "forms-sign-layer-2");
        assert_eq!(inner_ref(&rt.state).placements[0].page, 2);
    }

    #[test]
    fn added_text_moves_and_reaches_saved_and_flattened_files() {
        let path = fixture_copy("free-text.pdf");
        let mut rt = shell_runtime(open_pdf_state(&path));
        assert!(rt.find("forms-save").is_none(), "nothing to save yet");
        click_key(&mut rt, "forms-add-text");
        click_key(&mut rt, "forms-text-layer-0");
        rt.key(KeyEvent::from(Key::Text("Approved".into())));
        rt.key(KeyEvent::from(Key::Enter));
        rt.frame(1.0 / 60.0);

        let (id, x, y) = {
            let inner = inner_ref(&rt.state);
            let item = &inner.free_texts[0];
            (item.id, item.x, item.y)
        };
        let key = format!("free-text-{id}");
        let (cx, cy) = rt.find(&key).expect("Enter finishes editing");
        rt.pointer_down(cx, cy);
        rt.pointer_move(cx + 30.0, cy - 50.0);
        rt.pointer_up(cx + 30.0, cy - 50.0);
        rt.frame(1.0 / 60.0);
        {
            let item = &inner_ref(&rt.state).free_texts[0];
            let zoom = rt.state.pdf.zoom;
            assert!((item.x - x - 30.0 / zoom).abs() < 0.5, "{} -> {}", x, item.x);
            assert!((item.y - y + 50.0 / zoom).abs() < 0.5, "{} -> {}", y, item.y);
        }
        click_key(&mut rt, &key);
        assert!(rt.find(&format!("free-text-input-{id}")).is_some(), "a click edits");

        rt.key(KeyEvent { key: Key::Command('s'), mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);
        assert!(rt.find("forms-save").is_none(), "everything is saved");
        assert_eq!(page_text(&path, 0).matches("Approved").count(), 1);

        // Text stays movable after a save, and saving again does not leave a second copy.
        inner_mut(&mut rt.state).free_texts[0].x += 10.0;
        save_in_place(&mut rt.state).unwrap();
        assert_eq!(page_text(&path, 0).matches("Approved").count(), 1);
        let flat = path.with_file_name("free-text-flat.pdf");
        export_flattened_to(&mut rt.state, &flat).unwrap();
        assert_eq!(page_text(&flat, 0).matches("Approved").count(), 1);
    }

    #[test]
    fn keyboard_shortcuts_save_save_as_and_export_flattened_with_dialogs() {
        let path = fixture_copy("shortcuts.pdf");
        let mut state = open_pdf_state(&path);
        apply_values(
            &mut state,
            &[
                ("full_name".into(), "Matt List".into()),
                ("agree_terms".into(), "true".into()),
            ],
        )
        .unwrap();
        let spec = rune::AppSpec::<AppState> {
            min_size: Some((760.0, 520.0)),
            scenes: &[],
            on_key: Some(crate::shell::on_key),
            poll: Some(crate::shell::poll),
            ..rune::AppSpec::new(
                "Folio",
                (1080.0, 720.0),
                crate::shell::initial_state,
                test_view,
            )
        };
        let mut rt = rune::App::new(spec)
            .with_state(state)
            .headless_runtime((1080.0, 720.0), rune::Env::new(false, 1.0));
        rt.frame(0.0);

        rt.key(KeyEvent {
            key: Key::Command('s'),
            mods: rune::Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(
            read_values(&path).get("full_name").map(String::as_str),
            Some("Matt List")
        );

        let save_as = path.parent().unwrap().join("saved-as.pdf");
        rt.key(KeyEvent {
            key: Key::Command('s'),
            mods: rune::Mods {
                shift: true,
                ..rune::Mods::default()
            },
        });
        rt.frame(1.0 / 60.0);
        let (kind, options) = rt.file_dialog().map(|(k, o)| (k, o.clone())).unwrap();
        assert_eq!(kind, rune::FileDialogKind::Save);
        assert_eq!(options.title, "Save As");
        rt.resolve_save_file_dialog(Some(rune::SaveFileChoice {
            path: save_as.clone(),
            filter_index: None,
        }))
        .unwrap();
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            read_values(&save_as).get("full_name").map(String::as_str),
            Some("Matt List")
        );
        assert_eq!(
            rt.state.document.as_ref().map(|d| d.path()),
            Some(save_as.as_path())
        );

        let flat = path.parent().unwrap().join("flattened.pdf");
        rt.key(KeyEvent {
            key: Key::Command('e'),
            mods: rune::Mods {
                shift: true,
                ..rune::Mods::default()
            },
        });
        rt.frame(1.0 / 60.0);
        let (kind, options) = rt.file_dialog().map(|(k, o)| (k, o.clone())).unwrap();
        assert_eq!(kind, rune::FileDialogKind::Save);
        assert_eq!(options.title, "Export flattened copy");
        rt.resolve_save_file_dialog(Some(rune::SaveFileChoice {
            path: flat.clone(),
            filter_index: None,
        }))
        .unwrap();
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert!(flat.is_file());
        assert_eq!(field_count(&flat), 0);
    }

    #[test]
    fn drawing_an_opened_pdf_does_not_wait_for_its_form_fields() {
        let path = fixture_copy("load-async.pdf");
        let mut state = AppState::default();
        crate::shell::present_document(&mut state, OpenDocument::from_path(&path).unwrap(), false);
        let (held, is_held) = channel();
        let (drawn, is_drawn) = channel();
        let busy = std::thread::spawn(move || {
            with_pdfium(|_| {
                held.send(()).unwrap();
                Ok(is_drawn.recv_timeout(std::time::Duration::from_secs(5)).is_ok())
            })
        });
        is_held.recv().unwrap();
        let mut rt =
            rune::Runtime::new(state, test_view, (1080.0, 720.0), rune::Env::new(false, 1.0));
        rt.frame(0.0);
        assert!(rt.find("field-full_name").is_none());
        let _ = drawn.send(());
        assert!(busy.join().unwrap().unwrap(), "the first frame waited for PDFium");

        drop(inner_ref(&rt.state));
        rt.frame(1.0 / 60.0);
        assert!(rt.find("field-full_name").is_some());
    }

    #[test]
    fn overlay_tracks_pdf_zoom_and_renders_on_every_page() {
        let path = fixture_copy("overlay-zoom.pdf");
        for zoom in [1.0_f32, 1.5_f32] {
            let mut state = open_pdf_state(&path);
            state.pdf.zoom = zoom;
            state.pdf.zoom_percent = (zoom * 100.0).round() as u32;
            state.pdf.zoom_mode = crate::pdf::ZoomMode::Manual;
            state.pdf.pending_scroll = Some(0);
            let mut rt = rune::Runtime::new(
                state,
                test_view,
                (1080.0, 720.0),
                rune::Env::new(false, 1.0),
            );
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            let (_, full_y) = rt.find("field-full_name").expect("full_name overlay");
            let (_, email_y) = rt.find("field-email").expect("email overlay");
            let expected = 40.0 * zoom;
            assert!(
                ((email_y - full_y) - expected).abs() < 1.5,
                "field spacing must scale with zoom {zoom}: got {} vs {expected}",
                email_y - full_y
            );
        }

        let mut state = open_pdf_state(&path);
        state.pdf.zoom_mode = crate::pdf::ZoomMode::Manual;
        state.pdf.pending_scroll = Some(1);
        let mut rt = rune::Runtime::new(
            state,
            test_view,
            (1080.0, 720.0),
            rune::Env::new(false, 1.0),
        );
        rt.frame(0.0);
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert!(
            rt.find("field-declaration_name").is_some(),
            "page 2's declaration field overlay renders over the rendered page"
        );
    }
}
