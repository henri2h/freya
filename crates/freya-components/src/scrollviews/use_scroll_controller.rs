use std::{
    rc::Rc,
    time::{
        Duration,
        Instant,
    },
};

use freya_core::prelude::*;
use torin::prelude::Direction;

use crate::scrollviews::shared::{
    get_corrected_scroll_position,
    stretch_drag,
};

/// Logical scroll position in pixels.
pub type ScrollPoint = euclid::Point2D<f64, ()>;

/// Logical content or viewport size in pixels.
pub type ScrollSize = euclid::Size2D<f64, ()>;

/// Logical scroll movement or velocity.
pub type ScrollVector = euclid::Vector2D<f64, ()>;

/// Where along an axis a scroll should land, the beginning or the end.
#[derive(Default, PartialEq, Eq)]
pub enum ScrollPosition {
    #[default]
    Start,
    End,
}

impl ScrollPosition {
    /// Scroll offset in pixels of this position.
    fn offset(&self) -> f64 {
        match self {
            Self::Start => 0.,
            Self::End => ScrollController::END,
        }
    }

    pub(crate) fn target(&self, mut target: ScrollPoint, direction: Direction) -> ScrollPoint {
        match direction {
            Direction::Horizontal => target.x = self.offset(),
            Direction::Vertical => target.y = self.offset(),
        }
        target
    }
}

/// Which edge a scroll position is measured from, and therefore which edge
/// stays put when the content changes size.
///
/// A scroll offset is a distance from one edge of the content, so growing the
/// content moves the *other* edge. [`Top`](ScrollAnchor::Top) keeps the start
/// of the content still, which is what a document wants. [`Bottom`](ScrollAnchor::Bottom)
/// keeps the end of it still, which is what a chat log wants: messages loaded
/// above the viewport should not drag the newest message out of view, and a
/// conversation too short to fill the screen should rest on the bottom edge
/// rather than hang from the top.
#[derive(Default, PartialEq, Eq, Clone, Copy, Debug)]
pub enum ScrollAnchor {
    #[default]
    Top,
    Bottom,
}

/// Initial configuration for a [`ScrollController`] created with [`use_scroll_controller`].
#[derive(Default)]
pub struct ScrollConfig {
    /// Where the vertical axis starts scrolled to when first laid out.
    pub default_vertical_position: ScrollPosition,
    /// Where the horizontal axis starts scrolled to when first laid out.
    pub default_horizontal_position: ScrollPosition,
    /// Which edge the vertical scroll position is measured from. See [`ScrollAnchor`].
    pub vertical_anchor: ScrollAnchor,
}

/// Handle to drive a scrollview programmatically.
///
/// By default a scrollview owns its scroll position and only the user can move it, through the
/// wheel, the scrollbar, arrow keys or dragging. A [`ScrollController`] lets your own code read and
/// change that position instead. Create one with [`use_scroll_controller`] and hand it to a
/// scrollview through its `new_controlled` constructor.
///
/// Some cases where a controller is needed:
///
/// - Jumping to the top or bottom in response to an action, for example scrolling a chat to the
///   newest message after sending one.
/// - Keeping several scrollviews in sync, like a diff view with two panes that move together.
/// - Reading the current scroll position to drive something else, such as a "scroll to top" button
///   that only appears once the user has scrolled down.
///
/// # Scrolling from code
///
/// [`scroll_to`](ScrollController::scroll_to) jumps to the start or end of an axis, with the end
/// resolved against the content on the next layout. This is the common way to snap a list to its
/// top or bottom.
///
/// ```rust
/// # use freya::prelude::*;
/// fn app() -> impl IntoElement {
///     let mut scroll_controller = use_scroll_controller(ScrollConfig::default);
///
///     rect()
///         .child(
///             Button::new()
///                 .on_press(move |_| {
///                     scroll_controller.scroll_to(ScrollPosition::End, Direction::Vertical);
///                 })
///                 .child("Scroll to bottom"),
///         )
///         .child(
///             ScrollView::new_controlled(scroll_controller)
///                 .children((0..100).map(|i| label().key(i).text(format!("Item {i}")))),
///         )
/// }
/// ```
///
/// Use [`scroll_to_y`](ScrollController::scroll_to_y) or [`scroll_to_x`](ScrollController::scroll_to_x)
/// to scroll to an exact pixel position. [`position`](ScrollController::position) returns a
/// [`Readable<ScrollPoint>`].
///
/// # Animated scrolling
///
/// Scrolling to a position is instant by default. To animate, call
/// [`animate_from`](ScrollController::animate_from) with the current position before setting
/// the target offset.
///
/// ```rust
/// # use freya::prelude::*;
/// fn app() -> impl IntoElement {
///     let mut scroll_controller = use_scroll_controller(ScrollConfig::default);
///
///     rect()
///         .child(
///             Button::new()
///                 .on_press(move |_| {
///                     let current = *scroll_controller.position().peek();
///                     scroll_controller.animate_from(current);
///                     scroll_controller.scroll_to_y(500.);
///                 })
///                 .child("Animate scroll"),
///         )
///         .child(
///             ScrollView::new_controlled(scroll_controller)
///                 .children((0..100).map(|i| label().key(i).text(format!("Item {i}")))),
///         )
/// }
/// ```
///
/// # Keeping scrollviews in sync
///
/// Pass the same [`ScrollController`] to several scrollviews to share a single scroll position.
/// Moving any of them moves the rest.
///
/// ```rust
/// # use freya::prelude::*;
/// fn app() -> impl IntoElement {
///     let scroll_controller = use_scroll_controller(ScrollConfig::default);
///
///     rect()
///         .horizontal()
///         .spacing(6.)
///         .child(
///             ScrollView::new_controlled(scroll_controller)
///                 .width(Size::flex(1.))
///                 .children((0..30).map(|i| label().key(i).text(format!("Left {i}")))),
///         )
///         .child(
///             ScrollView::new_controlled(scroll_controller)
///                 .width(Size::flex(1.))
///                 .children((0..30).map(|i| label().key(i).text(format!("Right {i}")))),
///         )
/// }
/// ```
///
/// # Starting position
///
/// The [`ScrollConfig`] passed to [`use_scroll_controller`] also decides where each axis starts.
/// Set [`default_vertical_position`](ScrollConfig::default_vertical_position) to
/// [`ScrollPosition::End`] to open a list already scrolled to the bottom.
///
/// ```rust
/// # use freya::prelude::*;
/// fn app() -> impl IntoElement {
///     let scroll_controller = use_scroll_controller(|| ScrollConfig {
///         default_vertical_position: ScrollPosition::End,
///         ..Default::default()
///     });
///
///     ScrollView::new_controlled(scroll_controller)
///         .children((0..100).map(|i| label().key(i).text(format!("Item {i}"))))
/// }
/// ```
#[derive(PartialEq, Clone, Copy)]
pub struct ScrollController {
    pub(crate) scroll: State<ScrollPoint>,
    pub bounds: State<Option<(ScrollSize, ScrollSize)>>,
    pub(crate) damp: State<SmoothDamp>,
    pub(crate) drag: State<Drag>,
    pub(crate) task: State<Option<TaskHandle>>,
    pub(crate) vertical_anchor: ScrollAnchor,
    /// Content and viewport heights as of the last layout, used to convert the
    /// vertical position between the two anchors.
    pub(crate) last_content_height: State<f64>,
    pub(crate) last_viewport_height: State<f64>,
    /// Distance the content has been pulled past an edge of the scrolled axis,
    /// positive past the start and negative past the end. Rendered as a stretch.
    pub(crate) overscroll: State<f64>,
    overscroll_axis: State<Direction>,
    overscroll_task: State<Option<TaskHandle>>,
    /// Bumped when the scroll view claims a touch drag or sees a touch end.
    touch_generation: State<u64>,
    /// Whether [`ScrollController::release_touch`] gave up the current touch.
    touch_released: State<bool>,
}

