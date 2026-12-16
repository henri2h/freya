//! Touch editing for text editors (`use_editable`):
//! - a long press selects the word under the finger, and lifting it shows an
//!   [`EditMenu`] (cut, copy, paste, select all); sliding the finger instead
//!   moves the caret, which follows it to the letter;
//! - a double tap selects a word (and shows the menu); holding the second tap
//!   and sliding extends the selection from that word.
//!
//! [`Input`](crate::input::Input) uses it. Custom editors wire [`TouchEdit`]:
//! [`TouchEdit::touch_start`] when a touch starts on the editor,
//! [`TouchEdit::over`] from each paragraph's touch start and move (the finger
//! is followed onto the paragraph it was last over), [`TouchEdit::touch_move`]
//! from the editor's global pointer moves (a finger sliding along a line soon
//! leaves its narrow box), [`TouchEdit::touch_end`] from its global pointer up.

use std::time::Duration;

use freya_core::{
    elements::paragraph::ParagraphCursorExt,
    prelude::*,
};
use freya_edit::*;
use torin::{
    gaps::Gaps,
    prelude::CursorPoint,
};

use crate::{
    define_theme,
    get_theme,
    scrollviews::ScrollController,
};

define_theme! {
    %[component]
    pub EditMenu {
        %[fields]
        background: Color,
        color: Color,
        shadow: Color,
    }
}

const LONG_PRESS: Duration = Duration::from_millis(400);
/// A finger moving further than this before the long press is a scroll; after
/// it, a long press lifted within it selects the word instead of moving the caret.
const TOUCH_SLOP: f64 = 10.;

/// What the current touch does to the text.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
enum Gesture {
    /// A tap, or a touch not yet held long enough.
    #[default]
    Tap,
    /// A long press: its word is selected until the finger moves, then the
    /// caret follows the finger.
    Caret { moved: bool },
    /// The second tap of a double tap, held: the selection spans from its word
    /// to the finger.
    Range,
}

/// The paragraph the finger was last over, and its origin in the window.
#[derive(Clone)]
struct Target {
    holder: ParagraphHolder,
    line: EditorLine,
    origin: CursorPoint,
}

/// Touch state of one editor, see the [module docs](self).
#[derive(Clone, Copy, PartialEq)]
pub struct TouchEdit {
    /// Bumped by each touch start and end: a long-press timer only fires for its own touch.
    generation: State<u64>,
    /// Where the current touch started (global), until it moves too far for a long press.
    start: State<Option<CursorPoint>>,
    /// Whether a touch began in the editor and hasn't ended.
    active: State<bool>,
    gesture: State<Gesture>,
    /// The word the gesture started from (UTF-16 range): a range keeps it selected.
    word: State<(usize, usize)>,
    target: State<Option<Target>>,
    /// The scroll view around the editor: it gives up the touch once the finger edits.
    scroll: State<Option<ScrollController>>,
    menu: State<bool>,
}

pub fn use_touch_edit() -> TouchEdit {
    TouchEdit {
        generation: use_state(|| 0),
        start: use_state(|| None),
        active: use_state(|| false),
        gesture: use_state(Gesture::default),
        word: use_state(|| (0, 0)),
        target: use_state(|| None),
        scroll: use_state(|| None),
        menu: use_state(|| false),
    }
}

impl TouchEdit {
    pub fn show_menu(mut self, show: bool) {
        self.menu.set_if_modified(show);
    }

    /// The finger edits (a long press, or a double tap held): it moves the
    /// caret or the selection, not the view.
    pub fn is_dragging(&self) -> bool {
        *self.gesture.peek() != Gesture::Tap
    }

    /// Whether the [`EditMenu`] should show. Subscribes.
    pub fn is_menu_shown(&self) -> bool {
        *self.menu.read()
    }

