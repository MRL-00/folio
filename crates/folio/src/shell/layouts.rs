//! The three layout compositions: floating glass bar (default), sidebar, and command bar.

use rune::{
    Color, Cursor, Cx, El, KeyEvent, SystemMaterial, TextStyle, Tx, col, el, icon, row, text,
    text_input,
};

use crate::shared::tokens::typography;
use crate::shared::{AppState, DocumentKind, Layout, OpenDocument, Tokens, icons, tokens};

use super::widgets::{
    agent_panel_docked, agent_panel_float, agent_toggle, document_toolbar, drop_overlay,
    notice_bar, open_button, palette_item, settings_button, titlebar,
};
use super::{effective_theme, files, note_system_dark, palette, settings};

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    note_system_dark(s, cx);
    let effective = effective_theme(s, cx);
    let t = tokens(effective.is_dark());
    let body = match s.layout {
        Layout::Floating => floating(s, cx, t),
        Layout::Sidebar => sidebar(s, cx, t),
        Layout::CommandBar => command_bar(s, cx, t),
    };
    let mut root = col()
        .key("window")
        .w_full()
        .h_full()
        .fill(t.bg)
        .child(body)
        .on_drop_files(|s: &mut AppState, paths, _| {
            files::open_paths(s, paths);
        })
        .on_drop_hover_within(|s: &mut AppState, over, _| {
            s.shell.drop_hovering = over;
        });
    if s.shell.drop_hovering {
        root = root.child(drop_overlay(t));
    }
    if let Some(notice) = &s.shell.notice {
        root = root.child(notice_bar(notice, t));
    }
    if s.shell.settings_open {
        root = root.child(settings::overlay(s, cx, t));
    }
    root
}

fn floating(s: &AppState, cx: &mut Cx<AppState>, t: Tokens) -> El {
    let trailing = row()
        .gap(2.0)
        .items_center()
        .child(open_button(t))
        .child(
            crate::shared::ui::icon_button("top-search", &icons::SEARCH, "Search document", t)
                .on_press(|_: &mut AppState| {}),
        )
        .child(
            crate::shared::ui::icon_button("top-share", &icons::ARROW_UP_RIGHT, "Share", t)
                .on_press(|_: &mut AppState| {}),
        )
        .child(settings_button(t));

    let mut body = row().key("body").grow(1.0).min_h(0.0).child(document_canvas(
        s,
        cx,
        t,
        if s.shell.agent_open { 300.0 } else { 20.0 },
    ));
    if s.shell.agent_open {
        body = body.child(agent_panel_float(s, cx, t));
    }
    body = body.child(floating_pill(s, cx, t));

    col()
        .key("layout-floating")
        .w_full()
        .h_full()
        .child(titlebar(s, cx, t, trailing))
        .child(body)
}

fn floating_pill(s: &AppState, cx: &mut Cx<AppState>, t: Tokens) -> El {
    let mut inner = row().key("pill-inner").gap(2.0).items_center();
    match &s.document {
        Some(OpenDocument::Pdf(_)) => {
            inner = inner
                .child(crate::pdf::pill_controls(s, cx))
                .child(crate::shared::ui::bar_divider(t))
                .child(crate::forms::toolbar(s, cx))
                .child(crate::shared::ui::bar_divider(t));
        }
        Some(OpenDocument::Markdown(_)) => {
            inner = inner
                .child(crate::markdown::toolbar(s, cx))
                .child(crate::shared::ui::bar_divider(t));
        }
        _ => {}
    }
    inner = inner.child(agent_toggle(s, t));

    let pill = row()
        .key("floating-pill")
        .padding(4.0)
        .gap(2.0)
        .items_center()
        .radius(14.0)
        .system_material(SystemMaterial::Glass)
        .backdrop_blur(20.0)
        .fill(t.glass)
        .border(1.0, t.glass_border)
        .shadow(10.0, 30.0, t.pill_shadow)
        .clip_rounded(14.0)
        .child(inner);

    row()
        .key("pill-wrap")
        .pin(Some(0.0), None, Some(0.0), Some(16.0))
        .w_full()
        .justify_center()
        .child(pill)
}

