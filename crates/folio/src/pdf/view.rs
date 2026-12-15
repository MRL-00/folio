//! Rune elements for the PDF viewer: virtualized page list, search bar, pill controls, and
//! sidebar thumbnails.

use rune::tok::motion;
use rune::{
    Color, Cursor, Cx, El, GrowthSpec, MagnifyEvent, ScrollSpec, TextHighlight, TextStyle, Tx,
    col, el, icon, positioned_text, row, text, text_input,
};

use crate::shared::tokens::typography;
use crate::shared::{AppState, Layout, OpenDocument, ThemeMode, Tokens, icons, tokens};

use super::render::scale_bucket;
use super::{
    MAX_ZOOM, MIN_ZOOM, PdfStatus, ROW_EXTRA, ROW_PAD_BOTTOM, ROW_PAD_TOP, THUMB_FOOTER,
    THUMB_WIDTH, TOOLBAR_CLEARANCE, ZoomMode, actual_size, apply_zoom, fit_page, fit_width, fit_zoom, go_to_page,
    request_visible_pages, update_search_matches, zoom_in, zoom_out,
};

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let t = tokens(s.theme.is_dark());
    let Some(OpenDocument::Pdf(file)) = &s.document else {
        return col();
    };
    match &s.pdf.status {
        PdfStatus::Error(message) => return error_view(file.title.as_str(), message, t),
        PdfStatus::Unloaded => return loading_view(file.title.as_str(), t),
        PdfStatus::Loaded { .. } => {}
    }
    if s.pdf.pages.is_empty() {
        return error_view(file.title.as_str(), "This PDF has no pages.", t);
    }

    let scale = cx.env().scale.max(0.01);
    let zoom = s.pdf.zoom;
    let bucket = scale_bucket(zoom * scale);
    let count = s.pdf.pages.len();
    let content_w = (s.pdf.max_page_width() * zoom + 56.0).max(s.pdf.viewport.0.max(320.0));
    let estimate = s.pdf.pages[0].height_pt * zoom + ROW_EXTRA;

    let rows = col()
        .key("pdf-page-rows")
        .w(content_w)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            estimate,
            |_: &AppState, index| format!("pdf-row-{index}").into(),
            move |s: &AppState, index| page_row(s, index, zoom, scale, bucket, t),
        )
        .virtual_row_heights(|s: &AppState, index| {
            s.pdf
                .pages
                .get(index)
                .map(|page| page.height_pt * s.pdf.zoom + ROW_EXTRA)
        })
        .virtual_row_heights_version((s.pdf.revision, zoom.to_bits()))
        .on_visible_rows(|s: &mut AppState, range| {
            s.pdf.visible_pages = range.clone();
            let mut changed = false;
            if let Some(page) = s.pdf.current_page_from_probe() {
                if page != s.pdf.current_page {
                    s.pdf.current_page = page;
                    changed = true;
                }
            } else if let Some(first) = range.clone().next() {
                let page = first + 1;
                if page != s.pdf.current_page {
                    s.pdf.current_page = page;
                    changed = true;
                }
            }
            request_visible_pages(s);
            changed
        });

    let probe = s.pdf.probe.clone();
    let scroll = col()
        .key("pdf-pages")
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .scroll_xy()
        .selection_group(true)
        .on_scroll_offset(move |pos| probe.set(pos.offset[1], pos.viewport[1]))
        .on_layout_tx(|s: &mut AppState, rect: [f32; 4], tx: &mut Tx| {
            let width = rect[2];
            let height = rect[3];
            let mut changed = false;
            if (s.pdf.viewport.0 - width).abs() > 0.5 || (s.pdf.viewport.1 - height).abs() > 0.5
            {
                s.pdf.viewport = (width, height);
                changed = true;
                if s.pdf.zoom_mode.follows_viewport() && width > 0.0 {
                    let next =
                        fit_zoom(&s.pdf, s.pdf.current_page.saturating_sub(1), s.pdf.zoom_mode);
                    if (s.pdf.zoom - next).abs() > 0.001 {
                        s.pdf.zoom = next;
                        s.pdf.zoom_percent = (next * 100.0).round().clamp(1.0, 10000.0) as u32;
                        changed = true;
                    }
                }
            }
            if let Some(page) = s.pdf.pending_scroll.take() {
                let y = s.pdf.page_offset(page);
                tx.scroll_to_instant("pdf-pages", 0.0, y);
                changed = true;
            }
            if changed {
                request_visible_pages(s);
            }
        })
        .child(rows)
        .child(el().key("pdf-toolbar-clearance").w(content_w).h(TOOLBAR_CLEARANCE));

    let pane = col()
        .key("pdf-main-pane")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .child(scroll);

    let body = if s.layout != Layout::Sidebar && s.pdf.thumbs_open {
        row()
            .key("pdf-body")
            .w_full()
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .child(
                col()
                    .key("pdf-thumb-rail")
                    .w(148.0)
                    .h_full()
                    .min_h(0.0)
                    .pt(8.0)
                    .pr(8.0)
                    .border_sides([0.0, 1.0, 0.0, 0.0], t.line)
                    .child(thumbnails(s, cx)),
            )
            .child(pane)
    } else {
        row().key("pdf-body").w_full().grow(1.0).min_w(0.0).min_h(0.0).child(pane)
    };

    let mut root = col()
        .key("pdf-view")
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .on_magnify(|s: &mut AppState, ev: MagnifyEvent, _tx: &mut Tx| {
            if ev.delta.is_finite() {
                let next = (s.pdf.zoom * (1.0 + ev.delta)).clamp(MIN_ZOOM, MAX_ZOOM);
                apply_zoom(s, next, ZoomMode::Manual);
            }
            true
        })
        .on_smart_magnify(|s: &mut AppState, _x: f32, _y: f32, _tx: &mut Tx| {
            if s.pdf.zoom_mode.follows_viewport() {
                actual_size(s);
            } else {
                fit_width(s);
            }
            true
        });
    if s.pdf.search.open {
        root = root.child(search_bar(s, cx, t));
    }
    root.child(body)
}

