use std::time::{Duration, Instant};

use freya_core::prelude::*;
use torin::{
    geometry::{Point2D, Size2D, Vector2D},
    prelude::Direction,
};

use crate::scrollviews::shared::{get_corrected_scroll_position, stretch_drag};

/// Where along an axis a scroll should land, the beginning or the end.
#[derive(Default, PartialEq, Eq)]
pub enum ScrollPosition {
    #[default]
    Start,
    End,
}

impl ScrollPosition {
    /// Scroll offset in pixels of this position.
    fn offset(&self) -> i32 {
        match self {
            Self::Start => 0,
            Self::End => ScrollController::END,
        }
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
/// For an exact pixel offset use [`scroll_to_y`](ScrollController::scroll_to_y) or
/// [`scroll_to_x`](ScrollController::scroll_to_x). The current position is available by converting
/// the controller into a `(i32, i32)` tuple of `(x, y)` pixels.
///
/// # Keeping scrollviews in sync
///
/// Because a [`ScrollController`] is a cheap [`Copy`] handle, you can pass the same one to several
/// scrollviews and they share a single scroll position, moving any of them moves the rest.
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
    pub(crate) scroll: State<(i32, i32)>,
    bounds: State<Option<(Size2D, Size2D)>>,
    pub(crate) damp: State<SmoothDamp>,
    pub(crate) drag: State<Drag>,
    pub(crate) task: State<Option<TaskHandle>>,
    pub(crate) vertical_anchor: ScrollAnchor,
    /// Content and viewport heights as of the last layout, used to convert the
    /// vertical position between the two anchors.
    pub(crate) last_content_height: State<f32>,
    pub(crate) last_viewport_height: State<f32>,
    /// Distance the content has been pulled past an edge of the scrolled axis,
    /// positive past the start and negative past the end. Rendered as a stretch.
    pub(crate) overscroll: State<f32>,
    overscroll_axis: State<Direction>,
    overscroll_task: State<Option<TaskHandle>>,
    /// Bumped when the scroll view claims a touch drag or sees a touch end.
    touch_generation: State<u64>,
}

impl From<ScrollController> for (i32, i32) {
    /// Reads the current `(x, y)` scroll position in pixels, always as a
    /// distance from the start of the content regardless of the anchor.
    fn from(val: ScrollController) -> Self {
        let (x, y) = *val.scroll.read();
        (x, val.as_offset_from_start(y))
    }
}

impl ScrollController {
    /// Offset of an axis scrolled to its end, resolved against the content size on the next layout.
    const END: i32 = i32::MIN;

    /// Creates a controller starting at the scroll position `(x, y)`.
    pub fn new(x: i32, y: i32) -> Self {
        Self {
            scroll: State::create((x, y)),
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
        }
    }

    /// Which edge the vertical position is measured from. See [`ScrollAnchor`].
    pub fn vertical_anchor(&self) -> ScrollAnchor {
        self.vertical_anchor
    }

    /// The vertical position as stored, i.e. measured from whichever edge the
    /// anchor names rather than always from the start.
    ///
    /// Smooth scrolling animates towards this, so that for a
    /// [`Bottom`](ScrollAnchor::Bottom) anchor content arriving above the
    /// viewport does not move the target: expressed from the start it would
    /// shift by the whole height of the arriving content, and the animation
    /// would chase that shift across the screen.
    pub(crate) fn stored_vertical(&self) -> i32 {
        self.scroll.read().1
    }

    /// The position in the space scroll animations run in: as stored, so the
    /// vertical axis is measured from the anchored edge. Must match what
    /// [`ScrollView`](crate::scrollviews::ScrollView) passes to `animate_from`.
    fn stored_position(&self) -> Point2D {
        let (x, y) = *self.scroll.peek();
        Point2D::new(x as f32, y as f32)
    }

    /// Sets the vertical position as stored, bypassing the anchor conversion.
    fn set_stored_y(&mut self, to: i32) {
        if self.scroll.peek().1 != to {
            self.scroll.write().1 = to;
        }
    }

    /// How far the content can travel: zero once it is shorter than the viewport.
    fn scrollable_height(content_height: f32, viewport_height: f32) -> f32 {
        (content_height - viewport_height).max(0.)
    }

