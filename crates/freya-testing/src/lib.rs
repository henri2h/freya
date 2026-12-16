//! Testing utilities for Freya applications.
//!
//! Simulate your app execution in a headless environment.
//!
//! Use [launch_test] or [TestingRunner] to instantiate a headless testing runner.
//! Use [TestingRunner::query] for the whole app or [TestingNode::query] for descendants.
//! [TestingQuery::get] requires one match. [TestingQuery::find] also allows no matches.
//! Use [TestingQuery::count] or [TestingQuery::all] when multiple matches are expected.
//! Use [TestingRunner::wait_until] to wait for an asynchronous UI change without a fixed delay.
//!
//! # Examples
//!
//! Basic usage:
//!
//! ```rust,no_run
//! use freya::prelude::Button;
//! use freya_testing::prelude::*;
//!
//! fn app() -> impl IntoElement {
//!     let mut count = use_state(|| 0);
//!     let on_press = move |_: Event<PressEventData>| *count.write() += 1;
//!     Button::new()
//!         .on_press(on_press)
//!         .child(format!("Count: {}", count.read()))
//! }
//!
//! let mut test = launch_test(app);
//! let button = find::role(AccessibilityRole::Button);
//! let button_node = test.query(&button).get();
//! assert_eq!(button_node.query(&find::text("Count: 0")).count(), 1);
//! test.click(&button);
//! assert_eq!(test.query(&find::text("Count: 1")).count(), 1);
//! ```
//!
//! For a runnable example see `examples/feature_testing.rs` in the repository.

mod query;

use std::{
    any::Any,
    borrow::Cow,
    cell::RefCell,
    collections::HashMap,
    fs::File,
    io::Write,
    path::PathBuf,
    rc::Rc,
    time::{
        Duration,
        Instant,
    },
};

use accesskit::TreeUpdate;
use freya_clipboard::prelude::{
    Clipboard,
    MemoryClipboard,
};
use freya_components::{
    cache::AssetCacher,
    integration::integration,
};
use freya_core::{
    integration::*,
    prelude::*,
};
use freya_engine::prelude::{
    EncodedImageFormat,
    FontCollection,
    FontMgr,
    SkData,
    SkSurface,
    TypefaceFontProvider,
    raster_n32_premul,
    register_font_typeface,
};
use ragnarok::{
    CursorPoint,
    EventsExecutorRunner,
    EventsMeasurerRunner,
    NodesState,
};
use torin::prelude::{
    LayoutNode,
    Size2D,
};

pub use crate::query::{
    Selector,
    TestingQuery,
    find,
};

pub mod prelude {
    pub use freya_core::{
        events::platform::*,
        prelude::*,
    };

    pub use crate::{
        Selector,
        TestingNode,
        TestingQuery,
        TestingRunner,
        find,
        launch_test,
    };
}

