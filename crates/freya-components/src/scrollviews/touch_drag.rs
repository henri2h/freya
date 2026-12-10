use freya_core::prelude::*;
use torin::geometry::CursorPoint;

use crate::scrollviews::{
    ScrollPoint,
    ScrollSize,
    ScrollVector,
};

/// Travel after which a touch drag picks its owner, like Android's touch slop.
/// Below it taps wobbling by a few pixels still reach the children.
const DRAG_SLOP: f64 = 8.0;

#[derive(Clone, Copy, PartialEq)]
struct Candidate {
    id: AccessibilityId,
    // Room to scroll towards each end.
    to_start: ScrollVector,
    to_end: ScrollVector,
}

#[derive(Clone, PartialEq)]
struct Gesture {
    origin: CursorPoint,
    // Inner scroll views come first.
    candidates: Vec<Candidate>,
    owner: Option<AccessibilityId>,
    /// Past the slop: `owner` is final, `None` leaving the drag to the
    /// children. Decided once, so a swipe on a list row that drifts
    /// vertically stays the row's: claiming it later would cancel the
    /// row's remaining `touchmove`/`touchend` and leave it half-swiped.
    decided: bool,
}

impl Gesture {
    fn includes(&self, id: AccessibilityId) -> bool {
        self.candidates.iter().any(|candidate| candidate.id == id)
    }

    // A view scrolling along the drag's main axis, preferring one with room in
    // the drag direction. Drags across every view's axis are the children's.
    fn owner_at(&self, coords: CursorPoint) -> Option<AccessibilityId> {
        let delta = self.origin - coords;
        let distance = delta.abs();
        let mostly_vertical = distance.y >= distance.x;
        let towards_end = if mostly_vertical {
            delta.y > 0.0
        } else {
            delta.x > 0.0
        };
        let towards = |candidate: &&Candidate| {
            let room = if towards_end {
                candidate.to_end
            } else {
                candidate.to_start
            };
            (if mostly_vertical { room.y } else { room.x }) >= 1.0
        };
        let along = |candidate: &&Candidate| {
            let room = candidate.to_start + candidate.to_end;
            (if mostly_vertical { room.y } else { room.x }) >= 1.0
        };

        self.candidates
            .iter()
            .find(towards)
            .or_else(|| self.candidates.iter().find(along))
            .map(|candidate| candidate.id)
    }
}

// The current touch, shared by the window's scroll views.
#[derive(Clone, Copy, PartialEq)]
struct ScrollTouchGesture(State<Option<Gesture>>);

/// Tracks touch scrolling. When views are nested, the inner view gets the drag
/// if it can scroll in the drag direction.
#[derive(Clone, Copy, PartialEq)]
pub struct TouchDrag {
    // This scroll view's ID.
    id: AccessibilityId,
    // The touch shared by the window's scroll views.
    gesture: State<Option<Gesture>>,
    // The last touch position used by this view.
    last: State<Option<CursorPoint>>,
}

/// Track touch scrolling with the scroll view's accessibility ID.
pub fn use_touch_drag(id: AccessibilityId) -> TouchDrag {
    use_hook(|| TouchDrag::create(id))
}

impl TouchDrag {
    fn create(id: AccessibilityId) -> Self {
        let gesture = match try_consume_root_context::<ScrollTouchGesture>() {
            Some(ScrollTouchGesture(gesture)) => gesture,
            None => {
                let gesture = State::create_in_scope(None, ScopeId::ROOT);
                provide_context_for_scope_id(ScrollTouchGesture(gesture), ScopeId::ROOT);
                gesture
            }
        };
        Self {
            id,
            gesture,
            last: State::create(None),
        }
    }

    /// Start a touch using the scroll position and sizes to check where this view can scroll.
    pub fn press(
        &mut self,
        origin: CursorPoint,
        position: ScrollPoint,
        content: ScrollSize,
        viewport: ScrollSize,
    ) {
        let joined = self
            .gesture
            .peek()
            .as_ref()
            .filter(|gesture| !gesture.decided && gesture.origin == origin)
            .cloned();
        let mut gesture = joined.unwrap_or(Gesture {
            origin,
            candidates: Vec::new(),
            owner: None,
            decided: false,
        });
        if !gesture.includes(self.id) {
            let room = content - viewport;
            gesture.candidates.push(Candidate {
                id: self.id,
                to_start: (position.x, position.y).into(),
                to_end: (room.width - position.x, room.height - position.y).into(),
            });
        }
        self.gesture.set_if_modified(Some(gesture));
        self.last.set_if_modified(None);
    }

    /// Return how far to scroll, or `None` if this view does not have the drag.
    pub fn movement(&mut self, coords: CursorPoint) -> Option<ScrollVector> {
        let (origin, owner) = {
            let mut gesture = self.gesture.write();
            let gesture = gesture
                .as_mut()
                .filter(|gesture| gesture.includes(self.id))?;
            if !gesture.decided {
                let distance = (gesture.origin - coords).abs();
                if distance.x.max(distance.y) <= DRAG_SLOP {
                    return None;
                }
                gesture.decided = true;
                gesture.owner = gesture.owner_at(coords);
            }
            let owner = gesture.owner?;
            (gesture.origin, owner)
        };
        if owner != self.id {
            return None;
        }

        let from = self.last.peek().unwrap_or(origin);
        self.last.set_if_modified(Some(coords));
        Some(from - coords)
    }

    /// End the touch and return whether this view had the drag.
    pub fn release(&mut self) -> bool {
        let (was_dragged, ends_gesture) = match self.gesture.peek().as_ref() {
            Some(gesture) if gesture.includes(self.id) => {
                let was_dragged = gesture.owner == Some(self.id);
                // The view with the drag clears it. Other views may not receive the release.
                (was_dragged, was_dragged || gesture.owner.is_none())
            }
            _ => (false, false),
        };
        if ends_gesture {
            self.gesture.set_if_modified(None);
        }
        self.last.set_if_modified(None);
        was_dragged
    }
}
