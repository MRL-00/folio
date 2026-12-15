//! Shared Folio state, document types, design tokens and icons.
//!
//! Every part crate lives under `crate::<part>` and reads `AppState` from here. Add a part's
//! internal state to its own module (aliased below) instead of extending this file.

pub mod icons;
pub mod pdfium;
pub mod tokens;
pub mod ui;

use std::path::{Path, PathBuf};

use rune::{ColorScheme, Icon};

pub use tokens::{Tokens, tokens};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    Floating,
    Sidebar,
    CommandBar,
}

impl Layout {
    pub const ALL: [Layout; 3] = [Layout::Floating, Layout::Sidebar, Layout::CommandBar];

    pub fn id(self) -> &'static str {
        match self {
            Layout::Floating => "floating",
            Layout::Sidebar => "sidebar",
            Layout::CommandBar => "command-bar",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Layout::Floating => "Floating bar",
            Layout::Sidebar => "Sidebar",
            Layout::CommandBar => "Command bar",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Layout::Floating => {
                "The page gets the whole window and tools sit in one glass bar. The agent floats over the page."
            }
            Layout::Sidebar => {
                "Recents and page thumbnails stay one click away, with the agent docked on the right."
            }
            Layout::CommandBar => {
                "Only the document, with tools and the agent behind ⌘K. Fast once learned."
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeMode {
    #[default]
    Light,
    Dark,
}

impl ThemeMode {
    pub const ALL: [ThemeMode; 2] = [ThemeMode::Light, ThemeMode::Dark];

    pub fn is_dark(self) -> bool {
        matches!(self, ThemeMode::Dark)
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::Light => "Light",
            ThemeMode::Dark => "Dark",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        }
    }

    pub fn color_scheme(self) -> ColorScheme {
        match self {
            ThemeMode::Light => ColorScheme::Light,
            ThemeMode::Dark => ColorScheme::Dark,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentKind {
    Pdf,
    Markdown,
    PlainText,
}

impl DocumentKind {
    pub fn label(self) -> &'static str {
        match self {
            DocumentKind::Pdf => "PDF",
            DocumentKind::Markdown => "Markdown",
            DocumentKind::PlainText => "Plain text",
        }
    }

    pub fn icon(self) -> &'static Icon {
        match self {
            DocumentKind::Pdf => &icons::FILE,
            DocumentKind::Markdown => &icons::FILE_CODE,
            DocumentKind::PlainText => &icons::FILE_TEXT,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentFile {
    pub path: PathBuf,
    pub title: String,
}

impl DocumentFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let title = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        Self { path, title }
    }
}

/// The document currently open in the window. New file types belong here as variants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenDocument {
    Pdf(DocumentFile),
    Markdown(DocumentFile),
    PlainText(DocumentFile),
}

impl OpenDocument {
    pub fn text_language(path: &Path) -> Option<&'static str> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "md" | "markdown" => Some("markdown"),
            "htm" | "html" => Some("html"),
            "yaml" | "yml" => Some("yaml"),
            "csv" => Some("csv"),
            "json" => Some("json"),
            "xml" => Some("xml"),
            "log" => Some("log"),
            "txt" | "text" => Some("text"),
            _ => None,
        }
    }

    /// Route Finder, Open and drop events through the same extension list.
    pub fn from_path(path: &Path) -> Option<Self> {
        let file = DocumentFile::new(path);
        if path.extension()?.eq_ignore_ascii_case("pdf") {
            return Some(Self::Pdf(file));
        }
        Some(match Self::text_language(path)? {
            "markdown" => Self::Markdown(file),
            _ => Self::PlainText(file),
        })
    }

    pub fn file(&self) -> &DocumentFile {
        match self {
            OpenDocument::Pdf(file) | OpenDocument::Markdown(file) | OpenDocument::PlainText(file) => file,
        }
    }

    pub fn path(&self) -> &Path {
        &self.file().path
    }

    pub fn title(&self) -> &str {
        &self.file().title
    }

    pub fn kind(&self) -> DocumentKind {
        match self {
            OpenDocument::Pdf(_) => DocumentKind::Pdf,
            OpenDocument::Markdown(_) => DocumentKind::Markdown,
            OpenDocument::PlainText(_) => DocumentKind::PlainText,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentFile {
    pub path: PathBuf,
    pub title: String,
    pub kind: DocumentKind,
    pub when: String,
}

impl RecentFile {
    pub fn new(path: impl Into<PathBuf>, kind: DocumentKind, when: &str) -> Self {
        let path = path.into();
        let title = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        Self { path, title, kind, when: when.to_owned() }
    }
}

/// The single app state shared by every part. Part-specific state structs live in their own
/// modules; later parts add fields there, not here.
pub struct AppState {
    pub layout: Layout,
    pub theme: ThemeMode,
    pub document: Option<OpenDocument>,
    pub recents: Vec<RecentFile>,
    pub shell: crate::shell::ShellState,
    pub pdf: crate::pdf::PdfState,
    pub forms: crate::forms::FormsState,
    pub markdown: crate::markdown::MarkdownState,
    pub agent: crate::agent::AgentState,
}

/// Directory holding the sample documents used by scenes and recents.
/// Checks `FOLIO_FIXTURES`, the working directory, the executable's ancestors, then the
/// manifest-relative repository path.
pub fn fixture_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("FOLIO_FIXTURES") {
        return PathBuf::from(dir);
    }
    let relative = Path::new("fixtures");
    if relative.is_dir() {
        return relative.to_path_buf();
    }
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1).take(6) {
            let candidate = ancestor.join("fixtures");
            if candidate.is_dir() {
                return candidate;
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

pub fn fixture(name: &str) -> PathBuf {
    fixture_dir().join(name)
}

pub fn sample_pdf_document() -> Option<OpenDocument> {
    OpenDocument::from_path(&fixture("Contractor Agreement.pdf"))
}

pub fn sample_markdown_document() -> Option<OpenDocument> {
    OpenDocument::from_path(&fixture("README.md"))
}

pub fn sample_recents() -> Vec<RecentFile> {
    vec![
        RecentFile::new(fixture("Contractor Agreement.pdf"), DocumentKind::Pdf, "Now"),
        RecentFile::new(fixture("README.md"), DocumentKind::Markdown, "2m"),
        RecentFile::new(fixture("Q4 board pack.pdf"), DocumentKind::Pdf, "Fri"),
        RecentFile::new(fixture("Meeting notes.md"), DocumentKind::Markdown, "Thu"),
    ]
}

impl Default for AppState {
    fn default() -> Self {
        let document = sample_pdf_document();
        let mut state = AppState {
            layout: Layout::Floating,
            theme: ThemeMode::Light,
            document,
            recents: sample_recents(),
            shell: crate::shell::ShellState::default(),
            pdf: crate::pdf::PdfState::default(),
            forms: crate::forms::FormsState::default(),
            markdown: crate::markdown::MarkdownState::default(),
            agent: crate::agent::AgentState::default(),
        };
        if let Some(OpenDocument::Pdf(file)) = &state.document {
            crate::pdf::open_file(&mut state.pdf, &file.path);
        }
        state
    }
}
