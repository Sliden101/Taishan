//! Vector icons shared by the app.
//!
//! The web build embeds a Latin-only Inter subset, so Unicode symbol glyphs such as arrows and
//! chevrons fall back to tofu in the browser. These icons rasterize through Rune's own SVG path
//! pipeline and render the same on native and web.

use crate::prelude::*;
use rune::Icon;

pub(crate) static BACK: Icon = Icon {
    name: "taishan-back",
    view: 16.0,
    body: r#"<path d="M10 3.5 5.5 8 10 12.5" stroke="currentColor" stroke-width="1.6" fill="none" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub(crate) static CHEVRON_LEFT: Icon = Icon {
    name: "taishan-chevron-left",
    view: 16.0,
    body: r#"<path d="M9.5 4 5.5 8 9.5 12" stroke="currentColor" stroke-width="1.7" fill="none" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub(crate) static CHEVRON_RIGHT: Icon = Icon {
    name: "taishan-chevron-right",
    view: 16.0,
    body: r#"<path d="M6.5 4 10.5 8 6.5 12" stroke="currentColor" stroke-width="1.7" fill="none" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub(crate) static CHEVRON_UP: Icon = Icon {
    name: "taishan-chevron-up",
    view: 16.0,
    body: r#"<path d="M4 10 8 6 12 10" stroke="currentColor" stroke-width="1.5" fill="none" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub(crate) static CHEVRON_DOWN: Icon = Icon {
    name: "taishan-chevron-down",
    view: 16.0,
    body: r#"<path d="M4 6 8 10 12 6" stroke="currentColor" stroke-width="1.5" fill="none" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub(crate) static SEARCH: Icon = Icon {
    name: "taishan-search",
    view: 16.0,
    body: r#"<circle cx="7.2" cy="7.2" r="4.2" stroke="currentColor" stroke-width="1.5" fill="none"/><path d="M10.4 10.4 13.4 13.4" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};

pub(crate) static CLOSE: Icon = Icon {
    name: "taishan-close",
    view: 16.0,
    body: r#"<path d="M4 4 12 12M12 4 4 12" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};

pub(crate) static GRID: Icon = Icon {
    name: "taishan-grid",
    view: 16.0,
    body: r#"<rect x="2.5" y="2.5" width="4.5" height="4.5" rx="1" fill="currentColor"/><rect x="9" y="2.5" width="4.5" height="4.5" rx="1" fill="currentColor"/><rect x="2.5" y="9" width="4.5" height="4.5" rx="1" fill="currentColor"/><rect x="9" y="9" width="4.5" height="4.5" rx="1" fill="currentColor"/>"#,
};

pub(crate) static LIST: Icon = Icon {
    name: "taishan-list",
    view: 16.0,
    body: r#"<path d="M3 4h10M3 8h10M3 12h10" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};

pub(crate) static LIBRARY: Icon = Icon {
    name: "taishan-library",
    view: 16.0,
    body: r#"<path d="M3 3.5h2.6v9H3zM6.8 3.5h2.6v9H6.8zM10.6 4.2l2.5-.7 2.3 8.6-2.5.7z" fill="currentColor"/>"#,
};

pub(crate) static DISCOVER: Icon = Icon {
    name: "taishan-discover",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="5.5" stroke="currentColor" stroke-width="1.4" fill="none"/><path d="M10.4 5.6 9.2 9.2 5.6 10.4 6.8 6.8z" fill="currentColor"/>"#,
};

pub(crate) static SETTINGS: Icon = Icon {
    name: "taishan-settings",
    view: 16.0,
    body: r#"<path d="M3 5h10M3 11h10" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/><circle cx="6" cy="5" r="1.7" fill="currentColor"/><circle cx="10" cy="11" r="1.7" fill="currentColor"/>"#,
};

pub(crate) static ACCOUNT: Icon = Icon {
    name: "taishan-account",
    view: 16.0,
    body: r#"<circle cx="8" cy="5.7" r="2.5" stroke="currentColor" stroke-width="1.4" fill="none"/><path d="M3.5 13c.5-2.5 2.2-4 4.5-4s4 1.5 4.5 4" stroke="currentColor" stroke-width="1.4" fill="none" stroke-linecap="round"/>"#,
};

pub(crate) static SUN: Icon = Icon {
    name: "taishan-sun",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="2.5" stroke="currentColor" stroke-width="1.4" fill="none"/><path d="M8 1.8V3M8 13V14.2M1.8 8H3M13 8H14.2M3.6 3.6 4.5 4.5M11.5 11.5 12.4 12.4M3.6 12.4 4.5 11.5M11.5 4.5 12.4 3.6" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#,
};

pub(crate) static MOON: Icon = Icon {
    name: "taishan-moon",
    view: 16.0,
    body: r#"<path d="M13 9.4A5.4 5.4 0 0 1 6.6 3a5.5 5.5 0 1 0 6.4 6.4z" stroke="currentColor" stroke-width="1.4" fill="none" stroke-linejoin="round"/>"#,
};

pub(crate) static FOCUS: Icon = Icon {
    name: "taishan-focus",
    view: 16.0,
    body: r#"<path d="M3 6V3h3M10 3h3v3M13 10v3h-3M6 13H3v-3" stroke="currentColor" stroke-width="1.5" fill="none" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub(crate) static EXIT_FOCUS: Icon = Icon {
    name: "taishan-exit-focus",
    view: 16.0,
    body: r#"<path d="M6 3v3H3M10 3v3h3M13 10h-3v3M6 13v-3H3" stroke="currentColor" stroke-width="1.5" fill="none" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub(crate) static PLUS: Icon = Icon {
    name: "taishan-plus",
    view: 16.0,
    body: r#"<path d="M8 3.5v9M3.5 8h9" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/>"#,
};

pub(crate) static CHECK: Icon = Icon {
    name: "taishan-check",
    view: 16.0,
    body: r#"<path d="M3.5 8.5 6.4 11.4 12.5 4.6" stroke="currentColor" stroke-width="1.8" fill="none" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// An icon tinted with `color`.
pub(crate) fn glyph(icon: &'static Icon, size: f32, color: Color) -> El {
    rune::icon(icon, size).color(color)
}
