use crate::prelude::*;

pub(crate) fn kinetic_wheel(el: El, key: &str) -> El {
    let wheel_key = key.to_string();
    el.on_wheel(move |s: &mut State, ev: WheelEvent, tx: &mut Tx| {
        s.kinetic_wheel(&wheel_key, ev, tx)
    })
}

pub(crate) fn scroll_page(key: &str, content: El, motion: &Rc<RefCell<ScrollKinetics>>) -> El {
    scroll_page_pad(key, content, motion, 28.0)
}

pub(crate) fn scroll_page_pad(
    key: &str,
    content: El,
    motion: &Rc<RefCell<ScrollKinetics>>,
    pad: f32,
) -> El {
    let wheel_key = key.to_string();
    let track_key = key.to_string();
    let motion = motion.clone();
    col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .on_wheel(move |s: &mut State, ev: WheelEvent, tx: &mut Tx| {
            s.kinetic_wheel(&wheel_key, ev, tx)
        })
        .on_scroll_offset(move |at| motion.borrow_mut().track(&track_key, at))
        .scroll_edge_fade(20.0)
        .child(
            col()
                .w_full()
                .padding(pad)
                .pb(pad + 8.0)
                .gap(26.0)
                .child(content),
        )
}