impl ScrollController {
    /// A marker for a pending scroll to the end of an axis.
    const END: f64 = f64::INFINITY;

    /// Creates a controller starting at the scroll position `(x, y)`.
    pub fn new(x: f64, y: f64) -> Self {
        Self {
            scroll: State::create(ScrollPoint::new(x, y)),
            bounds: State::create(None),
            damp: State::create(SmoothDamp::new()),
            drag: State::create(Drag::default()),
            task: State::create(None),
            vertical_anchor: ScrollAnchor::default(),
            last_content_height: State::create(0.),
            last_viewport_height: State::create(0.),
            overscroll: State::create(0.),
            overscroll_axis: State::create(Direction::Vertical),
            overscroll_task: State::create(None),
            touch_generation: State::create(0),
            touch_released: State::create(false),
        }
    }

    /// Which edge the vertical position is measured from. See [`ScrollAnchor`].
    pub fn vertical_anchor(&self) -> ScrollAnchor {
        self.vertical_anchor
    }

    /// The vertical position as stored: for a [`Bottom`](ScrollAnchor::Bottom)
    /// anchor, the distance from the end of the content, as `0` down to
    /// `-scrollable`.
    ///
    /// Smooth scrolling animates towards this, so that for a bottom anchor
    /// content arriving above the viewport does not move the target: expressed
    /// from the start it would shift by the whole height of the arriving
    /// content, and the animation would chase that shift across the screen.
    pub(crate) fn stored_vertical(&self) -> f64 {
        self.scroll.read().y
    }

    /// The position in the space scroll animations run in: as stored, so the
    /// vertical axis is measured from the anchored edge. Must match what
    /// [`ScrollView`](crate::scrollviews::ScrollView) passes to `animate_from`.
    pub(crate) fn stored_position(&self) -> ScrollPoint {
        let ScrollPoint { x, y, .. } = *self.scroll.peek();
        // A pending end, as the last layout bounds it.
        let y = match (y == Self::END, self.vertical_anchor) {
            (false, _) => y,
            (true, ScrollAnchor::Top) => self.resolve_position(y, Direction::Vertical),
            (true, ScrollAnchor::Bottom) => 0.,
        };
        ScrollPoint::new(self.resolve_position(x, Direction::Horizontal), y)
    }

    /// Sets the vertical position as stored, bypassing the anchor conversion.
    fn set_stored_y(&mut self, to: f64) {
        if self.scroll.peek().y != to {
            self.scroll.write().y = to;
        }
    }

    /// How far the content can travel: zero once it is shorter than the viewport.
    fn scrollable_height(content_height: f64, viewport_height: f64) -> f64 {
        (content_height - viewport_height).max(0.)
    }

    fn last_scrollable_height(&self) -> f64 {
        Self::scrollable_height(
            *self.last_content_height.peek(),
            *self.last_viewport_height.peek(),
        )
    }

