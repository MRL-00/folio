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
    let reading = matches!(
        s.document,
        Some(OpenDocument::Markdown(_)) | Some(OpenDocument::PlainText(_))
    );
    let mut root = col()
        .key("window")
        .w_full()
        .h_full()
        .fill(if reading { t.reading } else { t.bg })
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
    if let Some(overlay) = crate::forms::window_overlay(s) {
        root = root.child(overlay);
    }
    if let Some(notice) = &s.shell.notice {
        root = root.child(notice_bar(notice, t));
    }
    if s.shell.settings_open {
        root = root.child(settings::overlay(s, cx, t));
    }
    root
}

/// Width the floating agent sheet takes from the canvas: 344pt plus its 12pt margins.
const AGENT_SHEET_SPACE: f32 = 368.0;

/// The titlebar's glass icon group: Open, Search, Share (PDFs) and Settings.
fn chrome_group(s: &AppState, t: Tokens) -> El {
    use crate::shared::ui::{chrome_button, glass_capsule};
    let mut group = glass_capsule("chrome-group", 3.0, t).shadow(1.0, 2.0, t.pill_shadow.alpha(0.4));
    if s.document.is_some() {
        group = group
            .child(
                chrome_button("open-file", &icons::FOLDER, "Open", t)
                    .on_press(|_: &mut AppState, tx: &mut Tx| crate::shell::open_dialog(tx)),
            )
            .child(
                chrome_button("top-search", &icons::SEARCH, "Search", t).on_press(
                    |s: &mut AppState, tx: &mut Tx| {
                        let find = KeyEvent {
                            key: rune::Key::Command('f'),
                            mods: rune::Mods { cmd: true, logo: true, ..rune::Mods::default() },
                        };
                        super::on_key(s, &find, tx);
                    },
                ),
            );
    }
    if matches!(s.document, Some(OpenDocument::Pdf(_))) {
        group = group.child(
            chrome_button("top-share", &icons::SHARE, "Share", t)
                .on_press(|_: &mut AppState, tx: &mut Tx| crate::forms::share_menu(tx, "top-share")),
        );
    }
    group.child(
        chrome_button("open-settings", &icons::SETTINGS, "Settings", t)
            .on_press(|s: &mut AppState| s.shell.settings_open = true),
    )
}

fn floating(s: &AppState, cx: &mut Cx<AppState>, t: Tokens) -> El {
    let sheet = s.shell.agent_open && s.document.is_some();
    let mut body = row().key("body").grow(1.0).min_h(0.0).child(document_canvas(
        s,
        cx,
        t,
        if sheet { AGENT_SHEET_SPACE } else { 0.0 },
    ));
    if sheet {
        body = body.child(agent_panel_float(s, cx, t));
    }
    if s.document.is_some() {
        body = body.child(floating_pill(s, cx, t));
    }

    col()
        .key("layout-floating")
        .w_full()
        .h_full()
        .child(titlebar(s, cx, t, chrome_group(s, t)))
        .child(body)
}

fn floating_pill(s: &AppState, cx: &mut Cx<AppState>, t: Tokens) -> El {
    let mut pill = crate::shared::ui::glass_capsule("floating-pill", 5.0, t)
        .shadow(14.0, 36.0, t.pill_shadow);
    match &s.document {
        Some(OpenDocument::Pdf(_)) => {
            pill = pill
                .child(crate::pdf::pill_controls(s, cx))
                .child(crate::shared::ui::bar_divider(t))
                .child(crate::forms::tools(s));
        }
        Some(_) if s.markdown.has_tools() => {
            pill = pill
                .child(crate::markdown::toolbar(s, cx))
                .child(crate::shared::ui::bar_divider(t));
        }
        _ => {}
    }
    pill = pill.child(agent_toggle(s, t));

    // Centre the bar under the document, not the window, when the agent sheet takes the right.
    let right = if s.shell.agent_open { AGENT_SHEET_SPACE } else { 0.0 };
    row()
        .key("pill-wrap")
        .pin(Some(0.0), None, Some(right), Some(22.0))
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

fn sidebar_column(s: &AppState, cx: &mut Cx<AppState>, t: Tokens) -> El {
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
            .child(crate::pdf::thumbnails(s, cx));
    } else if matches!(s.document, Some(OpenDocument::Markdown(_))) {
        side = side
            .child(section_heading("Outline", t))
            .child(crate::markdown::outline(s, cx));
    }
    side
}

fn section_heading(label: &'static str, t: Tokens) -> El {
    text(label).font(typography::SMALL).color(t.muted).pt(10.0).pb(4.0).px(8.0)
}

fn command_bar(s: &AppState, cx: &mut Cx<AppState>, t: Tokens) -> El {
    let trailing = row().gap(2.0).items_center().child(open_button(t)).child(settings_button(t));
    let show_agent = s.shell.agent_open && crate::agent::has_conversation(s);
    let mut body = col().key("body").grow(1.0).min_h(0.0).child(document_canvas(
        s,
        cx,
        t,
        if show_agent { 300.0 } else { 20.0 },
    ));
    if s.shell.agent_open {
        body = body.child(command_palette(s, t));
        if show_agent {
            body = body.child(agent_panel_float(s, cx, t));
        }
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
        None => welcome(s, t),
    };
    col()
        .key("canvas")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .items_center()
        .pr(right_pad)
        .child(content)
}

