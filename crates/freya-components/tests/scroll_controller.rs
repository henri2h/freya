use freya::prelude::*;
use freya_core::prelude::Label;
use freya_testing::{TestingNode, prelude::*};
use std::time::Duration;

fn reported_position(test: &TestingRunner) -> String {
    test.find(|node, element| {
        Label::try_downcast(element)
            .filter(|label| label.text.starts_with("position"))
            .map(move |_| node)
    })
    .map(|node| {
        Label::try_downcast(&*node.element())
            .unwrap()
            .text
            .to_string()
    })
    .unwrap()
}

fn scrollview(test: &mut TestingRunner) -> TestingNode {
    test.find(|node, element| {
        Rect::try_downcast(element)
            .filter(|rect| rect.accessibility.builder.role() == AccessibilityRole::ScrollView)
            .map(move |_| node)
    })
    .unwrap()
}

fn end_config() -> ScrollConfig {
    ScrollConfig {
        default_vertical_position: ScrollPosition::End,
        ..Default::default()
    }
}

fn position_label(scroll_controller: ScrollController) -> impl IntoElement {
    let (_, scrolled_y): (i32, i32) = scroll_controller.into();
    label()
        .height(Size::px(0.))
        .text(format!("position {scrolled_y}"))
}

#[test]
pub fn virtual_scroll_view_starts_at_the_end() {
    fn app() -> impl IntoElement {
        let scroll_controller = use_scroll_controller(end_config);

        rect().child(position_label(scroll_controller)).child(
            VirtualScrollView::new_controlled(
                |item, _| {
                    label()
                        .key(item.index)
                        .height(Size::px(50.))
                        .text(format!("{} Hello, World!", item.index))
                        .into()
                },
                scroll_controller,
            )
            .length(30usize)
            .item_size(50.),
        )
    }

    let mut test = launch_test(app);
    test.sync_and_update();
    test.sync_and_update();

    let scrollview = scrollview(&mut test);
    let content = scrollview.children()[0].children()[0].children();

    assert_eq!(
        Label::try_downcast(&*content[0].element()).unwrap().text,
        "20 Hello, World!"
    );
    assert_eq!(reported_position(&test), "position -1000");
}

#[test]
pub fn controlled_scroll_view_clamps_programmatic_scrolls() {
    fn app() -> impl IntoElement {
        let mut scroll_controller = use_scroll_controller(ScrollConfig::default);
        let scroll_to_end = move |_| {
            scroll_controller.scroll_to_y(-10_000);
        };

        rect()
            .child(position_label(scroll_controller))
            .child(Button::new().on_press(scroll_to_end).child("Scroll"))
            .child(
                ScrollView::new_controlled(scroll_controller).children((0..30).map(|i| {
                    label()
                        .key(i)
                        .height(Size::px(50.))
                        .text(format!("{i} Hello, World!"))
                })),
            )
    }

    let mut test = launch_test(app);
    test.sync_and_update();
    test.click_cursor((10., 10.));
    test.sync_and_update();

    assert_ne!(reported_position(&test), "position -10000");
}

#[test]
pub fn scroll_view_starts_at_the_end() {
    fn app() -> impl IntoElement {
        let scroll_controller = use_scroll_controller(end_config);

        rect().child(position_label(scroll_controller)).child(
            ScrollView::new_controlled(scroll_controller).children((0..30).map(|i| {
                label()
                    .key(i)
                    .height(Size::px(50.))
                    .text(format!("{i} Hello, World!"))
            })),
        )
    }

    let mut test = launch_test(app);
    test.sync_and_update();
    test.sync_and_update();

    assert_eq!(reported_position(&test), "position -1000");
}

fn row_top(test: &TestingRunner, prefix: &str) -> f32 {
    test.find(|node, element| {
        Label::try_downcast(element)
            .filter(|label| label.text.starts_with(prefix))
            .map(move |_| node)
    })
    .unwrap()
    .layout()
    .area
    .min_y()
}

/// A smooth (line) wheel scroll on a bottom-anchored view must animate away
/// from the bottom, not snap back to it until the animation settles.
#[test]
pub fn bottom_anchored_wheel_scroll_animates_up() {
    fn app() -> impl IntoElement {
        let scroll_controller = use_scroll_controller(|| ScrollConfig {
            default_vertical_position: ScrollPosition::End,
            vertical_anchor: ScrollAnchor::Bottom,
            ..Default::default()
        });

        rect().child(position_label(scroll_controller)).child(
            ScrollView::new_controlled(scroll_controller).children((0..30).map(|i| {
                label()
                    .key(i)
                    .height(Size::px(50.))
                    .text(format!("{i} Hello, World!"))
            })),
        )
    }

    let mut test = launch_test(app);
    test.sync_and_update();
    test.sync_and_update();
    assert_eq!(reported_position(&test), "position -1000");
    let resting_top = row_top(&test, "29 ");

    test.send_event(PlatformEvent::Wheel {
        name: WheelEventName::Wheel,
        scroll: (0., 100.).into(),
        cursor: (100., 100.).into(),
        source: WheelSource::Line,
    });
    test.sync_and_update();

    test.poll_n(Duration::from_millis(10), 2);
    let mid_top = row_top(&test, "29 ");
    assert!(
        mid_top > resting_top,
        "mid-animation the last row should move down from {resting_top}, got {mid_top}"
    );

    test.poll(Duration::from_millis(10), Duration::from_millis(500));
    assert_eq!(reported_position(&test), "position -900");
    assert!((row_top(&test, "29 ") - (resting_top + 100.)).abs() < 0.5);
}