    /// Converts a stored vertical position into a distance from the start.
    ///
    /// A [`Bottom`](ScrollAnchor::Bottom)-anchored controller stores the
    /// distance from the *end* of the content, so this resolves it against the
    /// current content size every time it is read. That is what keeps the
    /// bottom edge still in the same frame the content grows: nothing has to
    /// notice the growth and correct for it afterwards, which is always a
    /// layout too late and shows up as a blink.
    pub(crate) fn as_offset_from_start(&self, stored: f64) -> f64 {
        if stored == Self::END || self.vertical_anchor == ScrollAnchor::Top {
            return stored;
        }
        stored + self.last_scrollable_height()
    }

    /// Inverse of [`as_offset_from_start`](Self::as_offset_from_start).
    pub(crate) fn as_stored_offset(&self, from_start: f64) -> f64 {
        if from_start == Self::END || self.vertical_anchor == ScrollAnchor::Top {
            return from_start;
        }
        from_start - self.last_scrollable_height()
    }

    /// Updates the content and viewport bounds used to clamp scroll positions.
    ///
    /// A [`Bottom`](ScrollAnchor::Bottom)-anchored position is stored relative
    /// to the end of the content and resolved on every read, so content
    /// arriving above needs no correction here. It is only clamped to the new
    /// scrollable height: when that shrinks (the viewport grows back after a
    /// keyboard, content unloads), a stored distance past it would paint the
    /// content pushed down, its end hidden below the viewport.
    pub fn apply_layout(&mut self, content_size: ScrollSize, viewport_size: ScrollSize) {
        let target = *self.scroll.peek();
        self.apply_layout_at(content_size, viewport_size, target);
    }

    /// [`apply_layout`](Self::apply_layout), with `position` (as stored) as the target.
    pub(crate) fn apply_layout_at(
        &mut self,
        content_size: ScrollSize,
        viewport_size: ScrollSize,
        position: ScrollPoint,
    ) {
        self.bounds
            .set_if_modified(Some((content_size, viewport_size)));
        self.last_content_height
            .set_if_modified(content_size.height);
        self.last_viewport_height
            .set_if_modified(viewport_size.height);

        let x = get_corrected_scroll_position(content_size.width, viewport_size.width, position.x);
        let y = if self.vertical_anchor == ScrollAnchor::Top {
            get_corrected_scroll_position(content_size.height, viewport_size.height, position.y)
        } else if position.y == Self::END {
            0.
        } else {
            let max = Self::scrollable_height(content_size.height, viewport_size.height);
            position.y.clamp(-max, 0.)
        };
        self.scroll.set_if_modified(ScrollPoint::new(x, y));
    }

    /// The position from the start, bounded by the content as of the last
    /// layout. Input moves the content from here rather than from the rendered
    /// position: input is handled once per frame, and each event of a frame
    /// applied on top of the position as of the last render would leave only
    /// the last one counted.
    pub(crate) fn current_position(&self) -> ScrollPoint {
        let ScrollPoint { x, y, .. } = *self.scroll.peek();
        ScrollPoint::new(
            self.bounded_position(x, Direction::Horizontal),
            self.bounded_position(self.as_offset_from_start(y), Direction::Vertical),
        )
    }

    /// Returns a readable scroll position in pixels, always as a distance from the start of the
    /// content regardless of the anchor.
    pub fn position(self) -> Readable<ScrollPoint> {
        Readable::new(
            move || ReadableRef::Borrowed(Rc::new(self.resolve_target(self.target()))),
            move || ReadableRef::Borrowed(Rc::new(self.resolve_target(*self.scroll.peek()))),
            move |other| self.resolve_target(*self.scroll.peek()) == *other,
        )
    }

    /// The stored target, subscribing to it.
    pub(crate) fn target(&self) -> ScrollPoint {
        *self.scroll.read()
    }

    /// A stored target as a position from the start, a pending end resolved against the bounds.
    fn resolve_target(&self, target: ScrollPoint) -> ScrollPoint {
        ScrollPoint::new(
            self.resolve_position(target.x, Direction::Horizontal),
            self.resolve_position(self.as_offset_from_start(target.y), Direction::Vertical),
        )
    }

    fn resolve_position(&self, position: f64, direction: Direction) -> f64 {
        if position == Self::END {
            let bounded = self.bounded_position(position, direction);
            if bounded != Self::END {
                return bounded;
            }
            return 0.;
        }
        position
    }

    /// Scrolls the horizontal axis to `to` pixels. Returns whether the position actually changed.
    pub fn scroll_to_x(&mut self, to: f64) -> bool {
        let to = self.bounded_position(to, Direction::Horizontal);
        let changed = self.scroll.peek().x != to;
        if changed {
            self.scroll.write().x = to;
        }
        changed
    }

    /// Scrolls the vertical axis to `to` pixels from the start of the content.
    /// Returns whether the position actually changed.
    pub fn scroll_to_y(&mut self, to: f64) -> bool {
        let to = self.bounded_position(to, Direction::Vertical);
        let to = self.as_stored_offset(to);
        let changed = self.scroll.peek().y != to;
        if changed {
            self.scroll.write().y = to;
        }
        changed
    }

    fn bounded_position(&self, position: f64, direction: Direction) -> f64 {
        let Some((content_size, viewport_size)) = *self.bounds.peek() else {
            return position;
        };

        let (content_size, viewport_size) = match direction {
            Direction::Horizontal => (content_size.width, viewport_size.width),
            Direction::Vertical => (content_size.height, viewport_size.height),
        };
        get_corrected_scroll_position(content_size, viewport_size, position)
    }

    /// Scrolls `scroll_direction` to `scroll_position`.
    pub fn scroll_to(&mut self, scroll_position: ScrollPosition, scroll_direction: Direction) {
        // The end is resolved by the next layout, against the content as it is then.
        let target = scroll_position.target(*self.scroll.peek(), scroll_direction);
        self.scroll.set_if_modified(target);
    }