    /// Starts a touch at `location` (global); `on_long_press` runs when it
    /// becomes a long press (e.g. a haptic tick). The editor must have put its
    /// cursor under the finger already (`EditableEvent::Down`, dispatched
    /// before touch start): that's the word a long press selects, and a
    /// selection there means this is a double tap's second press. `scroll`:
    /// the scroll view around the editor, which then leaves this touch alone.
    pub fn touch_start(
        mut self,
        location: CursorPoint,
        mut editable: UseEditable,
        scroll: Option<ScrollController>,
        on_long_press: impl FnOnce() + 'static,
    ) {
        self.menu.set_if_modified(false);
        self.active.set(true);
        self.start.set(Some(location));
        self.scroll.set(scroll);
        let generation = *self.generation.peek() + 1;
        self.generation.set(generation);
        let selected = editable.editor().peek().get_selection_range();
        if let Some(word) = selected.filter(|(from, to)| from != to) {
            self.word.set(word);
            self.gesture.set(Gesture::Range);
            self.release_scroll();
            return;
        }
        self.gesture.set_if_modified(Gesture::Tap);
        spawn(async move {
            timer(LONG_PRESS).await;
            if *self.generation.peek() == generation && self.start.peek().is_some() {
                let word = {
                    let editor = editable.editor().peek();
                    let cursor = editor.cursor_pos();
                    if editor.len_utf16_cu() == 0 {
                        (cursor, cursor)
                    } else {
                        editor.find_word_boundaries(cursor)
                    }
                };
                if word.1 > word.0 {
                    editable.editor_mut().write().set_selection(word);
                }
                self.word.set(word);
                self.gesture.set(Gesture::Caret { moved: false });
                self.release_scroll();
                on_long_press();
            }
        });
    }

    fn release_scroll(self) {
        if let Some(mut scroll) = *self.scroll.peek() {
            scroll.release_touch();
        }
    }

    /// The finger is over this paragraph (from its touch start / move, with
    /// that event's data): moves are measured against it until it is over another.
    pub fn over(mut self, holder: &ParagraphHolder, line: EditorLine, event: &TouchEventData) {
        let origin = (event.global_location - event.element_location).to_point();
        self.target.set(Some(Target {
            holder: holder.clone(),
            line,
            origin,
        }));
    }

    /// The finger moved (global location, from a global pointer move): cancels
    /// a pending long press once it moved too far, else moves the caret or
    /// the selection. Ignores touches that didn't start in the editor.
    pub fn touch_move(mut self, mut editable: UseEditable, location: CursorPoint) {
        if !*self.active.peek() {
            return;
        }
        let start = *self.start.peek();
        let beyond_slop = start.is_none_or(|start| (location - start).length() > TOUCH_SLOP);
        let gesture = *self.gesture.peek();
        match gesture {
            Gesture::Tap => {
                if start.is_some() && beyond_slop {
                    self.start.set(None);
                }
            }
            Gesture::Caret { moved } => {
                if !moved {
                    if !beyond_slop {
                        return;
                    }
                    self.gesture.set(Gesture::Caret { moved: true });
                }
                let Some(pos) = self.position(editable, location) else {
                    return;
                };
                let cursor = TextSelection::new_cursor(pos);
                if *editable.editor().peek().selection() != cursor {
                    *editable.editor_mut().write().selection_mut() = cursor;
                }
            }
            Gesture::Range => {
                let Some(pos) = self.position(editable, location) else {
                    return;
                };
                let (start, end) = *self.word.peek();
                let range = if pos < start {
                    (pos, end)
                } else {
                    (start, pos.max(end))
                };
                if editable.editor().peek().get_selection_range() != Some(range) {
                    editable.editor_mut().write().set_selection(range);
                }
            }
        }
    }

    /// Text position under `location` (global), in the paragraph the finger was last over.
    fn position(self, editable: UseEditable, location: CursorPoint) -> Option<usize> {
        let target = self.target.peek();
        let target = target.as_ref()?;
        let local = (location - target.origin).to_point();
        position_at(editable, &target.holder, target.line, local)
    }

    /// Ends the touch. Shows the menu after a long press that didn't move the
    /// caret, a double tap, or a held one that selected a range.
    pub fn touch_end(mut self, editable: UseEditable) {
        if !*self.active.peek() {
            return;
        }
        let gesture = *self.gesture.peek();
        *self.generation.write() += 1;
        self.active.set(false);
        self.start.set(None);
        self.gesture.set_if_modified(Gesture::Tap);
        self.target.set(None);
        self.scroll.set(None);
        let menu = match gesture {
            Gesture::Caret { moved } => !moved,
            Gesture::Range => true,
            Gesture::Tap => editable.editor().peek().has_any_selection(),
        };
        if menu {
            self.menu.set(true);
        }
    }
}