type PendingFonts = Rc<RefCell<Vec<(Cow<'static, str>, Bytes)>>>;

/// Start a headless app with a 500 × 500 viewport and a scale factor of 1.
/// Use [`TestingRunner::new`] for custom setup.
pub fn launch_test(app: impl Into<AppComponent>) -> TestingRunner {
    TestingRunner::new(app, Size2D::new(500., 500.), |_| {}, 1.0).0
}

/// A headless app for testing layout, input, accessibility, and rendering.
///
/// After direct state changes or [`Self::send_event`], call [`Self::sync_and_update`].
/// Use [`Self::wait_until`] for async UI changes.
///
/// # Example
///
/// ```rust
/// use freya::prelude::Size;
/// use freya_testing::prelude::*;
///
/// fn app() -> impl IntoElement {
///     let mut count = use_consume::<State<i32>>();
///     rect()
///         .width(Size::px(100.))
///         .height(Size::px(100.))
///         .on_press(move |_| *count.write() += 1)
/// }
///
/// let (mut test, count) = TestingRunner::new(
///     app,
///     (300., 200.).into(),
///     |runner| runner.provide_root_context(|| State::create(0)),
///     1.,
/// );
/// test.click_at((10., 10.));
/// assert_eq!(*count.peek(), 1);
/// ```
pub struct TestingRunner {
    nodes_state: NodesState<NodeId>,
    runner: Runner,
    tree: Rc<RefCell<Tree>>,
    size: Size2D,
    surface: Option<SkSurface>,

    accessibility: AccessibilityTree,

    events_receiver: futures_channel::mpsc::UnboundedReceiver<EventsChunk>,
    events_sender: futures_channel::mpsc::UnboundedSender<EventsChunk>,

    requested_focus_strategy: Rc<RefCell<Option<AccessibilityFocusStrategy>>>,
    pending_fonts: PendingFonts,
    /// URLs passed to `Platform::open_url`, in order.
    opened_urls: Rc<RefCell<Vec<String>>>,

    font_provider: TypefaceFontProvider,
    font_manager: FontMgr,
    font_collection: FontCollection,

    platform: PlatformWindow,

    animation_clock: AnimationClock,
    ticker_sender: RenderingTickerSender,

    default_fonts: Vec<Cow<'static, str>>,
    scale_factor: f64,
}

impl Drop for TestingRunner {
    fn drop(&mut self) {
        if let Some(contexts) = GlobalContexts::try_get()
            && let Some(platform) = contexts.try_get_context::<Platform>()
        {
            platform.unregister_window(self.platform.id);
        }
    }
}

impl TestingRunner {
    /// Start a headless app with a viewport size in physical pixels and a scale factor.
    ///
    /// `hook` runs before the first render and can call [`Runner::provide_root_context`].
    /// Returns the runner and the hook's result.
    ///
    /// # Example
    ///
    /// ```rust
    /// use freya_testing::prelude::*;
    ///
    /// let (test, ()) = TestingRunner::new(|| rect(), (800., 600.).into(), |_| {}, 2.);
    /// let size = test.run_in(|| *Platform::get().current_window().root_size.read());
    /// assert_eq!(size.width, 400.);
    /// assert_eq!(size.height, 300.);
    /// ```
    pub fn new<T>(
        app: impl Into<AppComponent>,
        size: Size2D,
        hook: impl FnOnce(&mut Runner) -> T,
        scale_factor: f64,
    ) -> (Self, T) {
        GlobalContexts::register();

        let (events_sender, events_receiver) = futures_channel::mpsc::unbounded();
        let app = app.into();
        let mut runner = Runner::new(move || integration(app.clone()).into_element());

        GlobalContexts::get()
            .insert_context(Clipboard::create(Box::new(MemoryClipboard::default())));

        runner.provide_root_context(ScreenReader::new);

        let (ticker_sender, ticker) = RenderingTicker::new();
        runner.provide_root_context(|| ticker);

        let animation_clock = runner.provide_root_context(AnimationClock::new);

        runner.provide_root_context(AssetCacher::create);

        let tree = Tree::default();
        let tree = Rc::new(RefCell::new(tree));

        let requested_focus_strategy: Rc<RefCell<Option<AccessibilityFocusStrategy>>> =
            Rc::new(RefCell::new(None));

        let mut font_collection = FontCollection::new();
        let def_mgr = FontMgr::default();
        let provider = TypefaceFontProvider::new();
        let font_manager: FontMgr = provider.clone().into();
        font_collection.set_default_font_manager(def_mgr, None);
        font_collection.set_dynamic_font_manager(font_manager.clone());
        font_collection.paragraph_cache_mut().turn_on(false);

        let pending_fonts = Rc::new(RefCell::new(Vec::new()));
        let opened_urls = Rc::new(RefCell::new(Vec::new()));
        GlobalContexts::get().insert_context(Platform::new({
            let pending_fonts = pending_fonts.clone();
            let opened_urls = opened_urls.clone();
            move |event| match event {
                AppCommand::LoadFont {
                    font_name,
                    font_data,
                } => pending_fonts.borrow_mut().push((font_name, font_data)),
                AppCommand::OpenUrl(url) => opened_urls.borrow_mut().push(url),
                _ => {}
            }
        }));

        let platform = runner.run_in({
            let requested_focus_strategy = requested_focus_strategy.clone();
            || PlatformWindow {
                id: 0,
                focused_accessibility_id: State::create(ACCESSIBILITY_ROOT_ID),
                focused_accessibility_node: State::create(accesskit::Node::new(
                    accesskit::Role::Window,
                )),
                root_size: State::create(size / scale_factor as f32),
                scale_factor: State::create(scale_factor),
                custom_scale_factor: State::create(1.0),
                navigation_mode: State::create(NavigationMode::NotKeyboard),
                preferred_theme: State::create(PreferredTheme::Light),
                is_app_focused: State::create(true),
                accent_color: State::create(AccentColor::default()),
                sender: Rc::new(move |command| {
                    match command {
                        WindowCommand::FocusAccessibilityNode(strategy) => {
                            requested_focus_strategy.borrow_mut().replace(strategy);
                        }
                        WindowCommand::Erased(command) => {
                            if let Ok(command) = command.0.downcast::<PlatformDragCommand>() {
                                let _ = command.response.send(Err(DragError::Unsupported));
                            }
                        }
                        WindowCommand::RequestRedraw | WindowCommand::SetCustomScaleFactor(_) => {
                            // Nothing
                        }
                    }
                }),
            }
        });

        Platform::get().register_window(platform.clone());
        runner.provide_root_context(|| CurrentWindowId(platform.id));
        runner.provide_root_context(|| tree.borrow().accessibility_generator.clone());

        let hook_result = hook(&mut runner);

        runner.provide_root_context(|| font_collection.clone());

        let nodes_state = NodesState::default();
        let accessibility = AccessibilityTree::default();

        let mut runner = Self {
            runner,
            tree,
            size,
            surface: None,

            accessibility,
            platform,

            nodes_state,
            events_receiver,
            events_sender,

            requested_focus_strategy,
            pending_fonts,
            opened_urls,

            font_provider: provider,
            font_manager,
            font_collection,

            animation_clock,
            ticker_sender,

            default_fonts: default_fonts(),
            scale_factor,
        };

        runner.sync_and_update();

        (runner, hook_result)
    }

    /// Load fonts by family name and clear cached text layout.
    ///
    /// Call [`Self::sync_and_update`] to update text layout.
    ///
    /// # Panics
    ///
    /// Panics if a font cannot be loaded.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// use std::collections::HashMap;
    ///
    /// use freya_testing::prelude::*;
    ///
    /// let mut test = launch_test(|| rect().child("Hello"));
    /// let font_bytes = std::fs::read("assets/MyFont.ttf")?;
    /// test.set_fonts(HashMap::from([("MyFont", font_bytes.as_slice())]));
    /// test.sync_and_update();
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub fn set_fonts(&mut self, fonts: HashMap<&str, &[u8]>) {
        for (font_name, font_data) in fonts {
            self.register_font(font_name, font_data);
        }
        self.invalidate_text_layout();
    }

    fn register_font(&mut self, font_name: &str, font_data: &[u8]) {
        let typeface = self
            .font_collection
            .fallback_manager()
            .unwrap()
            .new_from_data(SkData::new_copy(font_data), None)
            .unwrap_or_else(|| panic!("Failed to load font {font_name}."));
        register_font_typeface(&mut self.font_provider, font_name, typeface);
    }

    fn invalidate_text_layout(&mut self) {
        self.font_collection.clear_caches();
        let mut tree = self.tree.borrow_mut();
        tree.layout.reset();
        tree.text_cache.reset();
    }

    /// Set default fonts in fallback order and update text layout.
    pub fn set_default_fonts(&mut self, fonts: &[Cow<'static, str>]) {
        self.default_fonts.clear();
        self.default_fonts.extend_from_slice(fonts);
        self.invalidate_text_layout();
        self.tree.borrow_mut().measure_layout(
            self.size,
            &mut self.font_collection,
            &self.font_manager,
            &self.events_sender,
            &mut self.nodes_state,
            self.scale_factor,
            &self.default_fonts,
        );
        self.tree.borrow_mut().accessibility_diff.clear();
        self.accessibility.focused_id = ACCESSIBILITY_ROOT_ID;
        self.accessibility.init(&mut self.tree.borrow_mut(), "");
        self.sync_and_update();
    }

    /// Run a closure inside the app runtime without applying pending updates.
    ///
    /// # Example
    ///
    /// ```rust
    /// # use freya_testing::prelude::*;
    /// # let test = launch_test(|| rect());
    /// let scale_factor = test.run_in(|| *Platform::get().current_window().scale_factor.read());
    /// assert_eq!(scale_factor, 1.);
    /// ```
    pub fn run_in<T>(&self, run: impl FnOnce() -> T) -> T {
        self.runner.run_in(run)
    }

    /// Process runtime messages and async tasks until a component needs an update.
    ///
    /// May wait indefinitely. Call [`Self::sync_and_update`] afterward.
    pub async fn handle_events(&mut self) {
        self.runner.handle_events().await
    }

    /// Process runtime messages and ready async tasks without waiting.
    ///
    /// Call [`Self::sync_and_update`] afterward to apply UI updates.
    pub fn handle_events_immediately(&mut self) {
        self.runner.handle_events_immediately()
    }

    /// Prepare a pending focus request for the next accessibility update.
    pub fn process_focus_strategy(&mut self) {
        if let Some(strategy) = self.requested_focus_strategy.borrow_mut().take() {
            self.tree
                .borrow_mut()
                .accessibility_diff
                .request_focus(strategy);
        }
    }

    /// Process queued UI events, update components, and measure layout.
    ///
    /// Events created during layout wait until the next call.
    pub fn process_events_and_layout(&mut self) {
        while let Ok(events_chunk) = self.events_receiver.try_recv() {
            match events_chunk {
                EventsChunk::Processed(processed_events) => {
                    let events_executor_adapter = EventsExecutorAdapter {
                        runner: &mut self.runner,
                    };
                    events_executor_adapter.run(&mut self.nodes_state, processed_events);
                }
                EventsChunk::Batch(events) => {
                    for event in events {
                        self.runner.handle_event(
                            event.node_id,
                            event.name,
                            event.data,
                            event.bubbles,
                        );
                    }
                }
            }
        }

        let mutations = self.runner.sync_and_update();
        let result = self.runner.run_in(|| {
            self.tree
                .borrow_mut()
                .apply_mutations(mutations, self.scale_factor as f32)
        });
        if let Some(strategy) = result.auto_focus {
            self.requested_focus_strategy.borrow_mut().replace(strategy);
        }
        let pending_fonts = self.pending_fonts.take();
        if !pending_fonts.is_empty() {
            for (font_name, font_data) in pending_fonts {
                self.register_font(&font_name, &font_data);
            }
            self.invalidate_text_layout();
        }
        self.tree.borrow_mut().measure_layout(
            self.size,
            &mut self.font_collection,
            &self.font_manager,
            &self.events_sender,
            &mut self.nodes_state,
            self.scale_factor,
            &self.default_fonts,
        );
    }

    /// Apply accessibility changes and share the focused node with the platform.
    ///
    /// May queue events for the next update.
    pub fn commit_accessibility(&mut self) -> TreeUpdate {
        let accessibility_update = self.accessibility.process_updates(
            &mut self.tree.borrow_mut(),
            &self.events_sender,
            "",
        );

        self.platform
            .focused_accessibility_id
            .set_if_modified(accessibility_update.focus);
        let node_id = self.accessibility.focused_node_id().unwrap();
        let tree = self.tree.borrow();
        let layout_node = tree.layout.get(&node_id).unwrap();
        self.platform
            .focused_accessibility_node
            .set_if_modified(AccessibilityTree::create_node(
                node_id,
                layout_node,
                &tree,
                "",
            ));

        accessibility_update
    }

    /// Apply pending focus, process UI events, and update layout and accessibility.
    ///
    /// Runs once without polling async tasks.
    pub fn sync_and_update(&mut self) -> TreeUpdate {
        self.process_focus_strategy();
        self.process_events_and_layout();
        self.commit_accessibility()
    }

    /// Run tasks and UI updates for `duration`, sleeping for `step` between updates.
    /// May exceed `duration`. Use [`Self::wait_until`] to stop at a condition.
    pub fn poll(&mut self, step: Duration, duration: Duration) {
        let started = Instant::now();
        while started.elapsed() < duration {
            self.handle_events_immediately();
            self.sync_and_update();
            std::thread::sleep(step);
            self.ticker_sender.notify();
        }
    }

    /// Run tasks and UI updates `times` times, sleeping for `step` after each update.
    pub fn poll_n(&mut self, step: Duration, times: u32) {
        for _ in 0..times {
            self.handle_events_immediately();
            self.sync_and_update();
            std::thread::sleep(step);
            self.ticker_sender.notify();
        }
    }

    /// Pumps pending tasks, events, layout, and animation ticks until `condition` returns `true`.
    /// A zero timeout checks the current UI without pumping it.
    ///
    /// # Panics
    /// Panics if the condition is still false at the timeout.
    #[track_caller]
    pub fn wait_until(&mut self, timeout: Duration, mut condition: impl FnMut(&Self) -> bool) {
        let started = Instant::now();
        if condition(self) {
            return;
        }

        if !timeout.is_zero() {
            loop {
                self.ticker_sender.notify();
                self.handle_events_immediately();
                self.sync_and_update();
                if condition(self) {
                    return;
                }
                let remaining = timeout.saturating_sub(started.elapsed());
                if remaining.is_zero() {
                    break;
                }
                std::thread::sleep(remaining.min(Duration::from_millis(5)));
            }
        }

        panic!("wait_until timed out after {timeout:?}");
    }

    /// The URLs the app asked to open (`Platform::open_url`), in order.
    pub fn opened_urls(&self) -> Vec<String> {
        self.opened_urls.borrow().clone()
    }

    /// Resolve the [CursorIcon] for the currently hovered nodes.
    pub fn cursor_icon(&self) -> CursorIcon {
        self.tree.borrow().cursor_icon(&self.nodes_state)
    }

    /// Queue an action requested by assistive technology for a supported target.
    ///
    /// Returns whether the action was accepted.
    /// Call [`Self::sync_and_update`] to process accepted actions.
    pub fn send_accessibility_action(&mut self, request: AccessibilityActionEventData) -> bool {
        self.accessibility
            .handle_action(request, &mut self.tree.borrow_mut(), &self.events_sender)
    }

    /// Check cursor visibility for the hovered nodes.
    pub fn cursor_visible(&self) -> bool {
        self.tree.borrow().cursor_visible(&self.nodes_state)
    }

    /// Find an event's targets in the current layout and queue it.
    ///
    /// Call [`Self::sync_and_update`] to process it. Use this for modifiers,
    /// other mouse buttons, key releases, or custom event data.
    ///
    /// # Example
    ///
    /// ```rust
    /// # use freya_testing::prelude::*;
    /// # let mut test = launch_test(|| rect());
    /// test.send_event(PlatformEvent::Keyboard {
    ///     name: KeyboardEventName::KeyUp,
    ///     key: Key::Named(NamedKey::Enter),
    ///     code: Code::Enter,
    ///     modifiers: Modifiers::default(),
    /// });
    /// test.sync_and_update();
    /// ```
    pub fn send_event(&mut self, platform_event: PlatformEvent) {
        let mut events_measurer_adapter = EventsMeasurerAdapter {
            tree: &mut self.tree.borrow_mut(),
            scale_factor: self.scale_factor,
        };
        let processed_events = events_measurer_adapter.run(
            &mut vec![platform_event],
            &mut self.nodes_state,
            self.accessibility.focused_node_id(),
        );
        self.events_sender
            .unbounded_send(EventsChunk::Processed(processed_events))
            .unwrap();
    }

    /// Move the mouse and update hover state.
    pub fn move_cursor_to(&mut self, cursor: impl Into<CursorPoint>) {
        self.send_event(PlatformEvent::Mouse {
            name: MouseEventName::MouseMove,
            cursor: cursor.into(),
            button: Some(MouseButton::Left),
        });
        self.sync_and_update();
    }

    /// Send text to the focused input as one key-down event.
    pub fn write_text(&mut self, text: impl ToString) {
        let text = text.to_string();
        self.send_event(PlatformEvent::Keyboard {
            name: KeyboardEventName::KeyDown,
            key: Key::Character(text),
            code: Code::Unidentified,
            modifiers: Modifiers::default(),
        });
        self.sync_and_update();
    }

    /// Send a key-down event without modifiers or a physical key code.
    pub fn press_key(&mut self, key: Key) {
        self.send_event(PlatformEvent::Keyboard {
            name: KeyboardEventName::KeyDown,
            key,
            code: Code::Unidentified,
            modifiers: Modifiers::default(),
        });
        self.sync_and_update();
    }

    /// Press the left mouse button without releasing it.
    pub fn press_at(&mut self, cursor: impl Into<CursorPoint>) {
        let cursor = cursor.into();
        self.send_event(PlatformEvent::Mouse {
            name: MouseEventName::MouseDown,
            cursor,
            button: Some(MouseButton::Left),
        });
        self.sync_and_update();
    }

    /// Release the left mouse button.
    ///
    /// # Example
    ///
    /// ```rust
    /// # use freya_testing::prelude::*;
    /// # let mut test = launch_test(|| rect().expanded());
    /// test.press_at((10., 10.));
    /// test.move_cursor_to((50., 10.));
    /// test.release_at((50., 10.));
    /// ```
    pub fn release_at(&mut self, cursor: impl Into<CursorPoint>) {
        let cursor = cursor.into();
        self.send_event(PlatformEvent::Mouse {
            name: MouseEventName::MouseUp,
            cursor,
            button: Some(MouseButton::Left),
        });
        self.sync_and_update();
    }

    /// Clicks at the center of the only node matching `selector` without waiting for a match.
    /// For scoped queries, pass the matched node's center to [Self::click_at].
    ///
    /// # Panics
    /// Panics if zero or multiple nodes match.
    #[track_caller]
    pub fn click(&mut self, selector: &Selector<'_>) {
        let center = self.query(selector).get().center();
        self.click_at(center);
    }

    /// Send mouse-down and mouse-up at the same point, updating the app after each event.
    pub fn click_at(&mut self, cursor: impl Into<CursorPoint>) {
        let cursor = cursor.into();
        self.press_at(cursor);
        self.release_at(cursor);
    }

    #[deprecated(note = "Use press_at instead")]
    pub fn press_cursor(&mut self, cursor: impl Into<CursorPoint>) {
        self.press_at(cursor);
    }

    #[deprecated(note = "Use release_at instead")]
    pub fn release_cursor(&mut self, cursor: impl Into<CursorPoint>) {
        self.release_at(cursor);
    }

    /// Start a touch with finger ID 0. Use [`Self::send_event`] for multi-touch.
    pub fn press_touch_at(&mut self, location: impl Into<CursorPoint>) {
        self.send_event(PlatformEvent::Touch {
            name: TouchEventName::TouchStart,
            location: location.into(),
            finger_id: 0,
            phase: TouchPhase::Started,
            force: None,
        });
        self.sync_and_update();
    }

    /// Move the touch started by [`Self::press_touch_at`].
    pub fn move_touch_to(&mut self, location: impl Into<CursorPoint>) {
        self.send_event(PlatformEvent::Touch {
            name: TouchEventName::TouchMove,
            location: location.into(),
            finger_id: 0,
            phase: TouchPhase::Moved,
            force: None,
        });
        self.sync_and_update();
    }

    /// End the touch started by [`Self::press_touch_at`].
    ///
    /// # Example
    ///
    /// ```rust
    /// # use freya_testing::prelude::*;
    /// # let mut test = launch_test(|| rect().expanded());
    /// test.press_touch_at((10., 10.));
    /// test.move_touch_to((50., 10.));
    /// test.release_touch_at((50., 10.));
    /// ```
    pub fn release_touch_at(&mut self, location: impl Into<CursorPoint>) {
        self.send_event(PlatformEvent::Touch {
            name: TouchEventName::TouchEnd,
            location: location.into(),
            finger_id: 0,
            phase: TouchPhase::Ended,
            force: None,
        });
        self.sync_and_update();
    }

    /// Scroll by the given horizontal and vertical deltas, then update hover state.
    pub fn scroll_at(&mut self, cursor: impl Into<CursorPoint>, scroll: impl Into<CursorPoint>) {
        let cursor = cursor.into();
        let scroll = scroll.into();
        self.send_event(PlatformEvent::Wheel {
            name: WheelEventName::Wheel,
            scroll,
            cursor,
            delta: WheelDelta::Custom,
            source: WheelSource::Unknown,
            phase: TouchPhase::Moved,
        });
        self.sync_and_update();
        // Refresh hover states after the scroll
        self.send_event(PlatformEvent::Mouse {
            name: MouseEventName::MouseMove,
            cursor,
            button: None,
        });
        self.sync_and_update();
    }

    /// Access the clock to control animation speed.
    ///
    /// # Example
    ///
    /// ```rust
    /// # use freya_testing::prelude::*;
    /// # let mut test = launch_test(|| rect());
    /// test.animation_clock().set_speed(2.);
    /// assert_eq!(test.animation_clock().speed(), 2.);
    /// ```
    pub fn animation_clock(&mut self) -> &mut AnimationClock {
        &mut self.animation_clock
    }

    /// Draw the current tree to a reusable surface without encoding an image.
    ///
    /// # Panics
    ///
    /// Panics if the raster surface cannot be created.
    pub fn render_to_surface(&mut self) {
        let surface = self.surface.get_or_insert_with(|| {
            raster_n32_premul((self.size.width as i32, self.size.height as i32))
                .expect("Failed to create the surface.")
        });

        let render_pipeline = RenderPipeline {
            font_collection: &mut self.font_collection,
            font_manager: &self.font_manager,
            tree: &self.tree.borrow(),
            canvas: surface.canvas(),
            scale_factor: self.scale_factor,
            background: Color::WHITE,
        };
        render_pipeline.render();
    }

    /// Render the current tree as PNG bytes.
    ///
    /// # Panics
    ///
    /// Panics if surface creation or PNG encoding fails.
    ///
    /// # Example
    ///
    /// ```rust
    /// # use freya_testing::prelude::*;
    /// let mut test = launch_test(|| rect().child("Hello"));
    /// let png = test.render();
    /// assert!(png.as_bytes().starts_with(b"\x89PNG\r\n\x1a\n"));
    /// ```
    pub fn render(&mut self) -> SkData {
        self.render_to_surface();
        let surface = self.surface.as_mut().expect("Surface was initialized.");
        let image = surface.image_snapshot();
        let mut context = surface.direct_context();
        image
            .encode(context.as_mut(), EncodedImageFormat::PNG, None)
            .expect("Failed to encode the snapshot.")
    }

    /// Render the current tree to a PNG file, creating or overwriting `path`.
    ///
    /// Parent directories must exist.
    ///
    /// # Panics
    ///
    /// Panics if rendering, file creation, or writing fails.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// # use freya_testing::prelude::*;
    /// let mut test = launch_test(|| rect().child("Hello"));
    /// test.render_to_file("snapshot.png");
    /// ```
    pub fn render_to_file(&mut self, path: impl Into<PathBuf>) {
        let path = path.into();

        let image = self.render();

        let mut snapshot_file = File::create(path).expect("Failed to create the snapshot file.");

        snapshot_file
            .write_all(&image)
            .expect("Failed to save the snapshot file.");
    }

    /// Searches the whole app tree with `selector`.
    pub fn query<'a>(&'a self, selector: &'a Selector<'a>) -> TestingQuery<'a> {
        TestingQuery::new(&self.tree, None, selector)
    }

    /// Search depth-first and return the first match.
    ///
    /// Return `None` to skip an element. Downcast to check its type or use
    /// [`TestingNode`] to inspect layout.
    ///
    /// Prefer [`Self::query`] when you only need to locate nodes.
    pub fn find<T>(
        &self,
        matcher: impl Fn(TestingNode, &dyn ElementExt) -> Option<T>,
    ) -> Option<T> {
        let mut matched = None;
        {
            let tree = self.tree.borrow();
            tree.traverse_depth(|id| {
                if matched.is_some() {
                    return;
                }
                let element = tree.elements.get(&id).unwrap();
                let node = TestingNode {
                    tree: self.tree.clone(),
                    id,
                };
                matched = matcher(node, element.as_ref());
            });
        }

        matched
    }

    /// Collect all matches in depth-first order.
    ///
    /// Return `None` to skip an element.
    ///
    /// Prefer [`Self::query`] when you only need to locate nodes.
    pub fn find_many<T>(
        &self,
        matcher: impl Fn(TestingNode, &dyn ElementExt) -> Option<T>,
    ) -> Vec<T> {
        let mut matched = Vec::new();
        {
            let tree = self.tree.borrow();
            tree.traverse_depth(|id| {
                let element = tree.elements.get(&id).unwrap();
                let node = TestingNode {
                    tree: self.tree.clone(),
                    id,
                };
                if let Some(result) = matcher(node, element.as_ref()) {
                    matched.push(result);
                }
            });
        }

        matched
    }
}

