use std::time::{
    Duration,
    Instant,
};

use freya::prelude::*;
use freya_core::prelude::Label;
use freya_testing::prelude::*;

fn setup(virtualized: bool, platform: TargetPlatform) -> (TestingRunner, ScrollController) {
    let (mut test, controller) = TestingRunner::new(
        move || {
            let controller = use_consume::<ScrollController>();
            if virtualized {
                VirtualScrollView::new_controlled(
                    |item, _| rect().key(item.index).height(Size::px(50.)),
                    controller,
                )
                .length(100usize)
                .item_size(50.)
                .into_element()
            } else {
                ScrollView::new_controlled(controller)
                    .child(rect().height(Size::px(5000.)))
                    .into_element()
            }
        },
        (500., 500.).into(),
        |runner| {
            TargetPlatform::set(platform);
            runner.provide_root_context(|| ScrollController::new(0., 0.))
        },
        1.,
    );
    test.sync_and_update();
    (test, controller)
}

fn wheel(test: &mut TestingRunner, phase: TouchPhase, delta: f64) {
    test.send_event(PlatformEvent::Wheel {
        name: WheelEventName::Wheel,
        scroll: (0., delta).into(),
        cursor: (5., 5.).into(),
        delta: WheelDelta::Pixel,
        source: WheelSource::Finger,
        phase,
    });
    test.sync_and_update();
}

/// Upper bound of how far a fling catches up on release: it advances by the
/// time since the drag's last move (at most 50 ms) at no more than `speed`.
fn max_catch_up(speed: f64, last_move: Instant) -> f64 {
    speed * last_move.elapsed().as_secs_f64().min(0.05) + 1.
}

fn position(test: &TestingRunner, controller: ScrollController) -> (f64, f64) {
    test.run_in(|| {
        let target = *controller.position().peek();
        let rendered = controller.animated_position(target);
        (rendered.y, target.y)
    })
}

#[test]
fn linux_scroll_gesture_smoothing_momentum_and_interruption() {
    for virtualized in [false, true] {
        let (mut test, controller) = setup(virtualized, TargetPlatform::Linux);
        wheel(&mut test, TouchPhase::Started, -40.);
        let (rendered, target) = position(&test, controller);
        assert_eq!(rendered, 0.);
        assert_eq!(target, 40.);

        test.poll(Duration::from_millis(8), Duration::from_millis(32));
        wheel(&mut test, TouchPhase::Moved, -40.);
        test.poll(Duration::from_millis(8), Duration::from_millis(32));
        wheel(&mut test, TouchPhase::Moved, -40.);
        let (rendered, target) = position(&test, controller);
        assert!(rendered > 0. && rendered < target);
        wheel(&mut test, TouchPhase::Ended, 0.);
        assert!(position(&test, controller).1 > target);

        test.poll(Duration::from_millis(8), Duration::from_millis(32));
        wheel(&mut test, TouchPhase::Started, 0.);
        wheel(&mut test, TouchPhase::Cancelled, 0.);
        let stopped = position(&test, controller);
        test.poll(Duration::from_millis(8), Duration::from_millis(150));
        assert_eq!(position(&test, controller), stopped);
    }
}

#[test]
fn linux_scroll_gesture_pause_does_not_fling() {
    for virtualized in [false, true] {
        let (mut test, controller) = setup(virtualized, TargetPlatform::Linux);
        wheel(&mut test, TouchPhase::Started, -40.);
        test.poll(Duration::from_millis(8), Duration::from_millis(32));
        wheel(&mut test, TouchPhase::Moved, -40.);
        test.poll(Duration::from_millis(8), Duration::from_millis(150));
        let target = position(&test, controller).1;
        wheel(&mut test, TouchPhase::Ended, 0.);
        assert_eq!(position(&test, controller).1, target);
    }
}