fn sidebar(s: &AppState, cx: &mut Cx<AppState>, t: Tokens) -> El {
    let trailing = row()
        .gap(4.0)
        .items_center()
        .child(document_toolbar(s, cx, t))
        .child(el().w(4.0))
        .child(agent_toggle(s, t))
        .child(el().w(4.0))
        .child(open_button(t))
        .child(settings_button(t));

    let mut body = row()
        .key("body")
        .grow(1.0)
        .min_h(0.0)
        .child(sidebar_column(s, cx, t))
        .child(document_canvas(s, cx, t, 20.0));
    if s.shell.agent_open {
        body = body.child(agent_panel_docked(s, cx, t));
    }

    col()
        .key("layout-sidebar")
        .w_full()
        .h_full()
        .child(titlebar(s, cx, t, trailing))
        .child(body)
}

fn sidebar_column(s: &AppState, _cx: &mut Cx<AppState>, t: Tokens) -> El {
    let mut side = col()
        .key("sidebar")
        .w(188.0)
        .h_full()
        .min_h(0.0)
        .pt(4.0)
        .px(8.0)
        .pb(12.0)
        .gap(2.0)
        .border_sides([0.0, 1.0, 0.0, 0.0], t.line)
        .child(section_heading("Recent", t));

    if s.recents.is_empty() {
        side = side.child(
            text("No recent files yet")
                .key("recents-empty")
                .px(8.0)
                .py(4.0)
                .font(TextStyle::new(12.0, 450.0))
                .color(t.muted),
        );
    }
    for (index, recent) in s.recents.iter().enumerate() {
        let selected = s.document.as_ref().is_some_and(|doc| doc.path() == recent.path);
        let title = recent.title.clone();
        let when = recent.when.clone();
        let kind_icon = recent.kind.icon();
        side = side.child(
            row()
                .key(format!("recent-{index}"))
                .role("button")
                .label(format!("Open {title}"))
                .focusable(true)
                .cursor(Cursor::Pointer)
                .w_full()
                .px(8.0)
                .py(5.0)
                .radius(6.0)
                .gap(8.0)
                .items_center()
                .fill(if selected { t.hover } else { Color::TRANSPARENT })
                .hover(t.hover)
                .on_press(move |s: &mut AppState| files::open_recent(s, index))
                .child(icon(kind_icon, 14.0).color(if selected { t.fg } else { t.muted }))
                .child(
                    text(title)
                        .font(TextStyle::new(13.0, 450.0))
                        .color(t.fg)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(text(when).font(TextStyle::new(11.0, 450.0)).color(t.muted)),
        );
    }

    let is_pdf = matches!(
        s.document.as_ref().map(|doc| doc.kind()),
        Some(DocumentKind::Pdf)
    );
    if is_pdf {
        side = side
            .child(section_heading("Pages", t))
            .child(thumbnails(s, t));
    } else {
        side = side
            .child(section_heading("Outline", t))
            .children(markdown_outline(s, t));
    }
    side
}

fn section_heading(label: &'static str, t: Tokens) -> El {
    text(label).font(typography::SMALL).color(t.muted).pt(10.0).pb(4.0).px(8.0)
}

fn thumbnails(s: &AppState, t: Tokens) -> El {
    let count = s.pdf.page_count().unwrap_or(3).clamp(1, 3);
    let mut thumbs = row().key("thumbs").gap(6.0).px(8.0).pt(4.0).pb(6.0);
    for index in 0..count {
        let selected = index + 1 == s.pdf.current_page;
        thumbs = thumbs.child(
            col()
                .key(format!("thumb-{index}"))
                .size(44.0, 58.0)
                .px(6.0)
                .pt(8.0)
                .gap(3.0)
                .radius(3.0)
                .fill(t.page)
                .border(
                    if selected { 2.0 } else { 1.0 },
                    if selected { t.accent } else { t.line },
                )
                .child(el().w_full().h(2.0).fill(t.line))
                .child(el().w(24.0).h(2.0).fill(t.line))
                .child(el().w_full().h(2.0).fill(t.line)),
        );
    }
    thumbs
}

fn markdown_outline(s: &AppState, t: Tokens) -> Vec<El> {
    let mut out = Vec::new();
    for raw in s.markdown.content.lines() {
        let trimmed = raw.trim_start();
        if !trimmed.starts_with('#') {
            continue;
        }
        let level = trimmed.chars().take_while(|c| *c == '#').count();
        let title = trimmed[level..].trim();
        if title.is_empty() {
            continue;
        }
        out.push(
            text(title.to_owned())
                .key(format!("outline-{}", out.len()))
                .w_full()
                .px(if level > 1 { 18.0 } else { 8.0 })
                .py(4.0)
                .font(TextStyle::new(12.0, 450.0))
                .color(t.muted)
                .truncate(),
        );
    }
    if out.is_empty() {
        out.push(text("No headings").font(typography::SMALL).color(t.muted).px(8.0).py(4.0));
    }
    out
}

fn command_bar(s: &AppState, cx: &mut Cx<AppState>, t: Tokens) -> El {
    let trailing = row().gap(2.0).items_center().child(open_button(t)).child(settings_button(t));
    let mut body = col().key("body").grow(1.0).min_h(0.0).child(document_canvas(s, cx, t, 20.0));
    if s.shell.agent_open {
        body = body.child(command_palette(s, t));
    } else {
        body = body.child(command_hint(t));
    }
    col()
        .key("layout-command")
        .w_full()
        .h_full()
        .child(titlebar(s, cx, t, trailing))
        .child(body)
}

fn command_palette(s: &AppState, t: Tokens) -> El {
    let items = palette::filtered(s);
    let selected = s.shell.palette_selected.min(items.len().saturating_sub(1));

    let field = text_input(&s.shell.palette, TextStyle::new(14.0, 450.0))
        .key("command-input")
        .label("Command")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(t.fg)
        .placeholder("Type a command or ask the agent…", t.muted)
        .on_edit(|s: &mut AppState| &mut s.shell.palette)
        .on_input_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            palette::on_input_key(s, ev, tx)
        })
        .on_input_change(|s: &mut AppState, _tx: &mut Tx| {
            s.shell.palette_selected = 0;
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| palette::run_selected(s, tx));

    let mut list = col().key("palette-list").w_full().px(6.0).py(6.0).gap(2.0);
    if items.is_empty() {
        list = list.child(
            text("No matching commands")
                .key("palette-empty")
                .px(8.0)
                .py(7.0)
                .font(TextStyle::new(12.5, 450.0))
                .color(t.muted),
        );
    }
    for (index, item) in items.into_iter().enumerate() {
        let action = item.action.clone();
        list = list.child(palette_item(
            item.key,
            item.icon,
            item.label,
            item.shortcut,
            index == selected,
            t,
            move |s: &mut AppState, tx: &mut Tx| {
                palette::run_action(s, action.clone(), tx);
            },
        ));
    }

    let palette = col()
        .key("command-palette")
        .role("dialog")
        .label("Command bar")
        .w_full()
        .max_w(460.0)
        .backdrop_blur(20.0)
        .system_material(SystemMaterial::Glass)
        .fill(t.glass)
        .border(1.0, t.glass_border)
        .radius(14.0)
        .clip_rounded(14.0)
        .shadow(10.0, 30.0, t.pill_shadow)
        .child(
            row()
                .key("palette-query")
                .w_full()
                .px(14.0)
                .py(11.0)
                .gap(8.0)
                .items_center()
                .border_sides([0.0, 0.0, 1.0, 0.0], t.line)
                .child(icon(&icons::SEARCH, 14.0).color(t.muted))
                .child(field)
                .child(crate::shared::ui::kbd("esc", t)),
        )
        .child(list);

    row()
        .key("palette-wrap")
        .pin(Some(0.0), Some(10.0), Some(0.0), None)
        .w_full()
        .px(12.0)
        .justify_center()
        .child(palette)
}

