#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]
//! Reproduction for a scroll view that is supposed to stay at its bottom while
//! content is added *above* the viewport — the way a chat timeline backfills
//! older messages.
//!
//! Two behaviours to watch, both consequences of the scroll offset being stored
//! as a distance from the *top*:
//!
//! 1. **Short content hangs from the top.** Press "prepend" once. Until the
//!    content is taller than the viewport it sits at the top, then jumps to the
//!    bottom the moment it overflows — everything already on screen moves by the
//!    difference.
//!
//! 2. **Growth above the viewport drags the bottom away.** Once scrolled to the
//!    bottom, press "prepend": the offset was measured from the top, so the
//!    bottom is now that much further down and the view is left stranded above
//!    it. "prepend + resnap" is how an app works around this today — it asks for
//!    the end again *after* the content grew, which corrects it a layout pass
//!    late, and that late correction is visible as a jump.
//!
//! The readout under the buttons is the distance from the bottom: 0 means
//! parked at the newest item, anything else is drift.
use freya::prelude::*;

fn main() {
    launch(
        LaunchConfig::new().with_window(
            WindowConfig::new(app)
                .with_size(560., 640.)
                .with_title("ScrollView bottom anchoring"),
        ),
    )
}

/// Heights vary the way messages do, so the drift is not a round number that
/// could be produced by some uniform-item shortcut.
fn item_height(id: usize) -> f32 {
    40. + (id % 5) as f32 * 22.
}

fn app() -> impl IntoElement {
    // Flip to `ScrollAnchor::Top` to see the behaviour this exists to fix.
    let mut scroll_controller = use_scroll_controller(|| ScrollConfig {
        default_vertical_position: ScrollPosition::End,
        vertical_anchor: ScrollAnchor::Bottom,
        ..Default::default()
    });

    // `ids` are the "messages". Prepending pushes older ones on the front, the
    // same shape as a backwards pagination.
    let mut ids = use_state(|| (0..3usize).collect::<Vec<_>>());
    let mut next_older = use_state(|| usize::MAX);
    let mut next_newer = use_state(|| 3usize);
    let mut size = use_state(SizedEventData::default);

    let mut prepend = move |resnap: bool| {
        let mut older = Vec::new();
        for _ in 0..8 {
            let id = *next_older.peek();
            older.push(id);
            next_older.set(id - 1);
        }
        older.reverse();
        older.extend(ids.peek().iter().copied());
        ids.set(older);

        if resnap {
            // What an app is forced to do without a bottom anchor, and the
            // reason the correction is visible: the content has already grown by
            // the time this runs.
            scroll_controller.scroll_to(ScrollPosition::End, Direction::Vertical);
        }
    };

    let content_h = size.read().inner_sizes.height;
    let viewport_h = size.read().area.height();
    let (_, y) = Into::<(f64, f64)>::into(scroll_controller);
    // At the true bottom this is 0. Positive means the viewport is stranded
    // above the newest item.
    let from_bottom = ((content_h.max(viewport_h) - viewport_h) as f64 - y).round();

    rect()
        .vertical()
        .expanded()
        .content(Content::Flex)
        .background((250, 250, 252))
        .child(
            rect()
                .horizontal()
                .width(Size::fill())
                .padding(Gaps::new_all(8.))
                .spacing(8.)
                .cross_align(Alignment::Center)
                .child(
                    Button::new()
                        .on_press(move |_| prepend(false))
                        .child("prepend"),
                )
                .child(
                    Button::new()
                        .on_press(move |_| prepend(true))
                        .child("prepend + resnap"),
                )
                .child(
                    Button::new()
                        .on_press(move |_| {
                            let id = *next_newer.peek();
                            let mut all = ids.peek().clone();
                            all.push(id);
                            ids.set(all);
                            next_newer.set(id + 1);
                        })
                        .child("append"),
                )
                .child(
                    Button::new()
                        .on_press(move |_| {
                            scroll_controller.scroll_to(ScrollPosition::End, Direction::Vertical);
                        })
                        .child("to bottom"),
                ),
        )
        .child(
            label()
                .width(Size::fill())
                .padding(Gaps::new(0., 8., 6., 8.))
                .font_size(13.)
                .color(if from_bottom.abs() < 1. {
                    (0, 120, 60)
                } else {
                    (190, 30, 30)
                })
                .text(format!(
                    "from_bottom {from_bottom}   y {y}   content {content_h:.0}   viewport {viewport_h:.0}   items {}",
                    ids.read().len()
                )),
        )
        .child(
            ScrollView::new_controlled(scroll_controller)
                .width(Size::fill())
                .height(Size::flex(1.))
                .on_sized(move |e: Event<SizedEventData>| size.set_if_modified(e.clone()))
                .children(ids.read().iter().map(|id| {
                    let newest = ids.read().last().copied() == Some(*id);
                    rect()
                        .key(*id)
                        .width(Size::fill())
                        .height(Size::px(item_height(*id)))
                        .margin(Gaps::new(3., 8., 3., 8.))
                        .corner_radius(8.)
                        .center()
                        .background(if newest {
                            (0, 119, 182)
                        } else {
                            (206, 212, 218)
                        })
                        .child(
                            label()
                                .font_size(13.)
                                .color(if newest { (255, 255, 255) } else { (40, 40, 40) })
                                .text(if *id == usize::MAX || *id > 1_000_000 {
                                    format!("older {}", usize::MAX - *id)
                                } else {
                                    format!("item {id}")
                                }),
                        )
                })),
        )
}
