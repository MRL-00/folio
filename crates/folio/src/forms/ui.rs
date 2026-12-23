//! Views for the form overlay, toolbar, signature pad and placeholder test page.

use rune::{
    Align, Color, Cursor, Cx, Drag, El, Family, Icon, LineCap, Phase, ScrollSpec, Shape, TextStyle, canvas,
    col, edit_access, el, icon, row, text, text_input,
};

use crate::shared::tokens::typography;
use crate::shared::ui::{icon_button, tool_button};
use crate::shared::{AppState, OpenDocument, Tokens, icons, tokens};

use super::model::{FieldKind, Rect, SignatureKind};
use super::{
    DragKind, Inner, PAD_H, PAD_W, PadMode, Tool, choose_saved_signature, close_pad,
    delete_free_text, drag_free_text, drag_to, end_drag, export_dialog, finish_free_text,
    inner_mut, inner_view, photo_dialog, place_free_text, place_signature, remove_signature,
    save_as_dialog, save_drawn_signature, save_in_place, save_photo_signature,
    save_typed_signature, select_option, start_drag, toggle_checkbox,
};

const SCRIPT_FAMILY: &str = "Snell Roundhand, Bradley Hand, Apple Chancery, Noteworthy";

const PAPER_INK: Color = Color {
    r: 0.12,
    g: 0.12,
    b: 0.12,
    a: 1.0,
};

const PAPER_MUTED: Color = Color {
    r: 0.48,
    g: 0.48,
    b: 0.46,
    a: 1.0,
};

const PAPER_BORDER: Color = Color {
    r: 0.62,
    g: 0.62,
    b: 0.60,
    a: 0.85,
};

pub static SAVE_ICON: Icon = Icon {
    name: "folio-save",
    view: 16.0,
    body: r#"<path d="M2.5 2.5H10.8L13.5 5.2V13.5H2.5V2.5Z" stroke="currentColor" stroke-linejoin="round"/><path d="M5 2.5V6H10V2.5M5 13.5V9.5H11V13.5" stroke="currentColor" stroke-linejoin="round"/>"#,
};

pub static SAVE_AS_ICON: Icon = Icon {
    name: "folio-save-as",
    view: 16.0,
    body: r#"<path d="M2.5 2.5H9.5L12.5 5.5V9M2.5 2.5V13.5H7" stroke="currentColor" stroke-linejoin="round"/><path d="M9.5 2.5V5.5H12.5M11.5 9.5V14M9.25 11.75H13.75" stroke="currentColor" stroke-linecap="round"/>"#,
};

pub static EXPORT_ICON: Icon = Icon {
    name: "folio-export",
    view: 16.0,
    body: r#"<path d="M8 2V10M5 5L8 2L11 5" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/><path d="M2.5 9.5V13.5H13.5V9.5" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static SIGN_ICON: Icon = Icon {
    name: "folio-sign",
    view: 16.0,
    body: r#"<path d="M2 12.5C3.2 10.2 4.4 10.2 5.5 12C6.7 9.5 7.6 4.8 9.3 4.8C10.4 4.8 10.2 7.2 9.4 8.8C10.5 8.1 11.7 8.3 12 9.3C12.6 8.6 13.3 8.8 14 9.8M2.5 14H13.5" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static GRIP_ICON: Icon = Icon {
    name: "folio-grip",
    view: 16.0,
    body: r#"<path d="M6 4V4.01M10 4V4.01M6 8V8.01M10 8V8.01M6 12V12.01M10 12V12.01" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>"#,
};