fn command_hint(t: Tokens) -> El {
    let hint = row()
        .key("command-hint")
        .role("button")
        .label("Open the command bar")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .px(10.0)
        .py(5.0)
        .radius(99.0)
        .gap(5.0)
        .items_center()
        .backdrop_blur(20.0)
        .fill(t.glass)
        .border(1.0, t.glass_border)
        .shadow(8.0, 24.0, t.pill_shadow)
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            s.shell.agent_open = true;
            s.shell.palette.clear();
            s.shell.palette_selected = 0;
            tx.focus("command-input", true);
        })
        .child(text("Press").font(typography::SMALL).color(t.muted))
        .child(crate::shared::ui::kbd("⌘K", t))
        .child(text("for tools and the agent").font(typography::SMALL).color(t.muted));

    row()
        .key("command-hint-wrap")
        .pin(Some(0.0), None, Some(0.0), Some(14.0))
        .w_full()
        .justify_center()
        .child(hint)
}

fn document_canvas(s: &AppState, cx: &mut Cx<AppState>, t: Tokens, right_pad: f32) -> El {
    let content = match &s.document {
        Some(OpenDocument::Pdf(_)) => crate::pdf::view(s, cx),
        Some(OpenDocument::Markdown(_)) | Some(OpenDocument::PlainText(_)) => {
            crate::markdown::view(s, cx)
        }
        None => welcome(t),
    };
    col()
        .key("canvas")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .items_center()
        .pt(8.0)
        .pl(20.0)
        .pr(right_pad)
        .child(content)
}

