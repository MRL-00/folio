//! Small shared shell controls built on the design tokens.

use rune::{Color, Cursor, El, Icon, TextStyle, el, icon, row, text};

use super::Tokens;

/// A square 26pt icon button in the mockup's toolbar style.
pub fn icon_button(
    key: impl Into<String>,
    glyph: &'static Icon,
    label: impl Into<String>,
    t: Tokens,
) -> El {
    icon_button_colored(key, glyph, label, t.muted, t)
}

pub fn icon_button_colored(
    key: impl Into<String>,
    glyph: &'static Icon,
    label: impl Into<String>,
    ink: Color,
    t: Tokens,
) -> El {
    el()
        .key(key.into())
        .role("button")
        .label(label)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .no_window_drag()
        .size(26.0, 26.0)
        .center()
        .radius(7.0)
        .hover(t.hover)
        .press(t.line)
        .motion(rune::tok::motion::SNAPPY)
        .child(icon(glyph, 14.0).color(ink))
}

/// A 26pt icon-and-text toolbar button (the mockup's `.ib`).
pub fn tool_button(
    key: impl Into<String>,
    glyph: &'static Icon,
    label: impl Into<String>,
    active: bool,
    t: Tokens,
) -> El {
    let label: String = label.into();
    let inactive_ink = if t.bg.r < 0.5 { t.fg.alpha(0.86) } else { t.muted };
    let ink = if active { t.accent } else { inactive_ink };
    row()
        .key(key.into())
        .role("button")
        .label(label.clone())
        .checked(active)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .no_window_drag()
        .h(26.0)
        .px(6.0)
        .radius(7.0)
        .center_y()
        .gap(5.0)
        .fill(if active { t.accent_soft } else { Color::TRANSPARENT })
        .hover(if active { Color::TRANSPARENT } else { t.hover })
        .press(t.line)
        .motion(rune::tok::motion::SNAPPY)
        .child(icon(glyph, 14.0).color(ink))
        .child(text(label.as_str()).font(TextStyle::new(12.0, 500.0)).color(ink))
}

/// A one-point hairline divider for the floating bar.
pub fn bar_divider(t: Tokens) -> El {
    el().w(1.0).h(16.0).mx(4.0).fill(t.line).a11y_hidden()
}

/// A small keyboard-key badge.
pub fn kbd(label: impl Into<String>, t: Tokens) -> El {
    let label: String = label.into();
    row()
        .key(format!("kbd-{label}"))
        .h(18.0)
        .px(6.0)
        .center()
        .radius(5.0)
        .border(1.0, t.line)
        .child(text(label.as_str()).font(TextStyle::new(10.5, 500.0)).color(t.muted))
}

/// A subtle rounded chip.
pub fn chip(label: impl Into<String>, t: Tokens) -> El {
    let label: String = label.into();
    row()
        .h(22.0)
        .px(8.0)
        .center()
        .radius(99.0)
        .border(1.0, t.line)
        .child(text(label.as_str()).font(TextStyle::new(11.0, 500.0)).color(t.muted))
}
