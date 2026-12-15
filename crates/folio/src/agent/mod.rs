//! Agent panel (Part 5): runs the Claude or Codex command-line tool installed on the Mac,
//! streams its reply, validates fixed-format JSON edits, and applies them with one-step Undo.

mod edit;
mod process;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use rune::{
    Color, Cursor, Cx, El, ScrollSpec, TextEdit, TextStyle, Tx, Waker, col, el, icon, row, text,
    text_input,
};

use crate::shared::tokens::typography;
use crate::shared::{AppState, DocumentKind, Layout, ThemeMode, Tokens, icons, tokens};

pub use edit::AppliedKind;
use edit::Edit;
pub use process::Installed;
use process::{StopControl, WorkerEvent};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Provider {
    #[default]
    Claude,
    Codex,
}

impl Provider {
    pub fn label(self) -> &'static str {
        match self {
            Provider::Claude => "Claude",
            Provider::Codex => "Codex",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Provider::Claude => Provider::Codex,
            Provider::Codex => Provider::Claude,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyStatus {
    Streaming,
    Done,
    Stopped,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    pub kind: AppliedKind,
    pub label: String,
    pub undone: bool,
    pub undoable: bool,
}

#[derive(Clone, Debug)]
pub struct Message {
    pub id: u64,
    pub role: Role,
    pub text: String,
    pub status: ReplyStatus,
    pub error: Option<String>,
    pub applied: Option<Applied>,
}

pub struct Chat {
    pub messages: Vec<Message>,
    pub draft: TextEdit,
}

impl Default for Chat {
    fn default() -> Self {
        Self {
            messages: Vec::new(),
            draft: TextEdit::new(""),
        }
    }
}

pub struct ActiveRun {
    doc_key: PathBuf,
    assistant_id: u64,
    rx: Receiver<WorkerEvent>,
    stop: Arc<StopControl>,
    _sender: Sender<WorkerEvent>,
}

pub struct AgentState {
    pub provider: Provider,
    pub installed: Installed,
    pub chats: HashMap<PathBuf, Chat>,
    pub active: Option<ActiveRun>,
    waker: Option<Waker>,
    next_id: u64,
    empty_draft: TextEdit,
}

impl Default for AgentState {
    fn default() -> Self {
        let installed = process::installed();
        let provider = installed.first_available().unwrap_or_default();
        Self {
            provider,
            installed,
            chats: HashMap::new(),
            active: None,
            waker: None,
            next_id: 1,
            empty_draft: TextEdit::new(""),
        }
    }
}

impl Drop for AgentState {
    fn drop(&mut self) {
        if let Some(active) = &self.active {
            active.stop.cancel();
        }
    }
}

impl AgentState {
    fn effective_provider(&self) -> Option<Provider> {
        self.installed.resolve(self.provider)
    }
}

fn doc_key_for(s: &AppState) -> PathBuf {
    s.document
        .as_ref()
        .map(|doc| doc.path().to_path_buf())
        .unwrap_or_default()
}

/// Whether the current document has an agent reply in progress or in its chat history.
pub fn has_conversation(s: &AppState) -> bool {
    if s.agent.active.is_some() {
        return true;
    }
    let key = doc_key_for(s);
    s.agent
        .chats
        .get(&key)
        .is_some_and(|chat| !chat.messages.is_empty())
}

/// Store Rune's thread-safe waker so the background worker can wake `poll`.
pub fn setup(s: &mut AppState, waker: Waker) {
    s.agent.waker = Some(waker);
    if let Some(provider) = s.agent.installed.first_available()
        && !s.agent.installed.has(s.agent.provider)
    {
        s.agent.provider = provider;
    }
}

/// Drain streamed agent events into the chat. Returns true when visible state changed.
pub fn poll(s: &mut AppState, _now: f64) -> bool {
    let (doc_key, assistant_id, events, terminal) = {
        let Some(active) = s.agent.active.as_ref() else {
            return false;
        };
        let mut events = Vec::new();
        let mut terminal = false;
        loop {
            match active.rx.try_recv() {
                Ok(event) => {
                    let end = matches!(
                        event,
                        WorkerEvent::Done(_) | WorkerEvent::Failed { .. } | WorkerEvent::Stopped(_)
                    );
                    events.push(event);
                    if end {
                        terminal = true;
                        break;
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    events.push(WorkerEvent::Failed {
                        text: String::new(),
                        message: "The agent stopped unexpectedly.".to_owned(),
                    });
                    terminal = true;
                    break;
                }
            }
        }
        (
            active.doc_key.clone(),
            active.assistant_id,
            events,
            terminal,
        )
    };
    if events.is_empty() && !terminal {
        return false;
    }
    let mut changed = false;
    for event in events {
        changed |= handle_event(s, &doc_key, assistant_id, event);
    }
    if terminal {
        s.agent.active = None;
    }
    changed
}

fn handle_event(
    s: &mut AppState,
    doc_key: &PathBuf,
    assistant_id: u64,
    event: WorkerEvent,
) -> bool {
    match event {
        WorkerEvent::Text(text) => update_message(s, doc_key, assistant_id, |message| {
            if message.status == ReplyStatus::Streaming {
                message.text = text;
            }
        }),
        WorkerEvent::Done(text) => handle_done(s, doc_key, assistant_id, text),
        WorkerEvent::Failed { text, message } => {
            let display = edit::visible_reply_text(&text).to_owned();
            update_message(s, doc_key, assistant_id, |reply| {
                reply.text = display;
                reply.status = ReplyStatus::Error;
                reply.error = Some(message);
                reply.applied = None;
            })
        }
        WorkerEvent::Stopped(text) => {
            let display = edit::visible_reply_text(&text).to_owned();
            update_message(s, doc_key, assistant_id, |reply| {
                reply.text = display;
                reply.status = ReplyStatus::Stopped;
                reply.error = None;
                reply.applied = None;
            })
        }
    }
}

fn handle_done(s: &mut AppState, doc_key: &PathBuf, assistant_id: u64, raw: String) -> bool {
    if doc_key_for(s) != *doc_key {
        let display = edit::visible_reply_text(&raw).to_owned();
        let error = raw.contains("```folio").then(|| {
            "The document changed while the agent was replying, so the edit was not applied."
                .to_owned()
        });
        return update_message(s, doc_key, assistant_id, |reply| {
            reply.text = display;
            reply.status = if error.is_some() {
                ReplyStatus::Error
            } else {
                ReplyStatus::Done
            };
            reply.error = error;
            reply.applied = None;
        });
    }
    let field_names = crate::forms::fields(s)
        .into_iter()
        .map(|field| field.name)
        .collect::<Vec<_>>();
    match edit::parse_edit_response(&raw, &field_names) {
        Ok((display, edit)) => {
            let applied = match edit {
                Some(edit) => match apply_edit(s, edit) {
                    Ok(applied) => {
                        clear_undoable(s);
                        Some(Ok(applied))
                    }
                    Err(err) => Some(Err(err)),
                },
                None => None,
            };
            update_message(s, doc_key, assistant_id, |reply| {
                reply.text = display;
                match applied {
                    None => {
                        reply.status = ReplyStatus::Done;
                        reply.error = None;
                        reply.applied = None;
                    }
                    Some(Ok(applied)) => {
                        reply.status = ReplyStatus::Done;
                        reply.error = None;
                        reply.applied = Some(applied);
                    }
                    Some(Err(err)) => {
                        reply.status = ReplyStatus::Error;
                        reply.error = Some(format!("Couldn't apply the change: {err}"));
                        reply.applied = None;
                    }
                }
            })
        }
        Err(err) => {
            let display = edit::visible_reply_text(&raw).to_owned();
            update_message(s, doc_key, assistant_id, |reply| {
                reply.text = display;
                reply.status = ReplyStatus::Error;
                reply.error = Some(format!("Couldn't apply the change: {err}"));
                reply.applied = None;
            })
        }
    }
}

fn apply_edit(s: &mut AppState, edit: Edit) -> Result<Applied, String> {
    match edit {
        Edit::FormValues(values) => {
            let count = crate::forms::apply_values(s, &values)?;
            let label = match count {
                0 => "No fields changed".to_owned(),
                1 => "1 field filled".to_owned(),
                count => format!("{count} fields filled"),
            };
            Ok(Applied {
                kind: AppliedKind::FormValues,
                label,
                undone: false,
                undoable: true,
            })
        }
        Edit::MarkdownReplace(new_text) => {
            crate::markdown::replace_text(s, new_text);
            Ok(Applied {
                kind: AppliedKind::Markdown,
                label: "Markdown updated".to_owned(),
                undone: false,
                undoable: true,
            })
        }
    }
}

fn clear_undoable(s: &mut AppState) {
    for chat in s.agent.chats.values_mut() {
        for message in &mut chat.messages {
            if let Some(applied) = message.applied.as_mut() {
                applied.undoable = false;
            }
        }
    }
}

fn update_message(
    s: &mut AppState,
    doc_key: &PathBuf,
    id: u64,
    update: impl FnOnce(&mut Message),
) -> bool {
    let Some(chat) = s.agent.chats.get_mut(doc_key) else {
        return false;
    };
    let Some(message) = chat.messages.iter_mut().find(|message| message.id == id) else {
        return false;
    };
    update(message);
    true
}

fn undo_change(s: &mut AppState, doc_key: &PathBuf, message_id: u64) -> bool {
    if doc_key_for(s) != *doc_key {
        return false;
    }
    let Some(chat) = s.agent.chats.get(doc_key) else {
        return false;
    };
    let Some(message) = chat
        .messages
        .iter()
        .find(|message| message.id == message_id)
    else {
        return false;
    };
    let Some(applied) = message.applied.as_ref().filter(|applied| applied.undoable) else {
        return false;
    };
    match applied.kind {
        AppliedKind::FormValues => crate::forms::undo(s),
        AppliedKind::Markdown => crate::markdown::undo(s),
    }
    update_message(s, doc_key, message_id, |message| {
        if let Some(applied) = message.applied.as_mut() {
            applied.undone = true;
            applied.undoable = false;
        }
    })
}

fn draft_mut(s: &mut AppState) -> &mut TextEdit {
    let key = doc_key_for(s);
    &mut s.agent.chats.entry(key).or_default().draft
}

fn submit_composer(s: &mut AppState, _tx: &mut Tx) {
    let key = doc_key_for(s);
    let prompt = s
        .agent
        .chats
        .get(&key)
        .map(|chat| chat.draft.text.trim().to_owned())
        .unwrap_or_default();
    start_prompt(s, prompt);
}

#[derive(Clone, Copy)]
enum QuickAction {
    Summarise,
    Fill,
    FixGrammar,
}

impl QuickAction {
    fn prompt(self) -> &'static str {
        match self {
            QuickAction::Summarise => "Summarise this document.",
            QuickAction::Fill => "Fill this in with my details.",
            QuickAction::FixGrammar => "Fix the grammar in this document.",
        }
    }
}

fn run_quick(s: &mut AppState, action: QuickAction) {
    start_prompt(s, action.prompt().to_owned());
}

/// Command palette action: open the agent panel and send a prompt.
pub fn ask(s: &mut AppState, prompt: &str) {
    s.shell.agent_open = true;
    start_prompt(s, prompt.to_owned());
}

fn start_prompt(s: &mut AppState, prompt: String) {
    let prompt = prompt.trim().to_owned();
    if prompt.is_empty() || s.agent.active.is_some() || s.document.is_none() {
        return;
    }
    let Some(provider) = s.agent.effective_provider() else {
        return;
    };
    let Some(program) = s.agent.installed.program(provider).map(PathBuf::from) else {
        return;
    };
    s.agent.provider = provider;
    let key = doc_key_for(s);
    let history = s
        .agent
        .chats
        .get(&key)
        .map(|chat| chat.messages.clone())
        .unwrap_or_default();
    let payload = edit::build_prompt(s, &prompt, &history);
    let cwd = s
        .document
        .as_ref()
        .and_then(|doc| doc.path().parent().map(|parent| parent.to_path_buf()));

    let user_id = s.agent.next_id;
    s.agent.next_id += 1;
    let assistant_id = s.agent.next_id;
    s.agent.next_id += 1;
    {
        let chat = s.agent.chats.entry(key.clone()).or_default();
        chat.messages.push(Message {
            id: user_id,
            role: Role::User,
            text: prompt,
            status: ReplyStatus::Done,
            error: None,
            applied: None,
        });
        chat.messages.push(Message {
            id: assistant_id,
            role: Role::Assistant,
            text: String::new(),
            status: ReplyStatus::Streaming,
            error: None,
            applied: None,
        });
        chat.draft.clear();
    }

    let (tx, rx) = mpsc::channel();
    let worker_tx = tx.clone();
    let wake = s.agent.waker.clone();
    let spec = process::RunSpec {
        provider,
        program,
        prompt: payload,
        cwd,
    };
    match process::spawn_worker(spec, worker_tx, wake) {
        Ok(stop) => {
            s.agent.active = Some(ActiveRun {
                doc_key: key,
                assistant_id,
                rx,
                stop,
                _sender: tx,
            });
        }
        Err(err) => {
            update_message(s, &key, assistant_id, |message| {
                message.status = ReplyStatus::Error;
                message.error = Some(err);
            });
        }
    }
}

fn stop_run(s: &mut AppState) {
    let Some(active) = s.agent.active.take() else {
        return;
    };
    active.stop.cancel();
    update_message(s, &active.doc_key, active.assistant_id, |message| {
        if message.status == ReplyStatus::Streaming {
            let shown = edit::visible_reply_text(&message.text).to_owned();
            message.text = shown;
            message.status = ReplyStatus::Stopped;
        }
    });
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let t = tokens(s.theme.is_dark());
    let mut panel = col()
        .key("agent-panel")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(header_view(s, t));
    if !s.agent.installed.any() {
        panel = panel.child(not_installed_view(t));
    } else {
        let key = doc_key_for(s);
        let chat = s.agent.chats.get(&key);
        panel = panel.child(messages_view(s, chat, t));
        if s.document.is_some() {
            panel = panel.child(composer(s, chat, t));
        }
    }
    panel
}

fn header_view(s: &AppState, t: Tokens) -> El {
    let subtitle = match &s.document {
        Some(doc) => format!("Reading {}", doc.file().title),
        None => "No document open".to_owned(),
    };
    let mut header = row()
        .key("agent-header")
        .w_full()
        .pl(18.0)
        .pr(10.0)
        .pt(14.0)
        .pb(10.0)
        .gap(10.0)
        .items_center()
        .child(icon(&icons::SPARKLE, 18.0).color(t.accent))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text("Agent").font(TextStyle::new(14.0, 600.0).tracking(-0.01)).color(t.fg))
                .child(text(subtitle).font(TextStyle::new(11.0, 400.0)).color(t.muted).truncate()),
        );
    if let Some(provider) = s.agent.effective_provider() {
        header = header.child(provider_switch(s, provider, t));
    }
    header.child(
        crate::shared::ui::icon_button("agent-close", &icons::CLOSE, "Close agent", t)
            .on_press(|s: &mut AppState| s.shell.agent_open = false),
    )
}

