//! Folio's design tokens, taken from the approved "Folio — macOS viewer" designs.

use rune::color;
use rune::Color;

fn hex(value: &str) -> Color {
    color::hex(value).expect("design token must be valid hex")
}

/// Colours for one appearance. Names follow the design's `t.*` values: `bg` is the canvas,
/// `paper` the PDF page, `page` a raised surface, `muted` the design's `sub` text.
#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    pub bg: Color,
    /// Background behind a Markdown reading column, which sits straight on the window.
    pub reading: Color,
    pub page: Color,
    pub paper: Color,
    pub fg: Color,
    pub muted: Color,
    pub line: Color,
    pub hover: Color,
    pub accent: Color,
    pub accent_soft: Color,
    /// Solid accent behind white text: primary buttons and the send button.
    pub accent_fill: Color,
    pub glass: Color,
    pub field: Color,
    pub ink: Color,
    pub accent_fg: Color,
    pub glass_border: Color,
    pub pill_shadow: Color,
    pub page_shadow: Color,
    pub track: Color,
    pub scrim: Color,
    /// Fill behind the user's own messages in the agent sheet.
    pub bubble: Color,
    /// Quiet inset fill: the agent's result card, code blocks, segmented controls.
    pub well: Color,
    /// Hairline around suggestion chips and inputs.
    pub chip_edge: Color,
}

pub fn tokens(dark: bool) -> Tokens {
    if dark {
        Tokens {
            bg: hex("#1a1918"),
            reading: hex("#1c1b19"),
            page: hex("#272523"),
            paper: hex("#e8e6e1"),
            fg: hex("#edebe6"),
            muted: hex("#a6a29a"),
            line: Color::WHITE.alpha(0.12),
            hover: Color::WHITE.alpha(0.06),
            accent: hex("#6aaaff"),
            accent_soft: hex("#6aaaff").alpha(0.16),
            accent_fill: hex("#2a6fe0"),
            glass: hex("#2e2c29").alpha(0.86),
            field: hex("#2a6fe0").alpha(0.10),
            ink: hex("#b9c3ff"),
            accent_fg: Color::WHITE,
            glass_border: Color::WHITE.alpha(0.10),
            pill_shadow: Color::BLACK.alpha(0.45),
            page_shadow: Color::BLACK.alpha(0.45),
            track: Color::WHITE.alpha(0.07),
            scrim: Color::BLACK.alpha(0.45),
            bubble: Color::WHITE.alpha(0.10),
            well: Color::WHITE.alpha(0.06),
            chip_edge: Color::WHITE.alpha(0.16),
        }
    } else {
        Tokens {
            bg: hex("#edece9"),
            reading: hex("#ffffff"),
            page: hex("#ffffff"),
            paper: hex("#ffffff"),
            fg: hex("#1d1c1a"),
            muted: hex("#67635c"),
            line: hex("#1d1c1a").alpha(0.10),
            hover: hex("#1d1c1a").alpha(0.05),
            accent: hex("#0b63e5"),
            accent_soft: hex("#0b63e5").alpha(0.10),
            accent_fill: hex("#0b63e5"),
            glass: hex("#ffffff").alpha(0.86),
            field: hex("#0b63e5").alpha(0.06),
            ink: hex("#18306e"),
            accent_fg: Color::WHITE,
            glass_border: Color::BLACK.alpha(0.06),
            pill_shadow: hex("#282014").alpha(0.14),
            page_shadow: hex("#282014").alpha(0.12),
            track: Color::BLACK.alpha(0.06),
            scrim: Color::BLACK.alpha(0.28),
            bubble: hex("#1d1c1a").alpha(0.06),
            well: hex("#1d1c1a").alpha(0.045),
            chip_edge: hex("#1d1c1a").alpha(0.14),
        }
    }
}

/// Type styles from the mockup. Rune's default Inter stands in for SF Pro; the document
/// heading uses Georgia as a dependable ui-serif.
pub mod typography {
    use rune::TextStyle;

    pub const BODY: TextStyle = TextStyle::new(13.0, 400.0);
    pub const SMALL: TextStyle = TextStyle::new(11.5, 450.0);
    pub const MICRO: TextStyle = TextStyle::new(10.5, 500.0).tracking(0.04);
    pub const TITLE: TextStyle = TextStyle::new(15.0, 600.0);
    pub const MONO: TextStyle = TextStyle::new(11.5, 450.0).mono();
}
