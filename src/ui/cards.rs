use crate::prelude::*;
use crate::ui::theme::*;
use rune::SurfaceFit;

pub(crate) fn card_section(p: Paint, title: &str, body: El) -> El {
    col()
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .radius(radius::LG)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .child(
            text(title)
                .font(TextStyle::new(14.0, 650.0))
                .color(p.t.text),
        )
        .child(body)
}

pub(crate) fn pill(label: &str, p: Paint) -> El {
    el().h(24.0)
        .px(9.0)
        .center()
        .radius(12.0)
        .fill(p.t.control_track)
        .child(
            text(label)
                .font(TextStyle::new(10.5, 500.0))
                .color(p.t.text_secondary),
        )
}

pub(crate) fn source_cover(name: &str, p: Paint, width: f32, height: f32) -> El {
    let hue = (name
        .bytes()
        .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32))
        % 360) as f32;
    let top = oklch(if p.dark { 0.42 } else { 0.62 }, 0.11, hue);
    let bottom = oklch(if p.dark { 0.23 } else { 0.38 }, 0.09, hue + 25.0);
    let initials = name
        .split_whitespace()
        .take(2)
        .filter_map(|w| w.chars().next())
        .collect::<String>();
    el().size(width, height)
        .radius(width * 0.1)
        .linear_gradient(0.8, [(0.0, top), (1.0, bottom)])
        .center()
        .child(
            text(initials)
                .font(TextStyle::new(width * 0.34, 800.0))
                .color(p.cover_ink),
        )
}

/// A source cover with the generated gradient underneath. The gradient stays visible while the
/// image downloads or when it fails, so a card never collapses to an empty rectangle.
pub(crate) fn book_cover(
    name: &str,
    cover: Option<&str>,
    source: &str,
    s: &State,
    p: Paint,
    width: f32,
    height: f32,
) -> El {
    let fallback = source_cover(name, p, width, height);
    let Some(image) = s.cover_image(source, cover, width, p.scale) else {
        return fallback;
    };
    // Keep the pending pixel handle in the scene: it paints nothing until decoded, then the
    // live pixel source repaints the card without another view build. The gradient stays
    // visible underneath for a missing, failed, or still-loading image.
    let radius = width * 0.1;
    fallback.child(
        el().absolute(0.0, 0.0)
            .size(width, height)
            .clip_rounded(radius)
            .pixels_fit(image.pixels(), SurfaceFit::Fill),
    )
}
