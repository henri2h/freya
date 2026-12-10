use freya_animation::prelude::*;
use freya_core::prelude::*;
use torin::{
    gaps::Gaps,
    prelude::{
        Alignment,
        Position,
    },
    size::Size,
};

use crate::{
    define_theme,
    get_theme,
    scrollviews::ScrollView,
};

define_theme! {
    for = BottomSheet;
    theme_field = theme;
    for = SheetHandle;
    theme_field = theme;

    %[component]
    pub BottomSheet {
        %[fields]
        background: Color,
        color: Color,
        backdrop: Color,
        handle_color: Color,
        shadow: Color,
        corner_radius: CornerRadius,
        padding: Gaps,
    }
}

/// A pull released further down than this closes the sheet; less springs it back.
const PULL_TO_CLOSE: f32 = 60.;
/// A pull past this isn't a tap any more: what it's released over isn't pressed.
const PULL_SLOP: f32 = 8.;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
struct PullData {
    /// Window y where the pointer went down; `None` while not pulling.
    start: Option<f64>,
    offset: f32,
    moved: bool,
}

/// A bottom sheet being pulled down to close it, see [`use_sheet_pull`].
///
/// Wire [`SheetPull::on_grab`] (or [`SheetPull::on_sheet_grab`]) on what grabs the
/// sheet, [`SheetPull::on_move`] / [`SheetPull::on_release`] as global pointer
/// handlers, and move the sheet down by [`SheetPull::offset`].
/// [`BottomSheet`] does all of it; use this for sheets laid out by hand.
#[derive(Clone, Copy, PartialEq)]
pub struct SheetPull(State<PullData>);

pub fn use_sheet_pull() -> SheetPull {
    SheetPull(use_state(PullData::default))
}

impl SheetPull {
    /// How far down the sheet is pulled. Subscribes to it.
    pub fn offset(&self) -> f32 {
        self.0.read().offset
    }

    /// The last pull went past a tap's slop. Kept until the next press, so that
    /// whatever the pull was released over can ignore its press.
    pub fn moved(&self) -> bool {
        self.0.peek().moved
    }

    /// Starts a pull, and stops the press there: a sheet's own
    /// [`SheetPull::on_sheet_grab`] mustn't then cancel it.
    pub fn on_grab(self) -> impl FnMut(Event<PointerEventData>) + 'static {
        let mut state = self.0;
        move |e: Event<PointerEventData>| {
            e.stop_propagation();
            state.set(PullData {
                start: Some(e.global_location().y),
                ..PullData::default()
            });
        }
    }

    /// Like [`SheetPull::on_grab`], for a whole sheet whose content scrolls: a
    /// press starts a pull only while that content is scrolled to its top, so
    /// dragging scrolled content scrolls it rather than dragging the sheet.
    pub fn on_sheet_grab(
        self,
        scroll: SheetScroll,
    ) -> impl FnMut(Event<PointerEventData>) + 'static {
        let mut state = self.0;
        move |e: Event<PointerEventData>| {
            state.set(PullData {
                start: scroll.at_top().then(|| e.global_location().y),
                ..PullData::default()
            });
        }
    }

    /// The sheet follows the pointer down, never up past where it rests.
    pub fn on_move(self) -> impl FnMut(Event<PointerEventData>) + 'static {
        let mut state = self.0;
        move |e: Event<PointerEventData>| {
            let PullData { start, moved, .. } = *state.peek();
            let Some(start) = start else {
                return;
            };
            let offset = (e.global_location().y - start).max(0.) as f32;
            state.set(PullData {
                start: Some(start),
                offset,
                moved: moved || offset > PULL_SLOP,
            });
        }
    }

    /// Ends the pull; runs `on_close` when it was released far enough down.
    pub fn on_release(
        self,
        mut on_close: impl FnMut() + 'static,
    ) -> impl FnMut(Event<PointerEventData>) + 'static {
        let mut state = self.0;
        move |_: Event<PointerEventData>| {
            let PullData {
                start,
                offset,
                moved,
            } = *state.peek();
            if start.is_none() {
                return;
            }
            state.set(PullData {
                start: None,
                offset: 0.,
                moved,
            });
            if offset > PULL_TO_CLOSE {
                on_close();
            }
        }
    }
}

/// Where a sheet's vertical [`ScrollView`] and its content start on screen, to
/// tell whether the content is scrolled. Wire with [`SheetScroll::track`] on the
/// view and [`SheetScroll::marker`] as its first child. For a sheet showing one
/// such view at a time, one pair serves them all.
#[derive(Clone, Copy, PartialEq)]
pub struct SheetScroll {
    viewport_top: State<f32>,
    content_top: State<f32>,
}