#[test]
fn android_touch_fling() {
    for virtualized in [false, true] {
        for direction in [-1., 1.] {
            let (mut test, mut controller) = setup(virtualized, TargetPlatform::Android);
            controller.scroll_to_y(2250.);
            test.sync_and_update();

            test.press_touch_at((100., 250.));
            let mut last_move = Instant::now();
            for step in 1..=3 {
                last_move = Instant::now();
                test.move_touch_to((100., 250. + direction * step as f64 * 10.));
            }
            let before_release = position(&test, controller).0;
            test.release_touch_at((100., 250. + direction * 30.));

            let (rendered, target) = position(&test, controller);
            // Continues from the last move, caught up by the time since it.
            // 10 px moves at most 1/120 s apart: under 1200 px/s.
            let ahead = (before_release - rendered) * direction;
            let max_ahead = max_catch_up(1500., last_move);
            assert!(
                (0. ..max_ahead).contains(&ahead),
                "{ahead} (max {max_ahead})"
            );
            assert!(target > 0. && target < 4500.);
            assert!((target - rendered) * direction < 0.);

            test.poll_n(Duration::from_millis(8), 4);
            let animated = position(&test, controller).0;
            assert!((animated - rendered) * direction < 0.);
            assert!((target - animated) * direction < 0.);
        }
    }
}

#[test]
fn other_platforms_keep_direct_pixel_scrolling() {
    for platform in [TargetPlatform::MacOs, TargetPlatform::Windows] {
        for virtualized in [false, true] {
            let (mut test, controller) = setup(virtualized, platform);
            wheel(&mut test, TouchPhase::Started, -40.);
            assert_eq!(position(&test, controller), (40., 40.));
            wheel(&mut test, TouchPhase::Moved, -40.);
            wheel(&mut test, TouchPhase::Ended, 0.);
            assert_eq!(position(&test, controller), (80., 80.));
        }
    }
}

thread_local! {
    static DRAG_CONTROLLER: std::cell::Cell<Option<ScrollController>> =
        const { std::cell::Cell::new(None) };
}

fn row(i: usize) -> Element {
    label()
        .key(i)
        .height(Size::px(50.))
        .text(format!("{i} row"))
        .into_element()
}

fn setup_drag(virtualized: bool, anchor: ScrollAnchor, scale: f64) -> TestingRunner {
    let (mut test, _) = TestingRunner::new(
        move || {
            let controller = use_scroll_controller(|| ScrollConfig {
                vertical_anchor: anchor,
                ..Default::default()
            });
            DRAG_CONTROLLER.with(|c| c.set(Some(controller)));
            if virtualized {
                VirtualScrollView::new_controlled(|item, _| row(item.index), controller)
                    .length(100usize)
                    .item_size(50.)
                    .into_element()
            } else {
                ScrollView::new_controlled(controller)
                    .children((0..100).map(row))
                    .into_element()
            }
        },
        (500., 1500.).into(),
        |runner| runner.provide_root_context(|| TargetPlatform::Android),
        scale,
    );
    test.sync_and_update();
    test
}

fn drag_controller() -> ScrollController {
    DRAG_CONTROLLER.with(|c| c.get()).expect("mounted")
}

/// Top of a row as painted, in physical pixels.
fn row_top(test: &TestingRunner, i: usize) -> f32 {
    let text = format!("{i} row");
    test.find(|node, element| {
        Label::try_downcast(element)
            .filter(|label| label.text == text)
            .map(move |_| node)
    })
    .unwrap()
    .layout()
    .area
    .min_y()
}

/// A slow drag on a high density screen moves by less than a logical pixel
/// per event. The content must stay under the finger at every move, not
/// lose or gain the fractions, nor step by whole logical pixels.
#[test]
fn touch_drag_follows_the_finger() {
    const SCALE: f64 = 2.75;
    for virtualized in [false, true] {
        for anchor in [ScrollAnchor::Top, ScrollAnchor::Bottom] {
            for direction in [-1., 1.] {
                let mut test = setup_drag(virtualized, anchor, SCALE);
                test.run_in(|| drag_controller().scroll_to_y(1000.));
                test.sync_and_update();

                // Physical pixels, as winit reports touches.
                let origin = 700.;
                let start = row_top(&test, 24);
                test.press_touch_at((300., origin));
                let mut claimed = None;
                for step in 1..=150 {
                    let finger = origin + direction * step as f64 * 2.;
                    test.move_touch_to((300., finger));
                    let top = row_top(&test, 24);
                    // Compared from the move that claimed the drag (past the slop).
                    if claimed.is_none() && top == start {
                        continue;
                    }
                    let (finger_from, top_from) = *claimed.get_or_insert((finger, top));
                    let error = (top - top_from) - (finger - finger_from) as f32;
                    assert!(
                        error.abs() <= 1.,
                        "virtualized {virtualized}, {anchor:?}, direction {direction}, \
                         step {step}: content is {error} physical pixels off the finger"
                    );
                }
                assert!(claimed.is_some(), "the drag never moved the content");
            }
        }
    }
}

