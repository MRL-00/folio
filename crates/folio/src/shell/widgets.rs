//! Reusable shell chrome: the titlebar, file name summary, agent panel wrapper, Settings modal
//! pieces and the command palette row.

use rune::tok::motion;
use rune::{Color, Cursor, Cx, El, SystemMaterial, TextStyle, col, el, icon, row, text};

use crate::shared::{AppState, OpenDocument, Tokens, icons};

pub fn agent_panel_float(s: &AppState, cx: &mut Cx<AppState>, t: Tokens) -> El {
    col()
        .key("agent-float")
        .pin(None, Some(8.0), Some(12.0), Some(12.0))
        .w(344.0)
        .system_material(SystemMaterial::Glass)
        .backdrop_blur(30.0)
        .fill(t.glass)
        .border(1.0, t.glass_border)
        .radius(24.0)
        .clip_rounded(24.0)
        .shadow(14.0, 36.0, t.pill_shadow)
        .child(crate::agent::view(s, cx))
}

pub fn agent_panel_docked(s: &AppState, cx: &mut Cx<AppState>, t: Tokens) -> El {
    col()
        .key("agent-dock")
        .w(280.0)
        .h_full()
        .min_h(0.0)
        .fill(t.bg)
        .border_sides([0.0, 0.0, 0.0, 1.0], t.line)
        .child(crate::agent::view(s, cx))
}

pub fn settings_button(t: Tokens) -> El {
    crate::shared::ui::icon_button("open-settings", &icons::SETTINGS, "Settings", t)
        .on_press(|s: &mut AppState| s.shell.settings_open = true)
}

pub fn open_button(t: Tokens) -> El {
    crate::shared::ui::icon_button("open-file", &icons::FOLDER, "Open file", t)
        .on_press(|_: &mut AppState, tx: &mut rune::Tx| crate::shell::open_dialog(tx))
}

pub fn agent_toggle(s: &AppState, t: Tokens) -> El {
    crate::shared::ui::tool_button(
        "agent-toggle",
        &icons::SPARKLE,
        "Agent",
        s.shell.agent_open,
        t,
    )
    .on_press(|s: &mut AppState| s.shell.agent_open = !s.shell.agent_open)
}

/// Height of the titlebar; the body starts below it.
pub const TITLEBAR_H: f32 = 52.0;

/// The design's titlebar: the file name centred over the window and the controls on the right.
pub fn titlebar(s: &AppState, cx: &mut Cx<AppState>, t: Tokens, trailing: El) -> El {
    let inset = cx.chrome_insets().leading.max(80.0);
    el()
        .key("titlebar")
        .h(TITLEBAR_H)
        .w_full()
        .window_drag()
        .child(
            row()
                .key("titlebar-title")
                .pin(Some(inset + 120.0), Some(0.0), Some(inset + 120.0), Some(0.0))
                .center()
                .child(file_summary(s, t)),
        )
        .child(
            row()
                .key("titlebar-trailing")
                .pin(None, Some(0.0), Some(12.0), Some(0.0))
                .items_center()
                .child(trailing),
        )
}

fn file_summary(s: &AppState, t: Tokens) -> El {
    let name = match &s.document {
        Some(OpenDocument::Pdf(file))
        | Some(OpenDocument::Markdown(file))
        | Some(OpenDocument::PlainText(file)) => file.title.clone(),
        None => "Folio".to_owned(),
    };
    let ink = if s.document.is_some() { t.fg } else { t.muted };
    row()
        .key("file-summary")
        .items_center()
        .gap(0.0)
        .shrink()
        .min_w(0.0)
        .child(
            text(name)
                .key("file-name")
                .font(TextStyle::new(13.0, 600.0).tracking(-0.01))
                .color(ink)
                .truncate(),
        )
        .children(crate::markdown::title_dot(s, t))
}

