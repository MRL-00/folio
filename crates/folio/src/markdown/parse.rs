//! Heading extraction for the sidebar outline and block-level change ranges for
//! highlighting agent edits.

use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Heading {
    pub level: u8,
    pub title: String,
    /// Byte offset of the heading's first source line.
    pub offset: usize,
    /// Zero-based source line index.
    pub line: usize,
}

impl Heading {
    pub(crate) fn key(&self, index: usize) -> String {
        format!("md-heading-{index}")
    }

    pub(crate) fn slug(&self) -> String {
        slugify(&self.title)
    }
}

fn clean_title(raw: &str) -> String {
    let raw = raw.trim();
    let mut out = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '`' | '*' | '_' | '~' => {}
            '[' => {
                // Keep a link's label, drop its destination.
                let mut label = String::new();
                let mut depth = 1usize;
                for c in chars.by_ref() {
                    match c {
                        '[' => depth += 1,
                        ']' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => label.push(c),
                    }
                }
                if chars.peek() == Some(&'(') {
                    let mut paren = 0usize;
                    for c in chars.by_ref() {
                        match c {
                            '(' => paren += 1,
                            ')' => {
                                paren = paren.saturating_sub(1);
                                if paren == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                out.push_str(&label);
            }
            _ => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn slugify(title: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for c in title.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            out.push(c);
            last_dash = false;
        } else if (c.is_whitespace() || c == '-' || c == '_') && !out.is_empty() && !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

fn fence_marker(line: &str) -> Option<(u8, usize)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let first = *trimmed.as_bytes().first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let count = trimmed.bytes().take_while(|&b| b == first).count();
    (count >= 3).then_some((first, count))
}

fn setext_level(line: &str) -> Option<u8> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let first = trimmed.as_bytes()[0];
    if first != b'=' && first != b'-' {
        return None;
    }
    if trimmed.bytes().all(|b| b == first) {
        Some(if first == b'=' { 1 } else { 2 })
    } else {
        None
    }
}

/// Top-level ATX and setext headings, skipping fenced code blocks.
pub(crate) fn headings(src: &str) -> Vec<Heading> {
    let mut out = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let lines: Vec<(&str, usize, usize)> = src
        .split_inclusive('\n')
        .enumerate()
        .scan(0usize, |ofs, (line_idx, raw)| {
            let start = *ofs;
            *ofs += raw.len();
            let line = raw.strip_suffix('\n').unwrap_or(raw);
            let line = line.strip_suffix('\r').unwrap_or(line);
            Some((line, start, line_idx))
        })
        .collect();

    let mut i = 0usize;
    while i < lines.len() {
        let (line, line_start, line_idx) = lines[i];
        if let Some((ch, len)) = fence_marker(line) {
            match fence {
                Some((open, open_len)) if open == ch && len >= open_len && line.trim_start_matches(' ').trim_start_matches(ch as char).trim().is_empty() => {
                    fence = None;
                }
                None => fence = Some((ch, len)),
                _ => {}
            }
            i += 1;
            continue;
        }
        if fence.is_some() {
            i += 1;
            continue;
        }

        // Setext heading: a paragraph line followed by === or ---.
        if !line.trim().is_empty() && i + 1 < lines.len() && line_indent(line) <= 3 {
            let next = lines[i + 1];
            if setext_level(next.0).is_some() && !is_block_start(line) {
                let level = setext_level(next.0).unwrap_or(2);
                let title = clean_title(line);
                if !title.is_empty() {
                    out.push(Heading { level, title, offset: line_start, line: line_idx });
                }
                i += 2;
                continue;
            }
        }

        if let Some((level, title)) = atx_heading(line) {
            let title = clean_title(title);
            if !title.is_empty() {
                out.push(Heading { level, title, offset: line_start, line: line_idx });
            }
        }
        i += 1;
    }
    out
}

fn line_indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn is_block_start(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with('#')
        || trimmed.starts_with('>')
        || trimmed.starts_with("- ")
        || trimmed.starts_with("* ")
        || trimmed.starts_with("+ ")
        || trimmed.chars().next().is_some_and(|c| c.is_ascii_digit()) && trimmed.contains(". ")
}

fn atx_heading(line: &str) -> Option<(u8, &str)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &trimmed[hashes..];
    if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
        return None;
    }
    let mut title = rest.trim();
    // Strip an optional closing run of hashes preceded by whitespace.
    if let Some(pos) = title.rfind(|c: char| c != '#') {
        let tail = &title[pos + 1..];
        if !tail.is_empty() && title[..=pos].ends_with([' ', '\t']) {
            title = title[..=pos].trim_end();
        }
    } else if !title.is_empty() {
        title = "";
    }
    Some((hashes as u8, title))
}

/// Byte ranges of blank-line-separated top-level blocks, keeping fenced code together.
fn blocks(src: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut block_start: Option<usize> = None;
    let mut block_end = 0usize;
    let mut offset = 0usize;
    for raw in src.split_inclusive('\n') {
        let start = offset;
        offset += raw.len();
        let line = raw.strip_suffix('\n').unwrap_or(raw);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let was_in_fence = fence.is_some();
        if let Some((ch, len)) = fence_marker(line) {
            match fence {
                Some((open, open_len)) if open == ch && len >= open_len && line.trim_start_matches(' ').trim_start_matches(ch as char).trim().is_empty() => {
                    fence = None;
                }
                None => fence = Some((ch, len)),
                _ => {}
            }
        }
        let in_fence = fence.is_some() || was_in_fence;
        if line.trim().is_empty() && !in_fence {
            if let Some(start) = block_start.take() {
                out.push(start..block_end);
            }
            continue;
        }
        if block_start.is_none() {
            block_start = Some(start);
        }
        block_end = offset;
    }
    if let Some(start) = block_start {
        out.push(start..block_end);
    }
    out
}

/// Ranges of `new` covering the blocks that changed from `old`, for a brief highlight.
pub(crate) fn changed_ranges(old: &str, new: &str) -> Vec<Range<usize>> {
    if old == new {
        return Vec::new();
    }
    let old_blocks = blocks(old);
    let new_blocks = blocks(new);
    if old_blocks.is_empty() && new_blocks.is_empty() {
        return if new.is_empty() { Vec::new() } else { vec![0..new.len()] };
    }
    if new_blocks.is_empty() {
        return Vec::new();
    }
    let same = |a: &Range<usize>, b: &Range<usize>| old.get(a.clone()) == new.get(b.clone());
    let max_prefix = old_blocks.len().min(new_blocks.len());
    let mut prefix = 0usize;
    while prefix < max_prefix && same(&old_blocks[prefix], &new_blocks[prefix]) {
        prefix += 1;
    }
    let mut suffix = 0usize;
    let max_suffix = max_prefix - prefix;
    while suffix < max_suffix
        && same(&old_blocks[old_blocks.len() - 1 - suffix], &new_blocks[new_blocks.len() - 1 - suffix])
    {
        suffix += 1;
    }
    let first = prefix.min(new_blocks.len());
    let last_excl = new_blocks.len() - suffix;
    if first < last_excl {
        vec![new_blocks[first].start..new_blocks[last_excl - 1].end]
    } else {
        let idx = first.min(new_blocks.len() - 1);
        vec![new_blocks[idx].clone()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_skip_fences_and_clean_inline_syntax() {
        let src = "# Title\n\n```md\n# Not a heading\n```\n\n## **Bold** and `code`\n\nSetext\n---\n";
        let hs = headings(src);
        assert_eq!(hs.iter().map(|h| (h.level, h.title.as_str())).collect::<Vec<_>>(), [
            (1, "Title"),
            (2, "Bold and code"),
            (2, "Setext"),
        ]);
        assert_eq!(hs[0].offset, 0);
        assert_eq!(hs[1].line, 6);
        assert_eq!(hs[2].offset, src.find("Setext").unwrap());
    }

    #[test]
    fn changed_ranges_cover_edited_blocks_only() {
        let old = "# Title\n\nFirst paragraph.\n\nSecond paragraph.\n";
        let new = "# Title\n\nFirst paragraph, edited.\n\nSecond paragraph.\n";
        let ranges = changed_ranges(old, new);
        assert_eq!(ranges.len(), 1);
        assert_eq!(&new[ranges[0].clone()], "First paragraph, edited.\n");
    }

    #[test]
    fn changed_ranges_handle_deletions() {
        let old = "A\n\nB\n\nC\n";
        let new = "A\n\nC\n";
        let ranges = changed_ranges(old, new);
        assert_eq!(ranges.len(), 1);
        assert_eq!(&new[ranges[0].clone()], "C\n");
    }
}