fn provider_switch(s: &AppState, provider: Provider, t: Tokens) -> El {
    let both = s.agent.installed.both();
    let accessible = if both {
        format!(
            "Agent provider: {}. Switch to {}",
            provider.label(),
            provider.toggle().label()
        )
    } else {
        format!("Agent provider: {}", provider.label())
    };
    let label = if both {
        format!("{} ▾", provider.label())
    } else {
        provider.label().to_owned()
    };
    let mut pill = row()
        .key("agent-provider")
        .label(accessible)
        .h(24.0)
        .px(9.0)
        .center()
        .radius(12.0)
        .border(1.0, t.chip_edge)
        .child(text(label).font(TextStyle::new(11.5, 450.0)).color(t.muted));
    if both {
        pill = pill
            .role("button")
            .focusable(true)
            .cursor(Cursor::Pointer)
            .hover(t.hover)
            .on_press(|s: &mut AppState| {
                let installed = s.agent.installed.clone();
                if let Some(current) = s.agent.effective_provider() {
                    let next = current.toggle();
                    if installed.has(next) {
                        s.agent.provider = next;
                    }
                }
            });
    } else {
        pill = pill.role("status");
    }
    pill
}

fn messages_view(s: &AppState, chat: Option<&Chat>, t: Tokens) -> El {
    let mut list = col()
        .key("agent-message-list")
        .w_full()
        .gap(10.0)
        .px(12.0)
        .py(6.0);
    if chat.is_none_or(|chat| chat.messages.is_empty()) {
        let intro = match s.document.as_ref() {
            Some(doc) => {
                let provider = s
                    .agent
                    .effective_provider()
                    .map(Provider::label)
                    .unwrap_or("Claude");
                format!(
                    "Ask about this {}, or ask the agent to change it. It runs on your {provider} subscription.",
                    doc.kind().label()
                )
            }
            None => "Open a document to ask the agent about it.".to_owned(),
        };
        list = list.child(
            text(intro)
                .key("agent-intro")
                .w_full()
                .wrap()
                .font(TextStyle::new(12.5, 450.0).lh(18.0))
                .color(t.muted),
        );
    } else if let Some(chat) = chat {
        let provider = s.agent.effective_provider().unwrap_or_default();
        for message in &chat.messages {
            list = list.child(message_view(message, provider, t));
        }
    }
    col()
        .key("agent-messages")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::stick_bottom())
        .scroll_edge_fade(14.0)
        .child(list)
}