fn page_row(
    s: &AppState,
    page_index: usize,
    zoom: f32,
    scale: f32,
    bucket: u32,
    t: Tokens,
) -> El {
    let Some(page) = s.pdf.pages.get(page_index) else {
        return col();
    };
    let display_w = page.width_pt * zoom;
    let display_h = page.height_pt * zoom;
    let row_h = display_h + ROW_EXTRA;
    let pixels = s.pdf.cache.best_for(page_index, bucket, false);

    // PDF pages are paper: white in both appearances, lifted off the canvas by a soft shadow.
    let mut card = el()
        .key(format!("pdf-page-{page_index}"))
        .size(display_w, display_h)
        .fill(t.paper)
        .radius(3.0)
        .clip_rounded(3.0)
        .shadow(12.0, 36.0, t.page_shadow);
    if let Some(pixels) = pixels {
        let mut image = el()
            .key(format!("pdf-image-{page_index}"))
            .size(display_w, display_h)
            .pixels(&pixels);
        let native = ((display_w * scale).round() as u32, (display_h * scale).round() as u32);
        if pixels.size() == native {
            image = image.image_filter(rune::ImageFilter::Nearest);
        }
        card = card.child(image);
        if s.theme.is_dark() {
            // Warm the paper to the design's #e8e6e1 in dark mode to take the glare off.
            card = card.child(
                el().key(format!("pdf-dim-{page_index}"))
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .fill(rune::color::hex("#3d3020").expect("valid hex").alpha(0.10)),
            );
        }
    } else {
        card = card.child(
            col()
                .key(format!("pdf-placeholder-{page_index}"))
                .size(display_w, display_h)
                .center()
                .gap(6.0)
                .child(
                    text(format!("{}", page_index + 1))
                        .font(typography::BODY)
                        .color(t.muted),
                ),
        );
    }

    if let Some(content) = s.pdf.texts.get(page_index) {
        if !content.text.is_empty() {
            let mut layer = positioned_text(&content.positioned)
                .key(format!("pdf-text-{page_index}"))
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .selection_color(t.accent.alpha(0.28));
            let highlights = page_highlights(s, page_index, t);
            if !highlights.is_empty() {
                layer = layer.text_highlights(highlights);
            }
            card = card.child(layer);
        }
    }

    if let Some(overlay) = crate::forms::page_overlay(
        s,
        page_index,
        (page.width_pt, page.height_pt),
        zoom,
    ) {
        card = card.child(
            col()
                .key(format!("forms-overlay-host-{page_index}"))
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .child(overlay.w_full().h_full()),
        );
    }

    col()
        .w_full()
        .h(row_h)
        .pt(ROW_PAD_TOP)
        .pb(ROW_PAD_BOTTOM)
        .items_center()
        .justify_start()
        .child(card)
}

