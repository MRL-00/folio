# Folio

A lightweight, open source (MIT) macOS file viewer for PDFs and Markdown, written in Rust on
[Rune](https://github.com/anomalyco/rune).

This is **Phase 0**: the project foundation. The app builds and renders all three layouts in
light and dark, with a working Settings switch, recents, Open dialog, drag and drop, Finder
open-with routing, and a PDFium-backed page-count stub. Each part below has its own module and
stub view ready for Parts 1–5 to fill in.

## Requirements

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
- `Esc` closes Settings, then the command palette
- Drag a PDF, `.md`, `.markdown`, `.txt` or `.text` file onto the window to open it
- Finder double-click / Open With / Dock drops route through `App::on_open_files`

The sample documents in `fixtures/` are used by scenes and recents during Phase 0.

## Headless snapshots

Every Rune app renders its view headlessly with `--snap`. Scenes:

`floating-light` (default), `floating-dark`, `sidebar-light`, `sidebar-dark`,
`command-light`, `command-dark`, `settings`, `settings-dark`, `markdown-read`,
`markdown-edit`, `command-hint`, `empty`.

```sh
cargo build -p folio

target/debug/folio --list-scenes
target/debug/folio --snap .amp/in/artifacts/floating-light.png --scene floating-light --size 1080x720 --scale 2
target/debug/folio --snap .amp/in/artifacts/floating-dark.png  --scene floating-dark  --size 1080x720 --scale 2
target/debug/folio --snap .amp/in/artifacts/sidebar-light.png  --scene sidebar-light  --size 1080x720 --scale 2
target/debug/folio --snap .amp/in/artifacts/sidebar-dark.png   --scene sidebar-dark   --size 1080x720 --scale 2
target/debug/folio --snap .amp/in/artifacts/command-light.png  --scene command-light  --size 1080x720 --scale 2
target/debug/folio --snap .amp/in/artifacts/command-dark.png   --scene command-dark   --size 1080x720 --scale 2
target/debug/folio --snap .amp/in/artifacts/settings-light.png --scene settings       --size 1080x720 --scale 2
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
```

## Module map

The workspace root holds the pinned Rune dependency and `[patch.crates-io]` entries; the app is
`crates/folio`.

| Part | Module | Responsibility |
| --- | --- | --- |
| Shared | `crates/folio/src/shared/` | `AppState`, `OpenDocument`, `Layout`, `ThemeMode`, design tokens matching the mockup, icons, shared UI helpers, PDFium loader |
| 1 | `crates/folio/src/shell/` | Window chrome, floating bar, three layouts, Settings, themes, recents, Open dialog, drag and drop, `App::on_open_files` routing |
| 2 | `crates/folio/src/pdf/` | PDF viewer (stub reports PDFium page count) |
| 3 | `crates/folio/src/forms/` | PDF forms and signing (form/signature preview stub) |
| 4 | `crates/folio/src/markdown/` | Markdown read and edit views (lightweight preview stub) |
| 5 | `crates/folio/src/agent/` | Agent panel (stub for `claude -p` / `codex exec`) |

See [AGENTS.md](AGENTS.md) for module boundaries and how parallel part agents should work.

## Status

Phase 0 is scaffolding, not a finished viewer. Parts 1–5 are stubs: they render and wire the
shared state, but the real PDF rendering, form filling, rich Markdown, and agent execution
land in later parts.

## Licence

MIT. See [LICENSE](LICENSE).
