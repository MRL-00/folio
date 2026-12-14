//! Folio — a lightweight macOS file viewer for PDFs and Markdown, built on Rune.
//!
//! Phase 0 wires the workspace, shared types and design tokens, the shell with its three
//! layouts, and a stub view for each part. Run `cargo run -p folio`, or render a layout
//! headlessly with `--snap` (see AGENTS.md).

#![forbid(unsafe_code)]

mod agent;
mod forms;
mod markdown;
mod pdf;
mod shared;
mod shell;

use rune::{App, AppSpec, ColorScheme, Titlebar};

use shared::{
    AppState, Layout, ThemeMode, sample_markdown_document, sample_pdf_document,
};

#[derive(Clone, Copy)]
enum SceneDoc {
    Pdf,
    Markdown,
    MarkdownEdit,
    Empty,
}

fn apply_scene(s: &mut AppState, layout: Layout, theme: ThemeMode, agent_open: bool, doc: SceneDoc) {
    s.layout = layout;
    s.theme = theme;
    s.shell.appearance = Some(shell::Appearance::from_theme(theme));
    s.shell.settings_open = false;
    s.shell.agent_open = agent_open;
    s.shell.notice = None;
    s.forms.signed = false;
    match doc {
        SceneDoc::Pdf => {
            if let Some(document) = sample_pdf_document()
                && s.document.as_ref() != Some(&document)
            {
                shell::present_document(s, document, false);
            }
        }
        SceneDoc::Markdown | SceneDoc::MarkdownEdit => {
            if let Some(document) = sample_markdown_document()
                && s.document.as_ref() != Some(&document)
            {
                shell::present_document(s, document, false);
            }
            s.markdown.mode = if matches!(doc, SceneDoc::MarkdownEdit) {
                markdown::MarkdownMode::Edit
            } else {
                markdown::MarkdownMode::Read
            };
        }
        SceneDoc::Empty => {
            s.document = None;
        }
    }
}

fn floating_light(s: &mut AppState) {
    apply_scene(s, Layout::Floating, ThemeMode::Light, true, SceneDoc::Pdf);
}
fn floating_dark(s: &mut AppState) {
    apply_scene(s, Layout::Floating, ThemeMode::Dark, true, SceneDoc::Pdf);
}
fn sidebar_light(s: &mut AppState) {
    apply_scene(s, Layout::Sidebar, ThemeMode::Light, true, SceneDoc::Pdf);
}
fn sidebar_dark(s: &mut AppState) {
    apply_scene(s, Layout::Sidebar, ThemeMode::Dark, true, SceneDoc::Pdf);
}
fn command_light(s: &mut AppState) {
    apply_scene(s, Layout::CommandBar, ThemeMode::Light, true, SceneDoc::Pdf);
}
fn command_dark(s: &mut AppState) {
    apply_scene(s, Layout::CommandBar, ThemeMode::Dark, true, SceneDoc::Pdf);
}
fn settings_scene(s: &mut AppState) {
    apply_scene(s, Layout::Floating, ThemeMode::Light, true, SceneDoc::Pdf);
    s.shell.settings_open = true;
}
fn settings_dark_scene(s: &mut AppState) {
    apply_scene(s, Layout::Floating, ThemeMode::Dark, true, SceneDoc::Pdf);
    s.shell.settings_open = true;
}
fn markdown_read_scene(s: &mut AppState) {
    apply_scene(s, Layout::Sidebar, ThemeMode::Light, true, SceneDoc::Markdown);
}
fn markdown_edit_scene(s: &mut AppState) {
    apply_scene(s, Layout::Sidebar, ThemeMode::Light, false, SceneDoc::MarkdownEdit);
}
fn command_hint_scene(s: &mut AppState) {
    apply_scene(s, Layout::CommandBar, ThemeMode::Light, false, SceneDoc::Pdf);
}
fn empty_scene(s: &mut AppState) {
    apply_scene(s, Layout::Floating, ThemeMode::Light, false, SceneDoc::Empty);
}

