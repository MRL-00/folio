use rune_kit::CodeEditor;
use rune_kit::syntax::{Highlight, Syntax};

use crate::shared::AppState;

pub(super) fn syntax(editor: CodeEditor, language: &'static str) -> CodeEditor {
    match language {
        "markdown" | "json" | "xml" | "yaml" | "html" => editor.language(language),
        "log" => editor.highlight_with(|_, text| log_highlights(text)),
        _ => editor.language_opt(None),
    }
}

fn log_highlights(text: &str) -> Vec<Highlight> {
    let mut highlights = Vec::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let mut rest = line;
        for _ in 0..6 {
            rest = rest.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '[' | ']'));
            if rest.is_empty() {
                break;
            }
            let start = offset + line.len() - rest.len();
            let end = rest.find(|c: char| c.is_whitespace() || c == ']').unwrap_or(rest.len());
            let word = rest[..end].trim_end_matches(':');
            rest = &rest[end..];
            let bytes = word.as_bytes();
            let date = bytes.get(4) == Some(&b'-') && bytes.get(7) == Some(&b'-');
            let time = bytes.get(2) == Some(&b':') && bytes.get(5) == Some(&b':');
            let range = start..start + word.len();
            if (date || time) && bytes[0].is_ascii_digit() {
                highlights.push((range, Syntax::Comment.into()));
                continue;
            }
            if word.len() > 8 {
                continue;
            }
            let kind = match word.to_ascii_uppercase().as_str() {
                "ERROR" | "ERR" | "FATAL" | "CRITICAL" | "PANIC" => Syntax::Deleted,
                "WARN" | "WARNING" => Syntax::Number,
                "INFO" | "NOTICE" => Syntax::Inserted,
                "DEBUG" | "TRACE" => Syntax::Keyword,
                _ => continue,
            };
            highlights.push((range, kind.into()));
            break;
        }
        offset += line.len();
    }
    highlights
}

pub(super) fn format_json(s: &mut AppState) {
    match pretty_json(&s.markdown.content) {
        Ok(formatted) => {
            s.markdown.save_error = None;
            super::replace_text(s, formatted);
        }
        Err(error) => s.markdown.save_error = Some(format!("Couldn't format JSON: {error}")),
    }
}

fn pretty_json(source: &str) -> Result<String, String> {
    // Validate without converting objects to maps or numbers to floating point.
    let raw = serde_json::from_str::<&serde_json::value::RawValue>(source).map_err(|e| e.to_string())?;
    let newline = if source.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::with_capacity(source.len());
    let mut depth = 0;
    let mut chars = raw.get().chars();
    let mut previous = None;
    while let Some(c) = chars.next() {
        if c.is_ascii_whitespace() {
            continue;
        }
        let close = matches!(c, '}' | ']');
        if close {
            depth -= 1;
        }
        let after_open = matches!(previous, Some('{' | '['));
        if previous == Some(',') || close != after_open {
            out.push_str(newline);
            out.extend(std::iter::repeat_n(' ', depth * 2));
        }
        out.push(c);
        match c {
            '{' | '[' => {
                depth += 1;
                if depth > 128 {
                    return Err("Maximum nesting depth exceeded".to_owned());
                }
            }
            ':' => out.push(' '),
            '"' => {
                while let Some(ch) = chars.next() {
                    out.push(ch);
                    match ch {
                        '\\' => out.push(chars.next().unwrap()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        previous = Some(c);
    }
    if source.ends_with('\n') {
        out.push_str(newline);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting_only_changes_whitespace_outside_strings() {
        let input = r#"{"z":1.2300e+999,"a":184467440737095516161,"z":[{},[],"é  \"\\,{}:\u0041"]}"#;
        let expected = r#"{
  "z": 1.2300e+999,
  "a": 184467440737095516161,
  "z": [
    {},
    [],
    "é  \"\\,{}:\u0041"
  ]
}"#;
        assert_eq!(pretty_json(input).unwrap(), expected);
        assert_eq!(pretty_json(expected).unwrap(), expected);
        assert_eq!(pretty_json("[true, null]\r\n").unwrap(), "[\r\n  true,\r\n  null\r\n]\r\n");
    }

    #[test]
    fn invalid_json_reports_an_error_without_editing() {
        let mut state = AppState::default();
        state.markdown.content = "[1,]".into();
        format_json(&mut state);
        assert!(state.markdown.save_error.is_some());
        assert_eq!(state.markdown.content, "[1,]");
        assert_eq!(state.markdown.edit.history_len().0, 0);
        assert!(pretty_json("true false").is_err());
    }

    #[test]
    fn log_ranges_follow_utf8_and_crlf_byte_offsets() {
        let text = "[2026-01-12T10:20:30Z] INFO héllo\r\n10:22:33 [warn] message\nERROR: failed";
        let spans = log_highlights(text);
        let words: Vec<_> = spans.iter().map(|(range, _)| &text[range.clone()]).collect();
        assert_eq!(words, ["2026-01-12T10:20:30Z", "INFO", "10:22:33", "warn", "ERROR"]);
        assert_ne!(spans[3].1, spans[4].1);
    }
}
