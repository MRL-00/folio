use std::ops::Range;

use rune::{Color, El, Key, KeyEvent, TextEdit, Tx, row};
use rune_kit::{Case, FindBar, Markdown, search::Fold};

use super::{AppState, MarkdownMode, MarkdownState, Tokens, theme};

pub(super) const HEIGHT: f32 = 46.0;
pub(super) type Match = Vec<Range<usize>>;

#[derive(Default)]
pub(super) struct Find {
    pub open: bool,
    query: TextEdit,
    current: usize,
}

impl Find {
    pub fn color(&self, index: usize, t: Tokens) -> Color {
        if index == self.current { t.accent.alpha(0.42) } else { t.accent_soft }
    }
}

pub(super) fn matches(md: &MarkdownState) -> Vec<Match> {
    if !md.find.open || md.find.query.text.is_empty() {
        return Vec::new();
    }
    let query = &md.find.query.text;
    let fold = Fold::default();
    if md.mode == MarkdownMode::Edit || md.language != "markdown" {
        fold.find(&md.content, query).into_iter().map(|range| vec![range]).collect()
    } else {
        Markdown::find(&md.content, query, Case::Folded(fold))
    }
}

fn navigate(md: &mut MarkdownState, step: isize, tx: &mut Tx) {
    let hits = matches(md);
    if hits.is_empty() {
        md.find.current = 0;
        return;
    }
    let index = (md.find.current as isize + step).rem_euclid(hits.len() as isize) as usize;
    md.find.current = index;
    if md.mode != MarkdownMode::Edit && md.language == "markdown" {
        tx.scroll_key_to(format!("md-hit-{index}-0"), 64.0);
    }
    if md.mode != MarkdownMode::Read
        && let Some(range) = hits[index].first()
        && let Some(y) = md.edit_layout.y_for_byte(range.start)
    {
        tx.scroll_to_y("markdown-editor/scroll-scroll-area/scroll", (y - 64.0).max(0.0));
    }
}

fn step(s: &mut AppState, forward: bool, tx: &mut Tx) {
    navigate(&mut s.markdown, if forward { 1 } else { -1 }, tx);
}

fn close(s: &mut AppState, tx: &mut Tx) {
    s.markdown.find = Find::default();
    if s.markdown.mode == MarkdownMode::Read {
        tx.blur();
    } else {
        tx.focus_in("markdown-editor", "input", true);
    }
}

pub(super) fn on_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.is_command('f') {
        if s.markdown.mode == MarkdownMode::Read && s.markdown.language != "markdown" {
            super::switch_mode(s, MarkdownMode::Split, tx);
        }
        s.markdown.find.open = true;
        tx.focus("md-find", true);
    } else if !s.markdown.find.open {
        return false;
    } else if ev.is_command('g') {
        step(s, !ev.mods.shift, tx);
    } else if ev.key == Key::Escape {
        close(s, tx);
    } else {
        return false;
    }
    true
}

pub(super) fn bar(s: &AppState, total: usize, t: Tokens) -> El {
    let find = &s.markdown.find;
    let bar = FindBar::new(&find.query)
        .placeholder("Find in document")
        .matches(Some(find.current), total)
        .on_edit(|s: &mut AppState| &mut s.markdown.find.query)
        .on_change(|s: &mut AppState, tx| {
            s.markdown.find.current = 0;
            navigate(&mut s.markdown, 0, tx);
        })
        .on_step(step)
        .on_close(close)
        .build(&theme::kit(t, s.theme.is_dark()))
        .key("md-find");
    row().w_full().h(HEIGHT).items_center().justify_center().child(bar)
}