const SCENES: &[(&str, fn(&mut AppState))] = &[
    ("floating-light", floating_light),
    ("floating-dark", floating_dark),
    ("sidebar-light", sidebar_light),
    ("sidebar-dark", sidebar_dark),
    ("command-light", command_light),
    ("command-dark", command_dark),
    ("settings", settings_scene),
    ("settings-dark", settings_dark_scene),
    ("markdown-read", markdown_read_scene),
    ("markdown-edit", markdown_edit_scene),
    ("command-hint", command_hint_scene),
    ("empty", empty_scene),
    ("pdf-zoom-150", pdf::scene_zoom_150),
    ("pdf-zoom-75", pdf::scene_zoom_75),
    ("pdf-scrolled", pdf::scene_scrolled),
    ("pdf-search", pdf::scene_search),
    ("pdf-dark", pdf::scene_dark),
    ("pdf-dark-zoom-150", pdf::scene_dark_zoom_150),
    ("forms-fill-light", forms::scene_fill_light),
    ("forms-fill-dark", forms::scene_fill_dark),
    ("forms-pad-light", forms::scene_pad_light),
    ("forms-pad-dark", forms::scene_pad_dark),
    ("forms-type-light", forms::scene_type_light),
    ("forms-type-dark", forms::scene_type_dark),
    ("forms-signed-light", forms::scene_signed_light),
    ("forms-signed-dark", forms::scene_signed_dark),
    ("markdown-rich-read-light", markdown::scene_rich_read_light),
    ("markdown-rich-read-dark", markdown::scene_rich_read_dark),
    ("markdown-rich-edit-light", markdown::scene_rich_edit_light),
    ("markdown-rich-edit-dark", markdown::scene_rich_edit_dark),
    ("agent-idle-light", agent::scene_idle_light),
    ("agent-idle-dark", agent::scene_idle_dark),
    ("agent-streaming-light", agent::scene_streaming_light),
    ("agent-streaming-dark", agent::scene_streaming_dark),
    ("agent-applied-light", agent::scene_applied_light),
    ("agent-applied-dark", agent::scene_applied_dark),
    ("agent-not-installed-light", agent::scene_not_installed_light),
    ("agent-not-installed-dark", agent::scene_not_installed_dark),
    ("agent-error-light", agent::scene_error_light),
    ("agent-error-dark", agent::scene_error_dark),
];

fn setup(s: &mut AppState, wake: rune::Waker) {
    shell::setup(s, wake);
    pdf::setup(s, wake);
    markdown::setup(s, wake);
    agent::setup(s, wake);
}

fn poll(s: &mut AppState, now: f64, tx: &mut rune::Tx) -> bool {
    let shell_changed = shell::poll(s, now, tx);
    let agent_changed = agent::poll(s, now);
    shell_changed || agent_changed
}