fn message_view(message: &Message, provider: Provider, t: Tokens) -> El {
    match message.role {
        Role::User => row()
            .key(format!("agent-msg-{}", message.id))
            .w_full()
            .justify_end()
            .child(
                row()
                    .w_fit()
                    .max_w(232.0)
                    .px(10.0)
                    .py(7.0)
                    .corners([14.0, 14.0, 4.0, 14.0])
                    .fill(t.bubble)
                    .child(
                        text(message.text.as_str())
                            .wrap()
                            .max_w_full()
                            .font(TextStyle::new(12.5, 450.0).lh(18.0))
                            .color(t.fg),
                    ),
            ),
        Role::Assistant => {
            let mut bubble = col()
                .key(format!("agent-msg-{}", message.id))
                .w_full()
                .gap(6.0);
            let shown = edit::visible_reply_text(&message.text).to_owned();
            if !shown.is_empty() {
                bubble = bubble.child(
                    text(shown)
                        .w_full()
                        .wrap()
                        .selectable(true)
                        .font(TextStyle::new(12.5, 450.0).lh(18.0))
                        .color(t.fg),
                );
            }
            match message.status {
                ReplyStatus::Streaming => {
                    let dots = row()
                        .key("agent-streaming-dots")
                        .gap(3.0)
                        .items_center()
                        .child(dot(t))
                        .child(dot(t))
                        .child(dot(t));
                    bubble = bubble.child(
                        row()
                            .key("agent-streaming")
                            .gap(6.0)
                            .items_center()
                            .child(dots)
                            .child(
                                text(format!("{} is replying…", provider.label()))
                                    .font(TextStyle::new(11.5, 450.0))
                                    .color(t.muted),
                            ),
                    );
                }
                ReplyStatus::Stopped => {
                    bubble = bubble.child(
                        row().key("agent-stopped").child(
                            text("Stopped.")
                                .font(TextStyle::new(11.5, 450.0))
                                .color(t.muted),
                        ),
                    );
                }
                ReplyStatus::Done | ReplyStatus::Error => {}
            }
            if let Some(error) = &message.error {
                bubble = bubble.child(error_box(error, t));
            }
            if let Some(applied) = &message.applied {
                bubble = bubble.child(applied_chip(message.id, applied, t));
            }
            bubble
        }
    }
}

