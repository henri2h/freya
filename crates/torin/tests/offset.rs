use rustc_hash::FxHashMap;
use torin::{
    prelude::*,
    test_utils::*,
};

#[test]
pub fn offset_change() {
    let (mut layout, mut measurer) = test_utils();

    let mut mocked_tree = TestingTree::default();
    mocked_tree.add(
        0,
        None,
        vec![1],
        Node::from_size_and_direction(Size::Inner, Size::Inner, Direction::Vertical),
    );
    mocked_tree.add(
        1,
        None,
        vec![2],
        Node::from_size_and_offset(
            Size::Pixels(Length::new(100.0)),
            Size::Pixels(Length::new(100.0)),
            Length::new(0.),
            Length::new(100.),
        ),
    );
    mocked_tree.add(
        2,
        Some(1),
        vec![],
        Node::from_size_and_direction(
            Size::Pixels(Length::new(50.0)),
            Size::Pixels(Length::new(50.0)),
            Direction::Vertical,
        ),
    );

    layout.measure(
        0,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(1000.0, 1000.0)),
        &mut measurer,
        &mocked_tree,
    );

    assert_eq!(
        layout.get(&0).unwrap().area,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(100.0, 100.0)),
    );

    assert_eq!(
        layout.get(&1).unwrap().area,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(100.0, 100.0)),
    );

    assert_eq!(
        layout.get(&2).unwrap().area,
        Rect::new(Point2D::new(0.0, 100.0), Size2D::new(50.0, 50.0)),
    );

    mocked_tree.set_node(
        1,
        Node::from_size_and_offset(
            Size::Pixels(Length::new(100.0)),
            Size::Pixels(Length::new(100.0)),
            Length::new(0.),
            Length::new(150.),
        ),
    );
    layout.invalidate_with_reason(1, DirtyReason::InnerLayout);

    layout.find_best_root(&mocked_tree);

    assert_eq!(
        layout.get_dirty_nodes(),
        &FxHashMap::from_iter([(1, DirtyReason::InnerLayout)])
    );
    layout.measure(
        0,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(1000.0, 1000.0)),
        &mut measurer,
        &mocked_tree,
    );

    assert_eq!(
        layout.get(&0).unwrap().area,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(100.0, 100.0)),
    );

    assert_eq!(
        layout.get(&1).unwrap().area,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(100.0, 100.0)),
    );

    assert_eq!(
        layout.get(&2).unwrap().area,
        Rect::new(Point2D::new(0.0, 150.0), Size2D::new(50.0, 50.0)),
    );
    assert_eq!(layout.get(&1).unwrap().inner_area.min_y(), 150.);
}

