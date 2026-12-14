//! Folio's design tokens, matching the approved light and dark layouts mockup.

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
}

pub fn tokens(dark: bool) -> Tokens {
    if dark {
        Tokens {
            bg: hex("#161616"),
            page: hex("#1e1e1e"),
            fg: hex("#ececea"),
            muted: hex("#8d8d88"),
            line: Color::WHITE.alpha(0.08),
            hover: Color::WHITE.alpha(0.06),
            accent: hex("#8f8ff5"),
            accent_soft: hex("#8f8ff5").alpha(0.14),
            glass: hex("#282828").alpha(0.70),
            field: hex("#8f8ff5").alpha(0.08),
            ink: hex("#b9c3ff"),
            accent_fg: hex("#111111"),
            glass_border: Color::WHITE.alpha(0.12),
            pill_shadow: Color::BLACK.alpha(0.60),
            page_shadow: Color::BLACK.alpha(0.35),
            track: Color::WHITE.alpha(0.07),
            scrim: Color::BLACK.alpha(0.45),
        }
    } else {
        Tokens {
            bg: hex("#f7f7f5"),
            page: hex("#ffffff"),
            fg: hex("#1f1f1d"),
            muted: hex("#8b8b86"),
            line: Color::BLACK.alpha(0.07),
            hover: Color::BLACK.alpha(0.045),
            accent: hex("#5b5bd6"),
            accent_soft: hex("#5b5bd6").alpha(0.10),
            glass: hex("#ffffff").alpha(0.72),
            field: hex("#5b5bd6").alpha(0.06),
            ink: hex("#1d2a6b"),
            accent_fg: Color::WHITE,
            glass_border: Color::BLACK.alpha(0.12),
            pill_shadow: Color::BLACK.alpha(0.30),
            page_shadow: Color::BLACK.alpha(0.18),
            track: Color::BLACK.alpha(0.06),
            scrim: Color::BLACK.alpha(0.28),
        }
    }
}

/// Type styles from the mockup. Rune's default Inter stands in for SF Pro; the document
/// heading uses Georgia as a dependable ui-serif.
pub mod typography {
    use rune::{Family, TextStyle};

    pub const BODY: TextStyle = TextStyle::new(13.0, 400.0);
    pub const SMALL: TextStyle = TextStyle::new(11.5, 450.0);
    pub const MICRO: TextStyle = TextStyle::new(10.5, 500.0).tracking(0.04);
    pub const TITLE: TextStyle = TextStyle::new(15.0, 600.0);
    pub const DOC_TITLE: TextStyle = TextStyle::new(19.0, 600.0).family(Family::Named("Georgia"));
    pub const MD_H1: TextStyle = TextStyle::new(24.0, 600.0).tracking(-0.01);
    pub const MD_H2: TextStyle = TextStyle::new(15.0, 600.0);
    pub const MONO: TextStyle = TextStyle::new(11.5, 450.0).mono();
    pub const MONO_BODY: TextStyle = TextStyle::new(12.0, 450.0).mono();
}
