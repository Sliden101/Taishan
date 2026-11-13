use crate::prelude::*;
use crate::ui::theme::*;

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

pub(crate) fn cover_art(novel: &Novel, p: Paint, width: f32, height: f32) -> El {
    cover_art_rounded(novel, p, width, height, width * 0.08)
}

pub(crate) fn cover_art_rounded(
    novel: &Novel,
    p: Paint,
    width: f32,
    height: f32,
    corner: f32,
) -> El {
    let top = oklch(if p.dark { 0.42 } else { 0.62 }, 0.115, novel.hue);
    let bottom = oklch(if p.dark { 0.22 } else { 0.38 }, 0.095, novel.hue + 26.0);
    el().size(width, height)
        .radius(corner)
        .linear_gradient(0.85, [(0.0, top), (1.0, bottom)])
        .clip_rounded(corner)
        .child(
            el().absolute(width * 0.52, -height * 0.12)
                .size(width * 0.85, width * 0.85)
                .radius(width * 0.425)
                .fill(oklcha(1.0, 0.0, 0.0, 0.09)),
        )
        .child(
            el().absolute(-width * 0.15, height * 0.55)
                .size(width * 0.7, width * 0.7)
                .radius(width * 0.35)
                .fill(oklcha(0.0, 0.0, 0.0, 0.07)),
        )
}

pub(crate) fn cover(novel: &Novel, p: Paint, width: f32, height: f32) -> El {
    let initials: String = novel
        .title
        .split_whitespace()
        .take(2)
        .filter_map(|w| w.chars().next())
        .collect();
    let small = width < 90.0;
    cover_art(novel, p, width, height).child(
        col()
            .w_full()
            .h_full()
            .padding(if small { 9.0 } else { 13.0 })
            .justify_between()
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .child(
                        text(initials)
                            .font(TextStyle::new(if small { 11.0 } else { 15.0 }, 800.0))
                            .color(oklcha(1.0, 0.0, 0.0, 0.72)),
                    )
                    .child(
                        el().size(if small { 5.0 } else { 6.0 }, if small { 5.0 } else { 6.0 })
                            .radius(3.0)
                            .fill(oklcha(1.0, 0.0, 0.0, 0.55)),
                    ),
            )
            .child(
                col()
                    .gap(3.0)
                    .child(
                        text(novel.title)
                            .font(
                                TextStyle::new(if small { 9.0 } else { 12.5 }, 700.0)
                                    .lh(if small { 11.0 } else { 15.0 }),
                            )
                            .color(p.cover_ink)
                            .wrap()
                            .w_full(),
                    )
                    .child(
                        text(novel.author)
                            .font(TextStyle::new(if small { 7.5 } else { 9.5 }, 500.0))
                            .color(oklcha(1.0, 0.0, 0.0, 0.72))
                            .truncate(),
                    ),
            ),
    )
}