#[test]
pub fn offset_change_and_nested_changed() {
    let (mut layout, mut measurer) = test_utils();

    let mut mocked_tree = TestingTree::default();
    mocked_tree.add(
        0,
        None,
        vec![1, 3],
        Node::from_size_and_direction(Size::Inner, Size::Inner, Direction::Vertical),
    );
    mocked_tree.add(
        1,
        None,
        vec![2],
        Node::from_size_and_offset(
            Size::Pixels(Length::new(100.0)),
            Size::Pixels(Length::new(100.0)),
            Length::new(0.),
            Length::new(100.),
        ),
    );
    mocked_tree.add(
        2,
        Some(1),
        vec![],
        Node::from_size_and_direction(
            Size::Pixels(Length::new(50.0)),
            Size::Pixels(Length::new(50.0)),
            Direction::Vertical,
        ),
    );
    mocked_tree.add(
        3,
        Some(0),
        vec![],
        Node::from_size_and_direction(
            Size::Pixels(Length::new(100.0)),
            Size::Pixels(Length::new(100.0)),
            Direction::Vertical,
        ),
    );

    layout.measure(
        0,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(1000.0, 1000.0)),
        &mut measurer,
        &mocked_tree,
    );

    assert_eq!(
        layout.get(&0).unwrap().area,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(100.0, 200.0)),
    );

    assert_eq!(
        layout.get(&1).unwrap().area,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(100.0, 100.0)),
    );

    assert_eq!(
        layout.get(&2).unwrap().area,
        Rect::new(Point2D::new(0.0, 100.0), Size2D::new(50.0, 50.0)),
    );

    assert_eq!(
        layout.get(&3).unwrap().area,
        Rect::new(Point2D::new(0.0, 100.0), Size2D::new(100.0, 100.0)),
    );

    mocked_tree.set_node(
        1,
        Node::from_size_and_offset(
            Size::Pixels(Length::new(100.0)),
            Size::Pixels(Length::new(100.0)),
            Length::new(0.),
            Length::new(150.),
        ),
    );
    layout.invalidate_with_reason(1, DirtyReason::InnerLayout);
    mocked_tree.set_node(
        2,
        Node::from_size_and_direction(
            Size::Pixels(Length::new(100.0)),
            Size::Pixels(Length::new(100.0)),
            Direction::Vertical,
        ),
    );
    layout.invalidate_with_reason(2, DirtyReason::None);

    layout.find_best_root(&mocked_tree);

    assert_eq!(layout.get_dirty_nodes().len(), 2);
    assert_eq!(layout.get_dirty_nodes().get(&1), Some(&DirtyReason::None));

    layout.measure(
        0,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(1000.0, 1000.0)),
        &mut measurer,
        &mocked_tree,
    );

    assert_eq!(
        layout.get(&0).unwrap().area,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(100.0, 200.0)),
    );

    assert_eq!(
        layout.get(&1).unwrap().area,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(100.0, 100.0)),
    );

    assert_eq!(
        layout.get(&2).unwrap().area,
        Rect::new(Point2D::new(0.0, 150.0), Size2D::new(100.0, 100.0)),
    );

    assert_eq!(
        layout.get(&3).unwrap().area,
        Rect::new(Point2D::new(0.0, 100.0), Size2D::new(100.0, 100.0)),
    );
}

