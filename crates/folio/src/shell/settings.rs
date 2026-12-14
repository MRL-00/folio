//! Settings modal: switch between the floating bar, sidebar and command bar layouts and
//! between light and dark appearance. Changes apply immediately and persist in Rune prefs.

use rune::{Cursor, Cx, El, TextStyle, col, el, icon, row, text};

use crate::shared::tokens::typography;
use crate::shared::{AppState, Layout, ThemeMode, Tokens, icons};

use super::widgets::segment_button;
use super::files;

pub fn overlay(s: &AppState, _cx: &mut Cx<AppState>, t: Tokens) -> El {
    el()
        .key("settings-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(t.scrim)
        .center()
        .child(card(s, t))
}

fn card(s: &AppState, t: Tokens) -> El {
    col()
        .key("settings-card")
        .role("dialog")
        .label("Settings")
        .modal(true, |s: &mut AppState| s.shell.settings_open = false)
        .w(380.0)
        .padding(20.0)
        .gap(16.0)
        .fill(t.page)
        .radius(14.0)
        .border(1.0, t.line)
        .shadow(18.0, 40.0, t.pill_shadow)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(text("Settings").font(typography::TITLE).color(t.fg).grow(1.0))
                .child(
                    crate::shared::ui::icon_button("settings-close", &icons::CLOSE, "Close settings", t)
                        .on_press(|s: &mut AppState| s.shell.settings_open = false),
                ),
        )
        .child(
            col()
                .key("settings-layout")
                .w_full()
                .gap(6.0)
                .child(text("LAYOUT").font(typography::MICRO).color(t.muted))
                .child(layout_segments(s, t))
                .child(
                    text(s.layout.description())
                        .key("layout-description")
                        .w_full()
                        .wrap()
                        .font(TextStyle::new(11.5, 450.0).lh(16.5))
                        .color(t.muted),
                ),
        )
        .child(
            col()
                .key("settings-appearance")
                .w_full()
                .gap(6.0)
                .child(text("APPEARANCE").font(typography::MICRO).color(t.muted))
                .child(theme_segments(s, t)),
        )
        .child(open_row(s, t))
        .child(
            text("Floating bar is the default. Changes apply immediately.")
                .w_full()
                .wrap()
                .font(typography::SMALL)
                .color(t.muted),
        )
}

fn layout_segments(s: &AppState, t: Tokens) -> El {
    let mut track = row()
        .key("layout-segmented")
        .role("segmented")
        .label("Layout")
        .w_full()
        .padding(2.0)
        .gap(2.0)
        .radius(9.0)
        .fill(t.track);
    for layout in Layout::ALL {
        let selected = s.layout == layout;
        track = track.child(
            segment_button(format!("layout-{}", layout.id()), layout.label(), selected, t)
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    s.layout = layout;
                    files::save_preferences(s);
                    tx.instant();
                }),
        );
    }
    track
}

fn theme_segments(s: &AppState, t: Tokens) -> El {
    let mut track = row()
        .key("theme-segmented")
        .role("segmented")
        .label("Appearance")
        .w(220.0)
        .padding(2.0)
        .gap(2.0)
        .radius(9.0)
        .fill(t.track);
    for theme in ThemeMode::ALL {
        let selected = s.theme == theme;
        track = track.child(
            segment_button(format!("theme-{}", theme.id()), theme.label(), selected, t)
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    s.theme = theme;
                    tx.set_color_scheme(theme.color_scheme());
                    s.shell.applied_theme = Some(theme);
                    files::save_preferences(s);
                    tx.instant();
                }),
        );
    }
    track
}

fn open_row(s: &AppState, t: Tokens) -> El {
    let _ = s;
    row()
        .key("settings-open-row")
        .w_full()
        .items_center()
        .gap(10.0)
        .child(
            col()
                .grow(1.0)
                .gap(2.0)
                .child(text("Open a document").font(TextStyle::new(13.0, 500.0)).color(t.fg))
                .child(
                    text("Or drop a PDF, Markdown or text file anywhere on the window.")
                        .w_full()
                        .wrap()
                        .font(TextStyle::new(11.5, 450.0).lh(16.0))
                        .color(t.muted),
                ),
        )
        .child(
            row()
                .key("settings-open-button")
                .role("button")
                .label("Open a document")
                .focusable(true)
                .cursor(Cursor::Pointer)
                .h(28.0)
                .px(10.0)
                .center()
                .gap(6.0)
                .radius(7.0)
                .fill(t.accent)
                .hover(t.accent.alpha(0.88))
                .on_press(|_: &mut AppState, tx: &mut rune::Tx| {
                    super::open_dialog(tx);
                })
                .child(icon(&icons::FOLDER, 13.0).color(t.accent_fg))
                .child(text("Open…").font(TextStyle::new(12.0, 500.0)).color(t.accent_fg)),
        )
}
