//! PDFium binding and library lookup, shared by the PDF viewer and forms parts.
//!
//! Fetch the dylib with `scripts/fetch-pdfium.sh` before running PDF features. `rune bundle`
//! stages `third_party/pdfium/lib/libpdfium.dylib` into `Contents/Resources/libpdfium.dylib`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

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
/// Callers of [`with_pdfium`] still waiting for the lock.
static WAITING: AtomicUsize = AtomicUsize::new(0);

/// Run a closure with Folio's single Pdfium instance. Pdfium itself is not re-entrant, so
/// callers borrow it through this helper rather than holding a raw handle.
pub fn with_pdfium<T>(f: impl FnOnce(&Pdfium) -> Result<T, PdfiumError>) -> Result<T, String> {
    WAITING.fetch_add(1, Ordering::AcqRel);
    run_locked(f, || {
        WAITING.fetch_sub(1, Ordering::AcqRel);
    })
}

/// [`with_pdfium`] for long work nobody is waiting on, such as reading a whole document's text.
/// It lets every [`with_pdfium`] caller go first. The closure should check [`pdfium_wanted`]
/// between pages and return early, then come back for the rest.
pub fn with_pdfium_background<T>(
    f: impl FnOnce(&Pdfium) -> Result<T, PdfiumError>,
) -> Result<T, String> {
    // The system lock is unfair: without this wait, a worker that releases and retakes it in a
    // loop can keep a page render out for seconds.
    while pdfium_wanted() {
        std::thread::sleep(Duration::from_micros(200));
    }
    run_locked(f, || {})
}

/// Whether a [`with_pdfium`] caller is waiting, so background work should give up the lock.
pub fn pdfium_wanted() -> bool {
    WAITING.load(Ordering::Acquire) > 0
}

fn run_locked<T>(
    f: impl FnOnce(&Pdfium) -> Result<T, PdfiumError>,
    acquired: impl FnOnce(),
) -> Result<T, String> {
    let cell = PDFIUM.get_or_init(|| Mutex::new(init_pdfium()));
    let guard = cell.lock();
    acquired();
    let guard = guard.map_err(|e| format!("PDFium lock poisoned: {e}"))?;
    match &*guard {
        Ok(pdfium) => f(pdfium).map_err(|e| format!("PDFium error: {e}")),
        Err(message) => Err(message.clone()),
    }
}
