//! File routing, recents, the native Open dialog, drag and drop targets, and preferences.

use std::path::{Path, PathBuf};

use rune::prefs::Prefs;
use rune::{FileDialogOptions, Tx};

use crate::shared::{AppState, DocumentKind, Layout, OpenDocument, RecentFile, ThemeMode};

use super::APP_ID;

pub fn open_dialog_options() -> FileDialogOptions {
    FileDialogOptions { title: "Open a document".into(), ..FileDialogOptions::new() }
        .filter("Documents", &["pdf", "md", "markdown", "txt", "text"])
        .filter("PDF", &["pdf"])
        .filter("Markdown", &["md", "markdown"])
        .filter("Plain text", &["txt", "text"])
}

pub fn open_dialog(tx: &mut Tx) {
    tx.open_files(open_dialog_options(), |s: &mut AppState, result, _tx| {
        handle_dialog_result(s, result);
    });
}

pub fn handle_dialog_result(s: &mut AppState, result: rune::FileDialogFilesResult) {
    match result {
        Ok(Some(files)) => {
            if !files.is_empty() {
                open_paths(s, &files);
            }
        }
        Ok(None) => {}
        Err(err) => {
            s.shell.notice = Some(format!("Open dialog error: {err}"));
        }
    }
}

/// Route a batch of opened paths (Finder open-with, Open dialog, or drop). The first supported
/// document becomes active; unsupported files leave a short notice.
pub fn open_paths(s: &mut AppState, paths: &[PathBuf]) -> bool {
    for path in paths {
        if open_path(s, path) {
            return true;
        }
    }
    if let Some(first) = paths.first() {
        s.shell.notice = Some(format!(
            "Folio can't open {} yet — try a PDF, Markdown or text file.",
            first.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| first.display().to_string())
        ));
    }
    false
}

/// Route one path to the viewer for its extension.
pub fn open_path(s: &mut AppState, path: &Path) -> bool {
    let Some(document) = OpenDocument::from_path(path) else {
        return false;
    };
    present_document(s, document, true);
    true
}

/// Make `document` the open document and refresh the owning part's state.
pub fn present_document(s: &mut AppState, document: OpenDocument, remember: bool) {
    match &document {
        OpenDocument::Pdf(file) => {
            s.pdf = crate::pdf::PdfState::default();
            crate::pdf::open_file(&mut s.pdf, &file.path);
        }
        OpenDocument::Markdown(file) | OpenDocument::PlainText(file) => {
            crate::markdown::open_file(&mut s.markdown, &file.path);
        }
    }
    if remember {
        let file = document.file();
        s.recents.retain(|recent| recent.path != file.path);
        s.recents.insert(
            0,
            RecentFile::new(file.path.clone(), document.kind(), "Now"),
        );
        s.recents.truncate(8);
    }
    s.shell.notice = None;
    s.document = Some(document);
}

pub fn open_recent(s: &mut AppState, index: usize) {
    let Some(recent) = s.recents.get(index) else { return };
    let doc = match recent.kind {
        DocumentKind::Pdf => OpenDocument::Pdf(crate::shared::DocumentFile::new(recent.path.clone())),
        DocumentKind::Markdown => {
            OpenDocument::Markdown(crate::shared::DocumentFile::new(recent.path.clone()))
        }
        DocumentKind::PlainText => {
            OpenDocument::PlainText(crate::shared::DocumentFile::new(recent.path.clone()))
        }
    };
    present_document(s, doc, true);
}

/// macOS `App::on_open_files`: Finder double-click, Open With, Dock drops.
pub fn on_open_files(s: &mut AppState, paths: &[PathBuf], _tx: &mut Tx) {
    if !paths.is_empty() {
        open_paths(s, paths);
    }
}

pub fn load_preferences(s: &mut AppState) {
    let prefs = Prefs::open(APP_ID);
    if let Some(id) = prefs.get::<String>("layout") {
        s.layout = match id.as_str() {
            "sidebar" => Layout::Sidebar,
            "command-bar" => Layout::CommandBar,
            "floating" => Layout::Floating,
            _ => s.layout,
        };
    }
    if let Some(id) = prefs.get::<String>("theme") {
        s.theme = match id.as_str() {
            "dark" => ThemeMode::Dark,
            "light" => ThemeMode::Light,
            _ => s.theme,
        };
    }
}

pub fn save_preferences(s: &AppState) {
    let mut prefs = Prefs::open(APP_ID);
    let _ = prefs.set("layout", &s.layout.id());
    let _ = prefs.set("theme", &s.theme.id());
}