pub fn document_toolbar(s: &AppState, cx: &mut Cx<AppState>, _t: Tokens) -> El {
    match &s.document {
        Some(OpenDocument::Pdf(_)) => col().child(crate::forms::toolbar(s, cx)),
        Some(_) if s.markdown.has_tools() => col().child(crate::markdown::toolbar(s, cx)),
        _ => col(),
    }
}

pub fn segment_button(key: String, label: &'static str, selected: bool, t: Tokens) -> El {
    let mut b = row()
        .key(key)
        .role("segment")
        .label(label)
        .checked(selected)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .grow(1.0)
        .min_w(0.0)
        .h(26.0)
        .center()
        .radius(6.0)
        .motion(motion::SNAPPY)
        .fill(if selected { t.page } else { Color::TRANSPARENT })
        .hover(if selected { Color::TRANSPARENT } else { t.hover })
        .child(
            text(label)
                .font(TextStyle::new(12.0, 500.0))
                .color(if selected { t.fg } else { t.muted })
                .truncate(),
        );
    if selected {
        b = b.shadow(1.0, 3.0, t.pill_shadow.alpha(0.35));
    }
    b
}

pub fn palette_item(
    key: String,
    glyph: &'static rune::Icon,
    label: String,
    shortcut: &'static str,
    selected: bool,
    t: Tokens,
    action: impl Fn(&mut AppState, &mut rune::Tx) + 'static,
) -> El {
    let ink = if selected { t.accent } else { t.muted };
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .w_full()
        .h(30.0)
        .px(8.0)
        .radius(6.0)
        .gap(8.0)
        .items_center()
        .fill(if selected { t.accent_soft } else { Color::TRANSPARENT })
        .hover(if selected { Color::TRANSPARENT } else { t.hover })
        .on_press(action)
        .child(icon(glyph, 14.0).color(ink))
        .child(text(label).font(TextStyle::new(12.5, 450.0)).color(t.fg).grow(1.0).truncate())
        .child(text(shortcut).font(TextStyle::new(11.0, 450.0)).color(t.muted))
}


/// A dismissible status pill used for open errors, missing recents and unsupported drops.
pub fn notice_bar(notice: &str, t: Tokens) -> El {
    row()
        .key("notice-wrap")
        .pin(Some(0.0), None, Some(0.0), Some(58.0))
        .w_full()
        .justify_center()
        .child(
            row()
                .key("notice")
                .role("status")
                .label(notice)
                .w_fit()
                .max_w(520.0)
                .h(34.0)
                .pl(12.0)
                .pr(4.0)
                .gap(8.0)
                .items_center()
                .radius(99.0)
                .fill(t.page)
                .border(1.0, t.line)
                .shadow(8.0, 24.0, t.pill_shadow)
                .child(
                    text(notice.to_owned())
                        .font(TextStyle::new(12.0, 450.0))
                        .color(t.fg)
                        .truncate(),
                )
                .child(
                    crate::shared::ui::icon_button("notice-close", &icons::CLOSE, "Dismiss", t)
                        .on_press(|s: &mut AppState| s.shell.notice = None),
                ),
        )
}

/// Accent outline shown while a file is dragged over the window.
pub fn drop_overlay(t: Tokens) -> El {
    el()
        .key("drop-overlay")
        .pin(Some(6.0), Some(6.0), Some(6.0), Some(6.0))
        .radius(12.0)
        .fill(t.accent.alpha(0.08))
        .border(2.0, t.accent.alpha(0.75))
        .center()
        .a11y_hidden()
        .child(
            row()
                .px(12.0)
                .py(6.0)
                .radius(99.0)
                .gap(6.0)
                .items_center()
                .fill(t.accent_fill)
                .child(icon(&icons::FOLDER, 14.0).color(t.accent_fg))
                .child(
                    text("Drop to open")
                        .font(TextStyle::new(12.5, 500.0))
                        .color(t.accent_fg),
                ),
        )
}