fn dot(t: Tokens) -> El {
    el().size(5.0, 5.0).radius(2.5).fill(t.muted)
}

fn error_box(error: &str, t: Tokens) -> El {
    row()
        .key("agent-error")
        .role("status")
        .w_full()
        .gap(6.0)
        .items_start()
        .px(8.0)
        .py(6.0)
        .radius(7.0)
        .fill(t.hover)
        .border(1.0, t.line)
        .child(icon(&icons::CLOSE, 12.0).color(t.muted))
        .child(
            text(error.to_owned())
                .w_full()
                .wrap()
                .font(TextStyle::new(11.5, 450.0).lh(16.0))
                .color(t.fg),
        )
}

fn applied_chip(message_id: u64, applied: &Applied, t: Tokens) -> El {
    let mut chip = row()
        .key("agent-applied")
        .role("status")
        .w_full()
        .px(14.0)
        .py(12.0)
        .radius(16.0)
        .fill(t.well)
        .gap(8.0)
        .items_center()
        .child(
            el().size(16.0, 16.0)
                .radius(8.0)
                .center()
                .fill(t.accent_fill)
                .child(icon(&icons::CHECK, 14.0).color(Color::WHITE)),
        )
        .child(
            text(applied.label.as_str())
                .font(TextStyle::new(13.0, 600.0))
                .color(t.fg),
        );
    if applied.undoable {
        chip = chip.child(text("·").font(TextStyle::new(13.0, 400.0)).color(t.muted)).child(
            row()
                .key("agent-undo")
                .role("button")
                .label("Undo change")
                .focusable(true)
                .cursor(Cursor::Pointer)
                .h(18.0)
                .px(4.0)
                .center()
                .radius(5.0)
                .hover(t.hover)
                .on_press(move |s: &mut AppState| {
                    let key = doc_key_for(s);
                    undo_change(s, &key, message_id);
                })
                .child(
                    text("Undo")
                        .font(TextStyle::new(13.0, 600.0))
                        .color(t.accent),
                ),
        );
    } else if applied.undone {
        chip = chip.child(
            text("Undone")
                .font(TextStyle::new(11.5, 450.0))
                .color(t.muted),
        );
    }
    chip
}

