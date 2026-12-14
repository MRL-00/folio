//! The agent's fixed JSON edit format, validation, and prompt/context construction.

use serde_json::Value;

use crate::shared::{AppState, DocumentKind};

use super::{Message, Role};

/// A validated change the agent asked Folio to apply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    FormValues(Vec<(String, String)>),
    MarkdownReplace(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppliedKind {
    FormValues,
    Markdown,
}

const FENCE_OPEN: &str = "```folio";
const MAX_CONTEXT_CHARS: usize = 160_000;

/// What the panel shows while a reply streams: everything before the `folio` edit block, and
/// never a trailing partial opening fence.
pub fn visible_reply_text(raw: &str) -> &str {
    if let Some(index) = raw.find(FENCE_OPEN) {
        return raw[..index].trim();
    }
    let trimmed = raw.trim_end_matches([' ', '\t']);
    let open_bytes = FENCE_OPEN.as_bytes();
    let max = open_bytes.len().min(trimmed.len());
    for len in (1..=max).rev() {
        let start = trimmed.len() - len;
        if !trimmed.is_char_boundary(start) {
            continue;
        }
        let suffix = &trimmed[start..];
        if suffix.starts_with('`') && FENCE_OPEN.starts_with(suffix) {
            return trimmed[..start].trim();
        }
    }
    raw.trim()
}

/// Split a reply into the visible prose and the optional validated edit in its final
/// `folio` fenced block. Any malformed or out-of-place edit is an error so Folio never applies
/// a guess.
pub fn parse_edit_response(
    raw: &str,
    field_names: &[String],
) -> Result<(String, Option<Edit>), String> {
    let Some(open) = raw.find(FENCE_OPEN) else {
        return Ok((raw.trim().to_owned(), None));
    };
    let after_open = open + FENCE_OPEN.len();
    let Some(newline_rel) = raw[after_open..].find('\n') else {
        return Err("The folio edit block is not closed.".to_owned());
    };
    let info_end = after_open + newline_rel;
    if !raw[after_open..info_end].trim().is_empty() {
        return Err("The folio edit block must start with ```folio on its own line.".to_owned());
    }
    let body_start = info_end + 1;
    let mut offset = body_start;
    let mut close = None;
    for line in raw[body_start..].split_inclusive('\n') {
        let line_start = offset;
        offset += line.len();
        let trimmed = line.trim_end_matches(['\r', '\n']).trim_end();
        if trimmed == "```" {
            close = Some((line_start, offset));
            break;
        }
    }
    let Some((close_start, close_end)) = close else {
        return Err("The folio edit block is not closed.".to_owned());
    };
    if !raw[close_end..].trim().is_empty() {
        return Err("The folio edit block must be the last part of the reply.".to_owned());
    }
    let body = raw[body_start..close_start].trim();
    let edit = parse_edit_json(body, field_names)?;
    Ok((raw[..open].trim_end().to_owned(), Some(edit)))
}

fn parse_edit_json(body: &str, field_names: &[String]) -> Result<Edit, String> {
    let value: Value = serde_json::from_str(body)
        .map_err(|err| format!("The folio block is not valid JSON: {err}"))?;
    let object = value
        .as_object()
        .ok_or_else(|| "The folio edit must be a JSON object.".to_owned())?;
    let kind = object
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| "The folio edit needs a string `kind`.".to_owned())?;
    match kind {
        "form_values" => {
            reject_extra_fields(object, &["kind", "values"])?;
            let values = object
                .get("values")
                .and_then(Value::as_object)
                .ok_or_else(|| "A form edit needs a `values` object.".to_owned())?;
            if field_names.is_empty() {
                return Err("This document has no form fields to fill.".to_owned());
            }
            if values.is_empty() {
                return Err("The form edit has no field values.".to_owned());
            }
            let mut pairs = Vec::with_capacity(values.len());
            for (name, value) in values {
                if !field_names.iter().any(|known| known == name) {
                    return Err(format!("Unknown form field `{name}`."));
                }
                let text = value
                    .as_str()
                    .ok_or_else(|| format!("The value for `{name}` must be a string."))?;
                pairs.push((name.clone(), text.to_owned()));
            }
            Ok(Edit::FormValues(pairs))
        }
        "markdown_replace" => {
            reject_extra_fields(object, &["kind", "text"])?;
            let text = object
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(|| "A Markdown edit needs a `text` string.".to_owned())?;
            if text.trim().is_empty() {
                return Err("The Markdown edit text is empty.".to_owned());
            }
            Ok(Edit::MarkdownReplace(text.to_owned()))
        }
        other => Err(format!(
            "Unknown edit kind `{other}`. Expected `form_values` or `markdown_replace`."
        )),
    }
}

fn reject_extra_fields(
    object: &serde_json::Map<String, Value>,
    allowed: &[&str],
) -> Result<(), String> {
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("Unexpected field `{key}` in the folio edit."));
        }
    }
    Ok(())
}

