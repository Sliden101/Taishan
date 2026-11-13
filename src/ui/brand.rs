use crate::prelude::*;
use crate::ui::theme::*;

pub(crate) fn brand_mark(size: f32, radius: f32, p: Paint) -> El {
    el().size(size, size)
        .radius(radius)
        .linear_gradient(
            0.8,
            [(0.0, p.accent), (1.0, oklch(0.55, 0.14, ACCENT_HUE + 30.0))],
        )
        .center()
        .child(
            text("T")
                .font(TextStyle::new(size * 0.48, 800.0))
                .color(p.accent_text),
        )
}