/// A handle to an element in a [`TestingRunner`].
///
/// Nodes refer to the live tree.
pub struct TestingNode {
    tree: Rc<RefCell<Tree>>,
    id: NodeId,
}

impl TestingNode {
    /// Searches this node's descendants, excluding the node itself.
    pub fn query<'a>(&'a self, selector: &'a Selector<'a>) -> TestingQuery<'a> {
        TestingQuery::new(&self.tree, Some(self.id), selector)
    }

    /// Returns the center of the node's current layout area in cursor coordinates.
    pub fn center(&self) -> CursorPoint {
        self.layout().area.center().to_f64()
    }

    /// Returns the current rendered element if it has type `T`.
    pub fn downcast<T: ElementExt>(&self) -> Option<Rc<T>> {
        let element: Rc<dyn Any> = self.tree.borrow().elements.get(&self.id)?.clone();
        element.downcast().ok()
    }

    /// Returns the rendered text of a label or paragraph.
    pub fn text(&self) -> Option<String> {
        let tree = self.tree.borrow();
        query::with_text(tree.elements.get(&self.id)?.as_ref(), str::to_owned)
    }

    /// Return a snapshot of the node's layout.
    ///
    /// # Panics
    ///
    /// Panics if the node no longer has a layout entry.
    pub fn layout(&self) -> LayoutNode {
        self.tree.borrow().layout.get(&self.id).cloned().unwrap()
    }

    /// Return the node's direct children in tree order.
    pub fn children(&self) -> Vec<Self> {
        let children = self
            .tree
            .borrow()
            .children
            .get(&self.id)
            .cloned()
            .unwrap_or_default();

        children
            .into_iter()
            .map(|child_id| Self {
                id: child_id,
                tree: self.tree.clone(),
            })
            .collect()
    }

    /// Check layout visibility without testing whether another element covers the node.
    ///
    /// # Panics
    ///
    /// Panics if the node no longer has layout or effect state.
    pub fn is_visible(&self) -> bool {
        let layout = self.layout();
        let effect_state = self
            .tree
            .borrow()
            .effect_state
            .get(&self.id)
            .cloned()
            .unwrap();

        effect_state.is_visible(&self.tree.borrow().layout, &layout.area)
    }

    /// Return a shared reference to the node's current element.
    ///
    /// # Panics
    ///
    /// Panics if the element no longer exists.
    ///
    /// # Example
    ///
    /// ```rust
    /// # use freya_testing::prelude::*;
    /// let test = launch_test(|| rect().child("Hello"));
    /// let node = test.query(&find::text("Hello")).get();
    /// let element = node.element();
    /// assert!(Label::try_downcast(element.as_ref()).is_some());
    /// assert!(node.children().is_empty());
    /// assert!(node.layout().area.size.width > 0.);
    /// ```
    pub fn element(&self) -> Rc<dyn ElementExt> {
        self.tree
            .borrow()
            .elements
            .get(&self.id)
            .cloned()
            .expect("Element does not exist.")
    }
}
