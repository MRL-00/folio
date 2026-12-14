//! Agent panel (Part 5). Phase 0 renders the panel chrome; Part 5 runs `claude -p` or
//! `codex exec`, streams replies and applies changes with one-step Undo.

use rune::{Color, Cursor, Cx, El, TextStyle, col, el, icon, row, text};

use crate::shared::{AppState, DocumentKind, icons, tokens};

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

pub struct AgentState {
    pub provider: Provider,
}

impl Default for AgentState {
    fn default() -> Self {
        Self { provider: Provider::Claude }
    }
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let t = tokens(s.theme.is_dark());
    let dark = s.theme.is_dark();
    let doc_label = s.document.as_ref().map(|d| d.kind().label()).unwrap_or("document");
    let is_pdf = matches!(s.document.as_ref().map(|d| d.kind()), Some(DocumentKind::Pdf));
    let sample_ask = if is_pdf { "Fill this in with my details" } else { "Tighten the intro and add a features list" };
    let placeholder = format!(
        "Ask about this {doc_label}, or ask the agent to change it. It runs on your {} subscription.",
        s.agent.provider.label()
    );

    let provider = doc_button(
        "agent-provider",
        s.agent.provider.label(),
        &format!("Agent provider: {}", s.agent.provider.label()),
        t,
    )
    .on_press(|s: &mut AppState| s.agent.provider = s.agent.provider.toggle());

    let header = row()
        .key("agent-header")
        .w_full()
        .px(12.0)
        .pt(10.0)
        .pb(6.0)
        .gap(6.0)
        .items_center()
        .child(icon(&icons::SPARKLE, 14.0).color(t.muted))
        .child(text("Agent").font(TextStyle::new(13.0, 500.0)).color(t.fg))
        .child(el().grow(1.0))
        .child(provider)
        .child(
            crate::shared::ui::icon_button("agent-close", &icons::CLOSE, "Close agent", t)
                .on_press(|s: &mut AppState| s.shell.agent_open = false),
        );

    let messages = col()
        .key("agent-messages")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(10.0)
        .px(12.0)
        .py(6.0)
        .child(
            row().w_full().justify_end().child(
                row()
                    .key("agent-user-bubble")
                    .w_fit()
                    .max_w(232.0)
                    .px(10.0)
                    .py(7.0)
                    .radius(12.0)
                    .fill(t.accent)
                    .child(
                        text(sample_ask)
                            .wrap()
                            .max_w_full()
                            .font(TextStyle::new(12.5, 450.0).lh(18.0))
                            .color(t.accent_fg),
                    ),
            ),
        )
        .child(
            col()
                .key("agent-reply")
                .w_full()
                .gap(6.0)
                .child(
                    text("Agent panel stub. Part 5 runs Claude Code or Codex on this document and streams the reply here.")
                        .w_full()
                        .wrap()
                        .font(TextStyle::new(12.5, 450.0).lh(18.0))
                        .color(t.fg),
                )
                .child(
                    row()
                        .key("agent-ready")
                        .w_fit()
                        .px(8.0)
                        .py(4.0)
                        .radius(7.0)
                        .gap(6.0)
                        .items_center()
                        .fill(t.accent_soft)
                        .child(icon(&icons::CHECK, 12.0).color(t.accent))
                        .child(text("Ready for Part 5").font(TextStyle::new(11.5, 500.0)).color(t.accent)),
                ),
        );

    let composer = col()
        .key("agent-composer")
        .mx(10.0)
        .mt(8.0)
        .mb(10.0)
        .px(10.0)
        .pt(8.0)
        .pb(6.0)
        .radius(12.0)
        .fill(t.page)
        .border(1.0, t.line)
        .child(
            text(placeholder)
                .key("agent-composer-placeholder")
                .w_full()
                .wrap()
                .font(TextStyle::new(12.5, 450.0).lh(17.5))
                .color(t.muted),
        )
        .child(
            row()
                .w_full()
                .mt(6.0)
                .items_center()
                .gap(6.0)
                .child(crate::shared::ui::chip("Summarise", t))
                .child(el().grow(1.0))
                .child(
                    el()
                        .key("agent-run")
                        .role("button")
                        .label("Run agent")
                        .focusable(true)
                        .cursor(Cursor::Pointer)
                        .size(24.0, 24.0)
                        .center()
                        .radius(12.0)
                        .fill(t.fg)
                        .hover(t.fg.alpha(0.86))
                        .on_press(|_: &mut AppState| {})
                        .child(icon(&icons::ARROW_UP, 12.0).color(if dark { Color::BLACK } else { Color::WHITE })),
                ),
        );

    col()
        .key("agent-panel")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(header)
        .child(messages)
        .child(composer)
}

fn doc_button(key: &'static str, label: &str, accessible: &str, t: crate::shared::Tokens) -> El {
    row()
        .key(key)
        .role("button")
        .label(accessible)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(22.0)
        .px(7.0)
        .center()
        .radius(99.0)
        .border(1.0, t.line)
        .hover(t.hover)
        .child(text(label).font(TextStyle::new(11.0, 450.0)).color(t.muted))
}