fn composer(s: &AppState, chat: Option<&Chat>, t: Tokens) -> El {
    let draft = chat.map(|chat| &chat.draft).unwrap_or(&s.agent.empty_draft);
    let running = s.agent.active.is_some();
    let doc_label = s
        .document
        .as_ref()
        .map(|doc| doc.kind().label())
        .unwrap_or("document");
    let placeholder = if running {
        format!(
            "{} is replying…",
            s.agent.effective_provider().unwrap_or_default().label()
        )
    } else {
        format!("Ask about this {doc_label}…")
    };
    let input = text_input(draft, TextStyle::new(13.0, 400.0).lh(18.0))
        .key("agent-input")
        .label("Message the agent")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .h(28.0)
        .color(t.fg)
        .placeholder(placeholder, t.muted)
        .caret(t.accent, t.accent_soft)
        .on_edit(draft_mut)
        .on_submit(submit_composer);

    let mut actions = row()
        .key("agent-composer-row")
        .w_full()
        .items_center()
        .gap(6.0);
    let send: Option<El>;
    if running {
        send = Some(stop_button(t));
    } else {
        match s.document.as_ref().map(|doc| doc.kind()) {
            Some(DocumentKind::Pdf) => {
                actions = actions
                    .child(quick_chip(
                        "agent-quick-summarise",
                        "Summarise",
                        QuickAction::Summarise,
                        t,
                    ))
                    .child(quick_chip(
                        "agent-quick-fill",
                        "Fill this in",
                        QuickAction::Fill,
                        t,
                    ));
            }
            Some(DocumentKind::Markdown) | Some(DocumentKind::PlainText) => {
                actions = actions
                    .child(quick_chip(
                        "agent-quick-summarise",
                        "Summarise",
                        QuickAction::Summarise,
                        t,
                    ))
                    .child(quick_chip(
                        "agent-quick-grammar",
                        "Fix grammar",
                        QuickAction::FixGrammar,
                        t,
                    ));
            }
            None => {}
        }
        let can_run = s.document.is_some();
        let mut run = el()
            .key("agent-run")
            .role("button")
            .label("Run agent")
            .focusable(true)
            .cursor(if can_run {
                Cursor::Pointer
            } else {
                Cursor::Default
            })
            .size(28.0, 28.0)
            .center()
            .radius(14.0)
            .fill(t.accent_fill)
            .hover(if can_run { t.accent_fill.alpha(0.88) } else { t.accent_fill })
            .on_press(|s: &mut AppState, tx: &mut Tx| submit_composer(s, tx))
            .child(icon(&icons::ARROW_UP, 14.0).color(Color::WHITE));
        if !can_run {
            run = run.disabled(true);
        }
        send = Some(run);
    }

    let field = row()
        .key("agent-field")
        .w_full()
        .pl(14.0)
        .pr(6.0)
        .py(6.0)
        .gap(8.0)
        .items_center()
        .radius(20.0)
        .fill(t.page.alpha(0.7))
        .border(1.0, t.chip_edge)
        .child(input)
        .children(send);
    col()
        .key("agent-composer")
        .padding(12.0)
        .gap(8.0)
        .child(actions)
        .child(field)
}

