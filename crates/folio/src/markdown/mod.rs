//! Markdown read and edit views (Part 4). Phase 0 renders a lightweight preview of the opened
//! file and a source-view stub; Part 4 swaps in rune-kit's markdown, mermaid and math rendering
//! plus its code editor.

use std::path::Path;

use rune::{Color, Cx, El, TextStyle, col, el, icon, row, text as ui_text};

use crate::shared::tokens::typography;
use crate::shared::{AppState, DocumentKind, Tokens, icons, tokens};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MarkdownMode {
    #[default]
    Read,
    Edit,
}

pub struct MarkdownState {
    pub mode: MarkdownMode,
    pub content: String,
    pub path: Option<std::path::PathBuf>,
    /// Part 5 hook stub: previous source for one-step undo. Part 4 replaces this with the
    /// editor's own undo history.
    stub_undo: Option<String>,
}

impl Default for MarkdownState {
    fn default() -> Self {
        Self { mode: MarkdownMode::Read, content: String::new(), path: None, stub_undo: None }
    }
}

/// Part 5 hook stub: the open Markdown or plain-text source for the agent's document context.
/// Part 4 replaces this with the editor's current document text.
pub fn text(s: &AppState) -> Option<String> {
    match s.document.as_ref().map(|doc| doc.kind()) {
        Some(DocumentKind::Markdown) | Some(DocumentKind::PlainText) => Some(s.markdown.content.clone()),
        _ => None,
    }
}

/// Part 5 hook stub: replaces the whole Markdown/plain-text source after an agent edit. Part 4
/// replaces this with an edit through its editor and undo history.
pub fn replace_text(s: &mut AppState, new_text: String) {
    let state = &mut s.markdown;
    state.stub_undo = Some(state.content.clone());
    state.content = new_text;
}

/// Part 5 hook stub: reverts the last `replace_text`. Part 4 replaces this with editor undo.
pub fn undo(s: &mut AppState) {
    if let Some(prev) = s.markdown.stub_undo.take() {
        s.markdown.content = prev;
    }
}

pub fn open_file(state: &mut MarkdownState, path: &Path) {
    state.path = Some(path.to_path_buf());
    state.mode = MarkdownMode::Read;
    state.stub_undo = None;
    state.content = std::fs::read_to_string(path).unwrap_or_default();
    if state.content.is_empty() {
        state.content = format!("# {}\n\nOpened with Folio.", path.file_name().and_then(|n| n.to_str()).unwrap_or("Document"));
    }
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let t = tokens(s.theme.is_dark());
    let Some(doc) = &s.document else { return col() };
    if doc.kind() == DocumentKind::PlainText {
        return plain_text_page(s, t);
    }
    match s.markdown.mode {
        MarkdownMode::Read => read_page(s, cx, t),
        MarkdownMode::Edit => edit_page(s, t),
    }
}

fn page_shell(t: Tokens) -> El {
    col()
        .key("markdown-page")
        .w_full()
        .max_w(620.0)
        .min_h(600.0)
        .px(40.0)
        .pt(32.0)
        .pb(36.0)
        .gap(0.0)
        .fill(t.page)
        .radius(4.0)
        .border(1.0, t.line)
        .shadow(0.0, 12.0, t.page_shadow)
}

fn read_page(s: &AppState, _cx: &mut Cx<AppState>, t: Tokens) -> El {
    let source = if s.markdown.content.is_empty() {
        "# Folio\n\nA tiny, fast viewer for the files you open every day.\n\n## Features\n\n- PDF forms and signatures\n- Markdown you can read and edit\n- An agent that works inside the document\n\n## Roadmap\n\n- [x] Fill and sign PDFs\n- [ ] Images and CSV\n\n## Install\n\n`brew install --cask folio`"
    } else {
        s.markdown.content.as_str()
    };
    let mut body = page_shell(t);
    for raw in source.lines() {
        let line = raw.trim_end();
        if line.trim().is_empty() {
            body = body.child(el().h(8.0));
        } else if let Some(title) = line.strip_prefix("# ") {
            body = body.child(
                ui_text(title)
                    .key("md-h1")
                    .w_full()
                    .wrap()
                    .font(typography::MD_H1)
                    .color(t.fg)
                    .mb(10.0),
            );
        } else if let Some(title) = line.strip_prefix("## ") {
            body = body.child(
                ui_text(title)
                    .w_full()
                    .wrap()
                    .font(typography::MD_H2)
                    .color(t.fg)
                    .mt(14.0)
                    .mb(6.0),
            );
        } else if let Some(task) = line.strip_prefix("- [x] ").or_else(|| line.strip_prefix("- [X] ")) {
            body = body.child(check_line(task, true, t));
        } else if let Some(task) = line.strip_prefix("- [ ] ") {
            body = body.child(check_line(task, false, t));
        } else if let Some(item) = line.strip_prefix("- ") {
            body = body.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .items_start()
                    .mb(2.0)
                    .child(ui_text("•").font(TextStyle::new(13.5, 450.0)).color(t.muted))
                    .child(ui_text(item).grow(1.0).wrap().font(TextStyle::new(13.5, 450.0).lh(22.0)).color(t.fg)),
            );
        } else if line.starts_with('`') && line.ends_with('`') && line.len() > 2 {
            let code = line.trim_matches('`');
            body = body.child(
                row()
                    .key("md-code")
                    .w_fit()
                    .mb(10.0)
                    .gap(0.0)
                    .child(
                        ui_text(code)
                            .px(5.0)
                            .py(1.0)
                            .radius(4.0)
                            .fill(t.hover)
                            .font(typography::MONO)
                            .color(t.fg),
                    ),
            );
        } else {
            body = body.child(
                ui_text(line)
                    .w_full()
                    .wrap()
                    .font(TextStyle::new(13.5, 450.0).lh(22.0))
                    .color(t.fg)
                    .mb(10.0),
            );
        }
    }
    body.child(
        ui_text("Markdown read stub · Part 4 adds rich reading with diagrams, maths and task lists")
            .w_full()
            .wrap()
            .font(typography::SMALL)
            .color(t.muted)
            .mt(14.0),
    )
}

