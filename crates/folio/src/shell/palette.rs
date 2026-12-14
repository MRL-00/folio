//! The ⌘K command palette: document commands filtered by the typed query, dispatched to the
//! PDF, forms, Markdown and agent modules.

use rune::{Icon, Key, KeyEvent, Tx};

use crate::shared::{AppState, DocumentKind, OpenDocument, icons};

use super::files;

#[derive(Clone)]
pub(crate) enum CommandAction {
    AgentAsk(String),
    ToggleSign,
    AddText,
    ExportFlattened,
    ToggleMarkdownEdit,
    JumpToHeading,
    OpenFile,
    Settings,
}

#[derive(Clone)]
pub(crate) struct Command {
    pub key: String,
    pub icon: &'static Icon,
    pub label: String,
    pub shortcut: &'static str,
    pub keywords: &'static str,
    pub action: CommandAction,
}

impl Command {
    fn new(
        key: &str,
        icon: &'static Icon,
        label: impl Into<String>,
        shortcut: &'static str,
        keywords: &'static str,
        action: CommandAction,
    ) -> Self {
        Self {
            key: key.to_owned(),
            icon,
            label: label.into(),
            shortcut,
            keywords,
            action,
        }
    }
}

/// Hooks into the other parts. Every palette action goes through the owning module's public
/// entry point.
mod hooks {
    use rune::Tx;

    use crate::shared::AppState;

    pub(super) fn agent_ask(s: &mut AppState, prompt: &str) {
        crate::agent::ask(s, prompt);
    }

    pub(super) fn forms_sign(s: &mut AppState) {
        crate::forms::toggle_signature(s);
    }

    pub(super) fn forms_add_text(s: &mut AppState) {
        crate::forms::add_text(s);
    }

    pub(super) fn forms_export_flattened(s: &mut AppState, tx: &mut Tx) {
        crate::forms::export_flattened(s, tx);
    }

    pub(super) fn markdown_toggle_edit(s: &mut AppState, tx: &mut Tx) {
        crate::markdown::toggle_mode(s, tx);
    }

    pub(super) fn markdown_jump_heading(s: &mut AppState, tx: &mut Tx) {
        let _ = crate::markdown::jump_to_heading(s, tx);
    }
}

pub(crate) fn commands(s: &AppState) -> Vec<Command> {
    match s.document.as_ref().map(OpenDocument::kind) {
        Some(DocumentKind::Pdf) => vec![
            Command::new(
                "cmd-ask",
                &icons::SPARKLE,
                "Ask agent: fill this in with my details",
                "↵",
                "agent ask fill form details",
                CommandAction::AgentAsk("fill this in with my details".to_owned()),
            ),
            Command::new(
                "cmd-sign",
                &icons::FILE,
                "Add signature",
                "S",
                "sign signature forms",
                CommandAction::ToggleSign,
            ),
            Command::new(
                "cmd-text",
                &icons::PLUS,
                "Add text",
                "T",
                "add text free text forms",
                CommandAction::AddText,
            ),
            Command::new(
                "cmd-export",
                &icons::ARROW_UP_RIGHT,
                "Export flattened copy",
                "⇧⌘E",
                "export flattened save pdf",
                CommandAction::ExportFlattened,
            ),
        ],
        Some(DocumentKind::Markdown) => {
            let reading = s.markdown.mode == crate::markdown::MarkdownMode::Read;
            vec![
                Command::new(
                    "cmd-ask",
                    &icons::SPARKLE,
                    "Ask agent: tighten the intro",
                    "↵",
                    "agent ask tighten intro rewrite",
                    CommandAction::AgentAsk("tighten the intro".to_owned()),
                ),
                Command::new(
                    "cmd-toggle-edit",
                    &icons::CODE,
                    if reading { "Edit source" } else { "Read" },
                    "E",
                    "edit read source view markdown",
                    CommandAction::ToggleMarkdownEdit,
                ),
                Command::new(
                    "cmd-heading",
                    &icons::SEARCH,
                    "Jump to heading",
                    "⌘J",
                    "jump heading outline search",
                    CommandAction::JumpToHeading,
                ),
            ]
        }
        Some(DocumentKind::PlainText) => vec![
            Command::new(
                "cmd-ask",
                &icons::SPARKLE,
                "Ask agent: summarise this file",
                "↵",
                "agent ask summarise summary",
                CommandAction::AgentAsk("summarise this file".to_owned()),
            ),
        ],
        None => vec![
            Command::new(
                "cmd-open",
                &icons::FOLDER,
                "Open File…",
                "⌘O",
                "open file document browse",
                CommandAction::OpenFile,
            ),
            Command::new(
                "cmd-settings",
                &icons::SETTINGS,
                "Settings…",
                "⌘,",
                "settings preferences layout appearance",
                CommandAction::Settings,
            ),
        ],
    }
}