fn stop_button(t: Tokens) -> El {
    row()
        .key("agent-stop")
        .role("button")
        .label("Stop agent")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(28.0)
        .px(10.0)
        .center()
        .radius(14.0)
        .gap(5.0)
        .fill(t.fg)
        .hover(t.fg.alpha(0.86))
        .on_press(|s: &mut AppState| stop_run(s))
        .child(el().size(8.0, 8.0).radius(2.0).fill(t.page))
        .child(text("Stop").font(TextStyle::new(11.5, 500.0)).color(t.page))
}

fn quick_chip(key: &'static str, label: &'static str, action: QuickAction, t: Tokens) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(30.0)
        .px(12.0)
        .center()
        .radius(15.0)
        .border(1.0, t.chip_edge)
        .hover(t.hover)
        .on_press(move |s: &mut AppState| run_quick(s, action))
        .child(text(label).font(TextStyle::new(12.0, 400.0)).color(t.fg))
}

fn not_installed_view(t: Tokens) -> El {
    col()
        .key("agent-not-installed")
        .role("status")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(14.0)
        .pt(10.0)
        .gap(10.0)
        .child(icon(&icons::SPARKLE, 20.0).color(t.muted))
        .child(text("No agent tool found").font(TextStyle::new(13.0, 600.0)).color(t.fg))
        .child(
            text("Folio uses the Claude or Codex command-line tool already installed on your Mac and your existing subscription. No API keys needed.")
                .w_full()
                .wrap()
                .font(TextStyle::new(12.0, 450.0).lh(17.0))
                .color(t.muted),
        )
        .child(
            text("Install either one, then reopen Folio:")
                .w_full()
                .wrap()
                .font(TextStyle::new(11.5, 450.0))
                .color(t.muted),
        )
        .child(install_hint(
            "Claude Code",
            "agent-install-claude",
            "npm install -g\n@anthropic-ai/claude-code",
            t,
        ))
        .child(install_hint("Codex", "agent-install-codex", "npm install -g @openai/codex", t))
        .child(
            text("Folio looks for claude and codex on your login-shell PATH.")
                .w_full()
                .wrap()
                .font(TextStyle::new(11.0, 450.0).lh(15.5))
                .color(t.muted),
        )
}