fn check_line(label: &str, done: bool, t: Tokens) -> El {
    row()
        .w_full()
        .gap(8.0)
        .items_center()
        .mb(4.0)
        .child(
            el()
                .size(13.0, 13.0)
                .radius(4.0)
                .fill(if done { t.accent } else { Color::TRANSPARENT })
                .border(if done { 0.0 } else { 1.5 }, t.muted)
                .center()
                .children(done.then(|| icon(&icons::CHECK, 9.0).color(t.accent_fg))),
        )
        .child(ui_text(label).font(TextStyle::new(13.0, 450.0)).color(t.fg))
}

fn edit_page(s: &AppState, t: Tokens) -> El {
    let source = if s.markdown.content.is_empty() {
        "# Folio\n\nA tiny, fast viewer for the files you open every day.\n\n## Features\n\n- PDF forms and signatures\n- Markdown you can read and edit\n- An agent that works inside the document\n\n## Install\n\n`brew install --cask folio`".to_owned()
    } else {
        s.markdown.content.clone()
    };
    let mut lines = col().key("md-source").w_full().gap(0.0);
    for raw in source.lines() {
        let (line, color) = if raw.starts_with('#') {
            (raw.to_owned(), t.accent)
        } else if raw.starts_with('-') || raw.starts_with('`') {
            (raw.to_owned(), t.muted)
        } else {
            (raw.to_owned(), t.fg)
        };
        let display = if line.is_empty() { " ".to_owned() } else { line };
        lines = lines.child(
            ui_text(display)
                .w_full()
                .wrap()
                .font(typography::MONO_BODY)
                .color(color),
        );
    }
    page_shell(t)
        .child(
            row()
                .w_full()
                .justify_between()
                .items_center()
                .mb(14.0)
                .child(ui_text("SOURCE").font(typography::MICRO).color(t.muted))
                .child(ui_text("Editing · stub").font(typography::SMALL).color(t.accent)),
        )
        .child(lines)
        .child(
            ui_text("Markdown edit stub · Part 4 swaps in rune-kit's code editor with syntax highlighting")
                .w_full()
                .wrap()
                .font(typography::SMALL)
                .color(t.muted)
                .mt(18.0),
        )
}

fn plain_text_page(s: &AppState, t: Tokens) -> El {
    let Some(doc) = &s.document else { return col() };
    let content = std::fs::read_to_string(doc.path()).unwrap_or_default();
    let shown = if content.is_empty() {
        format!("No readable text in {} yet.", doc.title())
    } else {
        content
    };
    page_shell(t)
        .child(ui_text("PLAIN TEXT").font(typography::MICRO).color(t.muted).mb(10.0))
        .child(
            ui_text(shown)
                .key("plain-text-body")
                .w_full()
                .wrap()
                .font(typography::MONO_BODY)
                .color(t.fg),
        )
}

/// Read / Edit segmented buttons in the toolbar for Markdown documents.
pub fn toolbar(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let t = tokens(s.theme.is_dark());
    if matches!(s.document, Some(crate::shared::OpenDocument::PlainText(_)) | None) {
        return row();
    }
    row()
        .key("markdown-toolbar")
        .gap(2.0)
        .items_center()
        .child(
            crate::shared::ui::tool_button(
                "md-read",
                &icons::EYE,
                "Read",
                s.markdown.mode == MarkdownMode::Read,
                t,
            )
            .on_press(|s: &mut AppState| s.markdown.mode = MarkdownMode::Read),
        )
        .child(
            crate::shared::ui::tool_button(
                "md-edit",
                &icons::CODE,
                "Edit",
                s.markdown.mode == MarkdownMode::Edit,
                t,
            )
            .on_press(|s: &mut AppState| s.markdown.mode = MarkdownMode::Edit),
        )
}