/// Commands matching the typed query. When nothing matches a document command, the query
/// itself becomes an "Ask agent" action.
pub(crate) fn filtered(s: &AppState) -> Vec<Command> {
    let query = s.shell.palette.text.trim();
    let all = commands(s);
    if query.is_empty() {
        return all;
    }
    let terms: Vec<String> = query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let mut matches: Vec<Command> = all
        .into_iter()
        .filter(|command| {
            let haystack = format!("{} {}", command.label, command.keywords).to_lowercase();
            terms.iter().all(|term| haystack.contains(term))
        })
        .collect();
    if matches.is_empty() && s.document.is_some() {
        matches.push(Command::new(
            "cmd-ask-query",
            &icons::SPARKLE,
            format!("Ask agent: {query}"),
            "↵",
            "",
            CommandAction::AgentAsk(query.to_owned()),
        ));
    }
    matches
}

pub(crate) fn move_selection(s: &mut AppState, delta: isize) {
    let count = filtered(s).len();
    if count == 0 {
        s.shell.palette_selected = 0;
        return;
    }
    let current = s.shell.palette_selected.min(count - 1) as isize;
    s.shell.palette_selected = (current + delta).rem_euclid(count as isize) as usize;
}

pub(crate) fn run_selected(s: &mut AppState, tx: &mut Tx) {
    let items = filtered(s);
    if items.is_empty() {
        return;
    }
    let index = s.shell.palette_selected.min(items.len() - 1);
    let action = items[index].action.clone();
    run_action(s, action, tx);
}

pub(crate) fn run_action(s: &mut AppState, action: CommandAction, tx: &mut Tx) {
    match action {
        CommandAction::AgentAsk(prompt) => {
            hooks::agent_ask(s, &prompt);
            s.shell.palette.clear();
            s.shell.palette_selected = 0;
        }
        CommandAction::ToggleSign => {
            hooks::forms_sign(s);
            close(s, tx);
        }
        CommandAction::AddText => {
            hooks::forms_add_text(s);
            close(s, tx);
        }
        CommandAction::ExportFlattened => {
            hooks::forms_export_flattened(s, tx);
            close(s, tx);
        }
        CommandAction::ToggleMarkdownEdit => {
            hooks::markdown_toggle_edit(s, tx);
            close(s, tx);
        }
        CommandAction::JumpToHeading => {
            hooks::markdown_jump_heading(s, tx);
            close(s, tx);
        }
        CommandAction::OpenFile => {
            close(s, tx);
            files::open_dialog(tx);
        }
        CommandAction::Settings => {
            close(s, tx);
            s.shell.settings_open = true;
        }
    }
}

pub(crate) fn close(s: &mut AppState, tx: &mut Tx) {
    s.shell.agent_open = false;
    s.shell.palette.clear();
    s.shell.palette_selected = 0;
    tx.blur();
}

pub(crate) fn on_input_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Down => {
            move_selection(s, 1);
            true
        }
        Key::Up => {
            move_selection(s, -1);
            true
        }
        Key::Escape | Key::Command('k') => {
            close(s, tx);
            true
        }
        _ => false,
    }
}