pub fn use_sheet_scroll() -> SheetScroll {
    SheetScroll {
        viewport_top: use_state(|| 0.),
        content_top: use_state(|| 0.),
    }
}

impl SheetScroll {
    /// Not scrolled down (overscrolled past the top counts too).
    pub fn at_top(&self) -> bool {
        *self.content_top.peek() >= *self.viewport_top.peek() - 1.
    }

    pub fn track(self, view: ScrollView) -> ScrollView {
        let mut viewport_top = self.viewport_top;
        view.on_sized(move |e: Event<SizedEventData>| viewport_top.set(e.area.min_y()))
    }

    /// Zero-height, at the content's top: moves with the scroll.
    pub fn marker(self) -> Element {
        let mut content_top = self.content_top;
        rect()
            .width(Size::fill())
            .height(Size::px(0.))
            .on_sized(move |e: Event<SizedEventData>| content_top.set(e.area.min_y()))
            .into()
    }
}

/// The grab bar atop a bottom sheet: pulling it moves `pull`. A tap (not the
/// release of a pull) calls `on_press`.
#[derive(Clone, PartialEq)]
pub struct SheetHandle {
    pub(crate) theme: Option<BottomSheetThemePartial>,
    pull: SheetPull,
    on_press: Option<EventHandler<()>>,
}

impl SheetHandle {
    pub fn new(pull: SheetPull) -> Self {
        Self {
            theme: None,
            pull,
            on_press: None,
        }
    }

    pub fn on_press(mut self, on_press: impl Into<EventHandler<()>>) -> Self {
        self.on_press = Some(on_press.into());
        self
    }
}

impl Component for SheetHandle {
    fn render(&self) -> impl IntoElement {
        let BottomSheetTheme { handle_color, .. } =
            get_theme!(&self.theme, BottomSheetThemePreference, "bottom_sheet");
        let pull = self.pull;
        let on_press = self.on_press.clone();

        rect()
            .width(Size::fill())
            .padding(Gaps::new_symmetric(12., 0.))
            .center()
            .on_pointer_down(pull.on_grab())
            .on_press(move |_: Event<PressEventData>| {
                if !pull.moved()
                    && let Some(on_press) = &on_press
                {
                    on_press.call(());
                }
            })
            .child(
                rect()
                    .width(Size::px(36.))
                    .height(Size::px(4.))
                    .corner_radius(2.)
                    .background(handle_color),
            )
    }
}

/// Modal sheet sliding up from the bottom of the window over a dimmed backdrop.
///
/// Like [`Popup`](crate::popup::Popup), it shows while it has children and plays
/// its close animation when they are removed; mounting it with children opens it
/// too. Pressing the backdrop, Esc / back, tapping the grab bar or pulling the
/// sheet down call `on_close_request`.
///
/// # Example
///
/// ```rust
/// # use freya::prelude::*;
/// fn app() -> impl IntoElement {
///     let mut open = use_state(|| false);
///
///     rect()
///         .child(
///             Button::new()
///                 .child("Open")
///                 .on_press(move |_| open.set(true)),
///         )
///         .child(
///             BottomSheet::new()
///                 .title("Options")
///                 .on_close_request(move |_| open.set(false))
///                 .maybe(open(), |sheet| sheet.child("Hello, World!")),
///         )
/// }
/// ```
#[derive(Clone, PartialEq)]
pub struct BottomSheet {
    pub(crate) theme: Option<BottomSheetThemePartial>,
    title: Option<String>,
    children: Vec<Element>,
    on_close_request: Option<EventHandler<()>>,
    show_handle: bool,
    pull: Option<SheetPull>,
    bottom_inset: f32,
    layer: Layer,
    key: DiffKey,
}

impl KeyExt for BottomSheet {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl ChildrenExt for BottomSheet {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl Default for BottomSheet {
    fn default() -> Self {
        Self::new()
    }
}

impl BottomSheet {
    pub fn new() -> Self {
        Self {
            theme: None,
            title: None,
            children: vec![],
            on_close_request: None,
            show_handle: true,
            pull: None,
            bottom_inset: 0.,
            layer: Layer::Overlay,
            key: DiffKey::None,
        }
    }

