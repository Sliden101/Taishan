//! Fonts the app registers with Rune. Native builds embed Inter and Literata; the web build keeps
//! Rune's embedded Inter and fetches Literata after the first frame.

use rune::Family;

pub(crate) const SERIF: Family = Family::Named("Literata");
pub(crate) const FAMILIES: (&str, &str) = ("Inter", "Inter");

#[cfg(not(target_arch = "wasm32"))]
pub(crate) const FONTS: &[&[u8]] = &[
    include_bytes!("../../rune/crates/rune/assets/Inter-Regular.ttf"),
    include_bytes!("../../rune/crates/rune/assets/Inter-Medium.ttf"),
    include_bytes!("../../rune/crates/rune/assets/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Literata.ttf"),
];

/// Keep Rune's embedded Inter and mono faces on the web; `start_web` fetches Literata after the
/// first frame.
#[cfg(target_arch = "wasm32")]
pub(crate) const FONTS: &[&[u8]] = &[];