/// Text position (UTF-16) at `location`, relative to the paragraph of `editor_line`.
fn position_at(
    editable: UseEditable,
    holder: &ParagraphHolder,
    editor_line: EditorLine,
    location: CursorPoint,
) -> Option<usize> {
    let location = holder.visible_location(location);
    let index = {
        let inner = holder.0.borrow();
        let inner = inner.as_ref()?;
        let point = location * inner.scale_factor;
        inner.paragraph.cursor_index_at_point(point.to_tuple())
    };
    Some(
        editable
            .editor()
            .peek()
            .measure_selection(index, editor_line)
            .pos(),
    )
}

/// Moves the cursor to `location`, relative to the paragraph of `editor_line`.
pub fn place_cursor(
    mut editable: UseEditable,
    holder: &ParagraphHolder,
    editor_line: EditorLine,
    location: CursorPoint,
) {
    let Some(pos) = position_at(editable, holder, editor_line, location) else {
        return;
    };
    let cursor = TextSelection::new_cursor(pos);
    if *editable.editor().peek().selection() != cursor {
        *editable.editor_mut().write().selection_mut() = cursor;
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum EditAction {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

impl EditAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cut => "Cut",
            Self::Copy => "Copy",
            Self::Paste => "Paste",
            Self::SelectAll => "Select all",
        }
    }

    /// The editor's own shortcut for it (Ctrl + key): the editor does the
    /// work (history, clipboard), like a hardware keyboard would.
    pub fn key(self) -> Key {
        Key::Character(
            match self {
                Self::Cut => "x",
                Self::Copy => "c",
                Self::Paste => "v",
                Self::SelectAll => "a",
            }
            .into(),
        )
    }

    pub fn apply(self, mut editable: UseEditable) {
        editable.process_event(EditableEvent::KeyDown {
            key: &self.key(),
            modifiers: Modifiers::CONTROL,
            editor_line: None,
            holder: None,
        });
    }

    /// What the menu offers: cut and copy need a selection (and a field that
    /// may be copied from, unlike a password).
    pub fn available(has_selection: bool, copyable: bool) -> &'static [EditAction] {
        if has_selection && copyable {
            &[Self::Cut, Self::Copy, Self::Paste, Self::SelectAll]
        } else {
            &[Self::Paste, Self::SelectAll]
        }
    }
}

/// Floating bar of [`EditAction`]s. Position it with the caller's layout (it
/// is placed where it's put), above the editor.
#[derive(Clone, PartialEq)]
pub struct EditMenu {
    pub(crate) theme: Option<EditMenuThemePartial>,
    actions: &'static [EditAction],
    on_action: EventHandler<EditAction>,
    on_press_start: Option<EventHandler<()>>,
}

impl EditMenu {
    pub fn new(
        actions: &'static [EditAction],
        on_action: impl Into<EventHandler<EditAction>>,
    ) -> Self {
        Self {
            theme: None,
            actions,
            on_action: on_action.into(),
            on_press_start: None,
        }
    }

    /// An action's press begins: the editor can tell it from a press
    /// elsewhere (which usually unfocuses it).
    pub fn on_press_start(mut self, handler: impl Into<EventHandler<()>>) -> Self {
        self.on_press_start = Some(handler.into());
        self
    }
}

impl Component for EditMenu {
    fn render(&self) -> impl IntoElement {
        let EditMenuTheme {
            background,
            color,
            shadow,
        } = get_theme!(&self.theme, EditMenuThemePreference, "edit_menu");
        rect()
            .horizontal()
            .padding(Gaps::new_all(4.))
            .corner_radius(20.)
            .background(background)
            .shadow(Shadow::new().y(2.).blur(6.).color(shadow))
            .children(self.actions.iter().map(|&action| {
                let on_action = self.on_action.clone();
                rect()
                    .a11y_role(AccessibilityRole::Button)
                    .padding(Gaps::new(8., 14., 8., 14.))
                    .corner_radius(16.)
                    .on_pointer_down({
                        let on_press_start = self.on_press_start.clone();
                        move |e: Event<PointerEventData>| {
                            e.stop_propagation();
                            if let Some(handler) = &on_press_start {
                                handler.call(());
                            }
                        }
                    })
                    .on_press(move |e: Event<PressEventData>| {
                        // The editor under it keeps its focus.
                        e.stop_propagation();
                        on_action.call(action);
                    })
                    .child(label().text(action.label()).font_size(14.).color(color))
                    .into_element()
            }))
    }
}
