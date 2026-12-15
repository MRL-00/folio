//! File routing, recents, the native Open dialog, drag and drop targets, startup loading and
//! preferences.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

use rune::prefs::Prefs;
use rune::{FileDialogOptions, Tx};

use crate::shared::{
    AppState, DocumentFile, DocumentKind, Layout, OpenDocument, RecentFile, ThemeMode,
};

use super::{APP_ID, Appearance};

pub fn open_dialog_options() -> FileDialogOptions {
    FileDialogOptions { title: "Open a document".into(), ..FileDialogOptions::new() }
        .filter("Documents", &["pdf", "md", "markdown", "txt", "text", "html", "htm", "json", "csv", "yaml", "yml", "xml", "log"])
        .filter("PDF", &["pdf"])
        .filter("Markdown", &["md", "markdown"])
        .filter("HTML", &["html", "htm"])
        .filter("Data", &["json", "csv", "yaml", "yml", "xml"])
        .filter("Text and logs", &["txt", "text", "log"])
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
            "Folio doesn't support the file type of {}.",
            file_title(first)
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
            if let Err(error) = crate::markdown::open_file(&mut s.markdown, &file.path) {
                s.shell.notice = Some(format!("Couldn't open {}: {error}", file.title));
                return;
            }
        }
    }
    if remember {
        let file = document.file();
        let now = now_ms();
        s.shell.recent_times.insert(file.path.clone(), now);
        s.recents.retain(|recent| recent.path != file.path);
        s.recents.insert(0, RecentFile::new(file.path.clone(), document.kind(), "Now"));
        s.recents.truncate(8);
        s.document = Some(document);
        save_preferences(s);
    } else {
        if s.recents.is_empty() {
            s.recents = crate::shared::sample_recents();
        }
        s.document = Some(document);
    }
    s.shell.notice = None;
}

/// Close the current document and return the window to its empty state.
pub fn close_document(s: &mut AppState) {
    s.document = None;
    s.pdf = crate::pdf::PdfState::default();
    s.markdown = crate::markdown::MarkdownState::default();
    s.shell.notice = None;
}

pub fn open_recent(s: &mut AppState, index: usize) {
    let Some(recent) = s.recents.get(index).cloned() else { return };
    if !recent.path.is_file() {
        s.recents.remove(index);
        s.shell.recent_times.remove(&recent.path);
        save_preferences(s);
        s.shell.notice = Some(format!(
            "{} isn't there anymore, so it was removed from Recents.",
            recent.title
        ));
        return;
    }
    let doc = match recent.kind {
        DocumentKind::Pdf => OpenDocument::Pdf(DocumentFile::new(recent.path)),
        DocumentKind::Markdown => OpenDocument::Markdown(DocumentFile::new(recent.path)),
        DocumentKind::PlainText => OpenDocument::PlainText(DocumentFile::new(recent.path)),
    };
    present_document(s, doc, true);
}

pub fn open_recent_path(s: &mut AppState, path: &Path) {
    if let Some(index) = s.recents.iter().position(|recent| recent.path == path) {
        open_recent(s, index);
        return;
    }
    if !path.is_file() {
        s.shell.notice = Some(format!(
            "{} isn't there anymore, so it was removed from Recents.",
            file_title(path)
        ));
        return;
    }
    if !open_path(s, path) {
        s.shell.notice = Some(format!(
            "Folio doesn't support the file type of {}.",
            file_title(path)
        ));
    }
}

pub fn on_open_files(s: &mut AppState, paths: &[PathBuf], _tx: &mut Tx) {
    if !paths.is_empty() {
        open_paths(s, paths);
    }
}

pub fn window_title(s: &AppState) -> String {
    match &s.document {
        Some(document) => format!("{} — Folio", document.title()),
        None => "Folio".to_owned(),
    }
}

fn file_title(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

// ---------------------------------------------------------------------------------------------
// Preferences and startup data

#[derive(Default)]
pub(crate) struct StartupData {
    pub layout: Option<Layout>,
    pub appearance: Option<Appearance>,
    pub recents: Vec<RecentFile>,
    pub recent_times: BTreeMap<PathBuf, i64>,
}

fn open_prefs() -> Prefs {
    Prefs::open(APP_ID)
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

fn file_mtime_ms(path: &Path) -> Option<i64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    modified
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|duration| duration.as_millis().min(i64::MAX as u128) as i64)
}

fn parse_layout(id: &str) -> Option<Layout> {
    match id {
        "floating" => Some(Layout::Floating),
        "sidebar" => Some(Layout::Sidebar),
        "command-bar" => Some(Layout::CommandBar),
        _ => None,
    }
}

fn parse_appearance(id: &str) -> Option<Appearance> {
    match id {
        "system" => Some(Appearance::System),
        "light" => Some(Appearance::Light),
        "dark" => Some(Appearance::Dark),
        _ => None,
    }
}

/// Read layout, appearance and recents off the UI thread (called by `setup`).
pub(crate) fn load_startup() -> StartupData {
    load_startup_from(open_prefs(), now_ms(), true)
}

