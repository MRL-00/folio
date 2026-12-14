# Folio agent guide

Folio is a macOS file viewer for PDFs and Markdown, written in Rust on Rune
(`https://github.com/anomalyco/rune`, pinned to `dev` rev
`58a7e2436740f2a9f07d8ba8cce3da988f0f83aa`). The workspace root is `README.md`'s directory;
the app crate is `crates/folio`.

## Module boundaries (parts build in parallel)

Each part owns its own folder. **Only edit files in your own part's module** unless you need an
additive one-line registration elsewhere; if you add a field to `AppState` or register a new
scene, keep it to one line and say so in your commit message. Parts 1–5 must not edit another
part's module.

| Part | Files | Owns | Do not edit |
| --- | --- | --- | --- |
| Shared | `crates/folio/src/shared/` | `AppState`, `OpenDocument`, `DocumentKind`, `Layout`, `ThemeMode`, design tokens (`tokens.rs`), icons (`icons.rs`), shared UI helpers (`ui.rs`), PDFium loader (`pdfium.rs`), fixture paths | — |
| 1 Shell | `crates/folio/src/shell/` (`mod.rs`, `layouts.rs`, `widgets.rs`, `settings.rs`, `files.rs`) | Window chrome, titlebar, floating bar, sidebar & command bar layouts, Settings, themes, recents, Open dialog, drag and drop, `App::on_open_files` routing, prefs persistence | `pdf/`, `forms/`, `markdown/`, `agent/` internals |
| 2 PDF | `crates/folio/src/pdf/` | PDF viewer, page layout/rendering, zoom and page controls (`pill_controls`) | other modules |
| 3 Forms | `crates/folio/src/forms/` | Form fields, free text, signatures, flatten/export (`view`, `toolbar`) | other modules |
| 4 Markdown | `crates/folio/src/markdown/` | Read view (rune-kit markdown/mermaid/math) and edit view (rune-kit code editor), save | other modules |
| 5 Agent | `crates/folio/src/agent/` | Agent panel, provider switch, `claude -p` / `codex exec`, streaming, one-step Undo | other modules |

Shared conventions:

- `AppState` lives in `shared/mod.rs` and holds shared fields (`layout`, `theme`, `document`,
  `recents`) plus each module's state (`shell`, `pdf`, `forms`, `markdown`, `agent`). Add
  part-specific fields to your own module's `State` struct, not to `AppState`.
- Each part exposes a stub view used by shell: `pdf::view`, `forms::view`, `markdown::view`,
  `agent::view`, plus small toolbar hooks (`pdf::pill_controls`, `forms::toolbar`,
  `markdown::toolbar`). Keep those signatures or update the single call site in
  `shell/layouts.rs` / `shell/widgets.rs` as a one-line registration.
- Shared design tokens are in `shared/tokens.rs` (`tokens(dark)`), matching the approved
  mockup's light and dark colours. Use these rather than hard-coded colours.
- Dependencies already present on `folio`: `rune`, `rune-kit` (features `markdown`, `mermaid`,
  `math`), `pdfium-render = "=0.9.7"`. Prefer them; if you truly need another crate, it is a
  one-line addition to `crates/folio/Cargo.toml`.
- Rune API reference is at `https://github.com/anomalyco/rune/blob/dev/docs/api-index.md`
  and examples under `examples/` (especially `examples/settings`, `examples/hello`,
  `examples/frosted-bar`, `examples/drop-files`). Read Rune's `crates/rune/README.md` for
  layout, handlers, `--snap`, and headless testing conventions.

## Build and test

Run from the repository root on macOS (the orb needs a Mac satellite for UI verification):

```sh
scripts/fetch-pdfium.sh      # once; installs third_party/pdfium/lib/libpdfium.dylib (gitignored)
cargo build -p folio
cargo test -p folio
```

Do not change the Rune `rev` or the `[patch.crates-io]` block without reading Rune's root
`Cargo.toml` at the new rev and keeping all six patches (including `wgpu`) on the same URL and
rev. `.rune-pin.json` records the expected pins.

## Check the UI before reporting done

Every agent must render PNGs with Rune's headless `--snap` and inspect them before reporting
done. A Linux build alone is not enough; verify on a real Mac (`mac_sidecar` in an orb, or a
Mac checkout).

```sh
cargo build -p folio
target/debug/folio --list-scenes
target/debug/folio --snap .amp/in/artifacts/floating-light.png --scene floating-light --size 1080x720 --scale 2
target/debug/folio --snap .amp/in/artifacts/floating-dark.png  --scene floating-dark  --size 1080x720 --scale 2
target/debug/folio --snap .amp/in/artifacts/sidebar-light.png  --scene sidebar-light  --size 1080x720 --scale 2
target/debug/folio --snap .amp/in/artifacts/sidebar-dark.png   --scene sidebar-dark   --size 1080x720 --scale 2
target/debug/folio --snap .amp/in/artifacts/command-light.png  --scene command-light  --size 1080x720 --scale 2
target/debug/folio --snap .amp/in/artifacts/command-dark.png   --scene command-dark   --size 1080x720 --scale 2
```

Other useful scenes: `settings`, `settings-dark`, `markdown-read`, `markdown-edit`,
`command-hint`, `empty`. Dump the tree with `--tree out.json` (or inspect accessibility roles)
when checking interactions. Save review screenshots under `.amp/in/artifacts/`; keep scratch
files in `.amp/in/orb-backup/`.

For interaction checks, Rune's headless script runner (`--script file.json`, `--frames`,
`--tree`) and `Runtime` tests (see Rune examples) work without opening a window. The shell
already supports `⌘K`, `⌘,`, `⌘O`, `Esc`, Settings segments, recents clicks, Open dialog, drag
and drop, and `App::on_open_files`.

## PDFium

PDFium is loaded at runtime; fetch it with `scripts/fetch-pdfium.sh`. Use
`shared::pdfium::with_pdfium(|pdfium| ...)` so every part shares one guarded Pdfium instance,
and `shared::pdfium::page_count(path)` for the Phase 0 page-count check. When packaging with
`rune bundle`, `rune.toml` stages `third_party/pdfium/lib/libpdfium.dylib` into
`Contents/Resources/libpdfium.dylib` and declares macOS document types for PDF, Markdown and
plain text. Run `rune bundle` only after fetching PDFium.

Bundle identifiers and file types live in `rune.toml`. `App::on_open_files` is wired in
`crates/folio/src/main.rs` to `shell::on_open_files`, which routes paths by extension through
`OpenDocument::from_path` to the PDF or Markdown/PlainText viewer.

## Phase 0 fixture and scenes

`fixtures/` holds small sample files (`Contractor Agreement.pdf` with 3 pages, `Q4 board pack.pdf`
with 2 pages, `README.md`, `Meeting notes.md`). They are silently opened by scenes and recents
during Phase 0. Scenes are registered in `crates/folio/src/main.rs`; keep them working for
visual checks.