#[test]
pub fn offset_change_and_nested_addition() {
    let (mut layout, mut measurer) = test_utils();

    let mut mocked_tree = TestingTree::default();
    mocked_tree.add(
        0,
        None,
        vec![1, 3],
        Node::from_size_and_direction(Size::Inner, Size::Inner, Direction::Vertical),
    );
    mocked_tree.add(
        1,
        None,
        vec![2],
        Node::from_size_and_offset(
            Size::Pixels(Length::new(100.0)),
            Size::Pixels(Length::new(100.0)),
            Length::new(0.),
            Length::new(100.),
        ),
    );
    mocked_tree.add(
        2,
        Some(1),
        vec![],
        Node::from_size_and_direction(
            Size::Pixels(Length::new(50.0)),
            Size::Pixels(Length::new(50.0)),
            Direction::Vertical,
        ),
    );
    mocked_tree.add(
        3,
        Some(0),
        vec![],
        Node::from_size_and_direction(
            Size::Pixels(Length::new(100.0)),
            Size::Pixels(Length::new(100.0)),
            Direction::Vertical,
        ),
    );

    layout.measure(
        0,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(1000.0, 1000.0)),
        &mut measurer,
        &mocked_tree,
    );

    assert_eq!(
        layout.get(&0).unwrap().area,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(100.0, 200.0)),
    );

    assert_eq!(
        layout.get(&1).unwrap().area,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(100.0, 100.0)),
    );

    assert_eq!(
        layout.get(&2).unwrap().area,
        Rect::new(Point2D::new(0.0, 100.0), Size2D::new(50.0, 50.0)),
    );

    assert_eq!(
        layout.get(&3).unwrap().area,
        Rect::new(Point2D::new(0.0, 100.0), Size2D::new(100.0, 100.0)),
    );

    mocked_tree.set_node(
        1,
        Node::from_size_and_offset(
            Size::Pixels(Length::new(100.0)),
            Size::Pixels(Length::new(100.0)),
            Length::new(0.),
            Length::new(150.),
        ),
    );
    layout.invalidate_with_reason(1, DirtyReason::InnerLayout);
    mocked_tree.add(
        2,
        Some(1),
        vec![3],
        Node::from_size_and_direction(
            Size::Pixels(Length::new(100.0)),
            Size::Pixels(Length::new(100.0)),
            Direction::Vertical,
        ),
    );
    layout.invalidate_with_reason(2, DirtyReason::None);
    mocked_tree.add(
        3,
        Some(2),
        vec![],
        Node::from_size_and_direction(
            Size::Pixels(Length::new(50.0)),
            Size::Pixels(Length::new(50.0)),
            Direction::Vertical,
        ),
    );

    layout.find_best_root(&mocked_tree);

    assert_eq!(layout.get_dirty_nodes().len(), 2);
    assert_eq!(layout.get_dirty_nodes().get(&1), Some(&DirtyReason::None));
    assert_eq!(layout.get_dirty_nodes().get(&2), Some(&DirtyReason::None));

    layout.measure(
        0,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(1000.0, 1000.0)),
        &mut measurer,
        &mocked_tree,
    );

    assert_eq!(
        layout.get(&0).unwrap().area,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(100.0, 200.0)),
    );

    assert_eq!(
        layout.get(&1).unwrap().area,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(100.0, 100.0)),
    );

    assert_eq!(
        layout.get(&2).unwrap().area,
        Rect::new(Point2D::new(0.0, 150.0), Size2D::new(100.0, 100.0)),
    );

    assert_eq!(
        layout.get(&3).unwrap().area,
        Rect::new(Point2D::new(0.0, 150.0), Size2D::new(50.0, 50.0)),
    );

    mocked_tree.remove(3);
    layout.invalidate_with_reason(1, DirtyReason::InnerLayout);
    layout.invalidate_with_reason(2, DirtyReason::None);

    layout.find_best_root(&mocked_tree);

    assert_eq!(layout.get_dirty_nodes().len(), 2);
    assert_eq!(layout.get_dirty_nodes().get(&1), Some(&DirtyReason::None));
    assert_eq!(layout.get_dirty_nodes().get(&2), Some(&DirtyReason::None));
}

/// Regression: the inner-sized origin recompute used to translate
/// descendants that the initial-phase pass had skipped caching.
#[test]
pub fn inner_sized_absolute_under_aligned_parent_does_not_panic() {
    let (mut layout, mut measurer) = test_utils();

    let mut mocked_tree = TestingTree::default();
    mocked_tree.add(
        0,
        None,
        vec![1],
        Node::from_size_and_alignments_and_direction(
            Size::Inner,
            Size::Inner,
            Alignment::Center,
            Alignment::Start,
            Direction::Vertical,
        ),
    );
    mocked_tree.add(
        1,
        Some(0),
        vec![2],
        Node::from_size_and_direction(Size::Inner, Size::Inner, Direction::Vertical),
    );
    mocked_tree.add(
        2,
        Some(1),
        vec![3],
        Node::from_size_and_position(Size::Inner, Size::Inner, Position::new_absolute().right(0.)),
    );
    mocked_tree.add(
        3,
        Some(2),
        vec![],
        Node::from_size_and_direction(
            Size::Pixels(Length::new(50.0)),
            Size::Pixels(Length::new(50.0)),
            Direction::Vertical,
        ),
    );

    layout.measure(
        0,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(1000.0, 1000.0)),
        &mut measurer,
        &mocked_tree,
    );

    assert_eq!(layout.get(&3).unwrap().area.size, Size2D::new(50.0, 50.0));
    assert_eq!(layout.get(&2).unwrap().area.size, Size2D::new(50.0, 50.0));
}