fn install_hint(name: &'static str, key: &'static str, command: &'static str, t: Tokens) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(text(name).font(TextStyle::new(11.5, 500.0)).color(t.fg))
        .child(
            text(command)
                .key(key)
                .w_full()
                .wrap()
                .px(8.0)
                .py(6.0)
                .radius(7.0)
                .fill(t.page)
                .border(1.0, t.line)
                .font(typography::MONO)
                .color(t.fg),
        )
}

#[cfg(test)]
mod tests;

// --- Snapshot scenes: idle, streaming, applied-with-Undo, not-installed and error, light/dark ---

fn scene_installed_both() -> Installed {
    Installed {
        claude: Some(PathBuf::from("/opt/homebrew/bin/claude")),
        codex: Some(PathBuf::from("/opt/homebrew/bin/codex")),
    }
}

fn scene_installed_claude() -> Installed {
    Installed {
        claude: Some(PathBuf::from("/opt/homebrew/bin/claude")),
        codex: None,
    }
}

fn scene_base(s: &mut AppState, dark: bool, installed: Installed) {
    s.layout = Layout::Floating;
    s.theme = if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    s.shell.appearance = Some(crate::shell::Appearance::from_theme(s.theme));
    s.shell.settings_open = false;
    s.shell.agent_open = true;
    s.shell.notice = None;
    let path = crate::shared::fixture("Folio intake form.pdf");
    if let Some(doc) = crate::shared::OpenDocument::from_path(&path) {
        crate::shell::present_document(s, doc, false);
    }
    s.agent = AgentState {
        provider: Provider::Claude,
        installed,
        chats: HashMap::new(),
        active: None,
        waker: None,
        next_id: 10,
        empty_draft: TextEdit::new(""),
    };
}

