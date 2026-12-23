//! PDFium reading, page-object stamping, and lopdf form-value/flatten patching.

use std::collections::HashMap;
use std::path::Path;

use lopdf::{Dictionary, Document, Object, ObjectId, StringFormat};
use pdfium_render::prelude::*;
use rune::TextEdit;

use crate::shared::pdfium::{pdfium_wanted, with_pdfium, with_pdfium_background};

use super::model::{Field, FieldKind, FreeText, Placement, Rect, SignatureKind, humanize_name};

const SCRIPT_FONT: &[u8] = include_bytes!("assets/Caveat.ttf");

pub(crate) struct LoadedPdf {
    pub page_sizes: Vec<(f32, f32)>,
    pub fields: Vec<Field>,
}

#[derive(Default)]
struct Meta {
    labels: HashMap<String, String>,
    values: HashMap<String, String>,
    checkbox_on: HashMap<String, String>,
    checkbox_selected: HashMap<String, bool>,
    radio_widgets: HashMap<String, Vec<MetaRadioWidget>>,
    radio_selected: HashMap<String, String>,
}

struct MetaRadioWidget {
    rect: [f32; 4],
    export: String,
}

fn decode_pdf_string(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        bytes.iter().map(|&b| b as char).collect()
    }
}

fn encode_pdf_string(value: &str) -> Object {
    if value.is_ascii() {
        Object::String(value.as_bytes().to_vec(), StringFormat::Literal)
    } else {
        let mut bytes = vec![0xFE, 0xFF];
        for unit in value.encode_utf16() {
            bytes.extend_from_slice(&unit.to_be_bytes());
        }
        Object::String(bytes, StringFormat::Hexadecimal)
    }
}

