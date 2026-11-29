//! A scroll made to show a node, as a focus move makes one, reaches the container's
//! `ScrollRef`.

use blinc_layout::div::div;
use blinc_layout::renderer::RenderTree;
use blinc_layout::selector::ScrollRef;
use blinc_layout::widgets::scroll::scroll;

#[test]
fn a_scroll_into_view_updates_the_bound_scroll_ref() {
    let scroll_ref = ScrollRef::new();
    let rows = (0..20).fold(div().flex_col(), |rows, i| {
        rows.child(div().id(format!("row-{i}")).size(80.0, 30.0))
    });
    let mut tree =
        RenderTree::from_element(&scroll().w(100.0).h(100.0).bind(&scroll_ref).child(rows));
    tree.compute_layout(100.0, 100.0);

    let row = tree.query_by_id("row-15").expect("the row");
    assert!(tree.scroll_into_view(row));
    let scrolled = -tree.get_scroll_offset(tree.root().expect("the scroll")).1;
    assert!(scrolled > 0.0);
    assert_eq!(scroll_ref.offset(), (0.0, scrolled));
}