    /// How far, in pixels, the view is from being scrolled to the end: 0 at the end.
    ///
    /// For a [`Bottom`](ScrollAnchor::Bottom) anchor this is what the
    /// controller stores, so it is exact whatever the content just did; a
    /// position measured from the end survives content loading above.
    pub fn distance_from_end(&self) -> f64 {
        let stored = self.scroll.peek().y;
        if stored == Self::END {
            return 0.;
        }
        match self.vertical_anchor {
            ScrollAnchor::Bottom => -stored,
            ScrollAnchor::Top => self.last_scrollable_height() - stored,
        }
    }

    /// Scrolls to `distance` pixels before the end (see
    /// [`distance_from_end`](Self::distance_from_end)), clamped at the next
    /// layout. `animate` eases there from where the view is.
    ///
    /// For a [`Bottom`](ScrollAnchor::Bottom) anchor it needs no content
    /// size, so it is right even when called before the layout that measures
    /// content just added.
    pub fn scroll_to_distance_from_end(&mut self, distance: f64, animate: bool) {
        let from = self.animated_stored_position();
        if animate {
            self.animate_from(from);
        } else {
            self.stop();
        }
        let distance = distance.max(0.);
        match self.vertical_anchor {
            ScrollAnchor::Bottom => self.set_stored_y(-distance),
            ScrollAnchor::Top => {
                self.scroll_to_y(self.last_scrollable_height() - distance);
            }
        }
    }

    /// Content `by` pixels tall was added past the end of a
    /// [`Bottom`](ScrollAnchor::Bottom)-anchored view (a new message under a
    /// chat scrolled up): keeps showing the same content instead of letting
    /// the anchor move it up. Within `follow_within` pixels of the end the
    /// view keeps following the end instead.
    pub fn content_added_at_end(&mut self, by: f64, follow_within: f64) {
        if self.vertical_anchor != ScrollAnchor::Bottom || by <= 0. {
            return;
        }
        let stored = self.scroll.peek().y;
        if stored == Self::END || -stored <= follow_within {
            return;
        }
        self.set_stored_y(stored - by);
        // A fling running in stored space must move with its target.
        if self.task.peek().is_some() {
            self.damp.write().position.y -= by;
        }
    }
}

/// Creates a [`ScrollController`], configured by the returned [`ScrollConfig`].
pub fn use_scroll_controller(config: impl FnOnce() -> ScrollConfig) -> ScrollController {
    use_hook(|| {
        let config = config();

        let mut controller = ScrollController::new(
            config.default_horizontal_position.offset(),
            config.default_vertical_position.offset(),
        );
        controller.vertical_anchor = config.vertical_anchor;
        controller
    })
}

/// Distance under which the animation is close enough to snap, in pixels.
pub(crate) const SETTLE_DISTANCE: f64 = 0.5;

/// Speed under which the animation is slow enough to stop, in pixels per second.
const SETTLE_SPEED: f64 = 20.0;

/// Slowest drag release speed that still starts a fling, in pixels per second.
const FLING_MIN_SPEED: f64 = 50.0;

/// A finger resting this long before lifting releases without a fling.
const FLING_MAX_REST: Duration = Duration::from_millis(60);

/// Angular frequency of the spring that settles an overscroll, in radians per second.
const OVERSCROLL_SPRING: f64 = 14.0;

/// Fastest drag release speed, in pixels per second: twice Android's cap
/// (8000 dp/s), so a hard flick races through a long list.
const FLING_MAX_SPEED: f64 = 16000.0;

/// Minimum sample interval for touch events delivered together.
/// 120 is rather a workaround right now, its requires an integration that winit doesnt expose yet.
const DRAG_MIN_SAMPLE_TIME: f64 = 1.0 / 120.0;

/// Longest catch-up of a fling taking over a drag (see `ScrollController::start`).
const MAX_FIRST_STEP: Duration = Duration::from_millis(50);

/// Maximum time since the last drag movement that still allows a fling.
const FLING_RELEASE_TIMEOUT: Duration = Duration::from_millis(100);

/// Scrolling feel of a [`TargetPlatform`].
pub(crate) trait ScrollFeel {
    /// Seconds wheel and keyboard scrolls take to reach their destination.
    fn scroll_smoothing_time(&self) -> f64;
    /// Time constant of a fling's exponential slow down, in seconds, for a
    /// release at `speed` pixels per second. A fling travels `speed` times
    /// this, so it grows faster than the release speed: a flick carries a
    /// list several screens while a nudge barely coasts, as on Android.
    fn scroll_fling_time(&self, speed: f64) -> f64;
}

/// Release speed, in pixels per second, flung for the platform's base time.
const FLING_REFERENCE_SPEED: f64 = 1500.;

impl ScrollFeel for TargetPlatform {
    fn scroll_smoothing_time(&self) -> f64 {
        if self.is_mobile() { 0.1 } else { 0.06 }
    }

    fn scroll_fling_time(&self, speed: f64) -> f64 {
        let base = if self.is_mobile() { 0.6 } else { 0.5 };
        base * (speed / FLING_REFERENCE_SPEED).sqrt().clamp(0.5, 2.)
    }
}

/// Outcome of one [`SmoothDamp::advance`] step.
enum Step {
    Moving,
    Settled,
    /// A fling reached the edge of the content, still moving at this velocity.
    Hit(ScrollVector),
}

