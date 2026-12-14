//! PDF viewer (Part 2). Phase 0 renders a document-page stub and reports PDFium's page count.

use std::path::Path;

use rune::tok::motion;
use rune::{Cx, El, TextStyle, col, icon, row, text};

use crate::shared::tokens::typography;
use crate::shared::{AppState, Tokens, icons, tokens};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PdfStatus {
    #[default]
    Unloaded,
    Loaded { page_count: usize },
    Error(String),
}

pub struct PdfState {
    pub status: PdfStatus,
    pub current_page: usize,
    pub zoom_percent: u32,
}

impl Default for PdfState {
    fn default() -> Self {
        Self { status: PdfStatus::Unloaded, current_page: 1, zoom_percent: 100 }
    }
}

impl PdfState {
    pub fn page_count(&self) -> Option<usize> {
        match self.status {
            PdfStatus::Loaded { page_count } => Some(page_count),
            _ => None,
        }
    }
}

/// Part 5 hook stub: page text for the agent's document context. Part 2 replaces this with
/// PDFium text extraction; until then a PDF contributes no page text.
pub fn page_text(_state: &AppState) -> Vec<String> {
    Vec::new()
}

/// Open a PDF path with PDFium and record its page count. Called whenever a PDF is routed to
/// the viewer (from the scene setup, Open dialog, Finder open-with, or drag and drop).
pub fn open_file(state: &mut PdfState, path: &Path) {
    state.current_page = 1;
    match crate::shared::pdfium::page_count(path) {
        Ok(page_count) => {
            let pages = page_count.max(1);
            state.current_page = state.current_page.min(pages);
            state.status = PdfStatus::Loaded { page_count };
            let label = if page_count == 1 { "page" } else { "pages" };
            eprintln!("folio: opened PDF {} ({page_count} {label})", path.display());
        }
        Err(message) => {
            state.status = PdfStatus::Error(message.clone());
            eprintln!("folio: could not open PDF {}: {message}", path.display());
        }
    }
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let t = tokens(s.theme.is_dark());
    let Some(crate::shared::OpenDocument::Pdf(file)) = &s.document else {
        return col();
    };
    let heading = if file.title.contains("Contractor") {
        "Independent Contractor Agreement".to_owned()
    } else {
        file.title.trim_end_matches(".pdf").to_owned()
    };
    let mut page = col()
        .key("pdf-page")
        .w_full()
        .max_w(620.0)
        .min_h(600.0)
        .px(40.0)
        .pt(32.0)
        .pb(36.0)
        .fill(t.page)
        .radius(4.0)
        .border(1.0, t.line)
        .shadow(0.0, 12.0, t.page_shadow)
        .child(text("SCHEDULE A").font(typography::MICRO).color(t.muted))
        .child(
            text(heading)
                .key("pdf-doc-title")
                .font(typography::DOC_TITLE)
                .color(t.fg)
                .mt(4.0)
                .mb(4.0),
        )
        .child(
            text("Complete all fields and sign below. This agreement is governed by the laws of New Zealand.")
                .key("pdf-doc-intro")
                .w_full()
                .wrap()
                .font(TextStyle::new(11.5, 450.0).lh(16.5))
                .color(t.muted)
                .mb(16.0),
        )
        .child(pdf_status_row(s, t))
        .child(crate::forms::view(s, cx))
        .child(
            text("PDF viewer stub · Part 2 draws PDFium pages here")
                .w_full()
                .wrap()
                .font(typography::SMALL)
                .color(t.muted)
                .mt(18.0),
        );
    page = page.child(
        row()
            .w_full()
            .mt(12.0)
            .justify_between()
            .items_center()
            .child(text(file.title.as_str()).font(typography::SMALL).color(t.muted))
            .child(
                text(format!("Page {} of {}", s.pdf.current_page, s.pdf.page_count().unwrap_or(0)))
                    .font(TextStyle::new(11.5, 450.0).features("'tnum' 1"))
                    .color(t.muted),
            ),
    );
    page
}

fn pdf_status_row(s: &AppState, t: Tokens) -> El {
    let (label, color, fill, icon_color) = match &s.pdf.status {
        PdfStatus::Loaded { page_count } => {
            let pages = if *page_count == 1 { "page" } else { "pages" };
            (
                format!("PDFium loaded · {page_count} {pages}"),
                t.accent,
                t.accent_soft,
                t.accent,
            )
        }
        PdfStatus::Unloaded => ("PDF not opened yet".to_owned(), t.muted, t.track, t.muted),
        PdfStatus::Error(_) => (
            "PDFium unavailable — run scripts/fetch-pdfium.sh".to_owned(),
            t.muted,
            t.track,
            t.muted,
        ),
    };
    row()
        .key("pdf-status")
        .role("status")
        .label(label.as_str())
        .w_fit()
        .max_w_full()
        .mb(16.0)
        .px(8.0)
        .py(4.0)
        .radius(7.0)
        .gap(6.0)
        .items_center()
        .fill(fill)
        .child(icon(&icons::CHECK, 13.0).color(icon_color))
        .child(text(label.as_str()).font(TextStyle::new(11.5, 500.0)).color(color))
}

/// Zoom and thumbnail controls that sit in the floating bar for PDF documents.
pub fn pill_controls(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let t = tokens(s.theme.is_dark());
    let label = format!("{}%", s.pdf.zoom_percent);
    row()
        .key("pdf-pill-controls")
        .gap(2.0)
        .items_center()
        .child(
            crate::shared::ui::icon_button("pdf-thumbnails", &icons::LIST, "Thumbnails", t)
                .on_press(|s: &mut AppState| {
                    // Part 2 wires the real thumbnail sidebar.
                    let _ = s.pdf.current_page;
                }),
        )
        .child(
            crate::shared::ui::icon_button("pdf-zoom-out", &icons::MINUS, "Zoom out", t)
                .on_press(|s: &mut AppState| {
                    s.pdf.zoom_percent = s.pdf.zoom_percent.saturating_sub(10).max(50);
                }),
        )
        .child(
            text(label)
                .key("pdf-zoom-label")
                .px(8.0)
                .font(TextStyle::new(11.5, 450.0).features("'tnum' 1"))
                .color(t.muted),
        )
        .child(
            crate::shared::ui::icon_button("pdf-zoom-in", &icons::PLUS, "Zoom in", t)
                .motion(motion::SNAPPY)
                .on_press(|s: &mut AppState| {
                    s.pdf.zoom_percent = (s.pdf.zoom_percent + 10).min(200);
                }),
        )
}