/// Touchpads report fractions of a pixel per event: they must add up.
#[test]
fn fractional_pixel_scrolls_add_up() {
    for virtualized in [false, true] {
        for direction in [-1., 1.] {
            let (mut test, mut controller) = setup(virtualized, TargetPlatform::MacOs);
            controller.scroll_to_y(2000.);
            test.sync_and_update();
            for _ in 0..100 {
                wheel(&mut test, TouchPhase::Moved, direction * 0.4);
            }
            let expected = 2000. - direction * 40.;
            let reached = position(&test, controller).1;
            assert!(
                (reached - expected).abs() < 1e-6,
                "virtualized {virtualized}, direction {direction}: {reached} instead of {expected}"
            );
        }
    }
}

/// Android hands the last move and the lift over together: the fling must
/// start where that move left the content, not where it was last painted, or
/// the first fling frame repeats the previous one (a hitch on every fast
/// scroll) and the fling lands a frame short.
#[test]
fn fling_starts_from_the_last_move() {
    for virtualized in [false, true] {
        for direction in [-1., 1.] {
            let (mut test, mut controller) = setup(virtualized, TargetPlatform::Android);
            controller.scroll_to_y(2250.);
            test.sync_and_update();

            test.press_touch_at((100., 250.));
            for step in 1..=3 {
                test.move_touch_to((100., 250. + direction * step as f64 * 20.));
            }
            let painted = position(&test, controller).0;
            // The last move, not yet painted, then the lift: one batch.
            let last_move_at = Instant::now();
            test.send_event(PlatformEvent::Touch {
                name: TouchEventName::TouchMove,
                location: (100., 250. + direction * 80.).into(),
                finger_id: 0,
                phase: TouchPhase::Moved,
                force: None,
            });
            test.release_touch_at((100., 250. + direction * 80.));

            let (rendered, _) = position(&test, controller);
            let last_move = painted - direction * 20.;
            let ahead = (last_move - rendered) * direction;
            // 20 px moves at most 1/120 s apart: under 2400 px/s.
            let max_ahead = max_catch_up(3000., last_move_at);
            assert!(
                (0. ..max_ahead).contains(&ahead),
                "virtualized {virtualized}, direction {direction}: {ahead} past the last move \
                 (max {max_ahead})"
            );
        }
    }
}

/// A hard flick (12000 px/s here) flings at its speed: the release speed is
/// capped well above what a finger reaches.
#[test]
fn hard_flicks_are_not_capped() {
    for virtualized in [false, true] {
        let (mut test, _) = TestingRunner::new(
            move || {
                let controller = use_scroll_controller(ScrollConfig::default);
                DRAG_CONTROLLER.with(|c| c.set(Some(controller)));
                if virtualized {
                    VirtualScrollView::new_controlled(
                        |item, _| rect().key(item.index).height(Size::px(50.)),
                        controller,
                    )
                    .length(2000usize)
                    .item_size(50.)
                    .into_element()
                } else {
                    ScrollView::new_controlled(controller)
                        .child(rect().height(Size::px(100_000.)))
                        .into_element()
                }
            },
            (500., 500.).into(),
            |runner| runner.provide_root_context(|| TargetPlatform::Android),
            1.,
        );
        test.sync_and_update();

        // Moves handled back to back count as 1/120 s apart: 100 px each.
        test.press_touch_at((100., 450.));
        for step in 1..=4 {
            test.move_touch_to((100., 450. - step as f64 * 100.));
        }
        test.release_touch_at((100., 50.));

        let target = test.run_in(|| {
            let position = *drag_controller().position().peek();
            position.y
        });
        assert!(
            target > 12_000.,
            "virtualized {virtualized}: a 12000 px/s flick only aims at {target}"
        );
    }
}