fn welcome(t: Tokens) -> El {
    let open_button = row()
        .key("welcome-open")
        .role("button")
        .label("Open a document")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(32.0)
        .px(14.0)
        .center()
        .gap(7.0)
        .radius(8.0)
        .fill(t.accent)
        .hover(t.accent.alpha(0.88))
        .on_press(|_: &mut AppState, tx: &mut Tx| files::open_dialog(tx))
        .child(icon(&icons::FOLDER, 14.0).color(t.accent_fg))
        .child(text("Open File…").font(TextStyle::new(12.5, 500.0)).color(t.accent_fg));

    col()
        .key("welcome")
        .w_full()
        .h_full()
        .center()
        .child(
            col()
                .key("welcome-card")
                .w(440.0)
                .max_w_full()
                .items_center()
                .gap(10.0)
                .padding(30.0)
                .radius(16.0)
                .fill(t.page)
                .border(1.0, t.line)
                .shadow(0.0, 12.0, t.page_shadow)
                .child(
                    row()
                        .size(46.0, 46.0)
                        .center()
                        .radius(23.0)
                        .fill(t.accent_soft)
                        .child(icon(&icons::FILE, 22.0).color(t.accent)),
                )
                .child(text("Open a document").font(TextStyle::new(17.0, 600.0)).color(t.fg))
                .child(
                    text("Drop a PDF, Markdown or text file anywhere on the window, or choose one from your Mac.")
                        .key("welcome-detail")
                        .w(320.0)
                        .max_w_full()
                        .wrap()
                        .font(typography::BODY.lh(18.0))
                        .color(t.muted),
                )
                .child(
                    row()
                        .mt(4.0)
                        .gap(8.0)
                        .items_center()
                        .child(open_button)
                        .child(crate::shared::ui::kbd("⌘O", t)),
                ),
        )
}