/// Build the prompt sent on stdin: instructions, document context, conversation so far, and the
/// user's request. Calls the part hooks for form fields, PDF page text and Markdown source.
pub fn build_prompt(s: &AppState, request: &str, history: &[Message]) -> String {
    let mut prompt = String::new();
    prompt.push_str(
        "You are the assistant inside Folio, a PDF and Markdown viewer. You have no tools and cannot read or write files; everything you need is in this prompt.\n\n",
    );
    let title = s
        .document
        .as_ref()
        .map(|doc| doc.title().to_owned())
        .unwrap_or_else(|| "No document".to_owned());
    let kind = s.document.as_ref().map(|doc| doc.kind());
    let fields = if matches!(kind, Some(DocumentKind::Pdf)) {
        crate::forms::fields(s)
    } else {
        Vec::new()
    };

    match kind {
        Some(DocumentKind::Pdf) => {
            prompt.push_str(&format!("Document: {title} (PDF)\n"));
            if fields.is_empty() {
                prompt.push_str("Form fields: none.\n");
            } else {
                prompt.push_str("Form fields (use these exact names in edits):\n");
                for field in &fields {
                    prompt.push_str(&format!(
                        "- name: {}\n  kind: {}\n  label: {}\n  page: {}\n  current value: {}\n",
                        field.name,
                        field_kind_name(field.kind),
                        field.label,
                        field.page,
                        display_value(&field.value)
                    ));
                    if !field.options.is_empty() {
                        prompt.push_str(&format!("  options: {}\n", field.options.join(", ")));
                    }
                }
            }
            let pages = crate::pdf::page_text(s);
            if pages.is_empty() {
                prompt.push_str("Page text: none available.\n");
            } else {
                for (index, page) in pages.iter().enumerate() {
                    prompt.push_str(&format!("\n--- Page {} ---\n{}\n", index + 1, page));
                }
            }
        }
        Some(kind @ (DocumentKind::Markdown | DocumentKind::PlainText)) => {
            let label = if kind == DocumentKind::Markdown {
                "Markdown"
            } else {
                "Plain text"
            };
            prompt.push_str(&format!("Document: {title} ({label})\n"));
            let source = crate::markdown::text(s).unwrap_or_default();
            prompt.push_str("\nDocument source:\n<<<DOCUMENT\n");
            prompt.push_str(&source);
            prompt.push_str("\nDOCUMENT>>>\n");
        }
        None => prompt.push_str("No document is open.\n"),
    }

    let mut prompt = truncate_chars(
        prompt,
        MAX_CONTEXT_CHARS,
        "\n[Document context truncated]\n",
    );

    let can_edit_form = matches!(kind, Some(DocumentKind::Pdf)) && !fields.is_empty();
    let can_edit_markdown = matches!(
        kind,
        Some(DocumentKind::Markdown) | Some(DocumentKind::PlainText)
    );
    if can_edit_form {
        prompt.push_str(
            "\nIf the user asks you to fill in or change the form, end your reply with exactly one fenced code block tagged folio containing JSON in this shape:\n```folio\n{\"kind\":\"form_values\",\"values\":{\"field_name\":\"value\"}}\n```\nUse only these exact field names: ",
        );
        prompt.push_str(
            &fields
                .iter()
                .map(|field| field.name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        );
        prompt.push_str(
            ". When the user says \"my details\", use the values already in the form, and leave a field unchanged rather than inventing a value. Put the block at the very end of your reply with nothing after it. Otherwise answer in plain text without a folio block.\n",
        );
    } else if can_edit_markdown {
        prompt.push_str(
            "\nIf the user asks you to change the document, end your reply with exactly one fenced code block tagged folio containing JSON in this shape:\n```folio\n{\"kind\":\"markdown_replace\",\"text\":\"<the complete new source>\"}\n```\nThe `text` value must be the complete replacement source for the whole document. Put the block at the very end of your reply with nothing after it. Otherwise answer in plain text without a folio block.\n",
        );
    } else {
        prompt.push_str(
            "\nThis document has no editable fields. Answer in plain text without a folio block.\n",
        );
    }

    if !history.is_empty() {
        prompt.push_str("\nConversation so far:\n");
        let start = history.len().saturating_sub(12);
        for message in &history[start..] {
            let shown = visible_reply_text(&message.text);
            if shown.trim().is_empty() {
                continue;
            }
            let role = if message.role == Role::User {
                "User"
            } else {
                "Assistant"
            };
            let shown = truncate_chars(shown.to_owned(), 4000, "…");
            prompt.push_str(&format!("{role}: {shown}\n"));
        }
    }
    prompt.push_str("\nUser request: ");
    prompt.push_str(request.trim());
    prompt.push('\n');
    prompt
}

fn field_kind_name(kind: crate::forms::FieldKind) -> &'static str {
    match kind {
        crate::forms::FieldKind::Text => "text",
        crate::forms::FieldKind::Checkbox => "checkbox",
        crate::forms::FieldKind::Radio => "radio",
        crate::forms::FieldKind::Dropdown => "dropdown",
    }
}

fn display_value(value: &str) -> String {
    if value.trim().is_empty() {
        "(empty)".to_owned()
    } else {
        format!("\"{value}\"")
    }
}

fn truncate_chars(mut text: String, max_chars: usize, marker: &str) -> String {
    if text.chars().count() <= max_chars {
        return text;
    }
    let cut = text
        .char_indices()
        .nth(max_chars)
        .map(|(index, _)| index)
        .unwrap_or(text.len());
    text.truncate(cut);
    text.push_str(marker);
    text
}
