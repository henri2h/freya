use std::time::Duration;

use freya::prelude::*;
use freya_testing::prelude::*;

fn app() -> impl IntoElement {
    let value = use_state(|| "hello world".to_string());
    rect()
        .padding(Gaps::new(100., 0., 0., 0.))
        .child(Input::new(value).width(Size::px(300.)))
        .child(format!("value={}", value.read()))
}

fn label_with(test: &TestingRunner, text: &str) -> bool {
    test.find(|_, element| Label::try_downcast(element).filter(|l| l.text.as_ref() == text))
        .is_some()
}

fn menu_item(test: &TestingRunner, text: &str) -> Option<CursorPoint> {
    test.find(|node, element| {
        Label::try_downcast(element)
            .filter(|l| l.text.as_ref() == text)
            .map(|_| node.layout().area.center().to_f64())
    })
}

fn long_press(test: &mut TestingRunner, at: (f64, f64), jitter: f64) {
    test.press_touch_at(at);
    test.poll(Duration::from_millis(20), Duration::from_millis(600));
    // A resting finger still moves a little.
    test.move_touch_to((at.0 + jitter, at.1));
    test.release_touch_at((at.0 + jitter, at.1));
    test.sync_and_update();
}

#[test]
pub fn long_press_selects_the_word_under_the_finger() {
    let mut test = launch_test(app);
    test.sync_and_update();
    // "world": the second word.
    long_press(&mut test, (75., 115.), 0.);
    assert!(
        menu_item(&test, "Copy").is_some(),
        "edit menu after a long press"
    );

    let cut = menu_item(&test, "Cut").unwrap();
    test.click_at(cut);
    test.sync_and_update();
    assert!(label_with(&test, "value=hello "), "cut takes only the word");
    // The input stays focused, ready to type.
    test.write_text("x");
    test.sync_and_update();
    assert!(label_with(&test, "value=hello x"));
}

#[test]
pub fn a_jittering_finger_keeps_the_selection() {
    let mut test = launch_test(app);
    test.sync_and_update();
    long_press(&mut test, (20., 115.), 2.);
    assert!(
        menu_item(&test, "Copy").is_some(),
        "the word stays selected"
    );
}

#[test]
pub fn short_tap_shows_no_menu() {
    let mut test = launch_test(app);
    test.sync_and_update();
    test.press_touch_at((20., 115.));
    test.release_touch_at((20., 115.));
    test.poll(Duration::from_millis(20), Duration::from_millis(600));
    assert!(menu_item(&test, "Copy").is_none());
    assert!(menu_item(&test, "Paste").is_none());
}