#[test]
pub fn offset() {
    let (mut layout, mut measurer) = test_utils();

    let mut mocked_tree = TestingTree::default();
    mocked_tree.add(
        0,
        None,
        vec![1, 2],
        Node::from_size_and_offset(
            Size::Pixels(Length::new(200.0)),
            Size::Pixels(Length::new(200.0)),
            Length::new(50.0),
            Length::new(0.0),
        ),
    );
    mocked_tree.add(
        1,
        Some(0),
        vec![],
        Node::from_size_and_direction(
            Size::Pixels(Length::new(100.0)),
            Size::Pixels(Length::new(100.0)),
            Direction::Vertical,
        ),
    );
    mocked_tree.add(
        2,
        Some(0),
        vec![],
        Node::from_size_and_direction(
            Size::Pixels(Length::new(100.0)),
            Size::Pixels(Length::new(100.0)),
            Direction::Vertical,
        ),
    );

    layout.find_best_root(&mocked_tree);
    layout.measure(
        0,
        Rect::new(Point2D::new(0.0, 0.0), Size2D::new(1000.0, 1000.0)),
        &mut measurer,
        &mocked_tree,
    );

    assert_eq!(
        layout.get(&1).unwrap().area,
        Rect::new(Point2D::new(50.0, 0.0), Size2D::new(100.0, 100.0)),
    );

    assert_eq!(
        layout.get(&2).unwrap().area,
        Rect::new(Point2D::new(50.0, 100.0), Size2D::new(100.0, 100.0)),
    );
}

/// Offsets that changed through the translation fast path must also be in the
/// node's cached inner area: a later relayout rooted at one of its children
/// starts from it, and would otherwise place the child with the old offset.
#[test]
pub fn relayout_from_child_after_offset_translation() {
    let (mut layout, mut measurer) = test_utils();

    let offset_node = |offset_x: f32| {
        Node::from_size_and_offset(
            Size::Pixels(Length::new(400.0)),
            Size::Pixels(Length::new(400.0)),
            Length::new(offset_x),
            Length::new(0.),
        )
    };
    let child = |width: f32| {
        Node::from_size_and_direction(
            Size::Pixels(Length::new(width)),
            Size::Pixels(Length::new(50.0)),
            Direction::Vertical,
        )
    };

    let mut mocked_tree = TestingTree::default();
    mocked_tree.add(
        0,
        None,
        vec![1],
        Node::from_size_and_direction(
            Size::Pixels(Length::new(1000.0)),
            Size::Pixels(Length::new(1000.0)),
            Direction::Vertical,
        ),
    );
    mocked_tree.add(1, Some(0), vec![2], offset_node(-48.));
    mocked_tree.add(2, Some(1), vec![3], child(200.));
    mocked_tree.add(3, Some(2), vec![], child(100.));

    let root_area = Rect::new(Point2D::new(0.0, 0.0), Size2D::new(1000.0, 1000.0));
    layout.measure(0, root_area, &mut measurer, &mocked_tree);
    assert_eq!(
        layout.get(&2).unwrap().area.origin,
        Point2D::new(-48.0, 0.0)
    );

    // The offset animates back to rest through the fast path.
    mocked_tree.set_node(1, offset_node(0.));
    layout.invalidate_with_reason(1, DirtyReason::InnerLayout);
    layout.find_best_root(&mocked_tree);
    layout.measure(0, root_area, &mut measurer, &mocked_tree);
    assert_eq!(layout.get(&2).unwrap().area.origin, Point2D::new(0.0, 0.0));

    // Later, only the child changes.
    mocked_tree.set_node(2, child(300.));
    layout.invalidate(2);
    layout.find_best_root(&mocked_tree);
    layout.measure(0, root_area, &mut measurer, &mocked_tree);
    assert_eq!(layout.get(&2).unwrap().area.origin, Point2D::new(0.0, 0.0));
    assert_eq!(layout.get(&3).unwrap().area.origin, Point2D::new(0.0, 0.0));
}