fn welcome(s: &AppState, t: Tokens) -> El {
    let open_button = row()
        .key("welcome-open")
        .role("button")
        .label("Open a document")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .w_fit()
        .h(38.0)
        .pl(20.0)
        .pr(18.0)
        .mt(28.0)
        .center()
        .gap(10.0)
        .radius(19.0)
        .fill(t.accent_fill)
        .hover(t.accent_fill.alpha(0.9))
        .shadow(1.0, 2.0, t.pill_shadow)
        .on_press(|_: &mut AppState, tx: &mut Tx| files::open_dialog(tx))
        .child(text("Open…").font(TextStyle::new(14.0, 600.0)).color(Color::WHITE))
        .child(text("⌘O").font(TextStyle::new(12.0, 500.0)).color(Color::WHITE.alpha(0.7)));

    let mut body = col()
        .key("welcome-body")
        .w(440.0)
        .max_w_full()
        .items_center()
        .child(document_glyph(t))
        .child(
            text("Open a document")
                .mt(24.0)
                .font(TextStyle::new(22.0, 600.0).tracking(-0.015))
                .color(t.fg),
        )
        .child(
            text("Drop a PDF, Markdown, HTML, data or text file here.")
                .key("welcome-detail")
                .mt(6.0)
                .font(TextStyle::new(14.0, 400.0))
                .color(t.muted),
        );
    if !s.recents.is_empty() {
        let mut list = col()
            .key("welcome-recents")
            .w_full()
            .mt(36.0)
            .child(
                text("RECENT")
                    .px(12.0)
                    .pb(6.0)
                    .font(TextStyle::new(11.0, 600.0).tracking(0.08))
                    .color(t.muted),
            );
        for (index, recent) in s.recents.iter().take(5).enumerate() {
            list = list.child(recent_row(index, recent, t));
        }
        body = body.child(list);
    }
    col()
        .key("welcome")
        .w_full()
        .h_full()
        .pb(40.0)
        .center()
        .child(body.child(open_button))
}

/// The empty state's page glyph: a small sheet with a blue bookmark and a few text lines.
fn document_glyph(t: Tokens) -> El {
    let line = |top: f32, width: f32, alpha: f32| {
        el().absolute(11.0, top).size(width, 3.0).radius(2.0).fill(Color::BLACK.alpha(alpha))
    };
    el()
        .key("welcome-glyph")
        .a11y_hidden()
        .size(56.0, 70.0)
        .radius(6.0)
        .fill(t.paper)
        .shadow(10.0, 28.0, t.page_shadow)
        .child(el().absolute(34.0, 0.0).size(10.0, 20.0).radius(1.0).fill(t.accent_fill))
        .child(line(28.0, 26.0, 0.14))
        .child(line(36.0, 34.0, 0.10))
        .child(line(44.0, 30.0, 0.10))
        .child(line(52.0, 20.0, 0.10))
}

fn recent_row(index: usize, recent: &crate::shared::RecentFile, t: Tokens) -> El {
    let title = recent.title.clone();
    let badge = match recent.kind {
        DocumentKind::Pdf => "PDF",
        DocumentKind::Markdown => "MD",
        DocumentKind::PlainText => "TXT",
    };
    let folder = recent
        .path
        .parent()
        .and_then(|dir| dir.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let file_icon = el()
        .a11y_hidden()
        .size(26.0, 32.0)
        .radius(4.0)
        .fill(t.paper)
        .shadow(0.5, 1.5, t.page_shadow.alpha(0.9))
        .child(
            row()
                .absolute(-3.0, 18.0)
                .px(3.0)
                .h(11.0)
                .radius(3.0)
                .center()
                .fill(rune::color::hex("#5e5a54").expect("valid hex"))
                .child(text(badge).font(TextStyle::new(7.5, 700.0).tracking(0.04)).color(Color::WHITE)),
        );
    row()
        .key(format!("welcome-recent-{index}"))
        .role("button")
        .label(format!("Open {title}"))
        .focusable(true)
        .cursor(Cursor::Pointer)
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(12.0)
        .radius(10.0)
        .items_center()
        .hover(t.hover)
        .on_press(move |s: &mut AppState| files::open_recent(s, index))
        .child(file_icon)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text(title).font(TextStyle::new(13.0, 500.0)).color(t.fg).truncate())
                .children((!folder.is_empty()).then(|| {
                    text(folder).font(TextStyle::new(12.0, 400.0)).color(t.muted).truncate()
                })),
        )
        .child(
            text(recent.when.clone())
                .font(TextStyle::new(12.0, 400.0).features("'tnum' 1"))
                .color(t.muted),
        )
}
