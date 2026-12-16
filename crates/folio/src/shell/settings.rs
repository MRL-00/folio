//! Settings modal: switch between the floating bar, sidebar and command bar layouts and
//! between System, light and dark appearance. Changes apply immediately and persist in Rune prefs.

use rune::{Cursor, Cx, El, TextStyle, col, el, icon, row, text};

use crate::shared::tokens::typography;
use crate::shared::{AppState, Layout, Tokens, icons};

use super::widgets::segment_button;
use super::update::{self, Status};
use super::{Appearance, files};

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
                .child(theme_segments(s, t))
                .child(
                    text(match current_appearance(s) {
                        Appearance::System => "Follows your Mac's light or dark appearance.",
                        Appearance::Light => "Always use the light appearance.",
                        Appearance::Dark => "Always use the dark appearance.",
                    })
                    .key("appearance-description")
                    .w_full()
                    .wrap()
                    .font(TextStyle::new(11.5, 450.0).lh(16.5))
                    .color(t.muted),
                ),
        )
        .child(open_row(s, t))
        .child(updates_row(s, t))
        .child(
            text("Changes apply immediately and are remembered next time you open Folio.")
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

fn current_appearance(s: &AppState) -> Appearance {
    s.shell
        .appearance
        .unwrap_or_else(|| Appearance::from_theme(s.theme))
}

fn theme_segments(s: &AppState, t: Tokens) -> El {
    let current = current_appearance(s);
    let mut track = row()
        .key("theme-segmented")
        .role("segmented")
        .label("Appearance")
        .w(250.0)
        .padding(2.0)
        .gap(2.0)
        .radius(9.0)
        .fill(t.track);
    for appearance in Appearance::ALL {
        let selected = current == appearance;
        track = track.child(
            segment_button(format!("theme-{}", appearance.id()), appearance.label(), selected, t)
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    files::set_appearance(s, appearance);
                    let scheme = appearance.color_scheme();
                    tx.set_color_scheme(scheme);
                    s.shell.applied_scheme = Some(scheme);
                    s.shell.applied_theme = Some(s.theme);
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
                    text("Or drop a PDF, Markdown, HTML, data or text file anywhere on the window.")
                        .w_full()
                        .wrap()
                        .font(TextStyle::new(11.5, 450.0).lh(16.0))
                        .color(t.muted),
                ),
        )
        .child(
            action_button("settings-open-button", "Open a document", t)
                .on_press(|_: &mut AppState, tx: &mut rune::Tx| {
                    super::open_dialog(tx);
                })
                .child(icon(&icons::FOLDER, 13.0).color(t.accent_fg))
                .child(text("Open…").font(TextStyle::new(12.0, 500.0)).color(t.accent_fg)),
        )
}

fn action_button(key: &str, label: &str, t: Tokens) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(28.0)
        .px(10.0)
        .center()
        .gap(6.0)
        .radius(7.0)
        .fill(t.accent_fill)
        .hover(t.accent.alpha(0.88))
}

fn updates_row(s: &AppState, t: Tokens) -> El {
    let can_install = update::can_install();
    let (detail, button) = match &s.shell.update.status {
        Status::Idle => ("Folio checks GitHub for a new version each time it opens.".to_owned(), Some("Check for Updates")),
        Status::Checking => ("Checking GitHub for a new version…".to_owned(), None),
        Status::UpToDate => ("You're using the latest version.".to_owned(), Some("Check for Updates")),
        Status::Available(release) if can_install && release.zip_url.is_some() => {
            (format!("Folio {} is available.", release.version), Some("Update"))
        }
        Status::Available(release) => {
            (format!("Folio {} is available to download from GitHub.", release.version), Some("Download"))
        }
        Status::Installing(release) => (format!("Downloading and checking Folio {}…", release.version), None),
        Status::Installed(release) => {
            (format!("Folio {} is installed. Restart Folio to start using it.", release.version), Some("Restart"))
        }
        Status::Failed(message) => (message.clone(), Some("Try Again")),
    };
    let button = match button {
        Some(label) => action_button("settings-update-button", label, t)
            .on_press(|s: &mut AppState, tx: &mut rune::Tx| match s.shell.update.status.clone() {
                Status::Available(release) if update::can_install() && release.zip_url.is_some() => {
                    update::install(s, release);
                }
                Status::Available(release) => {
                    let _ = tx.open_url(&release.page_url);
                }
                Status::Installed(_) => tx.request_relaunch_with_reason(rune::QuitReason::Update),
                _ => update::check(s, false),
            })
            .child(text(label).font(TextStyle::new(12.0, 500.0)).color(t.accent_fg)),
        None => row()
            .key("settings-update-busy")
            .h(28.0)
            .px(10.0)
            .center()
            .radius(7.0)
            .fill(t.track)
            .child(text("Working…").font(TextStyle::new(12.0, 500.0)).color(t.muted)),
    };
    row()
        .key("settings-update-row")
        .w_full()
        .items_center()
        .gap(10.0)
        .child(
            col()
                .grow(1.0)
                .gap(2.0)
                .child(
                    text(format!("Folio {}", update::CURRENT_VERSION))
                        .key("settings-version")
                        .font(TextStyle::new(13.0, 500.0))
                        .color(t.fg),
                )
                .child(
                    text(detail)
                        .key("settings-update-status")
                        .role("status")
                        .w_full()
                        .wrap()
                        .font(TextStyle::new(11.5, 450.0).lh(16.0))
                        .color(t.muted),
                ),
        )
        .child(button)
}
