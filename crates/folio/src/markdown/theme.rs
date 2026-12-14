//! Folio's rune-kit theme and Markdown typography, adapted from the shared design tokens.

use rune::{Color, TextStyle};
use rune_kit::syntax::SyntaxTheme;
use rune_kit::{Kit, MarkdownStyle, Palette, Radius, TextRole, Type};

use crate::shared::Tokens;

/// A rune-kit theme carrying Folio's light/dark colours, type scale and radii.
pub(crate) fn kit(t: Tokens, dark: bool) -> Kit {
    let base = Kit::neutral(dark);
    let ui = TextStyle::new(13.0, 450.0).lh(20.0);
    let mono = TextStyle::new(12.0, 450.0).mono().lh(19.0);
    Kit {
        dark,
        c: Palette {
            page: t.bg,
            bg_base: t.page,
            bg_deep: t.bg,
            layer_01: t.bg,
            layer_02: t.hover,
            layer_03: t.line,
            layer_04: t.muted,
            bg_inverse: t.fg,
            bg_contrast: t.fg,
            bg_button_neutral: t.page,
            bg_icon_button_contrast: t.fg,
            bg_accent: t.accent,
            submit_fg: t.accent_fg,
            submit_icon: t.accent_fg,
            text_base: t.fg,
            text_muted: t.muted,
            text_faint: t.muted.alpha(0.78),
            text_inverse: t.page,
            text_contrast: t.page,
            text_accent: t.accent,
            icon_base: t.fg,
            icon_muted: t.muted,
            icon_faint: t.muted.alpha(0.7),
            icon_inverse: t.page,
            icon_contrast: t.page,
            icon_accent: t.accent,
            border_muted: t.line,
            border_base: t.line,
            border_strong: t.muted.alpha(0.45),
            border_focus: t.accent,
            hover: t.hover,
            pressed: t.line,
            scrim: t.scrim,
            surface_base: t.hover,
            surface_weak: t.hover,
            surface_hover: t.hover,
            surface_raised: t.page,
            surface_raised_base: t.page,
            surface_raised_hover: t.hover,
            surface_float: t.fg,
            surface_disabled: t.hover,
            border_weak: t.line,
            border_hover: t.line,
            border_active: t.accent,
            border_disabled: t.line,
            text_strong: t.fg,
            text_weak: t.muted,
            text_invert_strong: t.page,
            icon_weaker: t.muted,
            std_border: t.line,
            std_icon: t.muted,
            std_icon_invert: t.page,
            std_icon_strong: t.fg,
            std_text: t.fg,
            ..base.c
        },
        ty: Type {
            ui,
            ui_medium: TextStyle { weight: 500.0, ..ui },
            ui_compact: ui.lh(17.0),
            mono,
            ..base.ty
        },
        radius: Radius { xs: 3.0, sm: 5.0, md: 6.0, lg: 8.0, xl: 10.0 },
        roles: base.roles.with(TextRole::Link, t.accent),
        ..base
    }
}

/// Notion-clean Markdown typography built on `k` and the mockup's tokens.
pub(crate) fn markdown_style(t: Tokens, dark: bool, text_width: f32) -> MarkdownStyle {
    let k = kit(t, dark);
    let body = TextStyle::new(13.5, 450.0).lh(22.0);
    let h1 = TextStyle::new(24.0, 600.0).lh(30.0).tracking(-0.01);
    let h2 = TextStyle::new(16.0, 600.0).lh(22.0);
    let h3 = TextStyle::new(14.0, 600.0).lh(20.0);
    let h4 = TextStyle::new(13.5, 600.0).lh(20.0);
    let mono = TextStyle::new(12.0, 450.0).mono().lh(19.0);
    let table_font = TextStyle::new(12.5, 450.0).lh(19.0);
    let diagram_font = TextStyle::new(12.0, 450.0).lh(17.0);
    let checkbox_border = t.muted.alpha(0.55);

    MarkdownStyle::from_kit(&k)
        .text(t.fg)
        .muted(t.muted)
        .link(t.accent)
        .link_hover(t.accent)
        .link_underline(t.accent.alpha(0.45))
        .inline_code_bg(t.hover)
        .inline_code_text(t.fg)
        .inline_code_pad(4.0)
        .code_block(t.bg, t.line)
        .code_block_text(t.fg)
        .plain_code_text(t.fg)
        .code_block_padding(14.0, 12.0)
        .code_block_radius(6.0)
        .code_block_font(mono)
        .body_font(body)
        .heading_color(t.fg)
        .heading_font(1, h1)
        .heading_font(2, h2)
        .heading_font(3, h3)
        .heading_font(4, h4)
        .heading_margin(1, 0.0, 10.0)
        .heading_margin(2, 22.0, 8.0)
        .heading_margin(3, 18.0, 6.0)
        .heading_margin(4, 16.0, 4.0)
        .paragraph_margin(0.0, 10.0)
        .image_margin(14.0, 16.0)
        .table_margin(14.0, 18.0)
        .code_margin(14.0, 18.0)
        .list(24.0, 4.0)
        .list_markers_outside(true)
        .list_nested_indent(18.0, 24.0)
        .quote(t.line, 2.0, 14.0, t.muted)
        .rule(t.line)
        .table(t.line, t.bg)
        .table_outline(Some(t.line))
        .table_rules(t.line)
        .table_column_rules(None)
        .table_row_hover(Some(t.hover))
        .table_header_text(t.fg)
        .table_header_fill(t.bg)
        .table_header_rule(t.line)
        .table_header_weight(600.0)
        .table_header_pad(10.0, 7.0)
        .table_cell_padding(10.0, 7.0)
        .table_font(table_font)
        .table_min_column(96.0)
        .table_tabular_figures(true)
        .table_full_width(true)
        .task_checkbox(13.0, 4.0, 3.0, None, t.accent, t.accent_fg, Color::TRANSPARENT, checkbox_border)
        .diagram_surface(t.bg, t.line, t.hover)
        .diagram(t.page, t.muted.alpha(0.28), t.muted)
        .diagram_note(t.bg, t.line)
        .diagram_font(diagram_font)
        .diagram_max_width((text_width - 8.0).max(220.0))
        .diagram_min_scale(0.55)
        .text_width(text_width)
        .prose_width(text_width)
        .prose_center(false)
        .syntax_theme(SyntaxTheme::from_kit(&k))
        .syntax_highlight(true)
        .selection(t.accent_soft)
        .highlight_bg(t.accent_soft)
        .highlight_fg(None)
        .highlight_ring(Some((t.accent.alpha(0.55), 1.0)))
        .highlight_current_bg(t.accent_soft)
        .highlight_current_ring(Some((t.accent, 1.0)))
        .math_scale(2.0)
}