fn pdf_obj_text(obj: &Object) -> Option<String> {
    match obj {
        Object::String(bytes, _) => Some(decode_pdf_string(bytes)),
        Object::Name(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
        _ => None,
    }
}

fn resolve<'a>(doc: &'a Document, obj: &'a Object) -> &'a Object {
    match obj {
        Object::Reference(id) => doc.get_object(*id).unwrap_or(obj),
        _ => obj,
    }
}

fn resolve_dict<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Dictionary> {
    resolve(doc, obj).as_dict().ok()
}

fn number(obj: &Object) -> Option<f32> {
    match obj {
        Object::Integer(v) => Some(*v as f32),
        Object::Real(v) => Some(*v),
        _ => None,
    }
}

fn rect_from_array(obj: &Object) -> Option<[f32; 4]> {
    let arr = obj.as_array().ok().filter(|arr| arr.len() >= 4)?;
    let nums: Vec<f32> = arr.iter().take(4).filter_map(number).collect();
    if nums.len() < 4 {
        return None;
    }
    Some([
        nums[0].min(nums[2]),
        nums[1].min(nums[3]),
        nums[0].max(nums[2]),
        nums[1].max(nums[3]),
    ])
}

fn widget_on_states(doc: &Document, widget: &Dictionary) -> Vec<String> {
    let Some(ap) = widget.get(b"AP").ok().and_then(|o| resolve_dict(doc, o)) else {
        return Vec::new();
    };
    let Some(normal) = ap.get(b"N").ok().and_then(|o| resolve_dict(doc, o)) else {
        return Vec::new();
    };
    normal
        .iter()
        .filter_map(|(key, _)| {
            let name = String::from_utf8_lossy(key).into_owned();
            (name != "Off").then_some(name)
        })
        .collect()
}

fn kid_dicts<'a>(doc: &'a Document, field: &'a Dictionary) -> Vec<&'a Dictionary> {
    if let Ok(Object::Array(kids)) = field.get(b"Kids") {
        kids.iter()
            .filter_map(|kid| resolve_dict(doc, kid))
            .filter(|kid| kid.get(b"Rect").is_ok())
            .collect()
    } else if field.get(b"Rect").is_ok() {
        vec![field]
    } else {
        Vec::new()
    }
}

fn read_meta(bytes: &[u8]) -> Meta {
    let mut meta = Meta::default();
    let Ok(doc) = Document::load_mem(bytes) else {
        return meta;
    };
    for object in doc.objects.values() {
        let Ok(field) = object.as_dict() else {
            continue;
        };
        let Some(name) = field.get(b"T").ok().and_then(|o| pdf_obj_text(o)) else {
            continue;
        };
        let Some(ft) = field
            .get(b"FT")
            .ok()
            .and_then(|o| resolve(&doc, o).as_name().ok())
        else {
            continue;
        };
        if let Some(label) = field.get(b"TU").ok().and_then(|o| pdf_obj_text(o)) {
            if !label.trim().is_empty() {
                meta.labels.insert(name.clone(), label);
            }
        }
        let value = field
            .get(b"V")
            .ok()
            .and_then(|o| pdf_obj_text(resolve(&doc, o)));
        match ft {
            b"Tx" => {
                if let Some(value) = value {
                    meta.values.insert(name.clone(), value);
                }
            }
            b"Ch" => {
                if let Some(value) = value {
                    meta.values.insert(name.clone(), value);
                }
            }
            b"Btn" => {
                let flags = field
                    .get(b"Ff")
                    .ok()
                    .and_then(|o| match resolve(&doc, o) {
                        Object::Integer(v) => Some(*v),
                        _ => None,
                    })
                    .unwrap_or(0);
                let is_radio = flags & (1 << 15) != 0;
                let widgets = kid_dicts(&doc, field);
                if is_radio {
                    let mut radio = Vec::new();
                    for widget in widgets {
                        let Some(rect) = widget.get(b"Rect").ok().and_then(|o| rect_from_array(o))
                        else {
                            continue;
                        };
                        let exports = widget_on_states(&doc, widget);
                        let export = exports
                            .into_iter()
                            .next()
                            .unwrap_or_else(|| format!("Option {}", radio.len() + 1));
                        radio.push(MetaRadioWidget { rect, export });
                    }
                    if !radio.is_empty() {
                        meta.radio_widgets.insert(name.clone(), radio);
                    }
                    let selected = value.unwrap_or_default();
                    meta.radio_selected.insert(name.clone(), selected);
                } else {
                    let on = widgets
                        .first()
                        .and_then(|widget| widget_on_states(&doc, widget).into_iter().next())
                        .unwrap_or_else(|| "Yes".to_owned());
                    let selected = match &value {
                        Some(v) => v != "Off" && !v.is_empty(),
                        None => false,
                    };
                    meta.checkbox_on.insert(name.clone(), on);
                    meta.checkbox_selected.insert(name, selected);
                }
            }
            _ => {}
        }
    }
    meta
}

pub(crate) fn load_pdf(bytes: &[u8]) -> Result<LoadedPdf, String> {
    let (page_sizes, has_form) = with_pdfium_background(|pdfium| {
        let doc = pdfium.load_pdf_from_byte_slice(bytes, None)?;
        let mut sizes = Vec::new();
        for index in 0..doc.pages().len() {
            let size = doc.pages().page_size(index)?;
            sizes.push((size.width().value, size.height().value));
        }
        Ok((sizes, doc.form().is_some()))
    })
    .map_err(|message| format!("could not read form fields: {message}"))?;
    // Finding widgets means parsing every page, so skip it for a document without a form.
    if !has_form {
        return Ok(LoadedPdf { page_sizes, fields: Vec::new() });
    }

    let meta = read_meta(bytes);
    let mut raw_fields: Vec<Field> = Vec::new();
    let mut raw_pdf_rects: Vec<Vec<[f32; 4]>> = Vec::new();
    let mut radio_indices: HashMap<String, usize> = HashMap::new();

    let mut next = 0;
    while next < page_sizes.len() {
        next = with_pdfium_background(|pdfium| {
            let doc = pdfium.load_pdf_from_byte_slice(bytes, None)?;
            for page_index in next..page_sizes.len() {
                if page_index > next && pdfium_wanted() {
                    return Ok(page_index);
                }
                let page = doc.pages().get(page_index as i32)?;
                let page_h = page.height().value;
                for annotation in page.annotations().iter() {
                    let Some(form_field) = annotation.as_form_field() else {
                        continue;
                    };
                    let name = form_field.name().unwrap_or_default();
                    if name.trim().is_empty() {
                        continue;
                    }
                    let bounds = annotation.bounds()?;
                    let pdf_rect = [
                        bounds.left().value,
                        bounds.bottom().value,
                        bounds.right().value,
                        bounds.top().value,
                    ];
                    let rect = Rect {
                        x: bounds.left().value,
                        y: page_h - bounds.top().value,
                        w: (bounds.right().value - bounds.left().value).max(1.0),
                        h: (bounds.top().value - bounds.bottom().value).max(1.0),
                    };
                    let label = meta
                        .labels
                        .get(&name)
                        .cloned()
                        .unwrap_or_else(|| humanize_name(&name));
                    match form_field.field_type() {
                        PdfFormFieldType::Text => {
                            let value = form_field
                                .as_text_field()
                                .and_then(|field| field.value())
                                .or_else(|| meta.values.get(&name).cloned())
                                .unwrap_or_default();
                            raw_fields.push(Field {
                                name,
                                kind: FieldKind::Text,
                                label,
                                page: page_index,
                                widgets: vec![rect],
                                value: String::new(),
                                options: Vec::new(),
                                editable: false,
                                edit: TextEdit::new(value),
                            });
                            raw_pdf_rects.push(vec![pdf_rect]);
                        }
                        PdfFormFieldType::Checkbox => {
                            let checked = form_field
                                .as_checkbox_field()
                                .and_then(|field| field.is_checked().ok())
                                .unwrap_or_else(|| {
                                    meta.checkbox_selected.get(&name).copied().unwrap_or(false)
                                });
                            raw_fields.push(Field {
                                name,
                                kind: FieldKind::Checkbox,
                                label,
                                page: page_index,
                                widgets: vec![rect],
                                value: if checked {
                                    "true".into()
                                } else {
                                    "false".into()
                                },
                                options: Vec::new(),
                                editable: false,
                                edit: TextEdit::default(),
                            });
                            raw_pdf_rects.push(vec![pdf_rect]);
                        }
                        PdfFormFieldType::ComboBox | PdfFormFieldType::ListBox => {
                            let (options, value, editable) =
                                if let Some(combo) = form_field.as_combo_box_field() {
                                    let options: Vec<String> = combo
                                        .options()
                                        .iter()
                                        .filter_map(|option| option.label().cloned())
                                        .collect();
                                    (
                                        options,
                                        combo
                                            .value()
                                            .or_else(|| meta.values.get(&name).cloned())
                                            .unwrap_or_default(),
                                        combo.has_editable_text_box(),
                                    )
                                } else if let Some(list) = form_field.as_list_box_field() {
                                    let options: Vec<String> = list
                                        .options()
                                        .iter()
                                        .filter_map(|option| option.label().cloned())
                                        .collect();
                                    (
                                        options,
                                        list.value()
                                            .or_else(|| meta.values.get(&name).cloned())
                                            .unwrap_or_default(),
                                        false,
                                    )
                                } else {
                                    (Vec::new(), String::new(), false)
                                };
                            raw_fields.push(Field {
                                name,
                                kind: FieldKind::Dropdown,
                                label,
                                page: page_index,
                                widgets: vec![rect],
                                value,
                                options,
                                editable,
                                edit: TextEdit::default(),
                            });
                            raw_pdf_rects.push(vec![pdf_rect]);
                        }
                        PdfFormFieldType::RadioButton => {
                            let selected = form_field
                                .as_radio_button_field()
                                .and_then(|field| field.group_value())
                                .filter(|value| !value.is_empty() && value != "Off")
                                .or_else(|| {
                                    meta.radio_selected
                                        .get(&name)
                                        .cloned()
                                        .filter(|v| !v.is_empty() && v != "Off")
                                })
                                .unwrap_or_default();
                            if let Some(&index) = radio_indices.get(&name) {
                                raw_fields[index].widgets.push(rect);
                                raw_pdf_rects[index].push(pdf_rect);
                                if raw_fields[index].value.is_empty() && !selected.is_empty() {
                                    raw_fields[index].value = selected;
                                }
                            } else {
                                let index = raw_fields.len();
                                radio_indices.insert(name.clone(), index);
                                raw_fields.push(Field {
                                    name,
                                    kind: FieldKind::Radio,
                                    label,
                                    page: page_index,
                                    widgets: vec![rect],
                                    value: selected,
                                    options: Vec::new(),
                                    editable: false,
                                    edit: TextEdit::default(),
                                });
                                raw_pdf_rects.push(vec![pdf_rect]);
                            }
                        }
                        _ => {}
                    }
                }
            }
            Ok(page_sizes.len())
        })
        .map_err(|message| format!("could not read form fields: {message}"))?;
    }

    for (field_index, field) in raw_fields.iter_mut().enumerate() {
        if field.kind == FieldKind::Radio {
            let mut options = Vec::new();
            if let Some(meta_widgets) = meta.radio_widgets.get(&field.name) {
                for pdf_rect in &raw_pdf_rects[field_index] {
                    let found = meta_widgets
                        .iter()
                        .find(|w| {
                            (w.rect[0] - pdf_rect[0]).abs() < 2.0
                                && (w.rect[1] - pdf_rect[1]).abs() < 2.0
                                && (w.rect[2] - pdf_rect[2]).abs() < 2.0
                                && (w.rect[3] - pdf_rect[3]).abs() < 2.0
                        })
                        .map(|w| w.export.clone());
                    options.push(found.unwrap_or_else(|| format!("Option {}", options.len() + 1)));
                }
            } else {
                for i in 0..field.widgets.len() {
                    options.push(format!("Option {}", i + 1));
                }
            }
            field.options = options;
            if !field.options.iter().any(|o| o == &field.value) {
                if field.value.is_empty() {
                    // keep empty
                } else if field.options.len() == 1 {
                    field.value = field.options[0].clone();
                }
            }
        }
        if field.kind == FieldKind::Checkbox {
            if let Some(selected) = meta.checkbox_selected.get(&field.name) {
                // PDFium is authoritative when it reports a value; the meta pass only fills in
                // odd widgets where Pdfium's checked check returns an error.
                let _ = selected;
            }
        }
    }

    Ok(LoadedPdf {
        page_sizes,
        fields: raw_fields,
    })
}

// ---------------------------------------------------------------------------------------------
// Writing values and flattening
// ---------------------------------------------------------------------------------------------

fn set_name(dict: &mut Dictionary, key: &[u8], value: &str) {
    dict.set(key, Object::Name(value.as_bytes().to_vec()));
}

fn field_kind_from_dict(doc: &Document, dict: &Dictionary) -> Option<FieldKind> {
    let ft = dict
        .get(b"FT")
        .ok()
        .and_then(|o| resolve(doc, o).as_name().ok())?;
    match ft {
        b"Tx" => Some(FieldKind::Text),
        b"Ch" => Some(FieldKind::Dropdown),
        b"Btn" => {
            let flags = dict
                .get(b"Ff")
                .ok()
                .and_then(|o| match resolve(doc, o) {
                    Object::Integer(v) => Some(*v),
                    _ => None,
                })
                .unwrap_or(0);
            if flags & (1 << 15) != 0 {
                Some(FieldKind::Radio)
            } else {
                Some(FieldKind::Checkbox)
            }
        }
        _ => None,
    }
}

fn field_on_state(doc: &Document, field: &Dictionary) -> String {
    kid_dicts(doc, field)
        .into_iter()
        .find_map(|widget| widget_on_states(doc, widget).into_iter().next())
        .unwrap_or_else(|| "Yes".to_owned())
}

fn escape_pdf_literal(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '\r' => out.push_str("\\r"),
            '\n' => out.push_str("\\n"),
            _ => out.push(ch),
        }
    }
    out
}