    /// Converts a stored vertical position into a distance from the start.
    ///
    /// A [`Bottom`](ScrollAnchor::Bottom)-anchored controller stores the
    /// distance from the *end* of the content, so this resolves it against the
    /// current content size every time it is read. That is what keeps the
    /// bottom edge still in the same frame the content grows: nothing has to
    /// notice the growth and correct for it afterwards, which is always a
    /// layout too late and shows up as a blink.
    pub(crate) fn as_offset_from_start(&self, stored: i32) -> i32 {
        if stored == Self::END || self.vertical_anchor == ScrollAnchor::Top {
            return stored;
        }
        let scrollable = Self::scrollable_height(
            *self.last_content_height.peek(),
            *self.last_viewport_height.peek(),
        );
        (stored as f32 - scrollable) as i32
    }

    /// Inverse of [`as_offset_from_start`](Self::as_offset_from_start).
    pub(crate) fn as_stored_offset(&self, from_start: i32) -> i32 {
        if from_start == Self::END || self.vertical_anchor == ScrollAnchor::Top {
            return from_start;
        }
        let scrollable = Self::scrollable_height(
            *self.last_content_height.peek(),
            *self.last_viewport_height.peek(),
        );
        (from_start as f32 + scrollable) as i32
    }

    /// Updates the content and viewport bounds used to clamp scroll positions.
    ///
    /// A [`Bottom`](ScrollAnchor::Bottom)-anchored position needs no correction
    /// here unless scrolled to the end: it is stored relative to the end of the
    /// content and resolved on every read, so it already accounts for whatever
    /// the content just did. Recording the sizes is what makes that resolution
    /// possible.
    pub(crate) fn apply_layout(&mut self, content_size: Size2D, viewport_size: Size2D) {
        self.bounds.set(Some((content_size, viewport_size)));
        self.last_content_height
            .set_if_modified(content_size.height);
        self.last_viewport_height
            .set_if_modified(viewport_size.height);

        let (x, y) = *self.scroll.peek();
        self.scroll_to_x(x);
        if y == Self::END || self.vertical_anchor == ScrollAnchor::Top {
            self.scroll_to_y(y);
        }
    }

    /// Scrolls the horizontal axis to `to` pixels. Returns whether the position actually changed.
    pub fn scroll_to_x(&mut self, to: i32) -> bool {
        let to = self.bounded_position(to, Direction::Horizontal);
        let changed = self.scroll.peek().0 != to;
        if changed {
            self.scroll.write().0 = to;
        }
        changed
    }

    /// Scrolls the vertical axis to `to` pixels from the start of the content.
    /// Returns whether the position actually changed.
    pub fn scroll_to_y(&mut self, to: i32) -> bool {
        let to = self.bounded_position(to, Direction::Vertical);
        let to = self.as_stored_offset(to);
        let changed = self.scroll.peek().1 != to;
        if changed {
            self.scroll.write().1 = to;
        }
        changed
    }

    fn bounded_position(&self, position: i32, direction: Direction) -> i32 {
        let Some((content_size, viewport_size)) = *self.bounds.read() else {
            return position;
        };

        let (content_size, viewport_size) = match direction {
            Direction::Horizontal => (content_size.width, viewport_size.width),
            Direction::Vertical => (content_size.height, viewport_size.height),
        };
        get_corrected_scroll_position(content_size, viewport_size, position as f32) as i32
    }