fn main() {
    rune::prewarm_gpu();
    let spec = AppSpec::<AppState> {
        min_size: Some((760.0, 520.0)),
        scenes: SCENES,
        setup: Some(setup),
        on_key: Some(shell::on_key),
        poll: Some(poll),
        ..AppSpec::new("Folio", (1080.0, 720.0), shell::initial_state, shell::view)
    };
    let app = shell::with_menus(
        App::new(spec)
            .on_key_capture(markdown::on_key_capture)
            .titlebar(Titlebar::new(40.0))
            .color_scheme(ColorScheme::System)
            .window_options(rune::WindowOptions::default().transparent(true))
            .on_open_files(shell::on_open_files)
            .settle_ready(std::time::Duration::from_secs(12), pdf::settle_ready),
    );
    app.run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn runtime_with(scene: fn(&mut AppState)) -> Runtime<AppState> {
        let spec = AppSpec::<AppState> {
            min_size: Some((760.0, 520.0)),
            scenes: SCENES,
            setup: Some(setup),
            on_key: Some(shell::on_key),
            poll: Some(poll),
            ..AppSpec::new("Folio", (1080.0, 720.0), shell::initial_state, shell::view)
        };
        let mut state = AppState::default();
        scene(&mut state);
        let mut rt = App::new(spec)
            .on_key_capture(markdown::on_key_capture)
            .with_state(state)
            .headless_runtime((1080.0, 720.0), Env::new(false, 2.0));
        rt.frame(0.0);
        rt
    }

    fn click(rt: &mut Runtime<AppState>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing element {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn design_tokens_match_the_mockup_light_and_dark_palettes() {
        let light = shared::tokens(false);
        assert_eq!(light.bg, rune::color::hex("#f7f7f5").unwrap());
        assert_eq!(light.page, rune::color::hex("#ffffff").unwrap());
        assert_eq!(light.fg, rune::color::hex("#1f1f1d").unwrap());
        assert_eq!(light.accent, rune::color::hex("#5b5bd6").unwrap());
        let dark = shared::tokens(true);
        assert_eq!(dark.bg, rune::color::hex("#161616").unwrap());
        assert_eq!(dark.page, rune::color::hex("#1e1e1e").unwrap());
        assert_eq!(dark.fg, rune::color::hex("#ececea").unwrap());
        assert_eq!(dark.accent, rune::color::hex("#8f8ff5").unwrap());
    }

    #[test]
    fn open_document_routes_pdf_markdown_and_plain_text_extensions() {
        use shared::{DocumentKind, OpenDocument, fixture};
        use std::path::Path;

        let cases = [
            ("a.pdf", Some(DocumentKind::Pdf)),
            ("a.PDF", Some(DocumentKind::Pdf)),
            ("a.md", Some(DocumentKind::Markdown)),
            ("a.markdown", Some(DocumentKind::Markdown)),
            ("a.txt", Some(DocumentKind::PlainText)),
            ("a.text", Some(DocumentKind::PlainText)),
            ("a.png", None),
            ("a", None),
        ];
        for (name, expected) in cases {
            assert_eq!(
                OpenDocument::from_path(Path::new(name)).map(|doc| doc.kind()),
                expected,
                "{name}"
            );
        }
        assert_eq!(fixture("README.md").file_name().unwrap(), "README.md");
    }

    #[test]
    fn on_open_files_routes_to_the_right_viewer() {
        let mut state = AppState::default();
        let md = shared::fixture("Meeting notes.md");
        // Test the routing helper directly without a window.
        assert!(shell::open_path(&mut state, &md));
        assert_eq!(state.document.as_ref().map(|d| d.kind()), Some(shared::DocumentKind::Markdown));
        assert_eq!(state.document.as_ref().map(|d| d.title()), Some("Meeting notes.md"));
        assert!(state.markdown.content.contains("Meeting notes"));
        assert_eq!(state.recents.first().map(|r| r.title.as_str()), Some("Meeting notes.md"));
        assert!(!shell::open_path(&mut state, std::path::Path::new("photo.png")));
        assert_eq!(state.document.as_ref().map(|d| d.title()), Some("Meeting notes.md"));
    }

    #[test]
    fn settings_switches_layout_and_theme() {
        let mut rt = runtime_with(settings_scene);
        click(&mut rt, "layout-sidebar");
        assert_eq!(rt.state.layout, Layout::Sidebar);
        click(&mut rt, "layout-command-bar");
        assert_eq!(rt.state.layout, Layout::CommandBar);
        click(&mut rt, "theme-dark");
        assert_eq!(rt.state.theme, ThemeMode::Dark);
        click(&mut rt, "layout-floating");
        assert_eq!(rt.state.layout, Layout::Floating);
        click(&mut rt, "theme-light");
        assert_eq!(rt.state.theme, ThemeMode::Light);
        assert!(rt.state.shell.settings_open, "settings stays open while switching");
    }

    #[test]
    fn clicking_a_recent_opens_the_document() {
        let mut rt = runtime_with(sidebar_light);
        click(&mut rt, "recent-1");
        assert_eq!(
            rt.state.document.as_ref().map(|d| d.title()),
            Some("README.md")
        );
        assert_eq!(rt.state.markdown.mode, markdown::MarkdownMode::Read);
        assert!(rt.state.markdown.content.contains("A tiny, fast viewer"));
    }

    #[test]
    fn command_bar_palette_toggles_with_cmd_k_and_escape() {
        let mut rt = runtime_with(command_light);
        assert!(rt.state.shell.agent_open);
        assert!(rt.find("command-palette").is_some());
        rt.key(rune::KeyEvent { key: rune::Key::Command('k'), mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.shell.agent_open);
        assert!(rt.find("command-hint").is_some());
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        rt.frame(2.0 / 60.0);
        assert!(!rt.state.shell.agent_open);
    }

    #[test]
    fn cmd_comma_opens_settings_and_escape_closes_it() {
        let mut rt = runtime_with(floating_light);
        rt.key(rune::KeyEvent { key: rune::Key::Command(','), mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.shell.settings_open);
        assert!(rt.find("settings-card").is_some());
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        rt.frame(2.0 / 60.0);
        assert!(!rt.state.shell.settings_open);
    }

    #[test]
    fn open_dialog_picks_a_file_and_routes_it() {
        let mut rt = runtime_with(empty_scene);
        click(&mut rt, "open-file");
        assert_eq!(
            rt.file_dialog().map(|(kind, options)| (kind, options.title.clone())),
            Some((rune::FileDialogKind::Open, "Open a document".to_owned()))
        );
        assert!(rt.file_dialog_multiple());
        let file = shared::fixture("README.md");
        rt.resolve_file_dialog_files(Some(vec![file])).unwrap();
        rt.frame(2.0 / 60.0);
        assert_eq!(rt.state.document.as_ref().map(|d| d.title()), Some("README.md"));
        assert!(rt.find("markdown-page").is_some());
    }

    #[test]
    fn dropping_a_file_on_the_window_routes_it() {
        let mut rt = runtime_with(empty_scene);
        let file = shared::fixture("Meeting notes.md");
        rt.drop_files(vec![file], Some((540.0, 360.0)));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.document.as_ref().map(|d| d.title()),
            Some("Meeting notes.md")
        );
        assert!(rt.state.markdown.content.contains("weekly review"));
    }
}