/// Rewrite a single-line text/dropdown widget's normal appearance stream with the value
/// vertically centred in its box. Returns false when the widget has no direct `/Rect` or the
/// value cannot be represented by the simple Helvetica appearance font.
fn set_centered_text_appearance(doc: &mut Document, id: ObjectId, value: &str) -> bool {
    if !value.is_ascii() {
        return false;
    }
    let rect = doc
        .get_dictionary(id)
        .ok()
        .and_then(|dict| dict.get(b"Rect").ok().and_then(rect_from_array));
    let Some([x1, y1, x2, y2]) = rect else {
        return false;
    };
    let w = (x2 - x1).max(1.0);
    let h = (y2 - y1).max(1.0);
    let size = (h * 0.46).clamp(9.5, 18.0);
    let baseline = (h / 2.0 - size * 0.36).max(1.0);
    let border_w = (w - 0.6).max(0.1);
    let border_h = (h - 0.6).max(0.1);
    let text = escape_pdf_literal(value.trim_end());
    let content = format!(
        "/Tx BMC q 1 1 1 rg 0 0 {w:.2} {h:.2} re f 0.55 0.55 0.55 RG 0.6 w 0.3 0.3 {border_w:.2} {border_h:.2} re S Q BT /Helv {size:.2} Tf 0.12 0.12 0.12 rg 4 {baseline:.2} Td ({text}) Tj ET EMC"
    );
    let mut ap_dict = Dictionary::new();
    ap_dict.set("Type", Object::Name(b"XObject".to_vec()));
    ap_dict.set("Subtype", Object::Name(b"Form".to_vec()));
    ap_dict.set(
        "BBox",
        Object::Array(vec![
            Object::Real(0.0),
            Object::Real(0.0),
            Object::Real(w),
            Object::Real(h),
        ]),
    );
    let mut font = Dictionary::new();
    font.set("Type", Object::Name(b"Font".to_vec()));
    font.set("Subtype", Object::Name(b"Type1".to_vec()));
    font.set("BaseFont", Object::Name(b"Helvetica".to_vec()));
    font.set("Encoding", Object::Name(b"WinAnsiEncoding".to_vec()));
    let mut fonts = Dictionary::new();
    fonts.set("Helv", Object::Dictionary(font));
    let mut resources = Dictionary::new();
    resources.set("Font", Object::Dictionary(fonts));
    ap_dict.set("Resources", Object::Dictionary(resources));
    let ap_id = doc.add_object(lopdf::Stream::new(ap_dict, content.into_bytes()));
    let Ok(dict) = doc.get_dictionary_mut(id) else {
        return false;
    };
    let mut ap = Dictionary::new();
    ap.set("N", Object::Reference(ap_id));
    dict.set("AP", Object::Dictionary(ap));
    true
}

