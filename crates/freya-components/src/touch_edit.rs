//! Touch editing for text editors (`use_editable`): a long press selects the
//! word under the finger (moving the finger after it extends the selection),
//! and lifting it, or a double tap selecting a word, shows an [`EditMenu`]
//! (cut, copy, paste, select all). [`Input`](crate::input::Input) uses it; custom editors wire
//! [`TouchEdit`] to their paragraph's touch events.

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
/// A finger moving further than this before the long press is a scroll.
const TOUCH_SLOP: f64 = 10.;

/// Touch state of one editor, see the [module docs](self).
#[derive(Clone, Copy, PartialEq)]
pub struct TouchEdit {
    /// Bumped by each touch start and end: a long-press timer only fires for its own touch.
    generation: State<u64>,
    /// Where the current touch started (global), until it moves too far for a long press.
    start: State<Option<CursorPoint>>,
    /// Whether a touch began in the editor and hasn't ended.
    active: State<bool>,
    /// Long press recognized: the selection follows the finger if it moves.
    dragging: State<bool>,
    /// The word the long press selected (UTF-16 range): a drag keeps it selected.
    word: State<(usize, usize)>,
    menu: State<bool>,
}

pub fn use_touch_edit() -> TouchEdit {
    TouchEdit {
        generation: use_state(|| 0),
        start: use_state(|| None),
        active: use_state(|| false),
        dragging: use_state(|| false),
        word: use_state(|| (0, 0)),
        menu: use_state(|| false),
    }
}

impl TouchEdit {
    pub fn show_menu(mut self, show: bool) {
        self.menu.set_if_modified(show);
    }

    /// A long press is being held: the selection follows the finger.
    pub fn is_dragging(&self) -> bool {
        *self.dragging.peek()
    }

    /// Whether the [`EditMenu`] should show. Subscribes.
    pub fn is_menu_shown(&self) -> bool {
        *self.menu.read()
    }

    /// Starts a touch at `location` (global); `on_long_press` runs when it
    /// becomes a long press (e.g. a haptic tick). The editor must have put its
    /// cursor under the finger already (`EditableEvent::Down`): that's the word
    /// a long press selects.
    pub fn touch_start(
        mut self,
        location: CursorPoint,
        mut editable: UseEditable,
        on_long_press: impl FnOnce() + 'static,
    ) {
        self.menu.set_if_modified(false);
        self.active.set(true);
        self.start.set(Some(location));
        let generation = *self.generation.peek() + 1;
        self.generation.set(generation);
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
                self.dragging.set(true);
                on_long_press();
            }
        });
    }

    /// Cancels the pending long press once the finger moved too far (global location).
    pub fn touch_move(mut self, location: CursorPoint) {
        let start = *self.start.peek();
        if let Some(start) = start
            && !*self.dragging.peek()
            && (location - start).length() > TOUCH_SLOP
        {
            self.start.set(None);
        }
    }

    /// Ends the touch. `has_selection`: a double tap selected a word. Shows
    /// the menu after a long press or with a selection.
    pub fn touch_end(mut self, has_selection: bool) {
        if !*self.active.peek() {
            return;
        }
        let was_dragging = *self.dragging.peek();
        *self.generation.write() += 1;
        self.active.set(false);
        self.start.set(None);
        self.dragging.set_if_modified(false);
        if was_dragging || has_selection {
            self.menu.set(true);
        }
    }
}

impl TouchEdit {
    /// After a long press, the finger moving (`location` relative to the
    /// paragraph of `editor_line`): the selection spans from the long-pressed
    /// word to it. Does nothing before the long press.
    pub fn drag(
        self,
        mut editable: UseEditable,
        holder: &ParagraphHolder,
        editor_line: EditorLine,
        location: CursorPoint,
    ) {
        if !self.is_dragging() {
            return;
        }
        let Some(pos) = position_at(editable, holder, editor_line, location) else {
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
