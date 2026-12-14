//! Folio's design tokens, matching the approved redesign mockup.

use rune::color;
use rune::Color;

fn hex(value: &str) -> Color {
    color::hex(value).expect("design token must be valid hex")
}

/// Colours for one appearance. The names mirror the CSS custom properties in the mockup
/// (`--w-bg`, `--w-page`, `--w-fg`, `--w-mut`, `--w-line`, `--w-hover`, `--w-acc`,
/// `--w-acc-soft`, `--w-glass`, `--w-field`, `--w-ink`).
#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    pub bg: Color,
    pub page: Color,
    pub fg: Color,
    pub muted: Color,
    pub line: Color,
    pub hover: Color,
    pub accent: Color,
    pub accent_soft: Color,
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
}

pub fn tokens(dark: bool) -> Tokens {
    if dark {
        Tokens {
            bg: hex("#1c1c1e"),
            page: hex("#232325"),
            fg: hex("#f2f2f7"),
            muted: hex("#98989f"),
            line: Color::WHITE.alpha(0.08),
            hover: Color::WHITE.alpha(0.07),
            accent: hex("#78a2ff"),
            accent_soft: hex("#78a2ff").alpha(0.15),
            glass: hex("#2c2c30").alpha(0.94),
            field: hex("#2f6fed").alpha(0.07),
            ink: hex("#b9c3ff"),
            accent_fg: hex("#111111"),
            glass_border: Color::WHITE.alpha(0.12),
            pill_shadow: Color::BLACK.alpha(0.55),
            page_shadow: Color::BLACK.alpha(0.55),
            track: Color::WHITE.alpha(0.07),
            scrim: Color::BLACK.alpha(0.45),
            bubble: Color::WHITE.alpha(0.08),
        }
    } else {
        Tokens {
            bg: hex("#f3f2ef"),
            page: hex("#ffffff"),
            fg: hex("#1d1d1f"),
            muted: hex("#86868b"),
            line: Color::BLACK.alpha(0.08),
            hover: Color::BLACK.alpha(0.05),
            accent: hex("#2f6fed"),
            accent_soft: hex("#2f6fed").alpha(0.10),
            glass: hex("#ffffff").alpha(0.94),
            field: hex("#2f6fed").alpha(0.055),
            ink: hex("#18306e"),
            accent_fg: Color::WHITE,
            glass_border: Color::BLACK.alpha(0.10),
            pill_shadow: Color::BLACK.alpha(0.20),
            page_shadow: Color::BLACK.alpha(0.16),
            track: Color::BLACK.alpha(0.06),
            scrim: Color::BLACK.alpha(0.28),
            bubble: Color::BLACK.alpha(0.055),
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