    /// Scrolls `scroll_direction` to `scroll_position`.
    pub fn scroll_to(&mut self, scroll_position: ScrollPosition, scroll_direction: Direction) {
        let to = scroll_position.offset();
        match scroll_direction {
            Direction::Vertical => self.scroll_to_y(to),
            Direction::Horizontal => self.scroll_to_x(to),
        };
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
const SETTLE_DISTANCE: f32 = 0.5;
/// Speed under which the animation is slow enough to stop, in pixels per second.
const SETTLE_SPEED: f32 = 20.0;

/// Slowest drag release speed that still starts a fling, in pixels per second.
const FLING_MIN_SPEED: f32 = 50.0;
/// A finger resting this long before lifting releases without a fling.
const FLING_MAX_REST: Duration = Duration::from_millis(60);

/// Angular frequency of the spring that settles an overscroll, in radians per second.
const OVERSCROLL_SPRING: f32 = 14.0;

/// Scrolling feel of a [`TargetPlatform`].
pub(crate) trait ScrollFeel {
    /// Seconds wheel and keyboard scrolls take to reach their destination.
    fn scroll_smoothing_time(&self) -> f32;
    /// Time constant of a fling's exponential slow down, in seconds.
    /// A fling travels its release speed times this.
    fn scroll_fling_time(&self) -> f32;
}

impl ScrollFeel for TargetPlatform {
    fn scroll_smoothing_time(&self) -> f32 {
        if self.is_mobile() { 0.1 } else { 0.06 }
    }

    fn scroll_fling_time(&self) -> f32 {
        if self.is_mobile() { 0.6 } else { 0.5 }
    }
}

/// Outcome of one [`SmoothDamp::advance`] step.
enum Step {
    Moving,
    Settled,
    /// A fling reached the edge of the content, still moving at this velocity.
    Hit(Vector2D),
}

/// Moves a value towards a target with a smooth and continuous animation.
#[derive(Clone, Copy, Default)]
pub(crate) struct SmoothDamp {
    position: Point2D,
    velocity: Vector2D,
    smooth_time: f32,
    /// While flinging, how far past the (clamped) target the fling would coast
    /// if the content did not end there.
    fling_overshoot: Option<Vector2D>,
}

impl SmoothDamp {
    pub(crate) fn new() -> Self {
        Self {
            position: Point2D::zero(),
            velocity: Vector2D::zero(),
            smooth_time: TargetPlatform::Unknown.scroll_smoothing_time(),
            fling_overshoot: None,
        }
    }

    fn advance(&mut self, target: Point2D, elapsed_seconds: f32) -> Step {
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
            self.velocity = Vector2D::zero();
            return Step::Settled;
        }

        self.position = position;
        self.velocity = velocity;
        Step::Moving
    }

    /// Fling: exponential slow down towards `target + overshoot`, so the speed
    /// falls off smoothly from the release speed instead of braking into a
    /// spring. Stops at the edge when the content ends before that.
    fn coast(&mut self, target: Point2D, overshoot: Vector2D, elapsed_seconds: f32) -> Step {
        let destination = target + overshoot;
        let decay = (-elapsed_seconds / self.smooth_time).exp();
        let mut position = destination + (self.position - destination) * decay;
        let mut velocity = (destination - position) / self.smooth_time;

        // Reached the edge this step: was short of it, is now on or past it.
        // Already sitting on it (an axis that can't scroll) is no hit.
        let crossed = |previous: f32, position: f32, target: f32, overshoot: f32| {
            let side = overshoot.signum();
            overshoot != 0. && (previous - target) * side < 0. && (position - target) * side >= 0.
        };
        let crossed_x = crossed(self.position.x, position.x, target.x, overshoot.x);
        let crossed_y = crossed(self.position.y, position.y, target.y, overshoot.y);
        if crossed_x || crossed_y {
            // Only the speed along the axes that hit their edge.
            let mut impact = Vector2D::zero();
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
            self.velocity = Vector2D::zero();
            return Step::Settled;
        }

        self.position = position;
        self.velocity = velocity;
        Step::Moving
    }
}

/// Velocity tracked while the content is dragged, to fling with on release.
#[derive(Clone, Copy)]
pub(crate) struct Drag {
    velocity: Vector2D,
    last_move: Instant,
    /// Whether the scroll view has claimed the touch and is moving the content.
    active: bool,
}

impl Default for Drag {
    fn default() -> Self {
        Self {
            velocity: Vector2D::zero(),
            last_move: Instant::now(),
            active: false,
        }
    }
}

impl Drag {
    fn track(&mut self, delta: Vector2D) {
        let now = Instant::now();
        let elapsed_seconds = now.duration_since(self.last_move).as_secs_f32();
        if elapsed_seconds > 0.0 {
            self.velocity = self.velocity.lerp(-delta / elapsed_seconds, 0.5);
        }
        self.last_move = now;
    }
}

/// Follows the target held by a [`ScrollController`].
impl ScrollController {
    /// Position to render, the animated one while a scroll animation is running.
    pub fn animated_position(&self, target: Point2D) -> Point2D {
        if self.task.read().is_some() {
            self.damp.read().position
        } else {
            target
        }
    }