fn scene_push_pair(s: &mut AppState, user: &str, assistant: &str, status: ReplyStatus) -> u64 {
    let key = doc_key_for(s);
    let chat = s.agent.chats.entry(key).or_default();
    chat.messages.push(Message {
        id: 1,
        role: Role::User,
        text: user.to_owned(),
        status: ReplyStatus::Done,
        error: None,
        applied: None,
    });
    chat.messages.push(Message {
        id: 2,
        role: Role::Assistant,
        text: assistant.to_owned(),
        status,
        error: None,
        applied: None,
    });
    2
}

fn fake_active(doc_key: PathBuf, assistant_id: u64) -> ActiveRun {
    let (tx, rx) = mpsc::channel();
    ActiveRun {
        doc_key,
        assistant_id,
        rx,
        stop: Arc::new(StopControl::new()),
        _sender: tx,
    }
}

fn scene_idle(s: &mut AppState, dark: bool) {
    scene_base(s, dark, scene_installed_both());
}

fn scene_streaming(s: &mut AppState, dark: bool) {
    scene_base(s, dark, scene_installed_both());
    let assistant_id = scene_push_pair(
        s,
        "Fill this in with my details",
        "I found the contractor fields. Filling in your name, email and IRD number now",
        ReplyStatus::Streaming,
    );
    let key = doc_key_for(s);
    s.agent.active = Some(fake_active(key, assistant_id));
}

fn scene_applied(s: &mut AppState, dark: bool) {
    scene_base(s, dark, scene_installed_both());
    let samples = [
        "Aroha Patel",
        "aroha@example.com",
        "049-123-456",
        "3 Feb 2027",
        "$160 / hour",
    ];
    let values = crate::forms::fields(s)
        .into_iter()
        .take(samples.len())
        .zip(samples)
        .map(|(field, value)| (field.name, value.to_owned()))
        .collect::<Vec<_>>();
    let count = crate::forms::apply_values(s, &values).unwrap_or(0);
    let label = match count {
        1 => "1 field filled".to_owned(),
        count if count > 0 => format!("{count} fields filled"),
        _ => "Form updated".to_owned(),
    };
    let assistant_id = scene_push_pair(
        s,
        "Fill this in with my details",
        "Filled in the contractor details. Check the IRD number before you sign.",
        ReplyStatus::Done,
    );
    if let Some(chat) = s.agent.chats.get_mut(&doc_key_for(s))
        && let Some(message) = chat
            .messages
            .iter_mut()
            .find(|message| message.id == assistant_id)
    {
        message.applied = Some(Applied {
            kind: AppliedKind::FormValues,
            label,
            undone: false,
            undoable: true,
        });
    }
}

fn scene_not_installed(s: &mut AppState, dark: bool) {
    scene_base(s, dark, Installed::default());
}

fn scene_error(s: &mut AppState, dark: bool) {
    scene_base(s, dark, scene_installed_claude());
    let assistant_id = scene_push_pair(s, "Summarise this document", "", ReplyStatus::Error);
    if let Some(chat) = s.agent.chats.get_mut(&doc_key_for(s))
        && let Some(message) = chat
            .messages
            .iter_mut()
            .find(|message| message.id == assistant_id)
    {
        message.error = Some(
            "Claude exited with status 1: Not signed in. Run claude in Terminal to sign in, then try again."
                .to_owned(),
        );
    }
}

pub fn scene_idle_light(s: &mut AppState) {
    scene_idle(s, false);
}
pub fn scene_idle_dark(s: &mut AppState) {
    scene_idle(s, true);
}
pub fn scene_streaming_light(s: &mut AppState) {
    scene_streaming(s, false);
}
pub fn scene_streaming_dark(s: &mut AppState) {
    scene_streaming(s, true);
}
pub fn scene_applied_light(s: &mut AppState) {
    scene_applied(s, false);
}
pub fn scene_applied_dark(s: &mut AppState) {
    scene_applied(s, true);
}
pub fn scene_not_installed_light(s: &mut AppState) {
    scene_not_installed(s, false);
}
pub fn scene_not_installed_dark(s: &mut AppState) {
    scene_not_installed(s, true);
}
pub fn scene_error_light(s: &mut AppState) {
    scene_error(s, false);
}
pub fn scene_error_dark(s: &mut AppState) {
    scene_error(s, true);
}