pub(crate) fn patch_form_values(bytes: &[u8], fields: &[Field]) -> Result<Vec<u8>, String> {
    let mut doc = Document::load_mem(bytes).map_err(|e| format!("could not parse PDF: {e}"))?;
    let mut by_name: HashMap<String, ObjectId> = HashMap::new();
    for (id, object) in &doc.objects {
        let Ok(dict) = object.as_dict() else {
            continue;
        };
        let Some(name) = dict.get(b"T").ok().and_then(|o| pdf_obj_text(o)) else {
            continue;
        };
        if dict.get(b"FT").is_ok() || dict.get(b"Kids").is_ok() {
            by_name.entry(name).or_insert(*id);
        }
    }

    let mut appearances_complete = true;
    for field in fields {
        let Some(&id) = by_name.get(&field.name) else {
            continue;
        };
        let kind = {
            let dict = doc
                .get_dictionary(id)
                .map_err(|e| format!("could not read field {}: {e}", field.name))?;
            field_kind_from_dict(&doc, dict).unwrap_or(field.kind)
        };
        match kind {
            FieldKind::Text | FieldKind::Dropdown => {
                let value = field.current_value();
                {
                    let dict = doc
                        .get_dictionary_mut(id)
                        .map_err(|e| format!("could not update field {}: {e}", field.name))?;
                    dict.set("V", encode_pdf_string(&value));
                    if kind == FieldKind::Dropdown {
                        if let Some(index) = field.options.iter().position(|o| o == &value) {
                            dict.set("I", Object::Array(vec![Object::Integer(index as i64)]));
                        } else {
                            dict.remove(b"I");
                        }
                    }
                }
                if !set_centered_text_appearance(&mut doc, id, &value) {
                    appearances_complete = false;
                }
            }
            FieldKind::Checkbox => {
                let (on, selected) = {
                    let dict = doc.get_dictionary(id).unwrap();
                    let on = field_on_state(&doc, dict);
                    (on, field.value == "true")
                };
                let dict = doc.get_dictionary_mut(id).unwrap();
                if selected {
                    set_name(dict, b"V", &on);
                    set_name(dict, b"AS", &on);
                } else {
                    set_name(dict, b"V", "Off");
                    set_name(dict, b"AS", "Off");
                }
            }
            FieldKind::Radio => {
                let kids: Vec<ObjectId> = {
                    let dict = doc.get_dictionary(id).unwrap();
                    match dict.get(b"Kids") {
                        Ok(Object::Array(arr)) => arr
                            .iter()
                            .filter_map(|o| match o {
                                Object::Reference(kid) => Some(*kid),
                                _ => None,
                            })
                            .collect(),
                        _ => Vec::new(),
                    }
                };
                let selected = field.value.clone();
                {
                    let dict = doc.get_dictionary_mut(id).unwrap();
                    if selected.is_empty() {
                        set_name(dict, b"V", "Off");
                    } else {
                        set_name(dict, b"V", &selected);
                    }
                }
                for kid_id in kids {
                    let on = {
                        let kid = doc.get_dictionary(kid_id).unwrap();
                        widget_on_states(&doc, kid).into_iter().next()
                    };
                    if let Some(on) = on {
                        let checked = !selected.is_empty() && on == selected;
                        let kid = doc.get_dictionary_mut(kid_id).unwrap();
                        set_name(kid, b"AS", if checked { &on } else { "Off" });
                        if checked {
                            set_name(kid, b"V", &on);
                        } else if kid.get(b"V").is_ok() {
                            set_name(kid, b"V", "Off");
                        }
                    }
                }
            }
        }
    }

    // Widgets whose appearance we could not rewrite ask viewers to regenerate it instead.
    let need_appearances = Object::Boolean(!appearances_complete);
    let acro_ref = doc
        .catalog()
        .ok()
        .and_then(|catalog| catalog.get(b"AcroForm").ok().cloned());
    if let Some(acro) = acro_ref {
        match acro {
            Object::Reference(id) => {
                if let Ok(dict) = doc.get_dictionary_mut(id) {
                    dict.set("NeedAppearances", need_appearances);
                }
            }
            Object::Dictionary(_) => {
                if let Ok(catalog) = doc.catalog_mut() {
                    if let Ok(Object::Dictionary(acro_dict)) = catalog.get_mut(b"AcroForm") {
                        acro_dict.set("NeedAppearances", need_appearances);
                    }
                }
            }
            _ => {}
        }
    }

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("could not write PDF: {e}"))?;
    Ok(out)
}