    /// Chases the controller position from `current`, keeping the current velocity.
    pub fn animate_from(&mut self, current: Point2D) {
        self.start(
            current,
            None,
            TargetPlatform::get().scroll_smoothing_time(),
            None,
        );
    }

    fn start(
        &mut self,
        current: Point2D,
        velocity: Option<Vector2D>,
        smooth_time: f32,
        fling_overshoot: Option<Vector2D>,
    ) {
        let is_animating = self.task.read().is_some();
        {
            let mut damp = self.damp.write();
            damp.smooth_time = smooth_time;
            damp.fling_overshoot = fling_overshoot;
            if let Some(velocity) = velocity {
                damp.velocity = velocity;
            }
            if !is_animating {
                damp.position = current;
            }
        }
        if is_animating {
            return;
        }

        let ticker = RenderingTicker::get();
        let platform = Platform::get().current_window();
        let animation_clock = AnimationClock::get();
        let mut scroll_controller = *self;
        let mut damp = self.damp;
        let mut task = self.task;

        let animation_task = spawn(async move {
            platform.send(UserEvent::RequestRedraw);
            let mut previous_frame = Instant::now();

            loop {
                ticker.tick().await;

                let elapsed_seconds = animation_clock
                    .correct_elapsed_duration(previous_frame.elapsed())
                    .as_secs_f32();
                previous_frame = Instant::now();

                let target = scroll_controller.stored_position();
                let step = damp.write().advance(target, elapsed_seconds);
                match step {
                    Step::Settled => break,
                    Step::Hit(impact) => scroll_controller.absorb(impact),
                    Step::Moving => {}
                }

                platform.send(UserEvent::RequestRedraw);
            }

            task.write().take();
        });
        task.write().replace(animation_task);
    }

    /// Freezes the animation and starts a drag from the momentum it caught.
    pub fn begin_drag(&mut self) {
        let caught_velocity = self.stop();
        self.stop_overscroll();
        self.drag.set(Drag {
            velocity: caught_velocity,
            last_move: Instant::now(),
            active: false,
        });
    }

    /// Feeds a drag movement into the tracked velocity.
    pub fn drag(&mut self, delta: Vector2D) {
        self.stop();
        self.drag.write().track(delta);
    }

    /// Whether a touch is currently dragging the content. Lets children tell a
    /// long press from a finger resting while the list scrolls.
    pub fn is_dragging(&self) -> bool {
        self.drag.peek().active
    }

    /// Changes whenever the scroll view claims a touch drag or sees a touch
    /// end. Once it claims a touch (or cancels its lift, e.g. after stopping a
    /// fling), children get no more `touchmove`/`touchend` nor global pointer
    /// up for it: a child's long-press timer compares this against the value at
    /// its touch start, and gives up if it changed.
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

    /// Drags the content by `delta` from `position` (measured from the start).
    /// Past the edges of `direction` the content stretches instead of stopping.
    pub fn drag_content(&mut self, position: Point2D, delta: Vector2D, direction: Direction) {
        self.drag(delta);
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
                self.scroll_to_y(y as i32);
                self.scroll_to_x((position.x - delta.x) as i32);
            }
            Direction::Horizontal => {
                let (x, overscroll) = stretch_drag(position.x, overscroll, delta.x, range);
                self.overscroll.set_if_modified(overscroll);
                self.scroll_to_x(x as i32);
                self.scroll_to_y((position.y - delta.y) as i32);
            }
        }
    }

