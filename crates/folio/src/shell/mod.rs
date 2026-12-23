//! App shell: window chrome, the three layouts, Settings, themes, recents, the Open dialog,
//! drag and drop, and routing opened files to the right viewer.

mod files;
mod layouts;
mod menu;
mod palette;
mod settings;
mod update;
mod widgets;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rune::{ColorScheme, Cx, El, Key, KeyEvent, TextEdit, Tx, Waker};

use crate::shared::{AppState, Layout, ThemeMode};

pub const APP_ID: &str = "dev.folio.app";

/// What Appearance in Settings asks for. `System` follows macOS.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [
        Appearance::System,
        Appearance::from_theme(ThemeMode::ALL[0]),
        Appearance::from_theme(ThemeMode::ALL[1]),
    ];

    pub fn id(self) -> &'static str {
        match self {
            Appearance::System => "system",
            Appearance::Light => "light",
            Appearance::Dark => "dark",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Appearance::System => "System",
            Appearance::Light => ThemeMode::Light.label(),
            Appearance::Dark => ThemeMode::Dark.label(),
        }
    }

    pub const fn from_theme(theme: ThemeMode) -> Self {
        match theme {
            ThemeMode::Light => Appearance::Light,
            ThemeMode::Dark => Appearance::Dark,
        }
    }

    pub fn color_scheme(self) -> ColorScheme {
        match self {
            Appearance::System => ColorScheme::System,
            Appearance::Light => ColorScheme::Light,
            Appearance::Dark => ColorScheme::Dark,
        }
    }
}

pub struct ShellState {
    pub settings_open: bool,
    /// In floating/sidebar layouts this shows the agent panel; in the command bar layout it
    /// shows the ⌘K palette.
    pub agent_open: bool,
    pub applied_theme: Option<ThemeMode>,
    pub applied_scheme: Option<ColorScheme>,
    pub notice: Option<String>,
    /// Selected appearance preference. `None` means a scene or test set `AppState::theme`
    /// directly, so that theme is authoritative.
    pub appearance: Option<Appearance>,
    /// The ⌘K palette query and highlighted row.
    pub palette: TextEdit,
    pub palette_selected: usize,
    pub drop_hovering: bool,
    pub applied_title: Option<String>,
    pub applied_menu_recents: Vec<PathBuf>,
    /// Latest OS light/dark reading captured from `Cx::system_dark` during a view build.
    pub system_dark: Arc<AtomicBool>,
    pub recent_times: BTreeMap<PathBuf, i64>,
    pub startup: Arc<Mutex<Option<files::StartupData>>>,
    pub update: update::UpdateState,
    /// Wakes the UI thread when background work, such as an update check, finishes.
    pub waker: Option<Waker>,
}

impl Default for ShellState {
    fn default() -> Self {
        Self {
            settings_open: false,
            agent_open: false,
            applied_theme: None,
            applied_scheme: None,
            notice: None,
            appearance: None,
            palette: TextEdit::new(""),
            palette_selected: 0,
            drop_hovering: false,
            applied_title: None,
            applied_menu_recents: Vec::new(),
            system_dark: Arc::new(AtomicBool::new(false)),
            recent_times: BTreeMap::new(),
            startup: Arc::new(Mutex::new(None)),
            update: update::UpdateState::default(),
            waker: None,
        }
    }
}

#[allow(unused_imports)]
pub use files::{
    close_document, load_preferences, on_open_files, open_dialog, present_document, save_preferences,
};
#[cfg(test)]
pub use files::open_path;
#[allow(unused_imports)]
pub use menu::{menu_items, with_menus};