/// Shared loader used by startup and tests. When `persist` is true, missing or unsupported
/// recents discovered while loading are pruned from disk as well.
pub(crate) fn load_startup_from(mut prefs: Prefs, now: i64, persist: bool) -> StartupData {
    let layout = prefs.get::<String>("layout").and_then(|id| parse_layout(&id));
    let appearance = prefs
        .get::<String>("appearance")
        .and_then(|id| parse_appearance(&id))
        .or_else(|| {
            prefs.get::<String>("theme").and_then(|id| match id.as_str() {
                "dark" => Some(Appearance::Dark),
                "light" => Some(Appearance::Light),
                _ => None,
            })
        });

    let raw_paths: Vec<String> = prefs.get("recents").unwrap_or_default();
    let raw_times: Vec<i64> = prefs.get("recent_times").unwrap_or_default();
    let mut recents = Vec::new();
    let mut recent_times = BTreeMap::new();
    let mut kept_paths = Vec::new();
    let mut kept_times = Vec::new();

    for (index, raw) in raw_paths.iter().enumerate() {
        let path = PathBuf::from(raw);
        let Some(document) = OpenDocument::from_path(&path) else { continue };
        if !path.is_file() {
            continue;
        }
        let opened = raw_times
            .get(index)
            .copied()
            .filter(|time| *time > 0)
            .or_else(|| file_mtime_ms(&path))
            .unwrap_or(now);
        let when = relative_time(now, opened);
        let title = file_title(&path);
        recents.push(RecentFile {
            path: path.clone(),
            title,
            kind: document.kind(),
            when,
        });
        recent_times.insert(path.clone(), opened);
        kept_paths.push(raw.clone());
        kept_times.push(opened);
        if recents.len() == 8 {
            break;
        }
    }

    let changed = kept_paths != raw_paths || kept_times != raw_times;
    if changed && persist {
        let _ = prefs.set("recents", &kept_paths);
        let _ = prefs.set("recent_times", &kept_times);
    }

    StartupData { layout, appearance, recents, recent_times }
}

pub(crate) fn take_startup(s: &mut AppState) -> Option<StartupData> {
    s.shell.startup.lock().ok().and_then(|mut slot| slot.take())
}

pub(crate) fn apply_startup(s: &mut AppState, data: StartupData) {
    if let Some(layout) = data.layout {
        s.layout = layout;
    }
    let appearance = data.appearance.unwrap_or(Appearance::System);
    s.shell.appearance = Some(appearance);
    s.theme = match appearance {
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark => ThemeMode::Dark,
        Appearance::System => {
            if s.shell.system_dark.load(Ordering::Relaxed) {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            }
        }
    };

    if s.document.is_some() && !s.recents.is_empty() {
        // The user opened something while startup was still loading; keep it first.
        let mut recents = std::mem::take(&mut s.recents);
        for recent in data.recents {
            if !recents.iter().any(|existing| existing.path == recent.path) {
                recents.push(recent);
            }
        }
        recents.truncate(8);
        s.recents = recents;
        for (path, time) in data.recent_times {
            s.shell.recent_times.entry(path).or_insert(time);
        }
    } else {
        s.recents = data.recents;
        s.shell.recent_times = data.recent_times;
    }
}

#[allow(dead_code)]
pub fn load_preferences(s: &mut AppState) {
    let data = load_startup_from(open_prefs(), now_ms(), true);
    apply_startup(s, data);
}

pub fn save_preferences(s: &AppState) {
    let mut prefs = open_prefs();
    write_preferences_to(&mut prefs, s);
}

pub(crate) fn write_preferences_to(prefs: &mut Prefs, s: &AppState) {
    let appearance = s
        .shell
        .appearance
        .unwrap_or_else(|| Appearance::from_theme(s.theme));
    let _ = prefs.set("layout", &s.layout.id());
    let _ = prefs.set("appearance", &appearance.id());
    let _ = prefs.set("theme", &s.theme.id());

    let paths: Vec<String> = s
        .recents
        .iter()
        .map(|recent| recent.path.to_string_lossy().into_owned())
        .collect();
    let times: Vec<i64> = s
        .recents
        .iter()
        .map(|recent| {
            s.shell
                .recent_times
                .get(&recent.path)
                .copied()
                .filter(|time| *time > 0)
                .unwrap_or(0)
        })
        .collect();
    let _ = prefs.set("recents", &paths);
    let _ = prefs.set("recent_times", &times);
}

/// Persist the current resolved theme after an Appearance choice, and apply it at once.
pub(crate) fn set_appearance(s: &mut AppState, appearance: Appearance) {
    s.shell.appearance = Some(appearance);
    s.theme = match appearance {
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark => ThemeMode::Dark,
        Appearance::System => {
            if s.shell.system_dark.load(Ordering::Relaxed) {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            }
        }
    };
}

/// Format how long ago a recent was opened, matching the mockup's compact style
/// (`Now`, `2m`, `3h`, `Fri`, `14 Dec`).
pub(crate) fn relative_time(now_ms: i64, then_ms: i64) -> String {
    let mut delta = now_ms.saturating_sub(then_ms);
    if delta < 0 {
        delta = 0;
    }
    let seconds = delta / 1_000;
    if seconds < 60 {
        return "Now".to_owned();
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return format!("{minutes}m");
    }
    let hours = minutes / 60;
    if hours < 24 {
        return format!("{hours}h");
    }
    let days = delta / 86_400_000;
    if days < 7 {
        return weekday_short(then_ms).to_owned();
    }
    let then = rune::LocalTime::at(then_ms);
    let now = rune::LocalTime::at(now_ms);
    let month = MONTHS
        .get(then.month.saturating_sub(1) as usize)
        .copied()
        .unwrap_or("");
    if then.year == now.year {
        format!("{} {}", then.day, month)
    } else {
        format!("{} {} {}", then.day, month, then.year)
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn weekday_short(epoch_ms: i64) -> &'static str {
    const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let local = rune::LocalTime::at(epoch_ms);
    let local_seconds = epoch_ms.div_euclid(1_000) + i64::from(local.offset);
    let days = local_seconds.div_euclid(86_400);
    // 1970-01-01 was a Thursday (index 4 when Sunday is 0).
    let index = (days + 4).rem_euclid(7) as usize;
    WEEKDAYS[index]
}
