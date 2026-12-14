//! PDFium binding and library lookup, shared by the PDF viewer and forms parts.
//!
//! Fetch the dylib with `scripts/fetch-pdfium.sh` before running PDF features. `rune bundle`
//! stages `third_party/pdfium/lib/libpdfium.dylib` into `Contents/Resources/libpdfium.dylib`.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use pdfium_render::prelude::{Pdfium, PdfiumError};

/// Where Folio looks for the PDFium library, in priority order. Exposed so the shell can
/// describe the lookup in a friendly error when the library is missing.
pub fn library_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(raw) = std::env::var_os("FOLIO_PDFIUM_LIB") {
        out.push(PathBuf::from(raw));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            out.push(dir.join(platform_library_name()));
            if let Some(contents) = dir.parent() {
                out.push(contents.join("Resources").join(platform_library_name()));
                out.push(contents.join("Frameworks").join(platform_library_name()));
                if let Some(app_dir) = contents.parent() {
                    out.push(app_dir.join("Resources").join(platform_library_name()));
                }
            }
            for ancestor in exe.ancestors().skip(1).take(6) {
                out.push(ancestor.join("third_party/pdfium/lib").join(platform_library_name()));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        out.push(cwd.join("third_party/pdfium/lib").join(platform_library_name()));
    }
    out.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../third_party/pdfium/lib")
            .join(platform_library_name()),
    );
    out
}

fn platform_library_name() -> String {
    Pdfium::pdfium_platform_library_name().to_string_lossy().into_owned()
}

fn resolve_library_path() -> Option<PathBuf> {
    for candidate in library_candidates() {
        if candidate.is_file() {
            return Some(candidate);
        }
        if candidate.is_dir() {
            let lib = Pdfium::pdfium_platform_library_name_at_path(&candidate);
            if lib.is_file() {
                return Some(lib);
            }
        }
    }
    None
}

fn init_pdfium() -> Result<Pdfium, String> {
    if let Some(path) = resolve_library_path() {
        let bindings = Pdfium::bind_to_library(&path)
            .map_err(|e| format!("could not load PDFium from {}: {e}", path.display()))?;
        eprintln!("folio: PDFium loaded from {}", path.display());
        return Ok(Pdfium::new(bindings));
    }
    match Pdfium::bind_to_system_library() {
        Ok(bindings) => {
            eprintln!("folio: PDFium loaded from the system library path");
            Ok(Pdfium::new(bindings))
        }
        Err(err) => {
            let searched = library_candidates()
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ");
            Err(format!(
                "PDFium library not found ({err}). Run scripts/fetch-pdfium.sh or set FOLIO_PDFIUM_LIB. Searched: {searched}"
            ))
        }
    }
}

static PDFIUM: OnceLock<Mutex<Result<Pdfium, String>>> = OnceLock::new();

/// Run a closure with Folio's single Pdfium instance. Pdfium itself is not re-entrant, so
/// callers borrow it through this helper rather than holding a raw handle.
pub fn with_pdfium<T>(f: impl FnOnce(&Pdfium) -> Result<T, PdfiumError>) -> Result<T, String> {
    let cell = PDFIUM.get_or_init(|| Mutex::new(init_pdfium()));
    let guard = cell.lock().map_err(|e| format!("PDFium lock poisoned: {e}"))?;
    match &*guard {
        Ok(pdfium) => f(pdfium).map_err(|e| format!("PDFium error: {e}")),
        Err(message) => Err(message.clone()),
    }
}

/// Open a PDF and return its page count. This is the Phase 0 PDF stub; Part 2 will keep the
/// document open for rendering.
pub fn page_count(path: &Path) -> Result<usize, String> {
    with_pdfium(|pdfium| {
        let document = pdfium.load_pdf_from_file(path, None)?;
        Ok(document.pages().len() as usize)
    })
    .map_err(|message| format!("{}: {message}", path.display()))
}