fn page_highlights(s: &AppState, page_index: usize, t: Tokens) -> Vec<TextHighlight> {
    if !s.pdf.search.open {
        return Vec::new();
    }
    s.pdf
        .search
        .matches
        .iter()
        .enumerate()
        .filter(|(_, matched)| matched.page == page_index)
        .map(|(index, matched)| {
            let background = if index == s.pdf.search.current {
                t.accent.alpha(0.46)
            } else {
                t.accent.alpha(0.20)
            };
            TextHighlight::new(matched.range.clone(), background)
                .key(format!("pdf-match-{index}"))
                .pad(0.5)
                .vpad(0.0)
                .radius(2.0)
        })
        .collect()
}

fn search_bar(s: &AppState, _cx: &mut Cx<AppState>, t: Tokens) -> El {
    let search = &s.pdf.search;
    let ink = t.muted;
    let count_label = if search.query.text.trim().is_empty() {
        String::new()
    } else if search.matches.is_empty() {
        "No matches".to_owned()
    } else {
        format!(
            "{} of {}",
            search.current.min(search.matches.len() - 1) + 1,
            search.matches.len()
        )
    };
    let has_matches = !search.matches.is_empty();
    let field = text_input(&search.query, TextStyle::new(12.5, 450.0))
        .key("pdf-search-input")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .h(28.0)
        .color(t.fg)
        .placeholder("Find in document", t.muted)
        .on_edit(|s: &mut AppState| &mut s.pdf.search.query)
        .on_input_change(|s: &mut AppState, tx: &mut Tx| {
            update_search_matches(&mut s.pdf, false);
            if let Some(first) = s.pdf.search.matches.first().cloned() {
                s.pdf.current_page = first.page + 1;
                scroll_to_match(s, 0, tx);
            }
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| next_match(s, tx));

    row()
        .key("pdf-search-bar")
        .w_full()
        .pt(8.0)
        .pb(4.0)
        .justify_center()
        .child(
            row()
                .key("pdf-search-field")
                .h(34.0)
                .max_w(400.0)
                .w_full()
                .px(8.0)
                .gap(6.0)
                .items_center()
                .radius(9.0)
                .fill(t.page)
                .border(1.0, t.line)
                .shadow(2.0, 10.0, t.page_shadow)
                .child(icon(&icons::SEARCH, 13.0).color(t.muted))
                .child(field)
                .children((!count_label.is_empty()).then(|| {
                    text(count_label)
                        .key("pdf-search-count")
                        .font(TextStyle::new(11.5, 450.0).features("'tnum' 1"))
                        .color(if has_matches { t.muted } else { t.muted.alpha(0.7) })
                }))
                .child(
                    compact_text_button("pdf-search-prev", "‹", "Previous match", ink, t)
                        .on_press(|s: &mut AppState, tx: &mut Tx| previous_match(s, tx)),
                )
                .child(
                    compact_text_button("pdf-search-next", "›", "Next match", ink, t)
                        .on_press(|s: &mut AppState, tx: &mut Tx| next_match(s, tx)),
                )
                .child(
                    crate::shared::ui::icon_button("pdf-search-close", &icons::CLOSE, "Close search", t)
                        .on_press(|s: &mut AppState| {
                            s.pdf.search.open = false;
                        }),
                ),
        )
}

/// Zoom, page and thumbnail controls that sit in the floating bar for PDF documents.
pub fn pill_controls(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let t = tokens(s.theme.is_dark());
    let count = s.pdf.pages.len().max(1);
    let page = s.pdf.current_page.clamp(1, count);
    let zoom_label = format!("{}%", s.pdf.zoom_percent);
    let fit_label = if s.pdf.zoom_mode == ZoomMode::FitPage { "Fit width" } else { "Fit page" };
    let thumbs = s.pdf.thumbs_shown(s);
    let tnum = |size: f32, weight: f32| TextStyle::new(size, weight).features("'tnum' 1");
    row()
        .key("pdf-pill-controls")
        .gap(2.0)
        .items_center()
        .child(
            crate::shared::ui::icon_button_colored(
                "pdf-thumbnails",
                &icons::GRID,
                "Thumbnails",
                if thumbs { t.accent } else { t.fg },
                t,
            )
            .size(36.0, 36.0)
            .radius(18.0)
            .fill(if thumbs { t.accent_soft } else { Color::TRANSPARENT })
            .on_press(|s: &mut AppState| {
                s.pdf.thumbs_open = !s.pdf.thumbs_open;
            }),
        )
        .child(crate::shared::ui::bar_divider(t))
        .child(
            row()
                .key("pdf-page-label")
                .role("status")
                .label(format!("Page {page} of {count}"))
                .px(10.0)
                .items_center()
                .child(text(page.to_string()).font(tnum(13.0, 600.0)).color(t.fg))
                .child(text(format!(" / {count}")).font(tnum(13.0, 400.0)).color(t.muted)),
        )
        .child(crate::shared::ui::bar_divider(t))
        .child(
            crate::shared::ui::icon_button_colored("pdf-zoom-out", &icons::MINUS, "Zoom out", t.fg, t)
                .size(32.0, 36.0)
                .on_press(|s: &mut AppState| zoom_out(s)),
        )
        .child(
            compact_text_button("pdf-fit-page", &zoom_label, fit_label, t.fg, t)
                .min_w(44.0)
                .help("Switch between fitting the width and the whole page")
                .on_press(|s: &mut AppState| {
                    if s.pdf.zoom_mode == ZoomMode::FitPage { fit_width(s) } else { fit_page(s) }
                }),
        )
        .child(
            crate::shared::ui::icon_button_colored("pdf-zoom-in", &icons::PLUS, "Zoom in", t.fg, t)
                .size(32.0, 36.0)
                .motion(motion::SNAPPY)
                .on_press(|s: &mut AppState| zoom_in(s)),
        )
}

fn compact_text_button(
    key: &'static str,
    label: &str,
    accessible: &'static str,
    ink: Color,
    t: Tokens,
) -> El {
    el()
        .key(key)
        .role("button")
        .label(accessible)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .no_window_drag()
        .h(36.0)
        .min_w(22.0)
        .px(4.0)
        .center()
        .radius(18.0)
        .hover(t.hover)
        .press(t.line)
        .motion(motion::SNAPPY)
        .child(text(label.to_owned()).font(TextStyle::new(13.0, 400.0).features("'tnum' 1")).color(ink))
}

/// Page thumbnails for the sidebar layout and the toggleable floating rail.
pub fn thumbnails(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let t = tokens(s.theme.is_dark());
    if s.pdf.pages.is_empty() {
        return col().key("pdf-thumbs").w_full();
    }
    let bucket = scale_bucket(cx.env().scale.max(0.01));
    let count = s.pdf.pages.len();
    let estimate = thumb_row_height(&s.pdf.pages[0]);
    col()
        .key("pdf-thumbs")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(
            col()
                .key("pdf-thumb-rows")
                .w_full()
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    estimate,
                    |_: &AppState, index| format!("thumb-row-{index}").into(),
                    move |s: &AppState, index| thumbnail_row(s, index, bucket, t),
                )
                .virtual_row_heights(|s: &AppState, index| {
                    s.pdf.pages.get(index).map(thumb_row_height)
                })
                .virtual_row_heights_version((s.pdf.revision, bucket))
                .on_visible_rows(|s: &mut AppState, range| {
                    s.pdf.thumb_visible = range;
                    request_visible_pages(s);
                    false
                }),
        )
}

