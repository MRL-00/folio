# <img src="assets/AppIcon.png" width="36" alt=""> Folio

A lightweight, open source (MIT) macOS viewer for PDFs, Markdown, HTML, data and text files, written in Rust on
[Rune](https://github.com/anomalyco/rune).

**[Download Folio for Apple silicon](https://github.com/MRL-00/folio/releases/download/v0.2.4/Folio-0.2.4-macOS-arm64.zip)**
or [build it yourself](#build-and-run).

The free download is signed and notarised for macOS 13 or later. Unzip it and drag Folio
into Applications. To make it your default, select a supported file in Finder, press
`⌘I`, choose Folio under **Open with**, then click **Change All**. Repeat for each file type.

## Features

- **Floating glass bar**, **sidebar**, and **⌘K command bar** layouts, switchable in Settings
  (`⌘,`), with light, dark and system appearance; layout and appearance persist in Rune prefs
- **PDF viewer** with off-thread PDFium page rendering, virtualized scrolling, zoom, fit width,
  thumbnails, text selection and search (`⌘F`, `⌘G`)
- **PDF forms and signing**: fill real AcroForm fields, add and move free text, draw or type
  signatures or take them from a photo (JPEG, PNG, HEIC), keep them for reuse, save in place (`⌘S`), Save As (`⇧⌘S`), and export flattened copies (`⇧⌘E`)
- **Markdown** rich reading (headings, GFM tables, code, Mermaid diagrams, LaTeX maths, task
  lists, relative images) with a syntax-highlighted source editor (`⌘E`), live split preview
  (`⇧⌘E`), saving (`⌘S`) and reload on external changes
- **HTML** preview and split editing for standalone pages. Embedded scripts run in a sandbox.
  The preview blocks remote resources and cannot load neighbouring files.
- **CSV** table with pinned headers, row numbers and a split source view
- **JSON** formatting and syntax highlighting for JSON, YAML, XML and logs
- **Agent panel** using `claude -p` or `codex exec` discovered on your login-shell PATH, with
  streamed replies, fixed-format JSON edits for forms and Markdown, and one-step Undo
- Recents, native Open dialog (`⌘O`), drag and drop, Finder Open With (`App::on_open_files`)

## Build requirements

- macOS 13 or later (the UI is checked on a real Mac)
- Rust 1.99.1, installed automatically by `rust-toolchain.toml`
- Internet access on the first build so Cargo can fetch the pinned Rune revision

## Build and run

```sh
# 1. Fetch the PDFium dylib (about 8 MB, into third_party/pdfium, gitignored)
scripts/fetch-pdfium.sh

# 2. Build and run
cargo build -p folio
cargo run -p folio
```

If PDFium is missing, Folio still runs; PDF documents show "PDFium unavailable" and print the
searched paths to stderr. Set `FOLIO_PDFIUM_LIB` to a dylib path or directory to override the
lookup.

## Layouts and controls

The default layout is the **floating glass bar**. Open Settings (the gear button or `⌘,`) to
switch to the **sidebar** or **command bar** layout, and to switch between **light** and
**dark** appearance. Layout and appearance persist between launches with Rune preferences.

- `⌘K` toggles the agent panel (or the command palette in the command bar layout)
- `⌘,` opens Settings
- `⌘O` opens the native Open dialog
- `⌘W` closes the document
- `⌘F` finds text in PDFs, Markdown and plain text. `⌘G` moves to the next match, `⇧⌘G` to the previous one.
- `⌘+` / `⌘-` / `⌘0` / `⌘9` zoom / fit width in PDFs
- `⌘E` toggles Markdown Read/Edit; `⌘S` saves; `⇧⌘S` PDF Save As; `⇧⌘E` export flattened PDF
- `Esc` closes Settings, the command palette, or a forms transient state
- Drag a PDF, `.md`, `.markdown`, `.txt` or `.text` file onto the window to open it
- Finder double-click / Open With / Dock drops route through `App::on_open_files`

The sample documents in `fixtures/` (`Contractor Agreement.pdf`, `Q4 board pack.pdf`,
`Folio intake form.pdf`, `README.md`, `rich-markdown.md`, `Meeting notes.md`) are used by scenes
and recents.

## Headless snapshots

Every Rune app renders its view headlessly with `--snap`. List all 40 scenes with
`--list-scenes`; the scene families are layout (`floating-*`, `sidebar-*`, `command-*`),
settings, markdown, PDF zoom/scroll/search, forms (fill/pad/type/signed), rich Markdown and
agent states (idle/streaming/applied/not-installed/error), in light and dark.

```sh
cargo build -p folio
target/debug/folio --list-scenes
target/debug/folio --snap .amp/in/artifacts/floating-light.png --scene floating-light --settle --size 1080x720 --scale 2
```

`--tree out.json` dumps the element and accessibility tree. The binary is a debug build, so
Rune's headless flags are always compiled in.

## PDFium

`pdfium-render = "=0.9.7"` binds to PDFium at runtime. `scripts/fetch-pdfium.sh` downloads the
prebuilt universal macOS dylib from
[bblanchon/pdfium-binaries](https://github.com/bblanchon/pdfium-binaries) (pinned to
`chromium/8206`; override with `PDFIUM_BUILD=chromium/<n>`) into
`third_party/pdfium/lib/libpdfium.dylib`.

`crates/folio/src/shared/pdfium.rs` looks for the library in this order:

1. `FOLIO_PDFIUM_LIB` (file or directory)
2. Alongside the executable; then `Contents/Resources/libpdfium.dylib` and
   `Contents/Frameworks/libpdfium.dylib` inside a `.app`
3. `third_party/pdfium/lib/libpdfium.dylib` relative to the executable, cwd, or manifest
4. The system library path

`rune.toml` registers PDF, Markdown (`.md`, `.markdown`) and plain text (`.txt`, `.text`) with
macOS through `[bundle] file_types`, and stages the dylib into `Contents/Resources` through
`resources = ["third_party/pdfium/lib/libpdfium.dylib:libpdfium.dylib"]`. To build the app
bundle, install the Rune CLI and run `rune bundle` after fetching PDFium:

```sh
cargo install --git https://github.com/anomalyco/rune --rev 58a7e2436740f2a9f07d8ba8cce3da988f0f83aa rune-cli
rune bundle
scripts/add-document-icons.sh target/bundle/Folio.app   # before signing
```

`rune bundle` has no per-type icon setting, so `scripts/add-document-icons.sh` copies the
Folio document icons in `assets/DocumentIcons/` into the app and sets `CFBundleTypeIconFile`
for each file type. Finder shows them for files that open in Folio by default.

`[bundle] features = ["tooling"]` keeps Rune's headless flags in the release binary, so
`Folio.app/Contents/MacOS/folio --list-scenes` and `--snap` work for packaged checks.

## Module map

The workspace root holds the pinned Rune dependency and `[patch.crates-io]` entries; the app is
`crates/folio`.

| Part | Module | Responsibility |
| --- | --- | --- |
| Shared | `crates/folio/src/shared/` | `AppState`, `OpenDocument`, `Layout`, `ThemeMode`, design tokens matching the mockup, icons, shared UI helpers, PDFium loader |
| 1 | `crates/folio/src/shell/` | Window chrome, floating bar, three layouts, Settings, themes, recents, Open dialog, drag and drop, `App::on_open_files` routing, command palette |
| 2 | `crates/folio/src/pdf/` | PDF viewer: off-thread PDFium rendering, virtualized pages, zoom, thumbnails, text selection and search |
| 3 | `crates/folio/src/forms/` | PDF forms and signing: AcroForm fields, free text, drawn/typed/photo signatures, save, Save As, flattened export |
| 4 | `crates/folio/src/markdown/` | Markdown read view (rune-kit markdown/mermaid/math) and edit view (rune-kit code editor), save, outline |
| 5 | `crates/folio/src/agent/` | Agent panel: `claude -p` / `codex exec`, streaming, JSON form/Markdown edits, one-step Undo |

See [AGENTS.md](AGENTS.md) for module boundaries and conventions.

## Saving

Saving a PDF (⌘S) runs PDFium and lopdf on the UI thread for now. On the two-page `Folio intake
form.pdf` fixture a debug-build save measured about 9–15 ms on the Mac satellite, so it is
brief and acceptable until we move it off-thread.

## Licence

MIT. See [LICENSE](LICENSE).
