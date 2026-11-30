use rune::tok;
use rune::{Color, Family, TextStyle, oklch, oklcha};

pub(crate) const ACCENT_HUE: f32 = 48.0;

#[derive(Clone, Copy)]
pub(crate) struct Paint {
    pub(crate) t: tok::Theme,
    pub(crate) dark: bool,
    /// The window's width in points, used for responsive gutters and grids.
    pub(crate) width: f32,
    /// The window's height in points, used to anchor overlays to the bottom edge.
    pub(crate) height: f32,
    /// Device pixels per point, used when an image is rasterized.
    pub(crate) scale: f32,
    /// Single-column, bottom-tab phone layout.
    pub(crate) mobile: bool,
    pub(crate) accent: Color,
    pub(crate) accent_text: Color,
    pub(crate) paper: Color,
    pub(crate) line: Color,
    pub(crate) cover_ink: Color,
}

pub(crate) fn paint(dark: bool, width: f32, height: f32, scale: f32) -> Paint {
    let t = tok::theme(dark);
    let accent = if dark {
        oklch(0.78, 0.125, ACCENT_HUE)
    } else {
        oklch(0.61, 0.145, ACCENT_HUE - 4.0)
    };
    let accent_text = if dark {
        oklch(0.20, 0.035, ACCENT_HUE)
    } else {
        oklch(0.99, 0.008, 82.0)
    };
    let paper = if dark {
        oklch(0.205, 0.006, 72.0)
    } else {
        oklch(0.976, 0.011, 86.0)
    };
    let line = if dark {
        oklcha(1.0, 0.0, 0.0, 0.075)
    } else {
        oklcha(0.0, 0.0, 0.0, 0.08)
    };
    Paint {
        t,
        dark,
        width,
        height,
        scale,
        mobile: width < 760.0,
        accent,
        accent_text,
        paper,
        line,
        cover_ink: oklch(0.985, 0.008, 80.0),
    }
}

/// Body type at the reader's text size and leading multiplier. The first paragraph uses the
/// same multiplier at its slightly larger size, so the chapter keeps one rhythm.
pub(crate) fn body_font_for(scale: f32, leading: f32, family: Family) -> TextStyle {
    body_font_at_for(17.0 * scale, 400.0, leading, family)
}

pub(crate) fn body_font_at_for(size: f32, weight: f32, leading: f32, family: Family) -> TextStyle {
    TextStyle::new(size, weight)
        .family(family)
        .lh(size * leading)
}

/// Display headings keep their own leading; body leading never stretches a chapter title.
pub(crate) fn title_font(size: f32) -> TextStyle {
    title_font_for(size, Family::Sans)
}

pub(crate) fn title_font_for(size: f32, family: Family) -> TextStyle {
    TextStyle::new(size, 650.0).family(family).lh(size * 1.25)
}