    pub fn on_close_request(mut self, on_close_request: impl Into<EventHandler<()>>) -> Self {
        self.on_close_request = Some(on_close_request.into());
        self
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Show the grab bar (default `true`). Without it the sheet can't be pulled.
    pub fn show_handle(mut self, show_handle: bool) -> Self {
        self.show_handle = show_handle;
        self
    }

    /// Pull the whole sheet, not only its grab bar, with a pull state owned by
    /// the caller: children can then ignore the press a pull ends with
    /// ([`SheetPull::moved`]).
    pub fn pull(mut self, pull: SheetPull) -> Self {
        self.pull = Some(pull);
        self
    }

    /// Extra bottom padding, e.g. for a system navigation bar drawn over.
    pub fn bottom_inset(mut self, bottom_inset: f32) -> Self {
        self.bottom_inset = bottom_inset;
        self
    }

    /// Layer of the sheet and its backdrop (default [`Layer::Overlay`]).
    pub fn layer(mut self, layer: Layer) -> Self {
        self.layer = layer;
        self
    }
}

impl Component for BottomSheet {
    fn render(&self) -> impl IntoElement {
        let show = !self.children.is_empty();
        let own_pull = use_sheet_pull();
        let pull = self.pull.unwrap_or(own_pull);

        // Hidden (1) to shown (0). Mounted closed it stays hidden, nothing animates.
        let animation = use_animation_with_dependencies(&show, |conf, show| {
            conf.on_creation(if *show {
                OnCreation::Run
            } else {
                OnCreation::Finish
            });
            conf.on_change(OnChange::Rerun);
            let value = AnimNum::new(1., 0.)
                .time(250)
                .ease(Ease::Out)
                .function(Function::Expo);
            if *show { value } else { value.into_reversed() }
        });
        let hidden = animation.get().value();
        let should_render = show || hidden < 1.;

        let BottomSheetTheme {
            background,
            color,
            backdrop,
            shadow,
            corner_radius,
            padding,
            ..
        } = get_theme!(&self.theme, BottomSheetThemePreference, "bottom_sheet");

        let request_close = {
            let handler = self.on_close_request.clone();
            move || {
                if let Some(handler) = &handler {
                    handler.call(());
                }
            }
        };

        let backdrop = backdrop.with_a((backdrop.a() as f32 * (1. - hidden)) as u8);
        let handle = self.show_handle.then(|| {
            let mut handle = SheetHandle::new(pull).on_press({
                let close = request_close.clone();
                move |_| close()
            });
            handle.theme = self.theme.clone();
            handle
        });
        let title = self.title.clone().map(|title| {
            label()
                .a11y_role(AccessibilityRole::TitleBar)
                .margin(Gaps::new(12., 24., 8., 24.))
                .text(title)
                .font_size(18.)
                .font_weight(FontWeight::BOLD)
                .color(color)
        });
        let whole_sheet_pulls = self.show_handle && self.pull.is_some();

        rect()
            .layer(self.layer)
            .position(Position::new_global())
            .maybe_child(should_render.then(|| {
                let on_backdrop = request_close.clone();
                let on_key = request_close.clone();
                let on_pulled = request_close.clone();
                rect()
                    .position(Position::new_global().top(0.).left(0.))
                    .width(Size::window_percent(100.))
                    .height(Size::window_percent(100.))
                    .background(backdrop)
                    .on_press(move |_| on_backdrop())
                    .on_global_key_down(move |e: Event<KeyboardEventData>| {
                        if matches!(e.key, Key::Named(NamedKey::Escape | NamedKey::BrowserBack)) {
                            on_key();
                        }
                    })
                    .on_global_pointer_move(pull.on_move())
                    .on_global_pointer_up(pull.on_release(on_pulled))
                    .child(
                        rect()
                            .a11y_role(AccessibilityRole::Dialog)
                            .position(Position::new_absolute().bottom(0.).left(0.))
                            .offset_y(hidden * 400. + pull.offset())
                            .width(Size::fill())
                            .vertical()
                            .cross_align(Alignment::Start)
                            .corner_radius(corner_radius)
                            .background(background)
                            .color(color)
                            .shadow(Shadow::new().y(-2.).blur(12.).color(shadow))
                            .padding(Gaps::new(
                                padding.top(),
                                padding.right(),
                                padding.bottom() + self.bottom_inset,
                                padding.left(),
                            ))
                            // A press inside must not reach the backdrop, which closes.
                            .on_press(|e: Event<PressEventData>| e.stop_propagation())
                            .maybe(whole_sheet_pulls, |r| r.on_pointer_down(pull.on_grab()))
                            .maybe_child(handle)
                            .maybe_child(title)
                            .children(self.children.clone()),
                    )
            }))
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}