pub static CHEVRON_ICON: Icon = Icon {
    name: "folio-chevron-down",
    view: 16.0,
    body: r#"<path d="M4 6L8 10L12 6" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

fn page_paper_tokens() -> Tokens {
    tokens(false)
}

/// Text and Sign for the floating bar, plus Save while there is something to save. Save As and
/// Export stay in the top-right share menu.
pub fn tools(s: &AppState) -> El {
    let t = tokens(s.theme.is_dark());
    let text_active = s.forms.tool == Tool::Text;
    let sign_active = s.forms.pad_open || s.forms.placing_signature.is_some();
    row()
        .key("forms-tools")
        .gap(2.0)
        .items_center()
        .child(
            tool_button("forms-add-text", &icons::TEXT, "Add Text", text_active, t)
                .help("Add free text: click anywhere on the page")
                .on_press(super::add_text),
        )
        .child(
            tool_button("forms-sign", &icons::SIGN, "Sign", sign_active, t)
                .help("Draw or type a signature, or reuse a saved one")
                .on_press(super::toggle_signature),
        )
        .children(inner_view(s).has_unsaved_edits().then(|| {
            tool_button("forms-save", &SAVE_ICON, "Save", false, t)
                .help("Save in place (⌘S)")
                .on_press(save_pressed)
        }))
}

fn save_pressed(s: &mut AppState) {
    if let Err(err) = save_in_place(s) {
        s.forms.notice = Some(err);
    }
}

/// Opens the native Save / Save As / Export menu under the element keyed `anchor`.
pub fn share_menu(tx: &mut rune::Tx, anchor: &str) {
    let menu = rune::PopupMenu::new()
        .item(rune::PopupItem::new("save", "Save").key_equivalent("mod+s".parse().unwrap()))
        .item(rune::PopupItem::new("save-as", "Save As…").key_equivalent("mod+shift+s".parse().unwrap()))
        .separator()
        .item(rune::PopupItem::new("export", "Export Flattened Copy…").key_equivalent("mod+shift+e".parse().unwrap()));
    tx.popup_menu(menu, anchor.to_string(), |s: &mut AppState, picked, tx| match picked {
        Some("save") => save_pressed(s),
        Some("save-as") => save_as_dialog(s, tx),
        Some("export") => export_dialog(s, tx),
        _ => {}
    });
}

pub fn toolbar(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let t = tokens(s.theme.is_dark());
    let text_active = s.forms.tool == Tool::Text;
    let sign_active = s.forms.pad_open || s.forms.placing_signature.is_some();
    row()
        .key("forms-toolbar")
        .gap(2.0)
        .items_center()
        .child(
            tool_button("forms-add-text", &icons::TEXT, "Add Text", text_active, t)
                .help("Add free text: click anywhere on the page")
                .on_press(super::add_text),
        )
        .child(
            tool_button("forms-sign", &icons::SIGN, "Sign", sign_active, t)
                .help("Draw or type a signature, or reuse a saved one")
                .on_press(super::toggle_signature),
        )
        .child(
            icon_button("forms-save", &SAVE_ICON, "Save", t)
                .help("Save in place (⌘S)")
                .on_press(save_pressed),
        )
        .child(
            icon_button("forms-save-as", &SAVE_AS_ICON, "Save As", t)
                .help("Save a copy (⇧⌘S)")
                .on_press(|s: &mut AppState, tx: &mut rune::Tx| save_as_dialog(s, tx)),
        )
        .child(
            icon_button("forms-export", &EXPORT_ICON, "Export flattened copy", t)
                .help("Export a flattened copy with no fields (⇧⌘E)")
                .on_press(|s: &mut AppState, tx: &mut rune::Tx| export_dialog(s, tx)),
        )
}

fn view_rect(rect: Rect, scale: f32) -> (f32, f32, f32, f32) {
    (
        rect.x * scale,
        rect.y * scale,
        rect.w * scale,
        rect.h * scale,
    )
}

/// The overlay Part 2 stacks over each rendered page. Coordinates are page points with a
/// top-left origin; `scale` converts PDF points to view points.
pub fn page_overlay(
    state: &AppState,
    page_index: usize,
    page_size_pt: (f32, f32),
    scale: f32,
) -> Option<El> {
    if !matches!(state.document, Some(OpenDocument::Pdf(_))) || scale <= 0.0 {
        return None;
    }
    let paper = page_paper_tokens();
    let (page_w, page_h) = page_size_pt;
    let view_w = page_w * scale;
    let view_h = page_h * scale;
    let inner = inner_view(state);

    let mut root = el()
        .key(format!("forms-overlay-{page_index}"))
        .absolute(0.0, 0.0)
        .size(view_w, view_h);

    // Clicking the page away from a selected text or signature finishes with it.
    if state.forms.selected_free_text.is_some() || state.forms.selected_placement.is_some() {
        root = root.on_background_press(|s: &mut AppState, tx: &mut rune::Tx| {
            finish_free_text(s);
            s.forms.selected_placement = None;
            tx.blur();
        });
    }

    // Dropdown dismiss layer sits below the fields and popup.
    if state.forms.open_dropdown.is_some() {
        root = root.child(
            el().key("forms-dropdown-scrim")
                .absolute(0.0, 0.0)
                .size(view_w, view_h)
                .on_press(|s: &mut AppState| s.forms.open_dropdown = None),
        );
    }

    for (field_index, field) in inner.fields.iter().enumerate() {
        if field.page != page_index {
            continue;
        }
        match field.kind {
            FieldKind::Text => {
                let Some(rect) = field.widgets.first().copied() else {
                    continue;
                };
                let (x, y, w, h) = view_rect(rect, scale);
                let font_size = (rect.h * 0.46 * scale).clamp(9.5, 18.0);
                let input = text_input(&field.edit, TextStyle::new(font_size, 450.0))
                    .key(format!("field-{}", field.name))
                    .label(field.label.clone())
                    .single_line()
                    .align_y(Align::Center)
                    .absolute(x, y)
                    .size(w, h)
                    .px((5.0 * scale).max(3.0))
                    .radius(3.0)
                    .fill(Color::WHITE.alpha(0.88))
                    .border(1.0, paper.accent.alpha(0.45))
                    .hover_fill(Color::WHITE)
                    .focus_border(paper.accent)
                    .color(PAPER_INK)
                    .caret(paper.accent, paper.accent_soft)
                    .selection_color(paper.accent_soft)
                    .on_input_press(|s: &mut AppState, _press, _tx| {
                        s.forms.selected_placement = None;
                        finish_free_text(s);
                        s.forms.open_dropdown = None;
                        false
                    })
                    .on_edit(edit_access(move |s: &mut AppState| {
                        let inner = inner_mut(s);
                        &mut inner.fields[field_index].edit
                    }));
                root = root.child(input);
            }
            FieldKind::Checkbox => {
                let Some(rect) = field.widgets.first().copied() else {
                    continue;
                };
                let (x, y, w, h) = view_rect(rect, scale);
                let hit = w.max(h).max(16.0);
                let cx = x + w / 2.0;
                let cy = y + h / 2.0;
                let on = field.value == "true";
                let label = field.label.clone();
                let box_el = el()
                    .key(format!("field-{}", field.name))
                    .role("checkbox")
                    .label(label.clone())
                    .checked(on)
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .absolute(cx - hit / 2.0, cy - hit / 2.0)
                    .size(hit, hit)
                    .radius(4.0)
                    .center()
                    .fill(if on { paper.accent } else { Color::WHITE })
                    .border(1.5, if on { paper.accent } else { PAPER_BORDER })
                    .hover(if on {
                        paper.accent.alpha(0.9)
                    } else {
                        paper.hover
                    })
                    .on_press(move |s: &mut AppState| {
                        s.forms.selected_placement = None;
                        finish_free_text(s);
                        toggle_checkbox(s, field_index);
                    })
                    .children(on.then(|| icon(&icons::CHECK, hit * 0.68).color(Color::WHITE)));
                root = root.child(box_el);
            }
            FieldKind::Radio => {
                for (option_index, rect) in field.widgets.iter().enumerate() {
                    let Some(option) = field.options.get(option_index) else {
                        continue;
                    };
                    let (x, y, w, h) = view_rect(*rect, scale);
                    let hit = w.max(h).max(16.0);
                    let cx = x + w / 2.0;
                    let cy = y + h / 2.0;
                    let checked = field.value == *option;
                    let chosen = option.clone();
                    let label = format!("{}: {}", field.label, option);
                    let dot = el()
                        .key(format!("field-{}-{option_index}", field.name))
                        .role("radio")
                        .label(label)
                        .checked(checked)
                        .focusable(true)
                        .cursor(Cursor::Pointer)
                        .absolute(cx - hit / 2.0, cy - hit / 2.0)
                        .size(hit, hit)
                        .radius(hit / 2.0)
                        .center()
                        .fill(Color::WHITE)
                        .border(1.5, if checked { paper.accent } else { PAPER_BORDER })
                        .hover(paper.hover)
                        .on_press(move |s: &mut AppState| {
                            s.forms.selected_placement = None;
                            finish_free_text(s);
                            select_option(s, field_index, chosen.clone());
                        })
                        .children(checked.then(|| {
                            el().size(hit * 0.44, hit * 0.44)
                                .radius(hit * 0.22)
                                .fill(paper.accent)
                        }));
                    root = root.child(dot);
                }
            }
            FieldKind::Dropdown => {
                let Some(rect) = field.widgets.first().copied() else {
                    continue;
                };
                let (x, y, w, h) = view_rect(rect, scale);
                let open = state.forms.open_dropdown.as_deref() == Some(field.name.as_str());
                let shown = if field.value.trim().is_empty() {
                    "Select…".to_owned()
                } else {
                    field.value.clone()
                };
                let name = field.name.clone();
                let button = row()
                    .key(format!("field-{}", field.name))
                    .role("combobox")
                    .label(field.label.clone())
                    .a11y_value(field.value.clone())
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .absolute(x, y)
                    .size(w, h)
                    .px((5.0 * scale).max(3.0))
                    .items_center()
                    .radius(3.0)
                    .fill(Color::WHITE.alpha(0.9))
                    .border(
                        1.0,
                        if open {
                            paper.accent
                        } else {
                            paper.accent.alpha(0.45)
                        },
                    )
                    .hover_fill(Color::WHITE)
                    .on_press(move |s: &mut AppState| {
                        s.forms.selected_placement = None;
                        finish_free_text(s);
                        if s.forms.open_dropdown.as_deref() == Some(name.as_str()) {
                            s.forms.open_dropdown = None;
                        } else {
                            s.forms.open_dropdown = Some(name.clone());
                        }
                    })
                    .child(
                        text(shown)
                            .font(TextStyle::new(
                                (rect.h * 0.46 * scale).clamp(9.5, 18.0),
                                450.0,
                            ))
                            .color(if field.value.trim().is_empty() {
                                PAPER_MUTED
                            } else {
                                PAPER_INK
                            })
                            .grow(1.0)
                            .truncate(),
                    )
                    .child(icon(&CHEVRON_ICON, 12.0 * scale.max(0.9)).color(PAPER_MUTED));
                root = root.child(button);

                if open {
                    let popup_w = w.max(150.0 * scale);
                    let item_h = (24.0 * scale).max(22.0);
                    let mut menu = col()
                        .key(format!("dropdown-menu-{}", field.name))
                        .role("listbox")
                        .label(field.label.clone())
                        .absolute(x, y + h + 2.0)
                        .w(popup_w)
                        .padding(4.0)
                        .gap(1.0)
                        .radius(7.0)
                        .fill(paper.page)
                        .border(1.0, paper.line)
                        .shadow(8.0, 20.0, paper.pill_shadow)
                        .paint_order(30);
                    let options = if field.options.is_empty() {
                        vec![field.value.clone()]
                    } else {
                        field.options.clone()
                    };
                    for option in options {
                        let selected = option == field.value;
                        let chosen = option.clone();
                        menu = menu.child(
                            row()
                                .key(format!("dropdown-option-{}", option))
                                .role("option")
                                .label(option.clone())
                                .checked(selected)
                                .focusable(true)
                                .cursor(Cursor::Pointer)
                                .w_full()
                                .h(item_h)
                                .px(6.0)
                                .items_center()
                                .radius(5.0)
                                .fill(if selected {
                                    paper.accent_soft
                                } else {
                                    Color::TRANSPARENT
                                })
                                .hover(paper.hover)
                                .on_press(move |s: &mut AppState| {
                                    s.forms.selected_placement = None;
                                    finish_free_text(s);
                                    select_option(s, field_index, chosen.clone());
                                    s.forms.open_dropdown = None;
                                })
                                .child(
                                    text(option)
                                        .font(TextStyle::new(
                                            (rect.h * 0.44 * scale).clamp(10.0, 15.0),
                                            450.0,
                                        ))
                                        .color(PAPER_INK)
                                        .truncate(),
                                ),
                        );
                    }
                    root = root.child(menu);
                }
            }
        }
    }

    // Free text anywhere on the page.
    for free in inner.free_texts.iter().filter(|f| f.page == page_index) {
        let id = free.id;
        let text_len = free.edit.text.chars().count() as f32;
        let width_pt = (text_len * free.size * 0.58 + 34.0)
            .max(150.0)
            .min((page_w - free.x - 8.0).max(90.0));
        let x = free.x * scale;
        let y = free.y * scale;
        let w = width_pt * scale;
        let h = free.height() * scale;
        let selected = state.forms.selected_free_text == Some(id);
        let style = TextStyle::new(free.size * scale, 450.0);
        let origin = [free.x, free.y];
        if !selected {
            root = root.child(
                row()
                    .key(format!("free-text-{id}"))
                    .role("button")
                    .label(format!("Edit text: {}", free.edit.text))
                    .focusable(true)
                    .help("Drag to move, click to edit")
                    .cursor(Cursor::Grab)
                    .absolute(x, y)
                    .h(h)
                    .px(4.0 * scale)
                    .items_center()
                    .radius(4.0)
                    .border(1.0, Color::TRANSPARENT)
                    .hover_border(paper.accent.alpha(0.55))
                    .on_drag(move |s: &mut AppState, d: &mut Drag, tx: &mut rune::Tx| {
                        let moved = d.dx.hypot(d.dy) >= 3.0;
                        match d.phase {
                            Phase::Down => d.set_data_xy(origin),
                            _ if d.cancelled() => drag_free_text(s, id, d.data_xy(), [0.0; 2]),
                            Phase::Up if !moved => {
                                finish_free_text(s);
                                s.forms.selected_placement = None;
                                s.forms.selected_free_text = Some(id);
                                tx.focus(format!("free-text-input-{id}"), false);
                            }
                            _ => drag_free_text(s, id, d.data_xy(), [d.dx / scale, d.dy / scale]),
                        }
                    })
                    .child(text(free.edit.text.as_str()).font(style).color(PAPER_INK)),
            );
            continue;
        }
        let input = text_input(&free.edit, style)
            .key(format!("free-text-input-{id}"))
            .label("Free text")
            .single_line()
            .align_y(Align::Center)
            .placeholder("Type anything…", PAPER_MUTED.alpha(0.65))
            .absolute(x, y)
            .size(w, h)
            .px(4.0 * scale)
            .radius(4.0)
            .fill(Color::WHITE.alpha(0.86))
            .border(1.25, paper.accent)
            .hover_fill(Color::WHITE)
            .focus_border(paper.accent)
            .color(PAPER_INK)
            .caret(paper.accent, paper.accent_soft)
            .selection_color(paper.accent_soft)
            .on_submit(|s: &mut AppState, tx: &mut rune::Tx| {
                finish_free_text(s);
                tx.blur();
            })
            .on_input_change(|_s: &mut AppState, _tx: &mut rune::Tx| {})
            .on_edit(edit_access(move |s: &mut AppState| {
                let inner = inner_mut(s);
                &mut inner
                    .free_texts
                    .iter_mut()
                    .find(|item| item.id == id)
                    .expect("free text exists while its key is mounted")
                    .edit
            }));
        root = root.child(input);
        // The input takes drags to select words, so moving while editing needs its own handle.
        let grip_x = if x >= 24.0 { x - 22.0 } else { x + w + 14.0 };
        root = root
            .child(
                row()
                    .key(format!("free-text-move-{id}"))
                    .role("button")
                    .label("Move text")
                    .help("Drag to move")
                    .cursor(Cursor::Grab)
                    .absolute(grip_x, y)
                    .size(18.0, h)
                    .center()
                    .radius(4.0)
                    .fill(paper.accent)
                    .paint_order(25)
                    .on_drag(move |s: &mut AppState, d: &mut Drag, _tx: &mut rune::Tx| {
                        if d.phase == Phase::Down {
                            d.set_data_xy(origin);
                        }
                        let delta = if d.cancelled() { [0.0; 2] } else { [d.dx / scale, d.dy / scale] };
                        drag_free_text(s, id, d.data_xy(), delta);
                    })
                    .child(icon(&GRIP_ICON, 14.0).color(Color::WHITE)),
            )
            .child(
                el().key(format!("free-text-delete-{id}"))
                    .role("button")
                    .label("Delete free text")
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .absolute(x + w - 10.0, y - 10.0)
                    .size(20.0, 20.0)
                    .center()
                    .radius(10.0)
                    .fill(paper.page)
                    .border(1.0, paper.line)
                    .hover(paper.hover)
                    .paint_order(25)
                    .on_press(move |s: &mut AppState| delete_free_text(s, id))
                    .child(icon(&icons::CLOSE, 11.0).color(paper.fg)),
            );
    }

    // Signatures placed on the page.
    for placement in inner.placements.iter().filter(|p| p.page == page_index) {
        let id = placement.id;
        let selected = state.forms.selected_placement == Some(id);
        let x = placement.x * scale;
        let y = placement.y * scale;
        let w = placement.w * scale;
        let h = placement.h * scale;
        let mut body = el()
            .key(format!("placement-{id}"))
            .role("button")
            .label(format!("Signature {}", placement.signature.name))
            .focusable(true)
            .cursor(Cursor::Pointer)
            .absolute(x, y)
            .size(w, h)
            .border(
                if selected { 1.5 } else { 1.0 },
                if selected {
                    paper.accent
                } else {
                    Color::TRANSPARENT
                },
            )
            .hover_border(paper.accent.alpha(0.55));
        match &placement.signature.kind {
            SignatureKind::Drawn { strokes, .. } => {
                let shape = drawn_shape(strokes, w, h, PAPER_INK);
                body = body.child(canvas(shape).size(w, h));
            }
            SignatureKind::Typed { text: value, .. } => {
                let size = (h * 0.74).clamp(12.0, 72.0);
                let style = TextStyle::new(size, 500.0).family(Family::Named(SCRIPT_FAMILY));
                body = body.child(
                    text(value)
                        .font(style)
                        .color(PAPER_INK)
                        .max_w_full()
                        .truncate(),
                );
            }
            SignatureKind::Photo(image) => {
                body = body.child(el().size(w, h).pixels(&image.pixels));
            }
        }
        let page_w = page_w;
        let page_h = page_h;
        body =
            body.on_drag(
                move |s: &mut AppState, d: &mut Drag, _tx: &mut rune::Tx| match d.phase {
                    Phase::Down => start_drag(s, id, DragKind::Move, page_w, page_h),
                    Phase::Move => drag_to(s, d.dx, d.dy, scale),
                    Phase::Up => {
                        drag_to(s, d.dx, d.dy, scale);
                        end_drag(s, d.cancelled());
                    }
                },
            );
        if selected {
            let handle = el()
                .key(format!("placement-resize-{id}"))
                .role("button")
                .label("Resize signature")
                .focusable(true)
                .cursor(Cursor::ResizeNwse)
                .absolute(w - 7.0, h - 7.0)
                .size(14.0, 14.0)
                .radius(4.0)
                .fill(Color::WHITE)
                .border(1.5, paper.accent)
                .hover(paper.accent_soft)
                .on_drag(
                    move |s: &mut AppState, d: &mut Drag, _tx: &mut rune::Tx| match d.phase {
                        Phase::Down => start_drag(s, id, DragKind::Resize, page_w, page_h),
                        Phase::Move => drag_to(s, d.dx, d.dy, scale),
                        Phase::Up => {
                            drag_to(s, d.dx, d.dy, scale);
                            end_drag(s, d.cancelled());
                        }
                    },
                );
            body = body.child(handle);
        }
        root = root.child(body);
        if selected {
            root = root.child(
                el().key(format!("placement-delete-{id}"))
                    .role("button")
                    .label("Remove signature")
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .absolute(x + w - 12.0, y - 12.0)
                    .size(22.0, 22.0)
                    .center()
                    .radius(11.0)
                    .fill(paper.page)
                    .border(1.0, paper.line)
                    .hover(paper.hover)
                    .paint_order(26)
                    .on_press(move |s: &mut AppState| {
                        let still_have = {
                            let inner = inner_mut(s);
                            inner.placements.retain(|p| p.id != id);
                            !inner.placements.is_empty()
                        };
                        if s.forms.selected_placement == Some(id) {
                            s.forms.selected_placement = None;
                        }
                        s.forms.signed = still_have;
                    })
                    .child(icon(&icons::CLOSE, 12.0).color(paper.fg)),
            );
        }
    }

    // Placement layers for the Text and Sign tools.
    if state.forms.tool == Tool::Text {
        root = root.child(
            el().key(format!("forms-text-layer-{page_index}"))
                .absolute(0.0, 0.0)
                .size(view_w, view_h)
                .cursor(Cursor::Crosshair)
                .paint_order(40)
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    let Some(point) = tx.press_point() else {
                        return;
                    };
                    let id = place_free_text(s, page_index, point.x / scale, point.y / scale);
                    tx.focus(format!("free-text-input-{id}"), false);
                }),
        );
    }
    if state.forms.placing_signature.is_some() {
        root = root.child(
            el().key(format!("forms-sign-layer-{page_index}"))
                .absolute(0.0, 0.0)
                .size(view_w, view_h)
                .cursor(Cursor::Crosshair)
                .paint_order(41)
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    let Some(point) = tx.press_point() else {
                        return;
                    };
                    place_signature(s, page_index, point.x / scale, point.y / scale);
                }),
        );
    }

    Some(root)
}

