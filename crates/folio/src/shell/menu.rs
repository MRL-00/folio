//! Native macOS menu bar: File > Open, Open Recent, Close, Settings, and Check for Updates in
//! the app menu.

use std::cell::RefCell;

use rune::{App, AppHandle, MenuItem, Shortcut, Tx};

use crate::shared::{AppState, RecentFile};

use super::files;

thread_local! {
    static MENU_HANDLE: RefCell<Option<AppHandle<AppState>>> = const { RefCell::new(None) };
}

fn shortcut(spec: &str) -> Shortcut {
    spec.parse().unwrap_or_else(|_| panic!("invalid menu shortcut {spec}"))
}

fn open_action(_: &mut AppState, tx: &mut Tx) {
    files::open_dialog(tx);
}

fn close_action(s: &mut AppState, tx: &mut Tx) {
    files::close_document(s);
    tx.instant();
}

fn settings_action(s: &mut AppState, tx: &mut Tx) {
    s.shell.settings_open = true;
    tx.instant();
}

fn check_updates_action(s: &mut AppState, tx: &mut Tx) {
    s.shell.settings_open = true;
    super::update::check(s, false);
    tx.instant();
}

fn items_for_recents(recents: &[RecentFile]) -> Vec<MenuItem<AppState>> {
    if recents.is_empty() {
        return vec![
            MenuItem::new("No Recent Documents", |_: &mut AppState, _: &mut Tx| {})
                .id("file-recent-empty")
                .enabled(false),
        ];
    }
    recents
        .iter()
        .take(8)
        .enumerate()
        .map(|(index, recent)| {
            let path = recent.path.clone();
            MenuItem::with_action(recent.title.clone(), move |s: &mut AppState, tx: &mut Tx| {
                files::open_recent_path(s, &path);
                tx.instant();
            })
            .id(format!("file-recent-{index}"))
        })
        .collect()
}

fn menu_items_for_recents(recents: &[RecentFile]) -> Vec<MenuItem<AppState>> {
    let file_menu = "File";
    vec![
        MenuItem::new("Open…", open_action)
            .id("file-open")
            .key_equivalent(shortcut("cmd+o"))
            .menu(file_menu),
        MenuItem::submenu("Open Recent", items_for_recents(recents))
            .id("file-open-recent")
            .menu(file_menu),
        MenuItem::separator().menu(file_menu),
        MenuItem::new("Close", close_action)
            .id("file-close")
            .key_equivalent(shortcut("cmd+w"))
            .menu(file_menu),
        MenuItem::separator().menu(file_menu),
        MenuItem::new("Settings…", settings_action)
            .id("file-settings")
            .key_equivalent(shortcut("cmd+,"))
            .menu(file_menu),
        MenuItem::new("Check for Updates…", check_updates_action).id("app-check-updates"),
    ]
}

/// The File menu entries for the current recents.
pub fn menu_items(s: &AppState) -> Vec<MenuItem<AppState>> {
    menu_items_for_recents(&s.recents)
}

/// Register the static menu bar items and remember the handle so Open Recent can refresh after
/// startup preferences load.
pub fn with_menus(app: App<AppState>) -> App<AppState> {
    let handle = app.handle();
    MENU_HANDLE.with(|slot| {
        *slot.borrow_mut() = Some(handle);
    });
    menu_items_for_recents(&[])
        .into_iter()
        .fold(app, |app, item| app.menu_item(item))
}

pub(crate) fn refresh(s: &AppState) {
    let handle = MENU_HANDLE.with(|slot| slot.borrow().clone());
    if let Some(handle) = handle {
        let _ = handle.set_menu(menu_items(s));
    }
}
