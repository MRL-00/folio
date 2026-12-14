//! Small hand-picked 16pt line icons used by Folio's shell and parts.

use rune::Icon;

pub static SEARCH: Icon = Icon {
    name: "folio-search",
    view: 16.0,
    body: r#"<path d="M11.5 7C11.5 9.48528 9.48528 11.5 7 11.5C4.51472 11.5 2.5 9.48528 2.5 7C2.5 4.51472 4.51472 2.5 7 2.5C9.48528 2.5 11.5 4.51472 11.5 7Z" stroke="currentColor"/><path d="M13.5 13.5L10.5 10.5" stroke-linecap="round" stroke="currentColor"/>"#,
};

pub static PLUS: Icon = Icon {
    name: "folio-plus",
    view: 16.0,
    body: r#"<path d="M8 2.5V13.5M2.5 8H13.5" stroke-linecap="round" stroke="currentColor"/>"#,
};

pub static MINUS: Icon = Icon {
    name: "folio-minus",
    view: 16.0,
    body: r#"<path d="M2.5 8H13.5" stroke-linecap="round" stroke="currentColor"/>"#,
};

pub static ARROW_UP: Icon = Icon {
    name: "folio-arrow-up",
    view: 16.0,
    body: r#"<path d="M8 12.5V3.5M11.5 7L8 3.5L4.5 7" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"#,
};

pub static ARROW_UP_RIGHT: Icon = Icon {
    name: "folio-arrow-up-right",
    view: 16.0,
    body: r#"<path d="M11 9.56V5H6.44M11 5L5 11" stroke="currentColor"/>"#,
};

pub static SHARE: Icon = Icon {
    name: "folio-share",
    view: 16.0,
    body: r#"<path d="M8 2V10M5 5L8 2L11 5" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/><path d="M2.5 9.5V13.5H13.5V9.5" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static SPARKLE: Icon = Icon {
    name: "folio-sparkle",
    view: 16.0,
    body: r#"<path d="M8 1.5Q10 6 14.5 8Q10 10 8 14.5Q6 10 1.5 8Q6 6 8 1.5Z" stroke="currentColor" stroke-linejoin="round"/>"#,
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
    view: 16.0,
    body: r#"<path d="M1.5 13.5V2.5H5.5L8.5 5.5H14.5V13.5H1.5Z" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"#,
};

pub static LIST: Icon = Icon {
    name: "folio-list",
    view: 16.0,
    body: r#"<path d="M6 4H14M6 8H14M6 12H14M2.5 4H3M2.5 8H3M2.5 12H3" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"#,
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
    view: 16.0,
    body: r#"<path d="M4.5 7.5L7 11.5L11.5 4.5" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"#,
};

pub static CLOSE: Icon = Icon {
    name: "folio-close",
    view: 16.0,
    body: r#"<path d="M4.5 11.5L8 8M8 8L11.5 4.5M8 8L4.5 4.5M8 8L11.5 11.5" stroke-linecap="round" stroke="currentColor"/>"#,
};

pub static SETTINGS: Icon = Icon {
    name: "folio-settings",
    view: 16.0,
    body: r#"<path d="M1.5 11V5L8 1L14.5 5V11L8 15L1.5 11Z" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/><path d="M10.5 8C10.5 9.38071 9.38071 10.5 8 10.5C6.61929 10.5 5.5 9.38071 5.5 8C5.5 6.61929 6.61929 5.5 8 5.5C9.38071 5.5 10.5 6.61929 10.5 8Z" stroke="currentColor"/>"#,
};

