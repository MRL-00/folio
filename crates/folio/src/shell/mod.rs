//! App shell (Part 1): window chrome, the three layouts, Settings, themes, recents, the Open
//! dialog, drag and drop, and routing opened files to the right viewer.

mod files;
mod layouts;
mod settings;
mod widgets;

use rune::{Cx, El, Key, KeyEvent, Tx};

use crate::shared::{AppState, Layout, ThemeMode};

pub const APP_ID: &str = "dev.folio.app";

pub struct ShellState {
    pub settings_open: bool,
    /// In floating/sidebar layouts this shows the agent panel; in the command bar layout it
    /// shows the ⌘K palette.
    pub agent_open: bool,
    pub applied_theme: Option<ThemeMode>,
    pub notice: Option<String>,
}

impl Default for ShellState {
    fn default() -> Self {
        Self { settings_open: false, agent_open: true, applied_theme: None, notice: None }
    }
}

pub use files::{on_open_files, open_dialog, present_document};
#[cfg(test)]
pub use files::open_path;

/// Initial state for the app: default sample document, then persisted layout and theme.
pub fn initial_state() -> AppState {
    let mut state = AppState::default();
    files::load_preferences(&mut state);
    state
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    layouts::view(s, cx)
}

pub fn on_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if crate::markdown::on_key(s, ev, tx) {
        return true;
    }
    match ev.key {
        Key::Command('k') => {
            s.shell.agent_open = !s.shell.agent_open;
            true
        }
        Key::Command(',') => {
            s.shell.settings_open = !s.shell.settings_open;
            true
        }
        Key::Command('o') => {
            files::open_dialog(tx);
            true
        }
        Key::Escape => {
            if s.shell.settings_open {
                s.shell.settings_open = false;
                true
            } else if s.layout == Layout::CommandBar && s.shell.agent_open {
                s.shell.agent_open = false;
                true
            } else {
                false
            }
        }
        _ => false,
    }
}

/// Keep the native window chrome in step with Folio's theme, including scenes and persisted
/// preferences that change `s.theme` without going through a Settings click.
pub fn poll(s: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let changed = crate::markdown::poll(s, now, tx);
    if s.shell.applied_theme == Some(s.theme) {
        return changed;
    }
    s.shell.applied_theme = Some(s.theme);
    tx.set_color_scheme(s.theme.color_scheme());
    true
}
