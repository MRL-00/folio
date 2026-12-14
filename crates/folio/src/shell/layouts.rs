//! The three layout compositions: floating glass bar (default), sidebar, and command bar.

use rune::{Color, Cursor, Cx, El, SystemMaterial, TextStyle, col, el, icon, row, text};

use crate::shared::tokens::typography;
use crate::shared::{AppState, DocumentKind, Layout, OpenDocument, Tokens, icons, tokens};

use super::widgets::{
    agent_panel_docked, agent_panel_float, agent_toggle, document_toolbar, open_button, palette_item,
    settings_button, titlebar,
};
use super::{files, settings};

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let t = tokens(s.theme.is_dark());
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
        });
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
            .child(crate::markdown::outline(s, _cx));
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
    let is_pdf = matches!(
        s.document.as_ref().map(|doc| doc.kind()),
        Some(DocumentKind::Pdf)
    );
    let reading = s.markdown.mode == crate::markdown::MarkdownMode::Read;

    let mut list = col().key("palette-list").w_full().px(6.0).py(6.0).gap(2.0);
    if is_pdf {
        list = list
            .child(palette_item(
                "cmd-ask".to_owned(),
                &icons::SPARKLE,
                "Ask agent: fill this in with my details".to_owned(),
                "↵",
                true,
                t,
                |s: &mut AppState, _| s.shell.agent_open = true,
            ))
            .child(palette_item(
                "cmd-sign".to_owned(),
                &icons::FILE,
                "Add signature".to_owned(),
                "S",
                false,
                t,
                |s: &mut AppState, _| {
                    s.forms.signed = !s.forms.signed;
                    s.shell.agent_open = false;
                },
            ))
            .child(palette_item(
                "cmd-text".to_owned(),
                &icons::PLUS,
                "Add text".to_owned(),
                "T",
                false,
                t,
                |s: &mut AppState, _| s.shell.agent_open = false,
            ))
            .child(palette_item(
                "cmd-export".to_owned(),
                &icons::ARROW_UP_RIGHT,
                "Export flattened copy".to_owned(),
                "⇧⌘E",
                false,
                t,
                |s: &mut AppState, _| s.shell.agent_open = false,
            ));
    } else {
        list = list
            .child(palette_item(
                "cmd-ask".to_owned(),
                &icons::SPARKLE,
                "Ask agent: tighten the intro".to_owned(),
                "↵",
                true,
                t,
                |s: &mut AppState, _| s.shell.agent_open = true,
            ))
            .child(palette_item(
                "cmd-toggle-edit".to_owned(),
                &icons::CODE,
                if reading { "Edit source" } else { "Read" }.to_owned(),
                "E",
                false,
                t,
                |s: &mut AppState, _| {
                    s.markdown.mode = if s.markdown.mode == crate::markdown::MarkdownMode::Read {
                        crate::markdown::MarkdownMode::Edit
                    } else {
                        crate::markdown::MarkdownMode::Read
                    };
                    s.shell.agent_open = false;
                },
            ))
            .child(palette_item(
                "cmd-heading".to_owned(),
                &icons::SEARCH,
                "Jump to heading".to_owned(),
                "⌘J",
                false,
                t,
                |s: &mut AppState, _| s.shell.agent_open = false,
            ))
            .child(palette_item(
                "cmd-export".to_owned(),
                &icons::ARROW_UP_RIGHT,
                "Export as PDF".to_owned(),
                "⇧⌘E",
                false,
                t,
                |s: &mut AppState, _| s.shell.agent_open = false,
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
                .child(
                    text("Type a command or ask the agent…")
                        .font(TextStyle::new(14.0, 450.0))
                        .color(t.muted)
                        .grow(1.0)
                        .truncate(),
                )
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
        .on_press(|s: &mut AppState| s.shell.agent_open = true)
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
    col()
        .key("welcome")
        .w_full()
        .h_full()
        .center()
        .gap(10.0)
        .child(icon(&icons::FILE, 28.0).color(t.muted))
        .child(text("Folio").font(TextStyle::new(20.0, 600.0)).color(t.fg))
        .child(
            text("Open a PDF, Markdown or text file, or drop one on the window.")
                .font(typography::BODY)
                .color(t.muted)
                .wrap(),
        )
        .child(
            row()
                .key("welcome-open")
                .role("button")
                .label("Open a document")
                .focusable(true)
                .cursor(Cursor::Pointer)
                .h(30.0)
                .px(12.0)
                .center()
                .radius(8.0)
                .fill(t.accent)
                .hover(t.accent.alpha(0.88))
                .on_press(|_: &mut AppState, tx: &mut rune::Tx| files::open_dialog(tx))
                .child(text("Open File…").font(TextStyle::new(12.5, 500.0)).color(t.accent_fg)),
        )
}
