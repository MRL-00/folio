//! Small shared shell controls built on the design tokens.

use rune::{Color, Cursor, El, Icon, TextStyle, el, icon, row, text};

use super::Tokens;

/// A round 32pt icon button, as in the design's toolbar and panel headers.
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
        .size(32.0, 32.0)
        .center()
        .radius(16.0)
        .hover(t.hover)
        .press(t.line)
        .motion(rune::tok::motion::SNAPPY)
        .child(icon(glyph, 16.0).color(ink))
}

/// A round 32pt button with an 18pt icon in the text colour, for the titlebar's icon group.
pub fn chrome_button(
    key: impl Into<String>,
    glyph: &'static Icon,
    label: impl Into<String>,
    t: Tokens,
) -> El {
    el()
        .key(key.into())
        .role("button")
        .label(label)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .no_window_drag()
        .size(32.0, 32.0)
        .center()
        .radius(16.0)
        .hover(t.hover)
        .press(t.line)
        .motion(rune::tok::motion::SNAPPY)
        .child(icon(glyph, 18.0).color(t.fg))
}

/// The design's glass capsule: the titlebar icon group and the floating toolbar.
pub fn glass_capsule(key: impl Into<String>, pad: f32, t: Tokens) -> El {
    row()
        .key(key.into())
        .padding(pad)
        .gap(2.0)
        .items_center()
        .radius(99.0)
        .system_material(rune::SystemMaterial::Glass)
        .backdrop_blur(24.0)
        .fill(t.glass)
        .border(1.0, t.glass_border)
}

/// A 36pt icon-and-label capsule button from the design's floating toolbar.
pub fn tool_button(
    key: impl Into<String>,
    glyph: &'static Icon,
    label: impl Into<String>,
    active: bool,
    t: Tokens,
) -> El {
    let label: String = label.into();
    let ink = if active { t.accent } else { t.fg };
    row()
        .key(key.into())
        .role("button")
        .label(label.clone())
        .checked(active)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .no_window_drag()
        .h(36.0)
        .pl(11.0)
        .pr(14.0)
        .radius(18.0)
        .center_y()
        .gap(6.0)
        .fill(if active { t.accent_soft } else { Color::TRANSPARENT })
        .hover(if active { Color::TRANSPARENT } else { t.hover })
        .press(t.line)
        .motion(rune::tok::motion::SNAPPY)
        .child(icon(glyph, 16.0).color(ink))
        .child(
            text(label.as_str())
                .font(TextStyle::new(13.0, if active { 600.0 } else { 500.0 }))
                .color(ink),
        )
}

/// A one-point hairline divider for the floating bar.
pub fn bar_divider(t: Tokens) -> El {
    el().w(1.0).h(18.0).mx(4.0).fill(t.line).a11y_hidden()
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
