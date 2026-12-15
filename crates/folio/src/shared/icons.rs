//! Line icons from the Folio designs (20pt grid) plus a few older 16pt ones used by Folio's shell and parts.

use rune::Icon;

pub static SEARCH: Icon = Icon {
    name: "folio-search",
    view: 20.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="9" cy="9" r="5.5"/><path d="M13 13l4 4"/></g>"#,
};

pub static PLUS: Icon = Icon {
    name: "folio-plus",
    view: 20.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M5 10h10M10 5v10"/></g>"#,
};

pub static MINUS: Icon = Icon {
    name: "folio-minus",
    view: 20.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M5 10h10"/></g>"#,
};

pub static ARROW_UP: Icon = Icon {
    name: "folio-arrow-up",
    view: 20.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 16V4M5 9l5-5 5 5"/></g>"#,
};

pub static ARROW_UP_RIGHT: Icon = Icon {
    name: "folio-arrow-up-right",
    view: 16.0,
    body: r#"<path d="M11 9.56V5H6.44M11 5L5 11" stroke="currentColor"/>"#,
};

pub static SHARE: Icon = Icon {
    name: "folio-share",
    view: 20.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M10 2.5v10M6.5 6L10 2.5 13.5 6"/><path d="M6.5 9H5.5A1.5 1.5 0 0 0 4 10.5v5A1.5 1.5 0 0 0 5.5 17h9a1.5 1.5 0 0 0 1.5-1.5v-5A1.5 1.5 0 0 0 14.5 9h-1"/></g>"#,
};

pub static SPARKLE: Icon = Icon {
    name: "folio-sparkle",
    view: 20.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"><path d="M9 2.5l1.6 4.4 4.4 1.6-4.4 1.6L9 14.5l-1.6-4.4L3 8.5l4.4-1.6z"/><path d="M15 12.5l.7 1.6 1.6.7-1.6.7-.7 1.6-.7-1.6-1.6-.7 1.6-.7z"/></g>"#,
};

pub static FILE: Icon = Icon {
    name: "folio-file",
    view: 16.0,
    body: r#"<path d="M3.5 1.5H9.5L12.5 4.5V14.5H3.5V1.5Z" stroke="currentColor" stroke-linejoin="round"/><path d="M9.5 1.5V4.5H12.5" stroke="currentColor" stroke-linejoin="round"/>"#,
};

pub static FILE_CODE: Icon = Icon {
    name: "folio-file-code",
    view: 16.0,
    body: r#"<path d="M3.5 1.5H9.5L12.5 4.5V14.5H3.5V1.5Z" stroke="currentColor" stroke-linejoin="round"/><path d="M9.5 1.5V4.5H12.5" stroke="currentColor" stroke-linejoin="round"/><path d="M7 8L5.5 9.75L7 11.5M9 8L10.5 9.75L9 11.5" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static FILE_TEXT: Icon = Icon {
    name: "folio-file-text",
    view: 16.0,
    body: r#"<path d="M3.5 1.5H9.5L12.5 4.5V14.5H3.5V1.5Z" stroke="currentColor" stroke-linejoin="round"/><path d="M9.5 1.5V4.5H12.5" stroke="currentColor" stroke-linejoin="round"/><path d="M5.5 8.5H10.5M5.5 10.5H10.5M5.5 12.5H8.5" stroke="currentColor"/>"#,
};

pub static FOLDER: Icon = Icon {
    name: "folio-folder",
    view: 20.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 6v8.5A1.5 1.5 0 0 0 4 16h12a1.5 1.5 0 0 0 1.5-1.5V8A1.5 1.5 0 0 0 16 6.5h-6L8.3 4.5H4A1.5 1.5 0 0 0 2.5 6z"/></g>"#,
};


pub static EYE: Icon = Icon {
    name: "folio-eye",
    view: 16.0,
    body: r#"<path d="M1.5 8C2.5 6.5 4.5 4 8 4C11.5 4 13.5 6.5 14.5 8C13.5 9.5 11.5 12 8 12C4.5 12 2.5 9.5 1.5 8Z" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/><path d="M9.5 8C9.5 8.82843 8.82843 9.5 8 9.5C7.17157 9.5 6.5 8.82843 6.5 8C6.5 7.17157 7.17157 6.5 8 6.5C8.82843 6.5 9.5 7.17157 9.5 8Z" fill="currentColor"/>"#,
};

pub static CODE: Icon = Icon {
    name: "folio-code",
    view: 16.0,
    body: r#"<path d="M4.5 4.5L1.5 8L4.5 11.5M11.5 4.5L14.5 8L11.5 11.5" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/><path d="M6.5 13.5L9.5 2.5" stroke-linecap="round" stroke="currentColor"/>"#,
};

pub static CHECK: Icon = Icon {
    name: "folio-check",
    view: 20.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M6.5 10.2l2.3 2.3 4.7-4.9"/></g>"#,
};

pub static CLOSE: Icon = Icon {
    name: "folio-close",
    view: 20.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M5 5l10 10M15 5L5 15"/></g>"#,
};

pub static SETTINGS: Icon = Icon {
    name: "folio-settings",
    view: 20.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><path d="M3 6.5h8M15 6.5h2M3 13.5h2M9 13.5h8"/><circle cx="13" cy="6.5" r="2"/><circle cx="7" cy="13.5" r="2"/></g>"#,
};


pub static GRID: Icon = Icon {
    name: "folio-grid",
    view: 20.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.5"><rect x="3" y="3" width="5.5" height="6" rx="1.2"/><rect x="11.5" y="3" width="5.5" height="6" rx="1.2"/><rect x="3" y="11" width="5.5" height="6" rx="1.2"/><rect x="11.5" y="11" width="5.5" height="6" rx="1.2"/></g>"#,
};

pub static TEXT: Icon = Icon {
    name: "folio-text",
    view: 20.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M4.5 5.5V4h11v1.5M10 4v12M7.5 16h5"/></g>"#,
};

pub static SIGN: Icon = Icon {
    name: "folio-sign",
    view: 20.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 14c2-3 3.5-7.5 5-7.5s-1 6.5 1 6.5 2.5-3 3.5-3 .5 2 2 2h3.5"/><path d="M2.5 17.5h15" stroke-opacity="0.45"/></g>"#,
};