fn row_bottom(test: &TestingRunner, prefix: &str) -> f32 {
    test.find(|node, element| {
        Label::try_downcast(element)
            .filter(|label| label.text.starts_with(prefix))
            .map(move |_| node)
    })
    .unwrap()
    .layout()
    .area
    .max_y()
}

/// The last row growing by itself (a chat message getting a reaction) must
/// not push its bottom out of a bottom-anchored view parked at the end: the
/// scroll view doesn't re-render for it, only the row does.
#[test]
pub fn bottom_anchored_view_follows_the_last_row_growing() {
    #[derive(PartialEq)]
    struct GrowingRow;
    impl Component for GrowingRow {
        fn render(&self) -> impl IntoElement {
            let mut height = use_state(|| 50.);
            use_hook(move || {
                spawn(async move {
                    timer(Duration::from_millis(50)).await;
                    height.set(90.);
                })
            });
            label()
                .height(Size::px(*height.read()))
                .text("last Hello, World!")
        }
    }

    fn app() -> impl IntoElement {
        let scroll_controller = use_scroll_controller(|| ScrollConfig {
            default_vertical_position: ScrollPosition::End,
            vertical_anchor: ScrollAnchor::Bottom,
            ..Default::default()
        });
        ScrollView::new_controlled(scroll_controller)
            .children((0..30).map(|i| {
                label()
                    .key(i)
                    .height(Size::px(50.))
                    .text(format!("{i} Hello, World!"))
                    .into_element()
            }))
            .child(rect().key(30).child(GrowingRow))
    }

    let mut test = launch_test(app);
    test.sync_and_update();
    test.sync_and_update();
    let resting_bottom = row_bottom(&test, "last ");

    test.poll(Duration::from_millis(10), Duration::from_millis(200));
    let grown_bottom = row_bottom(&test, "last ");
    assert!(
        (grown_bottom - resting_bottom).abs() < 0.5,
        "the last row's bottom should stay at {resting_bottom}, got {grown_bottom}"
    );
}

thread_local! {
    static FOOTER: std::cell::Cell<f32> = const { std::cell::Cell::new(0.) };
}

/// Parked at the bottom by hand (not `ScrollPosition::End`), then the last
/// row grows or the viewport shrinks (a bar appearing under it): the last
/// row stays fully visible.
#[test]
pub fn bottom_anchored_view_scrolled_to_the_end_keeps_the_last_row() {
    #[derive(PartialEq)]
    struct GrowingRow;
    impl Component for GrowingRow {
        fn render(&self) -> impl IntoElement {
            let mut height = use_state(|| 50.);
            use_hook(move || {
                spawn(async move {
                    timer(Duration::from_millis(300)).await;
                    height.set(90.);
                })
            });
            label()
                .height(Size::px(*height.read()))
                .text("last Hello, World!")
        }
    }

    fn app() -> impl IntoElement {
        let mut scroll_controller = use_scroll_controller(|| ScrollConfig {
            default_vertical_position: ScrollPosition::End,
            vertical_anchor: ScrollAnchor::Bottom,
            ..Default::default()
        });
        let mut footer = use_state(|| 0f32);
        use_hook(move || {
            spawn(async move {
                // Scrolled up then back down by hand.
                timer(Duration::from_millis(50)).await;
                scroll_controller.scroll_to_y(-500);
                timer(Duration::from_millis(50)).await;
                scroll_controller.scroll_to_y(-100_000);
                timer(Duration::from_millis(400)).await;
                footer.set(40.);
            })
        });
        FOOTER.with(|f| f.set(*footer.read()));
        rect()
            .expanded()
            .content(Content::Flex)
            .child(
                ScrollView::new_controlled(scroll_controller)
                    .height(Size::flex(1.))
                    .children((0..30).map(|i| {
                        label()
                            .key(i)
                            .height(Size::px(50.))
                            .text(format!("{i} Hello, World!"))
                            .into_element()
                    }))
                    .child(rect().key(30).child(GrowingRow)),
            )
            .child(rect().height(Size::px(*footer.read())))
    }

    let mut test = launch_test(app);
    test.sync_and_update();
    test.poll(Duration::from_millis(10), Duration::from_millis(200));
    let parked = row_bottom(&test, "last ");

    // The row grows.
    test.poll(Duration::from_millis(10), Duration::from_millis(250));
    let grown = row_bottom(&test, "last ");
    assert!(
        (grown - parked).abs() < 0.5,
        "after growing: bottom should stay at {parked}, got {grown}"
    );

    // A 40px bar appears under the view.
    test.poll(Duration::from_millis(10), Duration::from_millis(300));
    assert_eq!(FOOTER.with(|f| f.get()), 40.);
    let shrunk = row_bottom(&test, "last ");
    assert!(
        (shrunk - (parked - 40.)).abs() < 0.5,
        "after the viewport shrank: bottom should be at {}, got {shrunk}",
        parked - 40.
    );
}
