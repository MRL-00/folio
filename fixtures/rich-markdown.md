# Folio Markdown

A calm, fast reading view built on **rune-kit**: headings, tables, code, diagrams, maths, task lists and relative images all live in one document. Open [Rune](https://github.com/anomalyco/rune) for the framework underneath.

![Folio workflow](rich-banner.png)

## Why it feels light

Folio keeps the page comfortable to read and leaves the tools one shortcut away. Press `⌘E` to switch between reading and editing.

| View | Shortcut | What it does |
| --- | --- | --- |
| Read | `⌘E` | Renders Markdown as a clean page |
| Edit | `⌘E` | Opens the syntax-highlighted source editor |
| Save | `⌘S` | Writes changes back to the file |

### A small diagram

```mermaid
flowchart LR
  Open[Open file] --> Read[Read view]
  Read --> Edit[Edit view]
  Edit --> Save[Save to disk]
```

### Highlighted code

```rust
fn main() {
    let document = folio::open("notes.md");
    for block in document.blocks() {
        println!("{block}");
    }
}
```

### Maths

Inline maths sits on the text baseline, like $a^2 + b^2 = c^2$ or $e^{i\pi} + 1 = 0$.

$$
\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}
$$

## Today's tasks

- [x] Render headings, lists and tables
- [x] Render Mermaid diagrams and maths
- [ ] Review the weekly notes
- [ ] Share a flattened copy

> Good tools disappear while you read. The page should feel like paper, not a dashboard.