fn thumb_display_size(page: &super::PageSize) -> (f32, f32) {
    let width = THUMB_WIDTH;
    let height = (page.height_pt / page.width_pt.max(1.0)).max(0.01) * width;
    (width, height)
}

fn thumb_row_height(page: &super::PageSize) -> f32 {
    thumb_display_size(page).1 + THUMB_FOOTER
}

fn thumbnail_row(s: &AppState, page_index: usize, bucket: u32, t: Tokens) -> El {
    let Some(page) = s.pdf.pages.get(page_index) else {
        return col();
    };
    let (display_w, display_h) = thumb_display_size(page);
    let row_h = display_h + THUMB_FOOTER;
    let selected = page_index + 1 == s.pdf.current_page;
    let pixels = s.pdf.cache.best_for(page_index, bucket, true);

    let mut card = el()
        .key(format!("pdf-thumb-card-{page_index}"))
        .size(display_w, display_h)
        .fill(t.page)
        .border(
            if selected { 2.0 } else { 1.0 },
            if selected { t.accent } else { t.line },
        )
        .radius(3.0)
        .clip_rounded(3.0)
        .shadow(0.0, 3.0, t.page_shadow);
    if let Some(pixels) = pixels {
        card = card.child(
            el()
                .key(format!("pdf-thumb-image-{page_index}"))
                .size(display_w, display_h)
                .pixels(&pixels),
        );
    } else {
        card = card.child(
            col()
                .size(display_w, display_h)
                .center()
                .child(
                    text(format!("{}", page_index + 1))
                        .font(typography::SMALL)
                        .color(t.muted),
                ),
        );
    }

    col()
        .w_full()
        .h(row_h)
        .items_center()
        .child(
            col()
                .key(format!("thumb-{page_index}"))
                .role("button")
                .label(format!("Page {}", page_index + 1))
                .focusable(true)
                .cursor(Cursor::Pointer)
                .w_full()
                .h(row_h)
                .pt(4.0)
                .pb(8.0)
                .items_center()
                .gap(4.0)
                .radius(6.0)
                .hover(t.hover)
                .on_press(move |s: &mut AppState, tx: &mut Tx| go_to_page(s, page_index, tx))
                .child(card)
                .child(
                    text(format!("{}", page_index + 1))
                        .font(TextStyle::new(11.0, if selected { 600.0 } else { 450.0 }))
                        .color(if selected { t.accent } else { t.muted }),
                ),
        )
}

