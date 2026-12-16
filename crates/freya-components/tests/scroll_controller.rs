use std::time::Duration;

use freya::prelude::*;
use freya_core::prelude::Label;
use freya_testing::prelude::*;

fn reported_position(test: &TestingRunner) -> String {
    test.query(&find::text_matching(|text| text.starts_with("position")))
        .first()
        .map(|node| {
            Label::try_downcast(&*node.element())
                .unwrap()
                .text
                .to_string()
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
    let scrolled_y = scroll_controller.position().read().y;
    label()
        .height(Size::px(0.))
        .text(format!("position {scrolled_y}"))
}

#[test]
fn position_read_subscribes_but_peek_does_not() {
    for subscribe in [false, true] {
        let (mut test, mut controller) = TestingRunner::new(
            move || {
                let position = use_consume::<ScrollController>().position();
                let position = if subscribe {
                    position.read()
                } else {
                    position.peek()
                };
                label().text(format!("position {}", position.y))
            },
            (500., 500.).into(),
            |runner| runner.provide_root_context(|| ScrollController::new(0., 0.)),
            1.,
        );
        test.sync_and_update();
        assert_eq!(reported_position(&test), "position 0");

        let position = controller.position();
        controller.scroll_to_y(50.);
        test.sync_and_update();

        assert_eq!(*position.peek(), ScrollPoint::new(0., 50.));
        let expected = if subscribe {
            "position 50"
        } else {
            "position 0"
        };
        assert_eq!(reported_position(&test), expected);
    }
}

#[test]
fn smooth_scroll_settles_at_large_offsets() {
    for offset in [
        2_500_000_000.,
        25_000_000_000_000_000.,
        2_500_000_000_000_000_000.,
    ] {
        let start = ScrollPoint::new(0., offset);
        let target = ScrollPoint::new(0., offset + 1024.);
        let (mut test, mut controller) = TestingRunner::new(
            rect,
            (500., 500.).into(),
            |runner| runner.provide_root_context(|| ScrollController::new(start.x, start.y)),
            1.,
        );
        test.sync_and_update();

        test.run_in(|| {
            controller.animate_from(start);
            assert!(controller.scroll_to_y(target.y));
            assert_eq!(controller.animated_position(target), start);
        });

        // The fallback distinguishes completion from positions that round to the target.
        let fallback = ScrollPoint::zero();
        let mut previous_position = start.y;
        let mut settled = false;
        for _ in 0..120 {
            test.poll_n(Duration::from_millis(8), 1);
            let position = test.run_in(|| controller.animated_position(fallback));
            if position == fallback {
                settled = true;
                break;
            }
            assert!((previous_position..=target.y).contains(&position.y));
            previous_position = position.y;
        }

        assert!(settled, "scroll did not settle from {offset}");
        assert_eq!(test.run_in(|| controller.animated_position(target)), target);
    }
}

#[test]
fn follower_views_preserve_controller_bounds() {
    for virtual_follower in [false, true] {
        let (mut test, mut controller) = TestingRunner::new(
            move || {
                let controller = use_consume::<ScrollController>();
                rect()
                    .horizontal()
                    .child(
                        ScrollView::new()
                            .scroll_controller(controller)
                            .width(Size::px(400.))
                            .show_scrollbar(false)
                            .child(rect().width(Size::px(2000.)).height(Size::px(2000.))),
                    )
                    .child(if virtual_follower {
                        VirtualScrollView::new(|item, _| {
                            rect().key(item.index).height(Size::px(item.size))
                        })
                        .length(1usize)
                        .item_size(50.)
                        .width(Size::px(100.))
                        .show_scrollbar(false)
                        .follow_scroll_controller(controller)
                        .into_element()
                    } else {
                        ScrollView::new()
                            .width(Size::px(100.))
                            .show_scrollbar(false)
                            .follow_scroll_controller(controller)
                            .child(rect().height(Size::px(50.)))
                            .into_element()
                    })
            },
            (500., 500.).into(),
            |runner| runner.provide_root_context(|| ScrollController::new(0., 0.)),
            1.,
        );
        test.sync_and_update();
        let bounds = *controller.bounds.peek();
        assert_eq!(bounds, Some(((2000., 2000.).into(), (400., 500.).into())));

        controller.scroll_to_x(200.);
        controller.scroll_to_y(300.);
        test.sync_and_update();
        assert_eq!(*controller.position().peek(), (200., 300.).into());
        assert_eq!(*controller.bounds.peek(), bounds);

        test.scroll_at((450., 100.), (0., -100.));
        assert_eq!(*controller.position().peek(), (200., 400.).into());
        assert_eq!(*controller.bounds.peek(), bounds);

        test.scroll_at((450., 100.), (-100., 0.));
        assert_eq!(*controller.position().peek(), (300., 400.).into());
        assert_eq!(*controller.bounds.peek(), bounds);
    }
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

    let scrollview = test.query(&find::role(AccessibilityRole::ScrollView)).get();
    let content = scrollview.children()[0].children()[0].children();

    assert_eq!(
        Label::try_downcast(&*content[0].element()).unwrap().text,
        "20 Hello, World!"
    );
    assert_eq!(reported_position(&test), "position 1000");
}

#[test]
fn virtual_scroll_view_updates_bounds_when_offscreen_rows_are_appended() {
    let (mut test, (mut controller, mut row_count)) = TestingRunner::new(
        || {
            let (controller, row_count) = use_consume::<(ScrollController, State<usize>)>();
            VirtualScrollView::new_controlled(
                |item, _| {
                    label()
                        .key(item.index)
                        .height(Size::px(item.size))
                        .text(format!("Row {}", item.index + 1))
                },
                controller,
            )
            .length(*row_count.read())
            .item_size(|_| 25.)
        },
        (500., 500.).into(),
        |runner| {
            runner.provide_root_context(|| {
                (ScrollController::new(0., 2000.), State::create(100usize))
            })
        },
        1.,
    );
    test.sync_and_update();
    test.sync_and_update();
    assert!(test.query(&find::text("Row 100")).first().is_some());

    test.run_in(|| row_count.set(140));
    test.sync_and_update();
    assert_eq!(test.run_in(|| controller.position().peek().y), 2000.);
    test.scroll_at((100., 100.), (0., -2000.));
    assert!(test.query(&find::text("Row 140")).first().is_some());

    test.run_in(|| {
        row_count.set(180);
        controller.scroll_to(ScrollPosition::End, Direction::Vertical);
    });
    test.sync_and_update();
    assert_eq!(test.run_in(|| controller.position().peek().y), 4000.);
    assert!(test.query(&find::text("Row 180")).first().is_some());

    test.run_in(|| row_count.set(220));
    test.sync_and_update();
    assert_eq!(test.run_in(|| controller.position().peek().y), 4000.);
}

#[test]
pub fn controlled_scroll_view_clamps_programmatic_scrolls() {
    fn app() -> impl IntoElement {
        let mut scroll_controller = use_scroll_controller(ScrollConfig::default);
        let scroll_to_end = move |_| {
            scroll_controller.scroll_to_y(10_000.);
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
    test.click_at((10., 10.));
    test.sync_and_update();

    assert_ne!(reported_position(&test), "position 10000");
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

    assert_eq!(reported_position(&test), "position 1000");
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
    assert_eq!(reported_position(&test), "position 1000");
    let resting_top = row_top(&test, "29 ");

    test.send_event(PlatformEvent::Wheel {
        name: WheelEventName::Wheel,
        scroll: (0., 100.).into(),
        cursor: (100., 100.).into(),
        delta: WheelDelta::Line,
        source: WheelSource::Wheel,
        phase: TouchPhase::Moved,
    });
    test.sync_and_update();

    test.poll_n(Duration::from_millis(10), 2);
    let mid_top = row_top(&test, "29 ");
    assert!(
        mid_top > resting_top,
        "mid-animation the last row should move down from {resting_top}, got {mid_top}"
    );

    test.poll(Duration::from_millis(10), Duration::from_millis(500));
    assert_eq!(reported_position(&test), "position 900");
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
                scroll_controller.scroll_to_y(500.);
                timer(Duration::from_millis(50)).await;
                scroll_controller.scroll_to_y(100_000.);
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

thread_local! {
    static KEYBOARD: std::cell::Cell<f32> = const { std::cell::Cell::new(0.) };
}

/// Scrolled up while something under the view (a keyboard) shrinks it, then
/// that goes away: the distance from the end is longer than the view can now
/// scroll, and must be clamped, or the content hangs below the top edge with
/// its end hidden under the bottom one.
#[test]
pub fn bottom_anchored_view_clamps_when_the_viewport_grows_back() {
    fn app() -> impl IntoElement {
        let mut scroll_controller = use_scroll_controller(|| ScrollConfig {
            default_vertical_position: ScrollPosition::End,
            vertical_anchor: ScrollAnchor::Bottom,
            ..Default::default()
        });
        let mut keyboard = use_state(|| 0f32);
        use_hook(move || {
            spawn(async move {
                timer(Duration::from_millis(50)).await;
                keyboard.set(400.);
                timer(Duration::from_millis(50)).await;
                // Scrolled up (from the start: 200px down the content) while
                // the view is 100px tall.
                scroll_controller.scroll_to_y(200.);
                timer(Duration::from_millis(50)).await;
                keyboard.set(0.);
            })
        });
        KEYBOARD.with(|k| k.set(*keyboard.read()));
        rect()
            .expanded()
            .content(Content::Flex)
            .child(
                ScrollView::new_controlled(scroll_controller)
                    .height(Size::flex(1.))
                    .children((0..11).map(|i| {
                        label()
                            .key(i)
                            .height(Size::px(50.))
                            .text(format!("{i} Hello, World!"))
                            .into_element()
                    })),
            )
            .child(rect().height(Size::px(*keyboard.read())))
    }

    let mut test = launch_test(app);
    test.sync_and_update();
    test.poll(Duration::from_millis(10), Duration::from_millis(300));
    assert_eq!(KEYBOARD.with(|k| k.get()), 0.);
    let view_top = test
        .query(&find::role(AccessibilityRole::ScrollView))
        .get()
        .layout()
        .area
        .min_y();
    let first_top = row_top(&test, "0 ");
    assert!(
        first_top <= view_top + 0.5,
        "the content should start at the view's top {view_top}, got {first_top}"
    );
}

thread_local! {
    static ROWS: std::cell::Cell<usize> = const { std::cell::Cell::new(20) };
}

/// Scrolled up in a bottom-anchored view, rows arriving at the end (chat
/// messages) don't move what is on screen once reported; at the end the
/// view follows them.
#[test]
pub fn bottom_anchored_view_keeps_content_when_rows_arrive() {
    fn app() -> impl IntoElement {
        let mut scroll_controller = use_scroll_controller(|| ScrollConfig {
            default_vertical_position: ScrollPosition::End,
            vertical_anchor: ScrollAnchor::Bottom,
            ..Default::default()
        });
        let mut rows = use_state(|| 20usize);
        use_hook(move || {
            spawn(async move {
                timer(Duration::from_millis(50)).await;
                scroll_controller.scroll_to_distance_from_end(300., false);
                timer(Duration::from_millis(50)).await;
                rows.set(22);
                scroll_controller.content_added_at_end(100., 32.);
            })
        });
        ROWS.with(|r| r.set(*rows.read()));
        ScrollView::new_controlled(scroll_controller).children((0..*rows.read()).map(|i| {
            label()
                .key(i)
                .height(Size::px(50.))
                .text(format!("{i} Hello, World!"))
                .into_element()
        }))
    }

    let mut test = launch_test(app);
    test.sync_and_update();
    test.poll(Duration::from_millis(10), Duration::from_millis(80));
    let before = row_top(&test, "5 ");
    test.poll(Duration::from_millis(10), Duration::from_millis(100));
    assert_eq!(ROWS.with(|r| r.get()), 22);
    let after = row_top(&test, "5 ");
    assert!(
        (after - before).abs() < 0.5,
        "row 5 should stay at {before}, got {after}"
    );
}
