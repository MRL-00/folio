//! PDF forms and signing (Part 3). Phase 0 renders the form/signature preview inside the PDF
//! stub; Part 3 replaces it with real PDFium form fields, free text and signatures.

use rune::{Cx, El, TextStyle, col, icon, row, text};

use crate::shared::tokens::typography;
use crate::shared::{AppState, Tokens, icons, tokens};

pub struct FormsState {
    pub name: String,
    pub email: String,
    pub ird: String,
    pub start: String,
    pub rate: String,
    pub signed: bool,
}

impl Default for FormsState {
    fn default() -> Self {
        // Example content for the Phase 0 stub, matching the approved mockup.
        Self {
            name: "Matt List".to_owned(),
            email: "matt@example.com".to_owned(),
            ird: "123-456-789".to_owned(),
            start: "15 Jan 2027".to_owned(),
            rate: "$145 / hour".to_owned(),
            signed: false,
        }
    }
}

fn field(label: &str, value: &str, full: bool, t: Tokens) -> El {
    let mut box_ = row()
        .h(26.0)
        .w_full()
        .px(8.0)
        .items_center()
        .radius(5.0)
        .fill(t.field)
        .border(1.0, t.line);
    if value.is_empty() {
        box_ = box_.child(text("—").font(TextStyle::new(12.5, 450.0)).color(t.muted));
    } else {
        box_ = box_.child(text(value).font(TextStyle::new(12.5, 450.0)).color(t.fg));
    }
    let cell = col().gap(3.0).min_w(0.0).child(text(label).font(typography::MICRO).color(t.muted)).child(box_);
    if full { cell.w_full() } else { cell.grow(1.0) }
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let t = tokens(s.theme.is_dark());
    let f = &s.forms;

    let grid = col()
        .key("forms-grid")
        .w_full()
        .gap(10.0)
        .child(
            row()
                .w_full()
                .gap(14.0)
                .child(field("Contractor full name", &f.name, false, t))
                .child(field("Email", &f.email, false, t)),
        )
        .child(
            row()
                .w_full()
                .gap(14.0)
                .child(field("IRD number", &f.ird, false, t))
                .child(field("Start date", &f.start, false, t)),
        )
        .child(field("Hourly rate", &f.rate, true, t));

    let signature = if f.signed {
        row()
            .key("forms-signature")
            .w_full()
            .pb(6.0)
            .gap(6.0)
            .items_center()
            .child(icon(&icons::CHECK, 14.0).color(t.ink))
            .child(text("Matt List (stub signature)").font(TextStyle::new(13.0, 500.0)).color(t.ink))
    } else {
        row()
            .key("forms-sign-button")
            .role("button")
            .label("Click to sign")
            .focusable(true)
            .cursor(rune::Cursor::Pointer)
            .w_full()
            .h(44.0)
            .mb(4.0)
            .center()
            .gap(6.0)
            .radius(6.0)
            .fill(t.accent_soft)
            .hover(t.accent_soft.alpha(0.18))
            .on_press(|s: &mut AppState| s.forms.signed = !s.forms.signed)
            .child(icon(&icons::PLUS, 14.0).color(t.accent))
            .child(text("Click to sign").font(TextStyle::new(12.0, 500.0)).color(t.accent))
    };

    let sig_row = row()
        .key("forms-signature-row")
        .w_full()
        .mt(18.0)
        .gap(14.0)
        .items_end()
        .child(
            col()
                .grow(1.0)
                .gap(4.0)
                .child(
                    col()
                        .w_full()
                        .h(52.0)
                        .justify_end()
                        .border_sides([0.0, 0.0, 1.0, 0.0], t.muted)
                        .child(signature),
                )
                .child(text("Contractor signature").font(typography::MICRO).color(t.muted)),
        )
        .child(
            col()
                .w(120.0)
                .gap(4.0)
                .child(
                    row()
                        .w_full()
                        .h(52.0)
                        .pb(6.0)
                        .items_end()
                        .border_sides([0.0, 0.0, 1.0, 0.0], t.muted)
                        .child(
                            text(if f.signed { "14 Dec 2026" } else { "" })
                                .font(TextStyle::new(12.5, 450.0))
                                .color(t.fg),
                        ),
                )
                .child(text("Date").font(typography::MICRO).color(t.muted)),
        );

    col()
        .key("forms-stub")
        .w_full()
        .gap(10.0)
        .child(grid)
        .child(sig_row)
        .child(
            text("Forms & signing stub · Part 3 fills real PDF fields and signatures")
                .w_full()
                .wrap()
                .font(typography::SMALL)
                .color(t.muted)
                .mt(10.0),
        )
}

/// Part 2 calls this from the PDF page view to stack form fields and signatures over each page,
/// with the page's top-left as origin and `scale` converting PDF points to view points.
/// Part 3 replaces this stub with the real overlay.
pub fn page_overlay(
    _state: &AppState,
    _page_index: usize,
    _page_size_pt: (f32, f32),
    _scale: f32,
) -> Option<El> {
    None
}

/// Text and Sign controls shown in the floating pill and sidebar toolbar for PDFs.
pub fn toolbar(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let t = tokens(s.theme.is_dark());
    row()
        .key("forms-toolbar")
        .gap(2.0)
        .items_center()
        .child(
            crate::shared::ui::tool_button("forms-add-text", &icons::PLUS, "Text", false, t)
                .on_press(|s: &mut AppState| {
                    // Part 3 opens the free-text tool.
                    let _ = &mut s.forms;
                }),
        )
        .child(
            crate::shared::ui::tool_button("forms-sign", &icons::FILE, "Sign", s.forms.signed, t)
                .on_press(|s: &mut AppState| s.forms.signed = !s.forms.signed),
        )
}