fn error_view(title: &str, message: &str, t: Tokens) -> El {
    col()
        .key("pdf-error")
        .w_full()
        .h_full()
        .center()
        .px(24.0)
        .gap(8.0)
        .child(icon(&icons::FILE, 24.0).color(t.muted))
        .child(text(title).font(typography::TITLE).color(t.fg))
        .child(
            text(message)
                .w_full()
                .max_w(460.0)
                .wrap()
                .font(typography::SMALL)
                .color(t.muted),
        )
}

fn loading_view(title: &str, t: Tokens) -> El {
    col()
        .key("pdf-loading")
        .w_full()
        .h_full()
        .center()
        .gap(8.0)
        .child(icon(&icons::FILE, 24.0).color(t.muted))
        .child(text(title).font(typography::TITLE).color(t.fg))
        .child(text("Opening PDF…").font(typography::SMALL).color(t.muted))
}

pub(super) fn next_match(s: &mut AppState, tx: &mut Tx) {
    jump_match(s, 1, tx);
}

pub(super) fn previous_match(s: &mut AppState, tx: &mut Tx) {
    jump_match(s, -1, tx);
}

fn jump_match(s: &mut AppState, step: isize, tx: &mut Tx) {
    let count = s.pdf.search.matches.len();
    if count == 0 {
        return;
    }
    let current = s.pdf.search.current.min(count - 1) as isize;
    let next = (current + step).rem_euclid(count as isize) as usize;
    s.pdf.search.current = next;
    let matched = s.pdf.search.matches[next].clone();
    s.pdf.current_page = matched.page + 1;
    scroll_to_match(s, next, tx);
}