fn collect_field_tree(doc: &Document, object: &Object, out: &mut Vec<ObjectId>) {
    if let Object::Reference(id) = object {
        if !out.contains(id) {
            out.push(*id);
        }
        if let Ok(dict) = doc.get_dictionary(*id) {
            if let Ok(Object::Array(kids)) = dict.get(b"Kids") {
                for kid in kids {
                    collect_field_tree(doc, kid, out);
                }
            }
        }
    } else if let Ok(dict) = object.as_dict() {
        if let Ok(Object::Array(kids)) = dict.get(b"Kids") {
            for kid in kids {
                collect_field_tree(doc, kid, out);
            }
        }
    }
}

fn strip_form_fields(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut doc = Document::load_mem(bytes).map_err(|e| format!("could not parse PDF: {e}"))?;
    let mut remove_ids: Vec<ObjectId> = Vec::new();
    let acro = doc
        .catalog()
        .ok()
        .and_then(|catalog| catalog.get(b"AcroForm").ok().cloned());
    if let Some(acro) = acro {
        if let Object::Reference(id) = &acro {
            if let Ok(dict) = doc.get_dictionary(*id) {
                if let Ok(Object::Array(fields)) = dict.get(b"Fields") {
                    for field in fields {
                        collect_field_tree(&doc, field, &mut remove_ids);
                    }
                }
            }
        } else if let Ok(dict) = acro.as_dict() {
            if let Ok(Object::Array(fields)) = dict.get(b"Fields") {
                for field in fields {
                    collect_field_tree(&doc, field, &mut remove_ids);
                }
            }
        }
    }
    if let Ok(catalog) = doc.catalog_mut() {
        catalog.remove(b"AcroForm");
    }

    let page_ids: Vec<ObjectId> = doc.get_pages().values().copied().collect();
    for page_id in page_ids {
        let annots = match doc.get_dictionary(page_id) {
            Ok(page) => match page.get(b"Annots") {
                Ok(Object::Array(arr)) => arr.clone(),
                _ => continue,
            },
            Err(_) => continue,
        };
        let mut remaining = Vec::new();
        for annot in annots {
            let mut is_widget = false;
            if let Object::Reference(id) = &annot {
                if let Ok(dict) = doc.get_dictionary(*id) {
                    if let Ok(subtype) = dict.get(b"Subtype").and_then(|o| o.as_name()) {
                        if subtype == b"Widget" {
                            is_widget = true;
                            if !remove_ids.contains(id) {
                                remove_ids.push(*id);
                            }
                        }
                    }
                }
            } else if let Ok(dict) = annot.as_dict() {
                if let Ok(subtype) = dict.get(b"Subtype").and_then(|o| o.as_name()) {
                    if subtype == b"Widget" {
                        is_widget = true;
                    }
                }
            }
            if !is_widget {
                remaining.push(annot);
            }
        }
        if let Ok(page) = doc.get_dictionary_mut(page_id) {
            if remaining.is_empty() {
                page.remove(b"Annots");
            } else {
                page.set("Annots", Object::Array(remaining));
            }
        }
    }
    for id in remove_ids {
        doc.objects.remove(&id);
    }
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("could not write flattened PDF: {e}"))?;
    Ok(out)
}