    /// How far the content can scroll along `direction`.
    fn scroll_range(&self, direction: Direction) -> f32 {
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
    /// `from` is in stored space, like [`Self::animate_from`].
    pub fn release_drag(&mut self, from: Point2D, content: Size2D, viewport: Size2D) {
        self.drag.write().active = false;
        if *self.overscroll.peek() != 0. {
            self.spring_overscroll(0.);
            return;
        }

        let drag = *self.drag.peek();
        if drag.velocity.length() < FLING_MIN_SPEED || drag.last_move.elapsed() > FLING_MAX_REST {
            return;
        }

        // No fling along an axis the content can't scroll: a vertical flick
        // always drifts a little sideways.
        let mut velocity = drag.velocity;
        if content.width <= viewport.width {
            velocity.x = 0.;
        }
        if content.height <= viewport.height {
            velocity.y = 0.;
        }
        if velocity.length() < FLING_MIN_SPEED {
            return;
        }

        let fling_time = TargetPlatform::get().scroll_fling_time();
        let projected = from + velocity * fling_time;
        let target_x = get_corrected_scroll_position(content.width, viewport.width, projected.x);
        let projected_y = self.as_offset_from_start(projected.y as i32) as f32;
        let target_y = get_corrected_scroll_position(content.height, viewport.height, projected_y);

        self.scroll_to_x(target_x as i32);
        self.scroll_to_y(target_y as i32);
        let overshoot = projected - self.stored_position();
        self.start(from, Some(velocity), fling_time, Some(overshoot));
    }

    /// Turns the speed a fling hit the edge with into a stretch that springs back.
    fn absorb(&mut self, impact: Vector2D) {
        let velocity = match *self.overscroll_axis.peek() {
            Direction::Vertical => impact.y,
            Direction::Horizontal => impact.x,
        };
        if velocity.abs() > SETTLE_SPEED {
            self.spring_overscroll(velocity);
        }
    }

    /// Springs the overscroll back to rest, launched at `velocity`.
    fn spring_overscroll(&mut self, mut velocity: f32) {
        self.stop_overscroll();

        let ticker = RenderingTicker::get();
        let platform = Platform::get().current_window();
        let animation_clock = AnimationClock::get();
        let mut overscroll = self.overscroll;
        let mut task = self.overscroll_task;

        let spring_task = spawn(async move {
            platform.send(UserEvent::RequestRedraw);
            let mut previous_frame = Instant::now();

            loop {
                ticker.tick().await;

                let elapsed_seconds = animation_clock
                    .correct_elapsed_duration(previous_frame.elapsed())
                    .as_secs_f32();
                previous_frame = Instant::now();

                let (value, next_velocity) =
                    spring_step(*overscroll.peek(), velocity, elapsed_seconds);
                velocity = next_velocity;
                if value.abs() < SETTLE_DISTANCE && velocity.abs() < SETTLE_SPEED {
                    overscroll.set(0.);
                    break;
                }
                overscroll.set(value);

                platform.send(UserEvent::RequestRedraw);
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
    pub fn stop(&mut self) -> Vector2D {
        let task = self.task.write().take();
        if let Some(task) = task {
            task.cancel();

            // The animated position is in stored space; write it back as such.
            let position = self.damp.peek().position.to_i32();
            self.scroll_to_x(position.x);
            self.set_stored_y(position.y);
        }

        let velocity = self.damp.peek().velocity;
        self.damp.write().velocity = Vector2D::zero();
        velocity
    }
}

/// One step of a critically damped spring pulling `value` back to zero.
fn spring_step(value: f32, velocity: f32, elapsed_seconds: f32) -> (f32, f32) {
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
    use super::*;

    fn flinging(position: Point2D, overshoot: Vector2D) -> SmoothDamp {
        SmoothDamp {
            position,
            velocity: Vector2D::zero(),
            smooth_time: 0.6,
            fling_overshoot: Some(overshoot),
        }
    }

    #[test]
    fn fling_resting_on_a_cross_axis_edge_is_no_hit() {
        // Vertical fling with a sideways drift: x sits on its only position
        // (0) and must not count as hitting an edge.
        let target = Point2D::new(0., -800.);
        let overshoot = Vector2D::new(12., 0.);
        let mut damp = flinging(Point2D::new(0., -200.), overshoot);
        assert!(matches!(
            damp.coast(target, overshoot, 1. / 60.),
            Step::Moving
        ));
    }

    #[test]
    fn fling_crossing_the_edge_hits_with_that_axis_speed() {
        let target = Point2D::new(0., 0.);
        let overshoot = Vector2D::new(0., 300.);
        let mut damp = flinging(Point2D::new(0., -1.), overshoot);
        match damp.coast(target, overshoot, 1. / 60.) {
            Step::Hit(impact) => {
                assert_eq!(impact.x, 0.);
                assert!(impact.y > 0.);
            }
            _ => panic!("expected a hit"),
        }
    }
}