pub(super) fn scroll_to_match(s: &AppState, index: usize, tx: &mut Tx) {
    let Some(matched) = s.pdf.search.matches.get(index) else {
        return;
    };
    tx.scroll_center_highlight_in_instant(
        "pdf-pages",
        format!("pdf-row-{}", matched.page),
        format!("pdf-match-{index}"),
    );
}

fn prepare_scene(s: &mut AppState, layout: Layout, theme: ThemeMode, agent_open: bool) {
    s.layout = layout;
    s.theme = theme;
    s.shell.settings_open = false;
    s.shell.agent_open = agent_open;
    s.shell.notice = None;
    s.shell.appearance = Some(crate::shell::Appearance::from_theme(theme));
    s.forms.signed = false;
    if let Some(document) = crate::shared::sample_pdf_document() {
        if s.document.as_ref() != Some(&document) {
            crate::shell::present_document(s, document, false);
        }
    }
    s.pdf.thumbs_open = false;
}

fn set_scene_zoom(s: &mut AppState, zoom: f32) {
    s.pdf.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    s.pdf.zoom_percent = (s.pdf.zoom * 100.0).round() as u32;
    s.pdf.zoom_mode = ZoomMode::Manual;
}

pub fn scene_zoom_150(s: &mut AppState) {
    prepare_scene(s, Layout::Floating, ThemeMode::Light, false);
    set_scene_zoom(s, 1.5);
}

pub fn scene_zoom_75(s: &mut AppState) {
    prepare_scene(s, Layout::Floating, ThemeMode::Light, false);
    set_scene_zoom(s, 0.75);
}

pub fn scene_scrolled(s: &mut AppState) {
    prepare_scene(s, Layout::Floating, ThemeMode::Light, false);
    set_scene_zoom(s, 1.0);
    let count = s.pdf.pages.len();
    if count > 1 {
        s.pdf.current_page = 2;
        s.pdf.pending_scroll = Some(1.min(count - 1));
    }
}

pub fn scene_search(s: &mut AppState) {
    prepare_scene(s, Layout::Floating, ThemeMode::Light, false);
    set_scene_zoom(s, 1.0);
    s.pdf.search.open = true;
    s.pdf.search.query = rune::TextEdit::new("Agreement");
    update_search_matches(&mut s.pdf, false);
    if let Some(first) = s.pdf.search.matches.first() {
        s.pdf.current_page = first.page + 1;
    }
}

pub fn scene_dark(s: &mut AppState) {
    prepare_scene(s, Layout::Floating, ThemeMode::Dark, false);
    set_scene_zoom(s, 1.0);
}

pub fn scene_dark_zoom_150(s: &mut AppState) {
    prepare_scene(s, Layout::Floating, ThemeMode::Dark, false);
    set_scene_zoom(s, 1.5);
}