/// Initial state for the app. This is the stateless constructor that runs before the first
/// frame, so it does no file I/O: startup preferences and recents load in `setup` off the UI
/// thread and land through `poll`.
pub fn initial_state() -> AppState {
    let mut state = AppState {
        layout: Layout::Floating,
        theme: ThemeMode::Light,
        document: None,
        recents: Vec::new(),
        shell: ShellState::default(),
        pdf: crate::pdf::PdfState::default(),
        forms: crate::forms::FormsState::default(),
        markdown: crate::markdown::MarkdownState::default(),
        agent: crate::agent::AgentState::default(),
    };
    state.shell.appearance = Some(Appearance::System);
    state
}

/// Spawn the background load of persisted settings and recents and the update check once the
/// UI is starting.
pub fn setup(s: &mut AppState, wake: Waker) {
    s.shell.waker = Some(wake.clone());
    if cfg!(test) || running_headless_cli() {
        return;
    }
    let slot = Arc::clone(&s.shell.startup);
    let _ = rune::task::spawn("folio startup", move || {
        let data = files::load_startup();
        if let Ok(mut guard) = slot.lock() {
            *guard = Some(data);
        }
        wake();
    });
    update::check(s, true);
}

fn running_headless_cli() -> bool {
    std::env::args().skip(1).any(|arg| {
        matches!(
            arg.as_str(),
            "--snap"
                | "--tree"
                | "--script"
                | "--list-scenes"
                | "--list-stories"
                | "--list-windows"
                | "--html"
                | "--help"
                | "--version"
                | "--scene"
        ) || arg.starts_with("--scene=")
            || arg.starts_with("--snap=")
    })
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    layouts::view(s, cx)
}

/// The theme the window should draw in. When Appearance is System this follows the OS reading
/// on the same frame, so changing macOS appearance repaints immediately.
pub(crate) fn effective_theme(s: &AppState, cx: &Cx<AppState>) -> ThemeMode {
    match s.shell.appearance {
        Some(Appearance::System) => {
            if cx.system_dark() {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            }
        }
        Some(Appearance::Light) => ThemeMode::Light,
        Some(Appearance::Dark) => ThemeMode::Dark,
        None => s.theme,
    }
}

/// Record the OS light/dark reading from the view build so `poll` can keep shared state in step.
pub(crate) fn note_system_dark(s: &AppState, cx: &Cx<AppState>) {
    let dark = cx.system_dark();
    let previous = s.shell.system_dark.swap(dark, Ordering::Relaxed);
    if previous != dark && s.shell.appearance == Some(Appearance::System) {
        // Let the next frame update AppState::theme, which the document parts read.
        cx.wake_at_unix(cx.unix_ms() + 16);
    }
}

pub fn on_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if crate::forms::on_key(s, ev, tx) {
        return true;
    }
    if crate::markdown::on_key(s, ev, tx) {
        return true;
    }
    match ev.key {
        Key::Command('k') => {
            if s.layout == Layout::CommandBar {
                s.shell.agent_open = !s.shell.agent_open;
                s.shell.palette.clear();
                s.shell.palette_selected = 0;
                if s.shell.agent_open {
                    tx.focus("command-input", true);
                } else {
                    tx.blur();
                }
            } else {
                s.shell.agent_open = !s.shell.agent_open;
            }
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
        Key::Command('w') => {
            if s.document.is_some() {
                files::close_document(s);
                tx.instant();
                true
            } else {
                crate::pdf::on_key(s, ev, tx)
            }
        }
        Key::Escape => {
            if s.shell.settings_open {
                s.shell.settings_open = false;
                true
            } else if s.layout == Layout::CommandBar && s.shell.agent_open {
                palette::close(s, tx);
                true
            } else {
                crate::pdf::on_key(s, ev, tx)
            }
        }
        Key::Down if s.layout == Layout::CommandBar && s.shell.agent_open => {
            palette::move_selection(s, 1);
            true
        }
        Key::Up if s.layout == Layout::CommandBar && s.shell.agent_open => {
            palette::move_selection(s, -1);
            true
        }
        Key::Enter if s.layout == Layout::CommandBar && s.shell.agent_open => {
            palette::run_selected(s, tx);
            true
        }
        _ => crate::pdf::on_key(s, ev, tx),
    }
}

