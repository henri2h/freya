use std::{
    cell::RefCell,
    collections::VecDeque,
    rc::Rc,
    time::{
        Duration,
        Instant,
    },
};

use tiny_notify::BroadcastNotify;

use crate::prelude::consume_root_context;

/// Frame intervals kept to estimate the display's frame period.
const PERIOD_SAMPLES: usize = 15;
/// Frame intervals outside this range are not back to back frames
/// (idle gaps, or several frames at once): ignored for the period.
const PERIOD_RANGE: (Duration, Duration) = (Duration::from_millis(4), Duration::from_millis(40));

struct Frames {
    last: Instant,
    intervals: VecDeque<Duration>,
    period: Duration,
}

impl Frames {
    fn new() -> Self {
        Self {
            last: Instant::now(),
            intervals: VecDeque::with_capacity(PERIOD_SAMPLES),
            period: Duration::from_secs_f64(1. / 60.),
        }
    }

    fn rendered(&mut self, now: Instant) {
        let interval = now.saturating_duration_since(self.last);
        self.last = now;
        if !(PERIOD_RANGE.0..=PERIOD_RANGE.1).contains(&interval) {
            return;
        }
        if self.intervals.len() == PERIOD_SAMPLES {
            self.intervals.pop_front();
        }
        self.intervals.push_back(interval);
        let mut sorted = self.intervals.iter().copied().collect::<Vec<_>>();
        sorted.sort();
        self.period = sorted[sorted.len() / 2];
    }
}

/// Sends frame notifications to the [`RenderingTicker`].
#[derive(Clone)]
pub struct RenderingTickerSender {
    notify: BroadcastNotify,
    frames: Rc<RefCell<Frames>>,
}

impl RenderingTickerSender {
    /// A frame was rendered.
    pub fn notify(&self) {
        self.frames.borrow_mut().rendered(Instant::now());
        self.notify.notify();
    }
}

/// Receives frame notifications.
#[derive(Clone)]
pub struct RenderingTicker {
    notify: BroadcastNotify,
    frames: Rc<RefCell<Frames>>,
}

impl RenderingTicker {
    #[track_caller]
    pub fn get() -> Self {
        consume_root_context()
    }

    pub fn new() -> (RenderingTickerSender, Self) {
        let notify = BroadcastNotify::new();
        let frames = Rc::new(RefCell::new(Frames::new()));
        (
            RenderingTickerSender {
                notify: notify.clone(),
                frames: frames.clone(),
            },
            Self { notify, frames },
        )
    }

    /// Wait until the next frame should be processed.
    pub async fn tick(&self) {
        self.notify.notified().await;
    }

    /// When the latest frame was rendered.
    pub fn last_frame(&self) -> Instant {
        self.frames.borrow().last
    }

    /// The display's frame period, as measured between back to back frames
    /// (1/60 s until measured). When a frame is rendered varies by a few
    /// milliseconds while the display shows them at a steady rate: motion
    /// stepped by whole periods is even on screen.
    pub fn frame_period(&self) -> Duration {
        self.frames.borrow().period
    }
}

#[cfg(test)]
mod tests {
    use crate::rendering_ticker::*;

    #[test]
    fn period_is_the_median_of_back_to_back_frames() {
        let mut frames = Frames::new();
        let start = frames.last;
        let mut at = start;
        // 120 Hz with jitter, an idle gap and a frame rendered twice as late.
        for ms in [8.0, 9.5, 7.0, 8.5, 500.0, 8.0, 16.6, 8.3, 7.9, 8.4] {
            at += Duration::from_secs_f64(ms / 1000.);
            frames.rendered(at);
        }
        let period = frames.period.as_secs_f64() * 1000.;
        assert!((7.9..=8.5).contains(&period), "{period}");
    }
}