fn stamp_page_objects(
    bytes: &[u8],
    fields: &[Field],
    free_texts: &[FreeText],
    placements: &[Placement],
    flatten: bool,
) -> Result<Vec<u8>, String> {
    with_pdfium(|pdfium| {
        let mut doc = pdfium.load_pdf_from_byte_vec(bytes.to_vec(), None)?;
        let page_count = doc.pages().len();
        let mut page_sizes = Vec::new();
        for index in 0..page_count {
            let page = doc.pages().get(index)?;
            page_sizes.push((page.width().value, page.height().value));
        }
        let helv = doc.fonts_mut().helvetica();
        let helv_oblique = doc.fonts_mut().helvetica_oblique();
        let script = doc
            .fonts_mut()
            .load_true_type_from_bytes(SCRIPT_FONT, false)
            .ok();

        for page_index in 0..page_count {
            let index = page_index as usize;
            if !(free_texts.iter().any(|f| f.page == index)
                || placements.iter().any(|p| p.page == index)
                || flatten && fields.iter().any(|f| f.page == index))
            {
                continue;
            }
            let page_h = page_sizes[index].1;
            let mut page = doc.pages_mut().get(page_index)?;

            for free in free_texts.iter().filter(|f| f.page == page_index as usize) {
                let text = free.edit.text.trim_end();
                if !text.trim().is_empty() {
                    let rect = Rect { x: free.x, y: free.y, w: 0.0, h: free.height() };
                    stamp_text(&mut page, page_h, rect, text, helv, free.size)?;
                }
            }

            for placement in placements.iter().filter(|p| p.page == page_index as usize) {
                match &placement.signature.kind {
                    SignatureKind::Drawn { strokes, .. } => {
                        let width = (placement.w * 0.018).clamp(0.8, 3.5);
                        for stroke in strokes {
                            if stroke.is_empty() {
                                continue;
                            }
                            let points: Vec<[f32; 2]> = stroke
                                .iter()
                                .map(|[nx, ny]| {
                                    [
                                        placement.x + nx * placement.w,
                                        page_h - (placement.y + ny * placement.h),
                                    ]
                                })
                                .collect();
                            if points.len() == 1 {
                                let p = points[0];
                                let mut dot = page.objects_mut().create_path_object_circle_at(
                                    PdfPoints::new(p[0]),
                                    PdfPoints::new(p[1]),
                                    PdfPoints::new((width * 0.5).max(0.4)),
                                    None,
                                    None,
                                    Some(PdfColor::BLACK),
                                )?;
                                dot.set_fill_color(PdfColor::BLACK)?;
                                continue;
                            }
                            let mut path = PdfPagePathObject::new(
                                &doc,
                                PdfPoints::new(points[0][0]),
                                PdfPoints::new(points[0][1]),
                                Some(PdfColor::BLACK),
                                Some(PdfPoints::new(width)),
                                None,
                            )?;
                            for point in points.iter().skip(1) {
                                path.line_to(PdfPoints::new(point[0]), PdfPoints::new(point[1]))?;
                            }
                            let mut object = page.objects_mut().add_path_object(path)?;
                            object.set_line_cap(PdfPageObjectLineCap::Round)?;
                            object.set_line_join(PdfPageObjectLineJoin::Round)?;
                            object.set_stroke_color(PdfColor::BLACK)?;
                            object.set_stroke_width(PdfPoints::new(width))?;
                        }
                    }
                    SignatureKind::Typed { text, .. } => {
                        let text = text.trim();
                        if text.is_empty() {
                            continue;
                        }
                        let size = (placement.h * 0.74).clamp(11.0, 96.0);
                        let baseline_top = placement.y + placement.h * 0.82;
                        let mut object = page.objects_mut().create_text_object(
                            PdfPoints::new(placement.x + placement.w * 0.02),
                            PdfPoints::new(page_h - baseline_top),
                            text,
                            script.unwrap_or(helv_oblique),
                            PdfPoints::new(size),
                        )?;
                        object.set_fill_color(PdfColor::BLACK)?;
                    }
                    SignatureKind::Photo(image) => {
                        page.objects_mut().create_image_object(
                            PdfPoints::new(placement.x),
                            PdfPoints::new(page_h - (placement.y + placement.h)),
                            &image::DynamicImage::ImageRgba8(image.ink.clone()),
                            Some(PdfPoints::new(placement.w)),
                            Some(PdfPoints::new(placement.h)),
                        )?;
                    }
                }
            }

            if flatten {
                for field in fields.iter().filter(|f| f.page == page_index as usize) {
                    stamp_field(&mut page, page_h, field, helv)?;
                }
            }

            page.regenerate_content()?;
        }
        doc.save_to_bytes().map_err(Into::into)
    })
    .map_err(|message| format!("could not write PDF: {message}"))
}