/// Keep native window chrome, title, menus and background startup in step with app state.
pub fn poll(s: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let mut changed = crate::pdf::poll(s, now, tx);
    changed |= crate::forms::poll(s);
    changed |= crate::markdown::poll(s, now, tx);
    changed |= update::poll(s);

    if let Some(data) = files::take_startup(s) {
        files::apply_startup(s, data);
        tx.instant();
        changed = true;
    }

    let system_dark = s.shell.system_dark.load(Ordering::Relaxed);
    let desired_theme = match s.shell.appearance {
        Some(Appearance::System) => Some(if system_dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        }),
        Some(Appearance::Light) => Some(ThemeMode::Light),
        Some(Appearance::Dark) => Some(ThemeMode::Dark),
        None => None,
    };
    if let Some(theme) = desired_theme
        && s.theme != theme
    {
        s.theme = theme;
        tx.instant();
        changed = true;
    }

    let scheme = match s.shell.appearance {
        Some(Appearance::System) => ColorScheme::System,
        Some(Appearance::Light) => ColorScheme::Light,
        Some(Appearance::Dark) => ColorScheme::Dark,
        None => s.theme.color_scheme(),
    };
    if s.shell.applied_scheme != Some(scheme) {
        s.shell.applied_scheme = Some(scheme);
        tx.set_color_scheme(scheme);
        changed = true;
    }
    if s.shell.applied_theme != Some(s.theme) {
        s.shell.applied_theme = Some(s.theme);
        changed = true;
    }

    let title = files::window_title(s);
    if s.shell.applied_title.as_deref() != Some(title.as_str()) {
        s.shell.applied_title = Some(title.clone());
        tx.set_title(title);
        changed = true;
    }

    let recents_sig: Vec<PathBuf> = s.recents.iter().map(|recent| recent.path.clone()).collect();
    if s.shell.applied_menu_recents != recents_sig {
        s.shell.applied_menu_recents = recents_sig;
        menu::refresh(s);
    }

    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::{DocumentKind, OpenDocument, RecentFile};
    use rune::prefs::Prefs;
    use rune::{App, AppSpec, Mods};
    use std::path::Path;
    use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

    fn runtime_with_env(state: AppState, dark: bool) -> rune::Runtime<AppState> {
        let spec = AppSpec::<AppState> {
            on_key: Some(on_key),
            poll: Some(poll),
            ..AppSpec::new("Folio", (1080.0, 720.0), initial_state, view)
        };
        let mut rt = App::new(spec)
            .with_state(state)
            .headless_runtime((1080.0, 720.0), rune::Env::new(dark, 2.0));
        rt.frame(0.0);
        rt
    }

    fn temp_prefs_path(label: &str) -> (PathBuf, PathBuf) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "folio-shell-test-{}-{}-{}",
            std::process::id(),
            label,
            NEXT.fetch_add(1, AtomicOrdering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("prefs.json");
        (dir, path)
    }

    #[test]
    fn initial_state_starts_empty_without_touching_files() {
        let state = initial_state();
        assert!(state.document.is_none(), "cold launch renders the empty state first");
        assert!(state.recents.is_empty(), "recents load off the UI thread");
        assert_eq!(state.layout, Layout::Floating);
        assert_eq!(state.shell.appearance, Some(Appearance::System));
        assert!(!state.shell.agent_open, "cold launch starts with the agent panel closed");
    }

    #[test]
    fn settings_persist_layout_and_appearance() {
        let (dir, path) = temp_prefs_path("settings");
        let mut state = initial_state();
        state.layout = Layout::CommandBar;
        state.shell.appearance = Some(Appearance::Dark);
        state.theme = ThemeMode::Dark;
        {
            let mut prefs = Prefs::at(&path);
            files::write_preferences_to(&mut prefs, &state);
        }
        let mut loaded = initial_state();
        let prefs = Prefs::at(&path);
        let data = files::load_startup_from(prefs, files::now_ms(), true);
        files::apply_startup(&mut loaded, data);
        assert_eq!(loaded.layout, Layout::CommandBar);
        assert_eq!(loaded.shell.appearance, Some(Appearance::Dark));
        assert_eq!(loaded.theme, ThemeMode::Dark);

        // Legacy theme-only preferences still load as an explicit appearance.
        let legacy = Prefs::at(&path);
        let mut legacy_state = initial_state();
        let mut old = Prefs::at(&path);
        old.set("layout", &"sidebar").unwrap();
        old.set("theme", &"dark").unwrap();
        old.remove("appearance").unwrap();
        drop(legacy);
        let data = files::load_startup_from(Prefs::at(&path), files::now_ms(), true);
        files::apply_startup(&mut legacy_state, data);
        assert_eq!(legacy_state.layout, Layout::Sidebar);
        assert_eq!(legacy_state.shell.appearance, Some(Appearance::Dark));
        assert_eq!(legacy_state.theme, ThemeMode::Dark);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn recents_persist_and_prune_missing_files_with_real_names_and_times() {
        let (dir, path) = temp_prefs_path("recents");
        let existing = dir.join("Contractor Notes.md");
        let other = dir.join("Q4 pack.txt");
        std::fs::write(&existing, "# Notes").unwrap();
        std::fs::write(&other, "plain text").unwrap();
        let missing = dir.join("Gone.md");
        let now = 1_800_000_000_000_i64;
        {
            let mut prefs = Prefs::at(&path);
            let paths = vec![
                existing.to_string_lossy().into_owned(),
                missing.to_string_lossy().into_owned(),
                other.to_string_lossy().into_owned(),
            ];
            let times = vec![now - 120_000, now - 1_000, now - 3 * 3_600_000];
            prefs.set("recents", &paths).unwrap();
            prefs.set("recent_times", &times).unwrap();
        }
        let data = files::load_startup_from(Prefs::at(&path), now, true);
        assert_eq!(data.recents.len(), 2);
        assert_eq!(data.recents[0].title, "Contractor Notes.md");
        assert_eq!(data.recents[0].kind, DocumentKind::Markdown);
        assert_eq!(data.recents[0].when, "2m");
        assert_eq!(data.recents[1].title, "Q4 pack.txt");
        assert_eq!(data.recents[1].kind, DocumentKind::PlainText);
        assert_eq!(data.recents[1].when, "3h");

        let reread = Prefs::at(&path).get::<Vec<String>>("recents").unwrap();
        assert_eq!(reread.len(), 2, "pruning missing files persists");
        assert_eq!(reread[0], existing.to_string_lossy());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn relative_time_formats_now_minutes_hours_weekday_and_date() {
        let now = 1_800_000_000_000_i64;
        assert_eq!(files::relative_time(now, now), "Now");
        assert_eq!(files::relative_time(now, now - 120_000), "2m");
        assert_eq!(files::relative_time(now, now - 3 * 3_600_000), "3h");
        let weekday = files::relative_time(now, now - 2 * 86_400_000);
        assert!(weekday.len() <= 4 && weekday.chars().all(|c| c.is_ascii_alphabetic()));
        let old = files::relative_time(now, now - 30 * 86_400_000);
        assert!(old.contains(' '), "older entries show a date: {old}");
    }

    #[test]
    fn appearance_system_follows_the_os_dark_mode() {
        let mut state = initial_state();
        state.shell.appearance = Some(Appearance::System);
        state.theme = ThemeMode::Light;
        let mut rt = runtime_with_env(state, true);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.theme, ThemeMode::Dark, "system appearance follows dark macOS");
        rt.set_system_dark(false);
        rt.frame(2.0 / 60.0);
        rt.frame(3.0 / 60.0);
        assert_eq!(rt.state.theme, ThemeMode::Light, "and follows it back to light");
    }

    #[test]
    fn settings_appearance_switch_persists_system_light_and_dark() {
        let mut state = initial_state();
        state.shell.appearance = Some(Appearance::Light);
        state.shell.system_dark.store(true, Ordering::Relaxed);
        let mut rt = runtime_with_env(state, true);
        files::set_appearance(&mut rt.state, Appearance::System);
        rt.frame(1.0 / 60.0);
        rt.frame(2.0 / 60.0);
        assert_eq!(rt.state.shell.appearance, Some(Appearance::System));
        assert_eq!(rt.state.theme, ThemeMode::Dark);
        files::set_appearance(&mut rt.state, Appearance::Light);
        assert_eq!(rt.state.theme, ThemeMode::Light);
        files::set_appearance(&mut rt.state, Appearance::Dark);
        assert_eq!(rt.state.theme, ThemeMode::Dark);
    }

    #[test]
    fn command_palette_filters_commands_and_runs_the_selected_hook() {
        let mut state = initial_state();
        state.layout = Layout::CommandBar;
        state.document = OpenDocument::from_path(Path::new("Contractor Agreement.pdf"));
        state.shell.agent_open = true;
        let mut rt = runtime_with_env(state, false);
        rt.update(|s, tx| {
            s.shell.palette.replace_text("sign");
            let matches = palette::filtered(s);
            assert_eq!(matches.len(), 1);
            assert_eq!(matches[0].label, "Add signature");
            palette::run_selected(s, tx);
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.forms.pad_open, "palette runs the forms hook");
        assert!(!rt.state.shell.agent_open, "acting closes the command bar palette");
        assert_eq!(rt.state.shell.palette.text, "");

        rt.update(|s, _| {
            s.shell.agent_open = true;
            s.shell.palette.replace_text("not a real command");
            let matches = palette::filtered(s);
            assert_eq!(matches.len(), 1);
            assert!(matches[0].label.starts_with("Ask agent:"));
        });
        rt.frame(2.0 / 60.0);
    }

    #[test]
    fn typing_in_the_palette_filters_and_return_runs_the_command() {
        let mut state = initial_state();
        state.layout = Layout::CommandBar;
        state.document = OpenDocument::from_path(Path::new("Contractor Agreement.pdf"));
        state.shell.agent_open = false;
        let mut rt = runtime_with_env(state, false);
        rt.key(KeyEvent { key: Key::Command('k'), mods: Mods::default() });
        rt.frame(1.0 / 60.0);
        assert!(rt.find("command-palette").is_some());
        assert!(rt.find("command-input").is_some());
        for ch in "sign".chars() {
            rt.key(KeyEvent { key: Key::Text(ch.to_string()), mods: Mods::default() });
        }
        rt.frame(2.0 / 60.0);
        assert_eq!(rt.state.shell.palette.text, "sign");
        let tree = rt.accessibility_tree();
        let labels: Vec<String> = tree
            .nodes
            .iter()
            .filter_map(|(_, node)| node.label().map(str::to_owned))
            .collect();
        assert!(labels.iter().any(|label| label == "Add signature"));
        assert!(!labels.iter().any(|label| label.contains("Export flattened")));
        rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        rt.frame(3.0 / 60.0);
        assert!(rt.state.forms.pad_open, "Return runs the filtered command");
        assert!(!rt.state.shell.agent_open);
        assert!(rt.find("command-hint").is_some());
    }

    #[test]
    fn command_bar_ask_opens_the_agent_panel_and_sends_the_prompt() {
        let mut state = initial_state();
        state.layout = Layout::CommandBar;
        let doc = OpenDocument::from_path(&crate::shared::fixture("README.md")).unwrap();
        crate::shell::present_document(&mut state, doc, false);
        state.agent.provider = crate::agent::Provider::Claude;
        state.agent.installed = crate::agent::Installed {
            claude: Some(PathBuf::from("/bin/true")),
            codex: None,
        };
        let mut rt = runtime_with_env(state, false);
        rt.update(|s, tx| {
            s.shell.agent_open = true;
            s.shell.palette.replace_text("tighten the intro");
            let matches = palette::filtered(s);
            assert_eq!(matches.len(), 1);
            assert_eq!(matches[0].label, "Ask agent: tighten the intro");
            palette::run_selected(s, tx);
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.shell.agent_open, "asking keeps the agent panel visible");
        let key = rt.state.document.as_ref().unwrap().path().to_path_buf();
        let chat = rt.state.agent.chats.get(&key).expect("prompt opens a chat");
        assert_eq!(chat.messages[0].role, crate::agent::Role::User);
        assert_eq!(chat.messages[0].text, "tighten the intro");
        assert!(rt.find("agent-panel").is_some());
    }

    #[test]
    fn markdown_palette_offers_edit_toggle_and_runs_it() {
        let mut state = initial_state();
        state.layout = Layout::CommandBar;
        state.document = OpenDocument::from_path(Path::new("README.md"));
        state.shell.agent_open = true;
        let mut rt = runtime_with_env(state, false);
        rt.update(|s, tx| {
            s.shell.palette.replace_text("export");
            assert!(
                palette::filtered(s).iter().all(|item| !item.label.contains("Export")),
                "nothing implements Export as PDF, so the palette does not offer it"
            );
            s.shell.palette.replace_text("edit");
            let matches = palette::filtered(s);
            assert_eq!(matches.len(), 1);
            assert_eq!(matches[0].label, "Edit source");
            palette::run_selected(s, tx);
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.markdown.mode, crate::markdown::MarkdownMode::Edit);
    }

    #[test]
    fn window_title_tracks_the_open_file_and_menus_expose_file_actions() {
        let mut state = initial_state();
        state.document = OpenDocument::from_path(Path::new("/example/Contractor Agreement.pdf"));
        assert_eq!(files::window_title(&state), "Contractor Agreement.pdf — Folio");
        state.document = None;
        assert_eq!(files::window_title(&state), "Folio");

        state.document = OpenDocument::from_path(Path::new("/example/README.md"));
        state.recents = vec![RecentFile::new("/example/README.md", DocumentKind::Markdown, "Now")];
        let items = menu_items(&state);
        let titles: Vec<&str> = items.iter().map(|item| item.title()).collect();
        assert!(titles.contains(&"Open…"));
        assert!(titles.contains(&"Open Recent"));
        assert!(titles.contains(&"Close"));
        assert!(titles.contains(&"Settings…"));
        let open_recent = items.iter().find(|item| item.title() == "Open Recent").unwrap();
        let children = open_recent.children().unwrap();
        assert_eq!(children.len(), 1);
        assert_eq!(children[0].title(), "README.md");
        let settings = items.iter().find(|item| item.title() == "Settings…").unwrap();
        assert_eq!(settings.key_equivalent_shortcut(), Some(&"cmd+,".parse().unwrap()));
        let close = items.iter().find(|item| item.title() == "Close").unwrap();
        assert_eq!(close.key_equivalent_shortcut(), Some(&"cmd+w".parse().unwrap()));
        let open = items.iter().find(|item| item.title() == "Open…").unwrap();
        assert_eq!(open.key_equivalent_shortcut(), Some(&"cmd+o".parse().unwrap()));
    }

    #[test]
    fn closing_document_returns_to_the_empty_state() {
        let mut state = initial_state();
        state.document = OpenDocument::from_path(Path::new("README.md"));
        let mut rt = runtime_with_env(state, false);
        rt.key(KeyEvent { key: Key::Command('w'), mods: Mods::default() });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.document.is_none());
        assert!(rt.find("welcome").is_some());
    }
}