/// Moves a value towards a target with a smooth and continuous animation.
#[derive(Clone, Copy, Default)]
pub(crate) struct SmoothDamp {
    origin: ScrollPoint,
    position: ScrollPoint,
    velocity: ScrollVector,
    smooth_time: f64,
    /// While flinging, how far past the (clamped) target the fling would coast
    /// if the content did not end there.
    fling_overshoot: Option<ScrollVector>,
}

impl SmoothDamp {
    pub(crate) fn new() -> Self {
        Self {
            origin: ScrollPoint::zero(),
            position: ScrollPoint::zero(),
            velocity: ScrollVector::zero(),
            smooth_time: TargetPlatform::Unknown.scroll_smoothing_time(),
            fling_overshoot: None,
        }
    }

    fn absolute_position(&self) -> ScrollPoint {
        self.origin + self.position.to_vector()
    }

    fn advance(&mut self, target: ScrollPoint, elapsed_seconds: f64) -> Step {
        let target = (target - self.origin).to_point();
        if let Some(overshoot) = self.fling_overshoot {
            return self.coast(target, overshoot, elapsed_seconds);
        }

        let omega = 2.0 / self.smooth_time;
        let decay = (-omega * elapsed_seconds).exp();
        let change = self.position - target;
        let linear_term = (self.velocity + change * omega) * elapsed_seconds;

        let velocity = (self.velocity - linear_term * omega) * decay;
        let position = target + (change + linear_term) * decay;

        if (target - position).length() < SETTLE_DISTANCE && velocity.length() < SETTLE_SPEED {
            self.position = target;
            self.velocity = ScrollVector::zero();
            return Step::Settled;
        }

        self.position = position;
        self.velocity = velocity;
        Step::Moving
    }

    /// Fling: exponential slow down towards `target + overshoot`, so the speed
    /// falls off smoothly from the release speed instead of braking into a
    /// spring. Stops at the edge when the content ends before that.
    /// `target` is relative to the origin, like the position.
    fn coast(
        &mut self,
        target: ScrollPoint,
        overshoot: ScrollVector,
        elapsed_seconds: f64,
    ) -> Step {
        let destination = target + overshoot;
        let decay = (-elapsed_seconds / self.smooth_time).exp();
        let mut position = destination + (self.position - destination) * decay;
        let mut velocity = (destination - position) / self.smooth_time;

        // Reached the edge this step: was short of it, is now on or past it.
        // Already sitting on it (an axis that can't scroll) is no hit.
        let crossed = |previous: f64, position: f64, target: f64, overshoot: f64| {
            let side = overshoot.signum();
            overshoot != 0. && (previous - target) * side < 0. && (position - target) * side >= 0.
        };
        let crossed_x = crossed(self.position.x, position.x, target.x, overshoot.x);
        let crossed_y = crossed(self.position.y, position.y, target.y, overshoot.y);
        if crossed_x || crossed_y {
            // Only the speed along the axes that hit their edge.
            let mut impact = ScrollVector::zero();
            if crossed_x {
                impact.x = velocity.x;
                position.x = target.x;
                velocity.x = 0.;
            }
            if crossed_y {
                impact.y = velocity.y;
                position.y = target.y;
                velocity.y = 0.;
            }
            // Whatever is left on the other axis eases in normally.
            self.fling_overshoot = None;
            self.position = position;
            self.velocity = velocity;
            return Step::Hit(impact);
        }

        if (target - position).length() < SETTLE_DISTANCE {
            self.position = target;
            self.velocity = ScrollVector::zero();
            return Step::Settled;
        }

        self.position = position;
        self.velocity = velocity;
        Step::Moving
    }
}

/// Drag samples kept to estimate the release speed from.
const DRAG_SAMPLES: usize = 16;

/// How far back the release speed is estimated from, in seconds.
const VELOCITY_HORIZON: f64 = 0.1;

/// Where a drag has moved the content, to fling with on release.
#[derive(Clone, Copy)]
pub(crate) struct Drag {
    /// Seconds since `start` and travel since then, oldest first.
    samples: [(f64, ScrollVector); DRAG_SAMPLES],
    len: usize,
    start: Instant,
    travel: ScrollVector,
    last_move: Instant,
    /// Whether the scroll view has claimed the touch and is moving the content.
    active: bool,
}

impl Default for Drag {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            samples: [(0., ScrollVector::zero()); DRAG_SAMPLES],
            len: 1,
            start: now,
            travel: ScrollVector::zero(),
            last_move: now,
            active: false,
        }
    }
}

impl Drag {
    fn track(&mut self, delta: ScrollVector) {
        let now = Instant::now();
        self.travel += delta;
        // Moves handled back to back were delivered together: spaced as if
        // sampled at 120 Hz rather than all at once (a huge speed).
        let previous = self.samples[self.len - 1].0;
        let time = now
            .duration_since(self.start)
            .as_secs_f64()
            .max(previous + DRAG_MIN_SAMPLE_TIME);
        if self.len == DRAG_SAMPLES {
            self.samples.copy_within(1.., 0);
            self.len -= 1;
        }
        self.samples[self.len] = (time, self.travel);
        self.len += 1;
        self.last_move = now;
    }