/// The signature pad, placement hint and status messages. They belong to the window because a
/// page's own overlay is only on screen while that page is.
pub fn window_overlay(s: &AppState) -> Option<El> {
    if !matches!(s.document, Some(OpenDocument::Pdf(_))) {
        return None;
    }
    let t = tokens(s.theme.is_dark());
    if s.forms.pad_open {
        return Some(
            el().key("signature-pad-scrim")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .fill(t.scrim)
                .center()
                .child(signature_pad(s, &inner_view(s), t)),
        );
    }
    let placing = s.forms.placing_signature.is_some();
    let message = if placing {
        "Click the page to place your signature · Esc to cancel"
    } else {
        s.forms.notice.as_deref()?
    };
    Some(
        row()
            .key("forms-notice-wrap")
            .pin(Some(0.0), Some(52.0), Some(0.0), None)
            .justify_center()
            .child(
                row()
                    .key("forms-notice")
                    .role("status")
                    .label(message)
                    .max_w(520.0)
                    .h(34.0)
                    .pl(14.0)
                    .pr(if placing { 14.0 } else { 4.0 })
                    .gap(8.0)
                    .items_center()
                    .radius(99.0)
                    .fill(t.page)
                    .border(1.0, t.line)
                    .shadow(8.0, 24.0, t.pill_shadow)
                    .child(text(message).font(TextStyle::new(12.0, 450.0)).color(t.fg).truncate())
                    .children((!placing).then(|| {
                        icon_button("forms-notice-close", &icons::CLOSE, "Dismiss", t)
                            .on_press(|s: &mut AppState| s.forms.notice = None)
                    })),
            ),
    )
}