fn rect_pdf(page_h: f32, rect: Rect) -> PdfRect {
    PdfRect::new_from_values(
        page_h - (rect.y + rect.h),
        rect.x,
        page_h - rect.y,
        rect.x + rect.w,
    )
}

fn stamp_text(
    page: &mut PdfPage,
    page_h: f32,
    rect: Rect,
    text: &str,
    font: PdfFontToken,
    size: f32,
) -> Result<(), PdfiumError> {
    let baseline_top = rect.y + rect.h / 2.0 + size * 0.36;
    let mut object = page.objects_mut().create_text_object(
        PdfPoints::new(rect.x + 4.0),
        PdfPoints::new(page_h - baseline_top),
        text,
        font,
        PdfPoints::new(size),
    )?;
    object.set_fill_color(PdfColor::BLACK)?;
    Ok(())
}

fn stamp_field(
    page: &mut PdfPage,
    page_h: f32,
    field: &Field,
    helv: PdfFontToken,
) -> Result<(), PdfiumError> {
    let gray = PdfColor::new(150, 150, 150, 255);
    match field.kind {
        FieldKind::Text => {
            let Some(rect) = field.widgets.first().copied() else {
                return Ok(());
            };
            page.objects_mut().create_path_object_rect(
                rect_pdf(page_h, rect),
                Some(gray),
                Some(PdfPoints::new(0.6)),
                None,
            )?;
            let value = field.edit.text.trim_end();
            if !value.trim().is_empty() {
                let size = (rect.h * 0.5).clamp(8.0, 13.0);
                stamp_text(page, page_h, rect, value, helv, size)?;
            }
        }
        FieldKind::Dropdown => {
            let Some(rect) = field.widgets.first().copied() else {
                return Ok(());
            };
            page.objects_mut().create_path_object_rect(
                rect_pdf(page_h, rect),
                Some(gray),
                Some(PdfPoints::new(0.6)),
                None,
            )?;
            let value = field.value.trim();
            if !value.is_empty() {
                let size = (rect.h * 0.5).clamp(8.0, 13.0);
                stamp_text(page, page_h, rect, value, helv, size)?;
            }
        }
        FieldKind::Checkbox => {
            let Some(rect) = field.widgets.first().copied() else {
                return Ok(());
            };
            page.objects_mut().create_path_object_rect(
                rect_pdf(page_h, rect),
                Some(gray),
                Some(PdfPoints::new(0.8)),
                None,
            )?;
            if field.value == "true" {
                let width = (rect.w * 0.1).clamp(1.1, 2.4);
                let points = [
                    [rect.x + rect.w * 0.18, page_h - (rect.y + rect.h * 0.52)],
                    [rect.x + rect.w * 0.42, page_h - (rect.y + rect.h * 0.78)],
                    [rect.x + rect.w * 0.84, page_h - (rect.y + rect.h * 0.22)],
                ];
                for pair in points.windows(2) {
                    let mut line = page.objects_mut().create_path_object_line(
                        PdfPoints::new(pair[0][0]),
                        PdfPoints::new(pair[0][1]),
                        PdfPoints::new(pair[1][0]),
                        PdfPoints::new(pair[1][1]),
                        PdfColor::BLACK,
                        PdfPoints::new(width),
                    )?;
                    line.set_line_cap(PdfPageObjectLineCap::Round)?;
                    line.set_line_join(PdfPageObjectLineJoin::Round)?;
                }
            }
        }
        FieldKind::Radio => {
            for (index, rect) in field.widgets.iter().enumerate() {
                let gray_rect = rect_pdf(page_h, *rect);
                page.objects_mut().create_path_object_circle(
                    gray_rect,
                    Some(gray),
                    Some(PdfPoints::new(0.7)),
                    None,
                )?;
                let option = field.options.get(index);
                if option.is_some_and(|option| option == &field.value) {
                    let cx = rect.x + rect.w / 2.0;
                    let cy = page_h - (rect.y + rect.h / 2.0);
                    let mut dot = page.objects_mut().create_path_object_circle_at(
                        PdfPoints::new(cx),
                        PdfPoints::new(cy),
                        PdfPoints::new((rect.w.min(rect.h) * 0.22).max(1.0)),
                        None,
                        None,
                        Some(PdfColor::new(30, 30, 40, 255)),
                    )?;
                    dot.set_fill_color(PdfColor::new(30, 30, 40, 255))?;
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn build_saved_pdf(
    bytes: &[u8],
    fields: &[Field],
    free_texts: &[FreeText],
    placements: &[Placement],
    flatten: bool,
) -> Result<Vec<u8>, String> {
    if flatten {
        let stamped = stamp_page_objects(bytes, fields, free_texts, placements, true)?;
        strip_form_fields(&stamped)
    } else {
        let stamped = stamp_page_objects(bytes, fields, free_texts, placements, false)?;
        patch_form_values(&stamped, fields)
    }
}

pub(crate) fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("could not read {}: {e}", path.display()))
}