    /// The speed at the last move: a quadratic fit of the last
    /// [`VELOCITY_HORIZON`] of samples, like Android's velocity tracker. A
    /// flick speeds up until the finger lifts; averaging the moves (or a
    /// straight fit) flings slower than the finger went, a brake on release.
    fn velocity(&self) -> ScrollVector {
        let samples = &self.samples[..self.len];
        let end = samples[samples.len() - 1].0;
        let recent = samples
            .iter()
            .filter(|(time, _)| end - time <= VELOCITY_HORIZON)
            .map(|&(time, travel)| (time - end, travel))
            .collect::<Vec<_>>();
        let velocity = match recent.as_slice() {
            [] | [_] => ScrollVector::zero(),
            [(t0, p0), (t1, p1)] => (*p1 - *p0) / (t1 - t0),
            _ => ScrollVector::new(
                slope_at_end(recent.iter().map(|(t, p)| (*t, p.x))),
                slope_at_end(recent.iter().map(|(t, p)| (*t, p.y))),
            ),
        };
        velocity.with_max_length(FLING_MAX_SPEED)
    }
}

/// Least squares fit of `p = a + b·t + c·t²` to `(t, p)` samples ending at
/// `t = 0`: the slope there, `b`.
fn slope_at_end(samples: impl Iterator<Item = (f64, f64)>) -> f64 {
    // Normal equations: sums of t^k and of p·t^k.
    let (mut s, mut sp) = ([0f64; 5], [0f64; 3]);
    for (t, p) in samples {
        let mut tk = 1.;
        for k in 0..5 {
            s[k] += tk;
            if k < 3 {
                sp[k] += p * tk;
            }
            tk *= t;
        }
    }
    let m = [[s[0], s[1], s[2]], [s[1], s[2], s[3]], [s[2], s[3], s[4]]];
    let det = |m: [[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let d = det(m);
    if d.abs() < f64::EPSILON {
        return 0.;
    }
    // Cramer's rule for b: the second column replaced by the right side.
    let mut mb = m;
    for (row, value) in mb.iter_mut().zip(sp) {
        row[1] = value;
    }
    det(mb) / d
}

/// Follows the target held by a [`ScrollController`].
impl ScrollController {
    /// Position to render, the animated one while a scroll animation is running.
    pub fn animated_position(&self, target: ScrollPoint) -> ScrollPoint {
        if self.task.read().is_some() {
            self.damp.read().absolute_position()
        } else {
            target
        }
    }

    /// Chases the controller position from `current`, keeping the current velocity.
    /// For a [`Bottom`](ScrollAnchor::Bottom) anchor `current` is in stored
    /// space: the vertical axis is measured from the end, as `0` down to
    /// minus the scrollable height.
    pub fn animate_from(&mut self, current: ScrollPoint) {
        self.start(
            current,
            Instant::now(),
            None,
            TargetPlatform::get().scroll_smoothing_time(),
            None,
        );
    }

    /// The position being rendered, in stored space.
    pub(crate) fn animated_stored_position(&self) -> ScrollPoint {
        self.animated_position(self.stored_position())
    }

    /// Animates from `current`, where the content was at `since`. A fling
    /// continues a drag from its last move: caught up to now before its first
    /// frame, or that frame repeats the drag's last one.
    fn start(
        &mut self,
        current: ScrollPoint,
        since: Instant,
        velocity: Option<ScrollVector>,
        smooth_time: f64,
        fling_overshoot: Option<ScrollVector>,
    ) {
        let is_animating = self.task.peek().is_some();
        {
            let mut damp = self.damp.write();
            damp.smooth_time = smooth_time;
            damp.fling_overshoot = fling_overshoot;
            if let Some(velocity) = velocity {
                damp.velocity = velocity;
            }
            if !is_animating {
                damp.origin = current;
                damp.position = ScrollPoint::zero();
            }
        }
        if is_animating {
            return;
        }

        let ticker = RenderingTicker::get();
        let platform = Platform::get().current_window();
        let animation_clock = AnimationClock::get();

        let now = Instant::now();
        let behind = animation_clock
            .correct_elapsed_duration(now.saturating_duration_since(since).min(MAX_FIRST_STEP));
        if !behind.is_zero() {
            let target = self.stored_position();
            let step = self.damp.write().advance(target, behind.as_secs_f64());
            if let Step::Hit(impact) = step {
                self.absorb(impact);
            }
        }
        let mut scroll_controller = *self;
        let mut damp = self.damp;
        let mut task = self.task;

        let animation_task = spawn(async move {
            platform.request_redraw();
            let mut previous_frame = now;

            loop {
                ticker.tick().await;

                // Whole display frames: when a frame is rendered varies by a
                // few milliseconds, while the display shows them evenly.
                let frame = ticker.last_frame();
                let period = ticker.frame_period();
                let frames = (frame
                    .saturating_duration_since(previous_frame)
                    .as_secs_f64()
                    / period.as_secs_f64())
                .round()
                .max(1.);
                previous_frame = frame;
                let elapsed_seconds = animation_clock
                    .correct_elapsed_duration(period.mul_f64(frames))
                    .as_secs_f64();

                let target = scroll_controller.stored_position();
                let step = damp.write().advance(target, elapsed_seconds);
                match step {
                    Step::Settled => break,
                    Step::Hit(impact) => scroll_controller.absorb(impact),
                    Step::Moving => {}
                }

                platform.request_redraw();
            }

            task.write().take();
        });
        task.write().replace(animation_task);
    }

    /// Returns whether the gesture ended or was cancelled, so callers skip applying the scroll delta.
    pub(crate) fn scroll_gesture_phase(&mut self, phase: TouchPhase, delta: ScrollVector) -> bool {
        match phase {
            TouchPhase::Started => {
                self.stop();
                self.drag.set(Drag::default());
            }
            TouchPhase::Moved => self.drag.write().track(-delta),
            TouchPhase::Ended => {
                let bounds = *self.bounds.peek();
                if self.drag.peek().last_move.elapsed() < FLING_RELEASE_TIMEOUT
                    && let Some((content, viewport)) = bounds
                {
                    self.release_drag(content, viewport);
                }
                self.drag.set(Drag::default());
                return true;
            }
            TouchPhase::Cancelled => {
                self.stop();
                self.drag.set(Drag::default());
                return true;
            }
        }
        false
    }

    /// Freezes the animation and starts a drag.
    pub fn begin_drag(&mut self) {
        self.stop();
        self.stop_overscroll();
        self.drag.set(Drag::default());
        self.touch_released.set_if_modified(false);
    }

    /// Gives up the current touch: the scroll view ignores its remaining
    /// moves, e.g. once a long press opened a menu over the list.
    pub fn release_touch(&mut self) {
        self.stop();
        self.drag.write().active = false;
        self.touch_released.set_if_modified(true);
    }

    /// Whether [`Self::release_touch`] gave up the current touch.
    pub(crate) fn touch_released(&self) -> bool {
        *self.touch_released.peek()
    }

    /// Tracks a drag delta in scroll coordinates, positive toward the end.
    pub fn drag(&mut self, delta: ScrollVector) {
        self.stop();
        self.drag.write().track(delta);
    }

    /// Whether a touch is currently dragging the content. Lets children tell a
    /// long press from a finger resting while the list scrolls.
    pub fn is_dragging(&self) -> bool {
        self.drag.peek().active
    }

    /// Changes whenever the scroll view claims a touch drag or sees a touch
    /// end. Once it claims a touch, children get no more `touchmove`/`touchend`
    /// nor global pointer up for it: a child's long-press timer compares this
    /// against the value at its touch start, and gives up if it changed.
    pub fn touch_generation(&self) -> u64 {
        *self.touch_generation.peek()
    }

    /// A touch on the scroll view ended (see [`Self::touch_generation`]).
    pub(crate) fn end_touch(&mut self) {
        *self.touch_generation.write() += 1;
    }

    /// Whether a scroll animation (fling, smooth wheel or key scroll) is running.
    pub fn is_animating(&self) -> bool {
        self.task.peek().is_some()
    }

    /// Drags the content by `delta` (positive toward the end) from where the
    /// controller is, not from the rendered position: every move of a frame
    /// must add up. Past the edges of `direction` the content stretches
    /// instead of stopping.
    pub fn drag_content(&mut self, delta: ScrollVector, direction: Direction) {
        self.drag(delta);
        let position = self.current_position();
        if !self.drag.peek().active {
            self.drag.write().active = true;
            *self.touch_generation.write() += 1;
        }
        self.overscroll_axis.set_if_modified(direction);

        let overscroll = *self.overscroll.peek();
        let range = self.scroll_range(direction);
        match direction {
            Direction::Vertical => {
                let (y, overscroll) = stretch_drag(position.y, overscroll, delta.y, range);
                self.overscroll.set_if_modified(overscroll);
                self.scroll_to_y(y);
                self.scroll_to_x(position.x + delta.x);
            }
            Direction::Horizontal => {
                let (x, overscroll) = stretch_drag(position.x, overscroll, delta.x, range);
                self.overscroll.set_if_modified(overscroll);
                self.scroll_to_x(x);
                self.scroll_to_y(position.y + delta.y);
            }
        }
    }

    /// How far the content can scroll along `direction`.
    fn scroll_range(&self, direction: Direction) -> f64 {
        let Some((content, viewport)) = *self.bounds.peek() else {
            return 0.;
        };
        match direction {
            Direction::Vertical => (content.height - viewport.height).max(0.),
            Direction::Horizontal => (content.width - viewport.width).max(0.),
        }
    }

    /// Ends a drag, flinging when it was fast enough to be a flick, or letting
    /// a stretched edge spring back.
    ///
    /// The fling starts where the drag left the content, which may not be
    /// painted yet: the last move and the lift often arrive together. From
    /// the painted position, the first fling frame would repeat the last one.
    pub fn release_drag(&mut self, content: ScrollSize, viewport: ScrollSize) {
        self.drag.write().active = false;
        if *self.overscroll.peek() != 0. {
            self.spring_overscroll(0.);
            return;
        }

        let drag = *self.drag.peek();
        let mut velocity = drag.velocity();
        if velocity.length() < FLING_MIN_SPEED || drag.last_move.elapsed() > FLING_MAX_REST {
            return;
        }

        // No fling along an axis the content can't scroll: a vertical flick
        // always drifts a little sideways.
        if content.width <= viewport.width {
            velocity.x = 0.;
        }
        if content.height <= viewport.height {
            velocity.y = 0.;
        }
        if velocity.length() < FLING_MIN_SPEED {
            return;
        }

        let from = self.animated_stored_position();
        let fling_time = TargetPlatform::get().scroll_fling_time(velocity.length());
        let projected = from + velocity * fling_time;
        let target_x = get_corrected_scroll_position(content.width, viewport.width, projected.x);
        let projected_y = self.as_offset_from_start(projected.y);
        let target_y = get_corrected_scroll_position(content.height, viewport.height, projected_y);

        self.scroll_to_x(target_x);
        self.scroll_to_y(target_y);
        let overshoot = projected - self.stored_position();
        self.start(
            from,
            drag.last_move,
            Some(velocity),
            fling_time,
            Some(overshoot),
        );
    }

    /// Turns the speed a fling hit the edge with into a stretch that springs back.
    fn absorb(&mut self, impact: ScrollVector) {
        let velocity = match *self.overscroll_axis.peek() {
            Direction::Vertical => impact.y,
            Direction::Horizontal => impact.x,
        };
        if velocity.abs() > SETTLE_SPEED {
            // Moving toward the end stretches past it, a negative overscroll.
            self.spring_overscroll(-velocity);
        }
    }

    /// Springs the overscroll back to rest, launched at `velocity`.
    fn spring_overscroll(&mut self, mut velocity: f64) {
        self.stop_overscroll();

        let ticker = RenderingTicker::get();
        let platform = Platform::get().current_window();
        let animation_clock = AnimationClock::get();
        let mut overscroll = self.overscroll;
        let mut task = self.overscroll_task;

        let spring_task = spawn(async move {
            platform.request_redraw();
            let mut previous_frame = Instant::now();

            loop {
                ticker.tick().await;

                let elapsed_seconds = animation_clock
                    .correct_elapsed_duration(previous_frame.elapsed())
                    .as_secs_f64();
                previous_frame = Instant::now();

                let (value, next_velocity) =
                    spring_step(*overscroll.peek(), velocity, elapsed_seconds);
                velocity = next_velocity;
                if value.abs() < SETTLE_DISTANCE && velocity.abs() < SETTLE_SPEED {
                    overscroll.set(0.);
                    break;
                }
                overscroll.set(value);

                platform.request_redraw();
            }

            task.write().take();
        });
        self.overscroll_task.write().replace(spring_task);
    }

    /// Freezes the overscroll where it is, so a finger can catch it.
    fn stop_overscroll(&mut self) {
        let task = self.overscroll_task.write().take();
        if let Some(task) = task {
            task.cancel();
        }
    }

    /// Freezes the scroll where it is, returning the velocity it was moving at.
    pub fn stop(&mut self) -> ScrollVector {
        if self.task.peek().is_some() {
            let task = self.task.write().take();
            if let Some(task) = task {
                task.cancel();
            }

            // The animated position is in stored space; write it back as such.
            let position = self.damp.peek().absolute_position();
            self.scroll_to_x(position.x);
            self.set_stored_y(position.y);
        }

        let velocity = self.damp.peek().velocity;
        if velocity != ScrollVector::zero() {
            self.damp.write().velocity = ScrollVector::zero();
        }
        velocity
    }
}

/// One step of a critically damped spring pulling `value` back to zero.
fn spring_step(value: f64, velocity: f64, elapsed_seconds: f64) -> (f64, f64) {
    let omega = OVERSCROLL_SPRING;
    let decay = (-omega * elapsed_seconds).exp();
    let linear_term = (velocity + omega * value) * elapsed_seconds;
    (
        (value + linear_term) * decay,
        (velocity - omega * linear_term) * decay,
    )
}

#[cfg(test)]
mod tests {
    use crate::scrollviews::use_scroll_controller::*;

    fn flinging(position: ScrollPoint, overshoot: ScrollVector) -> SmoothDamp {
        SmoothDamp {
            origin: ScrollPoint::zero(),
            position,
            velocity: ScrollVector::zero(),
            smooth_time: 0.6,
            fling_overshoot: Some(overshoot),
        }
    }

    fn drag_through(samples: &[(f64, f64)]) -> Drag {
        let mut drag = Drag::default();
        for &(time, y) in samples {
            drag.travel = ScrollVector::new(0., y);
            drag.samples[drag.len] = (time, drag.travel);
            drag.len += 1;
        }
        drag
    }

    #[test]
    fn release_speed_is_the_speed_at_the_lift() {
        // Speeding up to 3000 px/s over 100 ms, sampled at 60 Hz.
        let frame = 1. / 60.;
        let accelerating = (1..=6)
            .map(|i| {
                let t = i as f64 * frame;
                (t, 3000. * t * t / (2. * 6. * frame))
            })
            .collect::<Vec<_>>();
        let speed = drag_through(&accelerating).velocity().y;
        assert!((2900. ..3100.).contains(&speed), "{speed}");

        let steady = (1..=6)
            .map(|i| (i as f64 * frame, 2000. * i as f64 * frame))
            .collect::<Vec<_>>();
        let speed = drag_through(&steady).velocity().y;
        assert!((1990. ..2010.).contains(&speed), "{speed}");
    }

    #[test]
    fn moves_handled_together_are_spaced_out() {
        let mut drag = Drag::default();
        for _ in 0..3 {
            drag.track(ScrollVector::new(0., 10.));
        }
        // Three 10 px moves at once: 1/120 s apart, not a near infinite speed.
        let speed = drag.velocity().y;
        assert!((1100. ..1300.).contains(&speed), "{speed}");
    }

    #[test]
    fn fling_resting_on_a_cross_axis_edge_is_no_hit() {
        // Vertical fling with a sideways drift: x sits on its only position
        // (0) and must not count as hitting an edge.
        let target = ScrollPoint::new(0., 800.);
        let overshoot = ScrollVector::new(-12., 0.);
        let mut damp = flinging(ScrollPoint::new(0., 200.), overshoot);
        assert!(matches!(
            damp.coast(target, overshoot, 1. / 60.),
            Step::Moving
        ));
    }

    #[test]
    fn fling_crossing_the_edge_hits_with_that_axis_speed() {
        let target = ScrollPoint::new(0., 0.);
        let overshoot = ScrollVector::new(0., -300.);
        let mut damp = flinging(ScrollPoint::new(0., 1.), overshoot);
        match damp.coast(target, overshoot, 1. / 60.) {
            Step::Hit(impact) => {
                assert_eq!(impact.x, 0.);
                assert!(impact.y < 0.);
            }
            _ => panic!("expected a hit"),
        }
    }
}