fn drawn_shape(strokes: &[Vec<[f32; 2]>], w: f32, h: f32, color: Color) -> Shape {
    let mut shape = Shape::new();
    let stroke_w = (w * 0.016).clamp(1.2, 3.2);
    for stroke in strokes {
        let points: Vec<[f32; 2]> = stroke.iter().map(|[x, y]| [x * w, y * h]).collect();
        match points.as_slice() {
            [] => {}
            [p] => {
                shape = shape.line(*p, *p, stroke_w, LineCap::Round, color);
            }
            _ => {
                shape = shape.stroke(points, stroke_w, color);
            }
        }
    }
    shape
}

fn signature_pad(s: &AppState, inner: &Inner, t: Tokens) -> El {
    let mut panel = col()
        .key("signature-pad-panel")
        .role("dialog")
        .label("Add signature")
        .modal(true, close_pad)
        .w(PAD_W + 32.0)
        .padding(16.0)
        .gap(12.0)
        .radius(14.0)
        .fill(t.page)
        .border(1.0, t.line)
        .shadow(16.0, 36.0, t.pill_shadow);

    let header = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .child(icon(&SIGN_ICON, 16.0).color(t.ink))
        .child(
            text("Add signature")
                .font(typography::TITLE)
                .color(t.fg)
                .grow(1.0),
        )
        .child(
            icon_button(
                "signature-pad-close",
                &icons::CLOSE,
                "Close signature pad",
                t,
            )
            .on_press(close_pad),
        );
    panel = panel.child(header);

    let segment =
        |key: &'static str, label: &'static str, selected: bool, t: Tokens, mode: PadMode| {
            let seg = row()
                .key(key)
                .role("segment")
                .label(label)
                .checked(selected)
                .focusable(true)
                .cursor(Cursor::Pointer)
                .grow(1.0)
                .h(26.0)
                .center()
                .radius(6.0)
                .fill(if selected { t.page } else { Color::TRANSPARENT })
                .hover(if selected {
                    Color::TRANSPARENT
                } else {
                    t.hover
                })
                .on_press(move |s: &mut AppState| {
                    s.forms.pad_mode = mode;
                    s.forms.notice = None;
                })
                .child(
                    text(label)
                        .font(TextStyle::new(12.0, 500.0))
                        .color(if selected { t.fg } else { t.muted }),
                );
            if selected {
                seg.shadow(1.0, 3.0, t.pill_shadow.alpha(0.35))
            } else {
                seg
            }
        };
    panel = panel.child(
        row()
            .key("signature-pad-tabs")
            .w_full()
            .padding(2.0)
            .gap(2.0)
            .radius(9.0)
            .fill(t.track)
            .child(segment(
                "signature-tab-draw",
                "Draw",
                s.forms.pad_mode == PadMode::Draw,
                t,
                PadMode::Draw,
            ))
            .child(segment(
                "signature-tab-type",
                "Type",
                s.forms.pad_mode == PadMode::Type,
                t,
                PadMode::Type,
            ))
            .child(segment(
                "signature-tab-photo",
                "Photo",
                s.forms.pad_mode == PadMode::Photo,
                t,
                PadMode::Photo,
            )),
    );

    match s.forms.pad_mode {
        PadMode::Draw => {
            let shape = {
                let mut shape = Shape::new();
                let ink = Color {
                    r: 0.11,
                    g: 0.11,
                    b: 0.12,
                    a: 1.0,
                };
                for stroke in &s.forms.pad_strokes {
                    let points: Vec<[f32; 2]> =
                        stroke.iter().map(|[x, y]| [x * PAD_W, y * PAD_H]).collect();
                    match points.as_slice() {
                        [] => {}
                        [p] => shape = shape.line(*p, *p, 2.6, LineCap::Round, ink),
                        _ => shape = shape.stroke(points, 2.6, ink),
                    }
                }
                shape
            };
            let empty = s.forms.pad_strokes.is_empty();
            let pad = canvas(shape)
                .key("signature-pad")
                .role("textbox")
                .label("Signature drawing area")
                .size(PAD_W, PAD_H)
                .radius(10.0)
                .fill(Color::WHITE)
                .border(
                    1.0,
                    Color {
                        r: 0.82,
                        g: 0.82,
                        b: 0.80,
                        a: 1.0,
                    },
                )
                .cursor(Cursor::Crosshair)
                .center()
                .children(empty.then(|| {
                    text("Draw your signature here")
                        .font(TextStyle::new(12.0, 450.0))
                        .color(PAPER_MUTED)
                }))
                .on_drag(|s: &mut AppState, d: &mut Drag, _tx: &mut rune::Tx| {
                    let point = [(d.x / PAD_W).clamp(0.0, 1.0), (d.y / PAD_H).clamp(0.0, 1.0)];
                    match d.phase {
                        Phase::Down => {
                            s.forms.pad_strokes.push(vec![point]);
                        }
                        Phase::Move | Phase::Up => {
                            if let Some(stroke) = s.forms.pad_strokes.last_mut() {
                                if stroke.last().copied() != Some(point) {
                                    stroke.push(point);
                                }
                            }
                        }
                    }
                });
            let actions = row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    text("Clear")
                        .key("signature-clear")
                        .role("button")
                        .label("Clear signature")
                        .focusable(true)
                        .cursor(Cursor::Pointer)
                        .px(8.0)
                        .h(28.0)
                        .radius(7.0)
                        .hover(t.hover)
                        .color(t.muted)
                        .font(TextStyle::new(12.0, 500.0))
                        .on_press(|s: &mut AppState| s.forms.pad_strokes.clear()),
                )
                .child(el().grow(1.0))
                .child(
                    row()
                        .key("signature-use")
                        .role("button")
                        .label("Save and use drawn signature")
                        .focusable(true)
                        .cursor(Cursor::Pointer)
                        .h(28.0)
                        .px(12.0)
                        .center()
                        .radius(7.0)
                        .fill(if s.forms.pad_strokes.is_empty() {
                            t.accent.alpha(0.4)
                        } else {
                            t.accent
                        })
                        .hover(t.accent.alpha(0.88))
                        .on_press(|s: &mut AppState| save_drawn_signature(s))
                        .child(
                            text("Save & use")
                                .font(TextStyle::new(12.0, 500.0))
                                .color(t.accent_fg),
                        ),
                );
            panel = panel.child(pad).child(actions);
        }
        PadMode::Type => {
            let field = text_input(
                &s.forms.pad_typed,
                TextStyle::new(18.0, 500.0).family(Family::Named(SCRIPT_FAMILY)),
            )
            .key("signature-typed")
            .label("Type your signature")
            .single_line()
            .align_y(Align::Center)
            .placeholder("Type your name", t.muted)
            .w_full()
            .h(40.0)
            .px(10.0)
            .radius(8.0)
            .fill(t.field)
            .border(1.0, t.line)
            .focus_border(t.accent)
            .color(t.fg)
            .caret(t.accent, t.accent_soft)
            .on_edit(|s: &mut AppState| &mut s.forms.pad_typed)
            .on_submit(|s: &mut AppState, _tx: &mut rune::Tx| save_typed_signature(s));
            let preview_text = {
                let value = s.forms.pad_typed.text.trim();
                if value.is_empty() {
                    text("Your signature preview")
                        .font(TextStyle::new(15.0, 450.0))
                        .color(t.muted)
                } else {
                    text(value)
                        .font(TextStyle::new(32.0, 500.0).family(Family::Named(SCRIPT_FAMILY)))
                        .color(Color {
                            r: 0.11,
                            g: 0.11,
                            b: 0.12,
                            a: 1.0,
                        })
                }
            };
            let preview = el()
                .key("signature-type-preview")
                .w_full()
                .h(78.0)
                .center()
                .radius(10.0)
                .fill(Color::WHITE)
                .border(
                    1.0,
                    Color {
                        r: 0.82,
                        g: 0.82,
                        b: 0.80,
                        a: 1.0,
                    },
                )
                .child(preview_text);
            let actions = row().w_full().items_center().child(el().grow(1.0)).child(
                row()
                    .key("signature-use-typed")
                    .role("button")
                    .label("Use typed signature")
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .h(28.0)
                    .px(12.0)
                    .center()
                    .radius(7.0)
                    .fill(t.accent_fill)
                    .hover(t.accent.alpha(0.88))
                    .on_press(|s: &mut AppState| save_typed_signature(s))
                    .child(
                        text("Use signature")
                            .font(TextStyle::new(12.0, 500.0))
                            .color(t.accent_fg),
                    ),
            );
            panel = panel.child(field).child(preview).child(actions);
        }
        PadMode::Photo => {
            let button = |key: &'static str, label: &'static str, primary: bool| {
                row()
                    .key(key)
                    .role("button")
                    .label(label)
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .h(28.0)
                    .px(12.0)
                    .center()
                    .radius(7.0)
                    .fill(if primary { t.accent_fill } else { Color::TRANSPARENT })
                    .hover(if primary { t.accent.alpha(0.88) } else { t.hover })
                    .child(
                        text(label)
                            .font(TextStyle::new(12.0, 500.0))
                            .color(if primary { t.accent_fg } else { t.fg }),
                    )
            };
            let photo = s.forms.pad_photo.as_ref();
            let content = match photo {
                Some(image) => {
                    let w = (PAD_W - 32.0).min((PAD_H - 24.0) * image.aspect());
                    el().key("signature-photo")
                        .role("image")
                        .label("Signature from photo")
                        .size(w, w / image.aspect())
                        .pixels(&image.pixels)
                }
                None => text("Sign plain white paper in dark ink and take a photo. Folio removes the paper and keeps the ink.")
                    .font(TextStyle::new(12.0, 450.0))
                    .color(PAPER_MUTED)
                    .wrap()
                    .max_w(280.0),
            };
            let preview = el()
                .key("signature-photo-preview")
                .size(PAD_W, PAD_H)
                .center()
                .radius(10.0)
                .fill(Color::WHITE)
                .border(1.0, PAPER_BORDER)
                .child(content);
            let choose = if photo.is_some() { "Choose another…" } else { "Choose photo…" };
            let actions = row()
                .w_full()
                .items_center()
                .child(el().grow(1.0))
                .gap(8.0)
                .child(
                    button("signature-choose-photo", choose, photo.is_none())
                        .on_press(|_: &mut AppState, tx: &mut rune::Tx| photo_dialog(tx)),
                )
                .children(photo.is_some().then(|| {
                    button("signature-use-photo", "Save & use", true).on_press(save_photo_signature)
                }));
            panel = panel.child(preview).child(actions);
        }
    }

    if let Some(notice) = &s.forms.notice {
        panel = panel.child(
            text(notice.as_str())
                .key("signature-pad-notice")
                .role("status")
                .wrap()
                .font(TextStyle::new(12.0, 450.0))
                .color(t.fg),
        );
    }

    if !inner.signatures.is_empty() {
        let saved_list: Vec<El> = inner
            .signatures
            .iter()
            .rev()
            .map(|signature| {
                let id = signature.id.clone();
                let preview = match &signature.kind {
                    SignatureKind::Drawn { strokes, aspect } => {
                        let w = 64.0;
                        let h = (w / aspect).clamp(18.0, 34.0);
                        canvas(drawn_shape(
                            strokes,
                            w,
                            h,
                            Color {
                                r: 0.11,
                                g: 0.11,
                                b: 0.12,
                                a: 1.0,
                            },
                        ))
                        .size(w, h)
                    }
                    SignatureKind::Typed { text: value, .. } => {
                        row().w(64.0).h(28.0).center().child(
                            text(value)
                                .font(
                                    TextStyle::new(15.0, 500.0)
                                        .family(Family::Named(SCRIPT_FAMILY)),
                                )
                                .color(Color {
                                    r: 0.11,
                                    g: 0.11,
                                    b: 0.12,
                                    a: 1.0,
                                })
                                .truncate(),
                        )
                    }
                    SignatureKind::Photo(image) => {
                        let w = 64.0_f32.min(28.0 * image.aspect());
                        el().size(w, w / image.aspect()).pixels(&image.pixels)
                    }
                };
                let remove_id = id.clone();
                let choose = row()
                    .key(format!("saved-signature-{}", signature.id))
                    .role("button")
                    .label(format!("Use saved signature {}", signature.name))
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .grow(1.0)
                    .min_w(0.0)
                    .h(44.0)
                    .px(6.0)
                    .gap(8.0)
                    .items_center()
                    .radius(8.0)
                    .fill(t.field)
                    .border(1.0, t.line)
                    .hover(t.hover)
                    .on_press(move |s: &mut AppState| choose_saved_signature(s, &id))
                    .child(
                        row()
                            .w(74.0)
                            .h(32.0)
                            .center()
                            .radius(6.0)
                            .fill(Color::WHITE)
                            .border(
                                1.0,
                                Color {
                                    r: 0.86,
                                    g: 0.86,
                                    b: 0.84,
                                    a: 1.0,
                                },
                            )
                            .child(preview),
                    )
                    .child(
                        text(signature.name.as_str())
                            .font(TextStyle::new(12.0, 450.0))
                            .color(t.fg)
                            .grow(1.0)
                            .truncate(),
                    );
                row().w_full().gap(4.0).items_center().child(choose).child(
                    icon_button(
                        format!("remove-signature-{}", signature.id),
                        &icons::CLOSE,
                        "Remove saved signature",
                        t,
                    )
                    .on_press(move |s: &mut AppState| remove_signature(s, &remove_id)),
                )
            })
            .collect();
        panel = panel.child(
            col()
                .key("saved-signatures")
                .w_full()
                .gap(5.0)
                .child(text("SAVED").font(typography::MICRO).color(t.muted))
                .child(
                    col()
                        .key("saved-signatures-list")
                        .w_full()
                        .max_h(142.0)
                        .gap(5.0)
                        .scroll(ScrollSpec { stick_bottom: false })
                        .children(saved_list),
                ),
        );
    }

    panel
}
