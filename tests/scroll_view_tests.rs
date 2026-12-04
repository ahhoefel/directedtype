use directedtype::compiler::{CompiledDocument, FsResolver, NodeId, Value};
use directedtype::component::{ComponentRegistry, ContextAction};
use directedtype::interaction::{Event, EventKind, MouseButton, Point};
use directedtype::parser::parse_document;
use std::path::Path;

#[test]
fn test_ctx_window_scroll_to() {
    let source = r##"
        \Component TestComp {
            \Rect(x: 0, y: 0, width: 100px, height: 100px, color: #1e293b, on_click: click)
        }
        \TestComp
    "##;

    struct TestComp;
    impl directedtype::component::Component for TestComp {
        fn dispatch(
            &mut self,
            method: &str,
            _event: &mut Event,
            ctx: &mut directedtype::component::Context<'_>,
        ) -> Result<(), directedtype::component::DispatchError> {
            if method == "click" {
                ctx.window().scroll_to(NodeId(42));
            }
            Ok(())
        }
    }

    let mut registry = ComponentRegistry::new();
    registry.register("TestComp", || Box::new(TestComp));

    let ast = parse_document(source).expect("parse ok");
    let mut compiled = CompiledDocument::compile_with_registry(
        &ast,
        800.0,
        600.0,
        Path::new("."),
        &FsResolver,
        &registry,
    )
    .expect("compile ok");

    let rect_node = compiled.layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    let mut click_event = Event::new(
        EventKind::Click {
            button: MouseButton::Left,
        },
        Point::new(10.0, 10.0),
        Point::new(5.0, 5.0),
        Default::default(),
        rect_node.id,
    )
    .with_bubble_path(vec![rect_node.id]);

    compiled.dispatch_event(&mut click_event).expect("dispatch ok");
    let actions = compiled.take_actions();
    assert_eq!(
        actions,
        vec![ContextAction::ScrollToNode {
            target: NodeId(42),
            container: None,
        }],
        "ctx.window().scroll_to must queue a ScrollToNode targeting None (the window)"
    );
}

#[test]
fn test_link_default_view_is_window() {
    let source = r##"
        \use "components/layout/VStack.dt";
        \use "components/text/Link.dt";
        \use "theme/default.dt";

        \VStack(width: 800px, gap: 20px) {
            \Link(url: "#target_header", link_style: link_default) {
                Jump to Target
            }
            \Anchor("target_header") {
                \Rect(width: 200px, height: 50px, color: #3b82f6)
            }
        }
    "##;

    let ast = parse_document(source).expect("parse ok");
    let mut compiled = CompiledDocument::compile_with_registry(
        &ast,
        800.0,
        600.0,
        Path::new("."),
        &FsResolver,
        &ComponentRegistry::standard(),
    )
    .expect("compile ok");

    let link_node = compiled.layout.nodes.iter().find(|n| n.name == "Link").unwrap();
    let link_id = link_node.id;
    let link_point = Point::new(link_node.rect.x + 5.0, link_node.rect.y + 5.0);
    let target_anchor_id = compiled.layout.nodes.iter().find(|n| n.name == "Anchor").unwrap().id;

    let mut click = Event::new(
        EventKind::Click {
            button: MouseButton::Left,
        },
        link_point,
        Point::default(),
        Default::default(),
        link_id,
    )
    .with_bubble_path(vec![link_id]);

    compiled.dispatch_event(&mut click).expect("dispatch click ok");
    let actions = compiled.take_actions();

    assert_eq!(
        actions,
        vec![ContextAction::ScrollToNode {
            target: target_anchor_id,
            container: None,
        }],
        "By default, Link view is window (container: None)"
    );
}

#[test]
fn test_link_custom_view_is_scroll_view() {
    let source = r##"
        \use "components/layout/ScrollView.dt";
        \use "components/text/Link.dt";
        \use "theme/default.dt";

        \let pane = \ScrollView(width: 400px, height: 250px) {
            \Anchor("inside_pane") {
                \Rect(width: 100px, height: 40px, color: #10b981)
            }
        };

        \Link(url: "#inside_pane", link_style: link_default, view: pane) {
            Scroll pane to anchor
        }
    "##;

    let ast = parse_document(source).expect("parse ok");
    let mut compiled = CompiledDocument::compile_with_registry(
        &ast,
        800.0,
        600.0,
        Path::new("."),
        &FsResolver,
        &ComponentRegistry::standard(),
    )
    .expect("compile ok");

    let pane_id = compiled.layout.nodes.iter().find(|n| n.name == "ScrollView").unwrap().id;
    let link_node = compiled.layout.nodes.iter().find(|n| n.name == "Link").unwrap();
    let link_id = link_node.id;
    let link_point = Point::new(link_node.rect.x + 5.0, link_node.rect.y + 5.0);
    let target_anchor_id = compiled.layout.nodes.iter().find(|n| n.name == "Anchor").unwrap().id;

    let mut click = Event::new(
        EventKind::Click {
            button: MouseButton::Left,
        },
        link_point,
        Point::default(),
        Default::default(),
        link_id,
    )
    .with_bubble_path(vec![link_id]);

    compiled.dispatch_event(&mut click).expect("dispatch click ok");
    let actions = compiled.take_actions();

    assert_eq!(
        actions,
        vec![ContextAction::ScrollToNode {
            target: target_anchor_id,
            container: Some(pane_id),
        }],
        "Passing view: pane must target that specific ScrollView container"
    );
}

#[test]
fn test_scroll_view_hardware_clip_boundary() {
    let source = r##"
        \use "components/layout/ScrollView.dt";

        \ScrollView(width: 300px, height: 200px, radius: 12px) {
            \Rect(width: 400px, height: 500px, color: #3b82f6)
        }
    "##;

    let ast = parse_document(source).expect("parse ok");
    let compiled = CompiledDocument::compile_with_registry(
        &ast,
        800.0,
        600.0,
        Path::new("."),
        &FsResolver,
        &ComponentRegistry::standard(),
    )
    .expect("compile ok");

    let scroll_view = compiled.layout.nodes.iter().find(|n| n.name == "ScrollView").unwrap();
    let child_rect = compiled.layout.nodes.iter().find(|n| n.parent == Some(scroll_view.id) && n.name == "Rect" && n.rect.width == 400.0).unwrap();

    // Child must be clipped to the ScrollView's hardware clip node
    assert!(child_rect.clip.is_some(), "Child inside ScrollView must inherit clip");
    let clip_node = compiled.layout.get_node(child_rect.clip.unwrap()).unwrap();
    assert_eq!(clip_node.name, "Clip");
}

#[test]
fn test_scroll_view_on_scroll_event() {
    let source = r##"
        \use "components/layout/ScrollView.dt";

        \ScrollView(width: 300px, height: 200px) {
            \Rect(width: 200px, height: 600px, color: #3b82f6)
        }
    "##;

    let ast = parse_document(source).expect("parse ok");
    let mut compiled = CompiledDocument::compile_with_registry(
        &ast,
        800.0,
        600.0,
        Path::new("."),
        &FsResolver,
        &ComponentRegistry::standard(),
    )
    .expect("compile ok");

    let scroll_view = compiled.layout.nodes.iter().find(|n| n.name == "ScrollView").unwrap();
    let scroll_view_id = scroll_view.id;

    let bg_rect = compiled.layout.nodes.iter().find(|n| n.parent == Some(scroll_view_id) && n.name == "Rect" && n.rect.width == 300.0).unwrap();

    // Dispatch scroll event: wheel down (delta_y = -35.0)
    let mut scroll_event = Event::new(
        EventKind::Scroll {
            delta_x: 0.0,
            delta_y: -35.0,
        },
        Point::new(50.0, 50.0),
        Point::new(50.0, 50.0),
        Default::default(),
        bg_rect.id,
    )
    .with_bubble_path(vec![bg_rect.id, scroll_view_id]);

    let changed = compiled.dispatch_event(&mut scroll_event).expect("dispatch ok");
    assert!(!changed.is_empty(), "Dispatching on_scroll should trigger DAG re-evaluation");

    assert_eq!(
        compiled.get_state(scroll_view_id, "scroll_y"),
        Some(&Value::Distance(35.0)),
        "ScrollView scroll_y should be updated to 35.0"
    );

    // Child rect retains static layout coordinates (DAG isolation), while clip provides GPU translation offset
    let child_rect = compiled.layout.nodes.iter().find(|n| n.parent == Some(scroll_view_id) && n.name == "Rect" && n.rect.width == 200.0).unwrap();
    assert_eq!(child_rect.rect.y, 0.0, "Child rect layout position must remain static in DAG");
    let (sx, sy) = compiled.layout.clip_scroll_offset(child_rect.clip);
    assert_eq!((sx, sy), (0.0, 35.0), "Clip must carry GPU scroll translation offset (0.0, 35.0)");
    assert_eq!(child_rect.rect.y - sy, -35.0, "Visual position rendered on GPU is shifted by -35.0");

    // Hit-testing inside the scrolled clip maps screen coords to static node coords
    let hit = compiled.layout.hit_test(Point::new(50.0, 15.0)).expect("hit test ok");
    assert_eq!(hit.target, child_rect.id, "Hit test must correctly target the scrolled child");
}

#[test]
fn test_scroll_view_scroll_container_to_node() {
    let source = r##"
        \use "components/layout/ScrollView.dt";

        \ScrollView(width: 300px, height: 200px) {
            \Rect(width: 200px, height: 100px, color: #ef4444)
            \Anchor("middle") {
                \Rect(width: 200px, height: 100px, color: #3b82f6)
            }
            \Rect(width: 200px, height: 100px, color: #10b981)
        }
    "##;

    let ast = parse_document(source).expect("parse ok");
    let mut compiled = CompiledDocument::compile_with_registry(
        &ast,
        800.0,
        600.0,
        Path::new("."),
        &FsResolver,
        &ComponentRegistry::standard(),
    )
    .expect("compile ok");

    let scroll_view = compiled.layout.nodes.iter().find(|n| n.name == "ScrollView").unwrap();
    let scroll_view_id = scroll_view.id;

    let anchor = compiled.layout.nodes.iter().find(|n| n.name == "Anchor").unwrap();
    let anchor_id = anchor.id;

    // Anchor is initially at y = 100.0
    assert_eq!(anchor.rect.y, 100.0);

    // Scroll container to the anchor
    let changed = compiled.scroll_container_to_node(scroll_view_id, anchor_id).expect("scroll ok");
    assert!(!changed.is_empty());

    // scroll_y should now be 100.0
    assert_eq!(
        compiled.get_state(scroll_view_id, "scroll_y"),
        Some(&Value::Distance(100.0))
    );

    // Target anchor layout position remains static, while clip scroll offset brings it visually to y = 0.0
    let updated_anchor = compiled.layout.get_node(anchor_id).unwrap();
    assert_eq!(updated_anchor.rect.y, 100.0, "Anchor layout position remains static");
    let (sx, sy) = compiled.layout.clip_scroll_offset(updated_anchor.clip);
    assert_eq!((sx, sy), (0.0, 100.0));
    assert_eq!(updated_anchor.rect.y - sy, 0.0, "Anchor visual position on GPU is brought to top of ScrollView (y = 0.0)");
}

#[test]
fn test_end_to_end_link_scrolls_scroll_view() {
    let source = r##"
        \use "components/layout/ScrollView.dt";
        \use "components/text/Link.dt";
        \use "theme/default.dt";

        \let my_scroll = \ScrollView(width: 300px, height: 150px) {
            \Rect(width: 200px, height: 120px, color: #ef4444)
            \Anchor("deep_section") {
                \Rect(width: 200px, height: 100px, color: #3b82f6)
            }
            \Rect(width: 200px, height: 150px, color: #10b981)
        };

        \Link(url: "#deep_section", link_style: link_default, view: my_scroll) {
            Jump To Deep Section
        }
    "##;

    let ast = parse_document(source).expect("parse ok");
    let mut compiled = CompiledDocument::compile_with_registry(
        &ast,
        800.0,
        600.0,
        Path::new("."),
        &FsResolver,
        &ComponentRegistry::standard(),
    )
    .expect("compile ok");

    let link_node = compiled.layout.nodes.iter().find(|n| n.name == "Link").unwrap();
    let scroll_view_node = compiled.layout.nodes.iter().find(|n| n.name == "ScrollView").unwrap();
    let scroll_view_id = scroll_view_node.id;

    let anchor = compiled.layout.nodes.iter().find(|n| n.name == "Anchor").unwrap();
    let anchor_id = anchor.id;
    assert_eq!(anchor.rect.y, 120.0);

    // 1. Click link
    let mut click = Event::new(
        EventKind::Click {
            button: MouseButton::Left,
        },
        Point::new(link_node.rect.x + 5.0, link_node.rect.y + 5.0),
        Point::default(),
        Default::default(),
        link_node.id,
    )
    .with_bubble_path(vec![link_node.id]);

    compiled.dispatch_event(&mut click).expect("dispatch click ok");
    let actions = compiled.take_actions();
    assert_eq!(actions.len(), 1);

    // 2. Execute the action through compiled document pipeline
    let action = actions.into_iter().next().unwrap();
    let changed = compiled.execute_action(action).expect("execute ok");
    assert!(!changed.is_empty());

    // 3. ScrollView state is updated to 120.0, bringing anchor visually to y = 0.0
    assert_eq!(
        compiled.get_state(scroll_view_id, "scroll_y"),
        Some(&Value::Distance(120.0))
    );
    let updated_anchor = compiled.layout.get_node(anchor_id).unwrap();
    assert_eq!(updated_anchor.rect.y, 120.0, "Anchor layout coordinate remains static");
    let (sx, sy) = compiled.layout.clip_scroll_offset(updated_anchor.clip);
    assert_eq!((sx, sy), (0.0, 120.0));
    assert_eq!(updated_anchor.rect.y - sy, 0.0, "Anchor visual position on GPU is at y = 0.0");
}

#[test]
fn test_scroll_event_coalescing_queue_and_flush() {
    use directedtype::render::{PendingScroll, ViewerApp, ViewerConfig};

    let source = r#"
        \use "components/layout/ScrollView.dt";

        \ScrollView(width: 400px, height: 200px, padding: 0) {
            \Rect(width: 400px, height: 100px, color: #ff0000)
            \Rect(width: 400px, height: 100px, color: #00ff00)
            \Rect(width: 400px, height: 100px, color: #0000ff)
            \Rect(width: 400px, height: 100px, color: #ffff00)
        }
    "#;
    let ast = parse_document(source).expect("parse ok");
    let compiled = CompiledDocument::compile_with_registry(
        &ast,
        400.0,
        200.0,
        Path::new("."),
        &FsResolver,
        &ComponentRegistry::standard(),
    )
    .expect("compile ok");

    let mut viewer = ViewerApp::new_with_compiled(compiled, ViewerConfig::default());
    let sv_id = viewer.layout().nodes.iter().find(|n| n.name == "ScrollView").unwrap().id;

    // Position cursor inside ScrollView
    viewer.set_cursor_pos(Some(Point::new(100.0, 100.0)));
    assert_eq!(viewer.pending_scroll(), None);
    assert_eq!(viewer.compiled().unwrap().get_state(sv_id, "scroll_y"), Some(&Value::Distance(0.0)));

    // Queue 3 high-frequency trackpad scroll ticks (delta_y = -10, -15, -25)
    viewer.queue_scroll(0.0, -10.0);
    assert_eq!(viewer.pending_scroll(), Some(PendingScroll::new(0.0, -10.0)));
    // State must remain un-mutated until flush (no DAG re-evaluation yet!)
    assert_eq!(viewer.compiled().unwrap().get_state(sv_id, "scroll_y"), Some(&Value::Distance(0.0)));

    viewer.queue_scroll(0.0, -15.0);
    viewer.queue_scroll(0.0, -25.0);
    assert_eq!(viewer.pending_scroll(), Some(PendingScroll::new(0.0, -50.0)));
    assert_eq!(viewer.compiled().unwrap().get_state(sv_id, "scroll_y"), Some(&Value::Distance(0.0)));

    // Flush the coalesced scroll
    let flushed = viewer.flush_pending_scroll();
    assert!(flushed);
    assert_eq!(viewer.pending_scroll(), None);

    // ScrollView state is now updated in a single pass to 50.0
    assert_eq!(viewer.compiled().unwrap().get_state(sv_id, "scroll_y"), Some(&Value::Distance(50.0)));

    // Second flush is a no-op
    assert!(!viewer.flush_pending_scroll());
}

#[test]
fn test_scroll_event_coalescing_2d() {
    use directedtype::render::{PendingScroll, ViewerApp, ViewerConfig};

    let source = r#"
        \use "components/layout/ScrollView.dt";

        \ScrollView(width: 200px, height: 200px, padding: 0) {
            \Rect(width: 500px, height: 500px, color: #ff0000)
        }
    "#;
    let ast = parse_document(source).expect("parse ok");
    let compiled = CompiledDocument::compile_with_registry(
        &ast,
        400.0,
        400.0,
        Path::new("."),
        &FsResolver,
        &ComponentRegistry::standard(),
    )
    .expect("compile ok");

    let mut viewer = ViewerApp::new_with_compiled(compiled, ViewerConfig::default());
    let sv_id = viewer.layout().nodes.iter().find(|n| n.name == "ScrollView").unwrap().id;

    viewer.set_cursor_pos(Some(Point::new(50.0, 50.0)));
    viewer.queue_scroll(-12.0, -8.0);
    viewer.queue_scroll(-18.0, -22.0);

    assert_eq!(viewer.pending_scroll(), Some(PendingScroll::new(-30.0, -30.0)));

    assert!(viewer.flush_pending_scroll());
    assert_eq!(viewer.compiled().unwrap().get_state(sv_id, "scroll_x"), Some(&Value::Distance(30.0)));
    assert_eq!(viewer.compiled().unwrap().get_state(sv_id, "scroll_y"), Some(&Value::Distance(30.0)));
}

#[test]
fn test_scroll_event_coalescing_window_fallback() {
    use directedtype::render::{PendingScroll, ViewerApp, ViewerConfig};

    let source = r#"
        \Rect(x: 0, y: 0, width: 400px, height: 1200px, color: #334455)
    "#;
    let ast = parse_document(source).expect("parse ok");
    let compiled = CompiledDocument::compile_with_registry(
        &ast,
        400.0,
        600.0,
        Path::new("."),
        &FsResolver,
        &ComponentRegistry::standard(),
    )
    .expect("compile ok");

    let mut viewer = ViewerApp::new_with_compiled(compiled, ViewerConfig::default());
    assert_eq!(viewer.scroll_y(), 0.0);

    // Queue scroll ticks when cursor position is unset or outside inner container
    viewer.queue_scroll(0.0, -40.0);
    viewer.queue_scroll(0.0, -60.0);
    assert_eq!(viewer.pending_scroll(), Some(PendingScroll::new(0.0, -100.0)));
    assert_eq!(viewer.scroll_y(), 0.0);

    assert!(viewer.flush_pending_scroll());
    assert_eq!(viewer.scroll_y(), 100.0);
    assert_eq!(viewer.pending_scroll(), None);
}

#[test]
fn test_scroll_view_box_clip_propagation_and_structural_match_resize_clamp() {
    use directedtype::render::{ViewerApp, ViewerConfig};

    let source = r#"
        \use "components/layout/ScrollView.dt";
        \Window(min_width: 400px, min_height: 300px, vscroll: false, hscroll: false)

        \ScrollView("feed"; x: 0px, y: 0px, width: window.width, height: window.height) {
            \match {
                window.width < 700px => \Box(width: window.width, height: 1200px) {
                    \Rect(id: "narrow_rect", x: parent.left, y: parent.top, width: 300px, height: 1200px, color: #ff0000)
                },
                _ => \Box(width: window.width, height: 500px) {
                    \Rect(id: "wide_rect", x: parent.left, y: parent.top, width: 600px, height: 500px, color: #00ff00)
                },
            }
        }
    "#;
    let ast = parse_document(source).expect("parse ok");
    let compiled = CompiledDocument::compile_with_registry(
        &ast,
        500.0,
        300.0,
        Path::new("."),
        &FsResolver,
        &ComponentRegistry::standard(),
    )
    .expect("compile ok");

    let mut viewer = ViewerApp::new_with_compiled(
        compiled,
        ViewerConfig {
            width: 500,
            height: 300,
            show_nav_bar: false,
            ..Default::default()
        },
    );

    let clip_id = viewer
        .layout()
        .nodes
        .iter()
        .find(|n| n.name == "Clip")
        .unwrap()
        .id;

    // 1. Rect nested inside \Box inside \ScrollView MUST inherit the ScrollView's Clip
    let narrow_rect = viewer
        .layout()
        .nodes
        .iter()
        .find(|n| n.properties.get("id") == Some(&Value::String("narrow_rect".to_string())))
        .unwrap();
    assert_eq!(
        narrow_rect.clip,
        Some(clip_id),
        "Children inside \\Box inside \\ScrollView must inherit ScrollView's clip"
    );

    // 2. Scroll down 700px in narrow tall layout (1200px tall, 300px viewport -> max_scroll 900px)
    viewer.set_cursor_pos(Some(Point::new(100.0, 100.0)));
    viewer.queue_scroll(0.0, -700.0);
    assert!(viewer.flush_pending_scroll());
    assert_eq!(
        viewer.layout().clip_scroll_offset(Some(clip_id)),
        (0.0, 700.0)
    );

    // 3. Widen window into wide short branch (500px tall, 300px viewport -> max_scroll 200px):
    //    - wide_rect inside \Box inherits clip
    //    - effective clip scroll clamps immediately from 700 -> 200
    viewer
        .compiled_mut()
        .unwrap()
        .resize_window(900.0, 300.0)
        .expect("resize wide");
    let wide_rect = viewer
        .layout()
        .nodes
        .iter()
        .find(|n| n.properties.get("id") == Some(&Value::String("wide_rect".to_string())))
        .unwrap();
    assert_eq!(wide_rect.clip, Some(clip_id));
    assert_eq!(
        viewer.layout().clip_scroll_offset(Some(clip_id)),
        (0.0, 200.0),
        "ScrollView clip scroll_y must clamp immediately when switching to shorter branch"
    );

    // 4. Scrolling up 20px after widening must immediately move from 200 -> 180 (not stay stuck at 200!)
    viewer.queue_scroll(0.0, 20.0);
    assert!(viewer.flush_pending_scroll());
    assert_eq!(
        viewer.layout().clip_scroll_offset(Some(clip_id)),
        (0.0, 180.0),
        "ScrollView companion must ignore inactive tall branch and scroll cleanly from clamped offset"
    );
}

#[test]
fn test_scroll_view_scrollbar_thumb_drag_and_clamping() {
    use directedtype::render::{ViewerApp, ViewerConfig};
    use winit::event::ElementState;

    // ScrollView at (100, 50), 300x200, content 1000px tall -> max_scroll_y = 800.
    // track_inset = 4, track_height = 192, thumb_height = 192 * (200/1000) = 38.4, usable_track = 153.6.
    // Initial thumb spans local_y [4.0, 42.4], x in [386, 400] hit lane.
    let source = r#"
        \use "components/layout/ScrollView.dt";

        \ScrollView(x: 100px, y: 50px, width: 300px, height: 200px, padding: 0) {
            \Rect(width: 260px, height: 1000px, color: #3b82f6)
        }
    "#;
    let ast = parse_document(source).expect("parse ok");
    let compiled = CompiledDocument::compile_with_registry(
        &ast,
        600.0,
        400.0,
        Path::new("."),
        &FsResolver,
        &ComponentRegistry::standard(),
    )
    .expect("compile ok");

    let mut viewer = ViewerApp::new_with_compiled(
        compiled,
        ViewerConfig {
            width: 600,
            height: 400,
            show_nav_bar: false,
            ..Default::default()
        },
    );
    let sv_id = viewer.layout().nodes.iter().find(|n| n.name == "ScrollView").unwrap().id;
    let clip_id = viewer.layout().nodes.iter().find(|n| n.name == "Clip").unwrap().id;

    // 1. Grab the thumb at local_y = 20.0 (global y = 70.0), 16px below thumb top (4.0).
    viewer.dispatch_mouse_input(ElementState::Pressed, MouseButton::Left, Point::new(395.0, 70.0));
    assert!(viewer.captured_node().is_some(), "Grabbing scrollbar thumb must acquire pointer capture");
    assert_eq!(
        viewer.compiled().unwrap().get_state(sv_id, "scroll_y"),
        Some(&Value::Distance(0.0)),
        "Pressing directly on thumb must not jump scroll position"
    );
    assert_eq!(
        viewer.compiled().unwrap().get_state(sv_id, "scrollbar_dragging"),
        Some(&Value::Bool(true))
    );

    // 2. Drag down by 76.8px (half of usable_track 153.6) while drifting horizontally outside ScrollView (x = 10).
    viewer.dispatch_cursor_moved(Point::new(10.0, 50.0 + 96.8));
    let sy = viewer
        .compiled()
        .unwrap()
        .get_state(sv_id, "scroll_y")
        .and_then(|v| v.as_f64())
        .unwrap();
    assert!((sy - 400.0).abs() < 1e-6, "Expected scroll_y=400.0 at midpoint, got {sy}");
    assert!((viewer.layout().clip_scroll_offset(Some(clip_id)).1 - 400.0).abs() < 1e-6);

    // 3. Drag far past bottom -> clamps to max_scroll_y = 800.0.
    viewer.dispatch_cursor_moved(Point::new(10.0, 500.0));
    let sy = viewer
        .compiled()
        .unwrap()
        .get_state(sv_id, "scroll_y")
        .and_then(|v| v.as_f64())
        .unwrap();
    assert!((sy - 800.0).abs() < 1e-6, "Expected clamped scroll_y=800.0, got {sy}");

    // 4. Drag back to midpoint -> grab offset is preserved accurately.
    viewer.dispatch_cursor_moved(Point::new(10.0, 50.0 + 96.8));
    let sy = viewer
        .compiled()
        .unwrap()
        .get_state(sv_id, "scroll_y")
        .and_then(|v| v.as_f64())
        .unwrap();
    assert!((sy - 400.0).abs() < 1e-6, "Expected scroll_y=400.0 after returning, got {sy}");

    // 5. Drag far past top -> clamps to 0.0.
    viewer.dispatch_cursor_moved(Point::new(10.0, -50.0));
    let sy = viewer
        .compiled()
        .unwrap()
        .get_state(sv_id, "scroll_y")
        .and_then(|v| v.as_f64())
        .unwrap();
    assert!((sy - 0.0).abs() < 1e-6, "Expected clamped scroll_y=0.0, got {sy}");

    // 6. Drag to 25% (38.4px down from 70.0 -> 108.4) and release outside the scrollbar.
    viewer.dispatch_cursor_moved(Point::new(10.0, 50.0 + 58.4));
    viewer.dispatch_mouse_input(ElementState::Released, MouseButton::Left, Point::new(10.0, 50.0 + 58.4));
    assert_eq!(viewer.captured_node(), None, "Releasing mouse must release pointer capture");
    assert_eq!(
        viewer.compiled().unwrap().get_state(sv_id, "scrollbar_dragging"),
        Some(&Value::Bool(false))
    );
    let sy_after_release = viewer
        .compiled()
        .unwrap()
        .get_state(sv_id, "scroll_y")
        .and_then(|v| v.as_f64())
        .unwrap();
    assert!((sy_after_release - 200.0).abs() < 1e-6, "Expected scroll_y=200.0, got {sy_after_release}");

    // 7. Subsequent cursor motion must not scroll after release.
    viewer.dispatch_cursor_moved(Point::new(395.0, 220.0));
    let sy_after_move = viewer
        .compiled()
        .unwrap()
        .get_state(sv_id, "scroll_y")
        .and_then(|v| v.as_f64())
        .unwrap();
    assert!((sy_after_move - 200.0).abs() < 1e-6, "Scroll must not change after drag release");
}

#[test]
fn test_scroll_view_scrollbar_track_click_and_drag() {
    use directedtype::render::{ViewerApp, ViewerConfig};
    use winit::event::ElementState;

    // ScrollView at (100, 50), 300x200, content 1000px -> max_scroll_y = 800, thumb_height = 38.4, usable_track = 153.6.
    let source = r#"
        \use "components/layout/ScrollView.dt";

        \ScrollView(x: 100px, y: 50px, width: 300px, height: 200px, padding: 0) {
            \Rect(width: 260px, height: 1000px, color: #3b82f6)
        }
    "#;
    let ast = parse_document(source).expect("parse ok");
    let compiled = CompiledDocument::compile_with_registry(
        &ast,
        600.0,
        400.0,
        Path::new("."),
        &FsResolver,
        &ComponentRegistry::standard(),
    )
    .expect("compile ok");

    let mut viewer = ViewerApp::new_with_compiled(
        compiled,
        ViewerConfig {
            width: 600,
            height: 400,
            show_nav_bar: false,
            ..Default::default()
        },
    );
    let sv_id = viewer.layout().nodes.iter().find(|n| n.name == "ScrollView").unwrap().id;

    // 1. Click on track below thumb at local_y = 100.0 (global y = 150.0) -> centers thumb at 100.0 -> scroll_y = 400.0.
    viewer.dispatch_mouse_input(ElementState::Pressed, MouseButton::Left, Point::new(395.0, 150.0));
    let sy = viewer
        .compiled()
        .unwrap()
        .get_state(sv_id, "scroll_y")
        .and_then(|v| v.as_f64())
        .unwrap();
    assert!((sy - 400.0).abs() < 1e-6, "Track click at midpoint must jump scroll_y to 400.0, got {sy}");
    assert!(viewer.captured_node().is_some(), "Track click must capture pointer for immediate dragging");

    // 2. Continue dragging down to bottom of usable range (local_y = 176.8 -> thumb top = 157.6 -> ratio 1.0 -> 800.0).
    viewer.dispatch_cursor_moved(Point::new(395.0, 50.0 + 176.8));
    let sy = viewer
        .compiled()
        .unwrap()
        .get_state(sv_id, "scroll_y")
        .and_then(|v| v.as_f64())
        .unwrap();
    assert!((sy - 800.0).abs() < 1e-6, "Dragging after track click must reach max_scroll_y 800.0, got {sy}");
    viewer.dispatch_mouse_input(ElementState::Released, MouseButton::Left, Point::new(395.0, 50.0 + 176.8));

    // 3. Click on track near top (local_y = 20.0 -> thumb top clamped to track_inset 4.0 -> scroll_y = 0.0).
    viewer.dispatch_mouse_input(ElementState::Pressed, MouseButton::Left, Point::new(395.0, 70.0));
    let sy = viewer
        .compiled()
        .unwrap()
        .get_state(sv_id, "scroll_y")
        .and_then(|v| v.as_f64())
        .unwrap();
    assert!((sy - 0.0).abs() < 1e-6, "Track click near top must jump scroll_y to 0.0, got {sy}");
    viewer.dispatch_mouse_input(ElementState::Released, MouseButton::Left, Point::new(395.0, 70.0));
}

#[test]
fn test_scroll_view_scrollbar_ignores_non_left_click_and_no_overflow() {
    use directedtype::render::{ViewerApp, ViewerConfig};
    use winit::event::ElementState;

    // 1. Overflowing ScrollView: right-click on scrollbar must not scroll or capture pointer.
    let overflow_src = r#"
        \use "components/layout/ScrollView.dt";

        \ScrollView(x: 0px, y: 0px, width: 300px, height: 200px, padding: 0) {
            \Rect(width: 260px, height: 800px, color: #3b82f6)
        }
    "#;
    let ast = parse_document(overflow_src).expect("parse ok");
    let compiled = CompiledDocument::compile_with_registry(
        &ast,
        400.0,
        300.0,
        Path::new("."),
        &FsResolver,
        &ComponentRegistry::standard(),
    )
    .expect("compile ok");
    let mut viewer = ViewerApp::new_with_compiled(
        compiled,
        ViewerConfig {
            width: 400,
            height: 300,
            show_nav_bar: false,
            ..Default::default()
        },
    );
    let sv_id = viewer.layout().nodes.iter().find(|n| n.name == "ScrollView").unwrap().id;
    viewer.dispatch_mouse_input(ElementState::Pressed, MouseButton::Right, Point::new(295.0, 120.0));
    assert_eq!(viewer.captured_node(), None, "Right-click on scrollbar must not capture pointer");
    assert_eq!(
        viewer.compiled().unwrap().get_state(sv_id, "scroll_y"),
        Some(&Value::Distance(0.0)),
        "Right-click on scrollbar must not change scroll_y"
    );

    // 2. Non-overflowing ScrollView: hidden scrollbar must not intercept hits on children near right edge.
    let no_overflow_src = r#"
        \use "components/layout/ScrollView.dt";

        \ScrollView(x: 0px, y: 0px, width: 300px, height: 200px, padding: 0) {
            \Rect(id: "short_child", width: 300px, height: 100px, color: #10b981)
        }
    "#;
    let ast = parse_document(no_overflow_src).expect("parse ok");
    let compiled = CompiledDocument::compile_with_registry(
        &ast,
        400.0,
        300.0,
        Path::new("."),
        &FsResolver,
        &ComponentRegistry::standard(),
    )
    .expect("compile ok");
    let child_id = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.properties.get("id") == Some(&Value::String("short_child".to_string())))
        .unwrap()
        .id;
    let hit = compiled.layout.hit_test(Point::new(295.0, 50.0)).expect("hit test ok");
    assert_eq!(
        hit.target, child_id,
        "Non-overflowing ScrollView must not block hits near the right edge"
    );
}

#[test]
fn test_scroll_view_interoperates_programmatic_wheel_and_scrollbar_drag() {
    use directedtype::render::{ViewerApp, ViewerConfig};
    use winit::event::ElementState;

    let source = r#"
        \use "components/layout/ScrollView.dt";

        \ScrollView(x: 0px, y: 0px, width: 300px, height: 200px, padding: 0) {
            \Rect(width: 260px, height: 400px, color: #ef4444)
            \Anchor("mid") {
                \Rect(width: 260px, height: 600px, color: #3b82f6)
            }
        }
    "#;
    let ast = parse_document(source).expect("parse ok");
    let compiled = CompiledDocument::compile_with_registry(
        &ast,
        400.0,
        300.0,
        Path::new("."),
        &FsResolver,
        &ComponentRegistry::standard(),
    )
    .expect("compile ok");

    let mut viewer = ViewerApp::new_with_compiled(
        compiled,
        ViewerConfig {
            width: 400,
            height: 300,
            show_nav_bar: false,
            ..Default::default()
        },
    );
    let sv_id = viewer.layout().nodes.iter().find(|n| n.name == "ScrollView").unwrap().id;
    let anchor_id = viewer.layout().nodes.iter().find(|n| n.name == "Anchor").unwrap().id;

    // 1. Programmatically scroll to anchor at y = 400.0
    viewer
        .compiled_mut()
        .unwrap()
        .scroll_container_to_node(sv_id, anchor_id)
        .expect("scroll_to ok");
    assert_eq!(
        viewer.compiled().unwrap().get_state(sv_id, "scroll_y"),
        Some(&Value::Distance(400.0))
    );

    // 2. Trackpad/wheel scroll down by 40px from programmatic position -> must become 440.0 (not 40.0!)
    viewer.set_cursor_pos(Some(Point::new(100.0, 100.0)));
    viewer.queue_scroll(0.0, -40.0);
    assert!(viewer.flush_pending_scroll());
    assert_eq!(
        viewer.compiled().unwrap().get_state(sv_id, "scroll_y"),
        Some(&Value::Distance(440.0)),
        "Wheel scroll after programmatic scroll must continue from live scroll_y state"
    );

    // 3. Grab thumb at its current position (ratio = 440/800 = 0.55, thumb_top = 4 + 0.55*153.6 = 88.48)
    //    and drag down by 38.4px (+25% -> +200px => 640.0).
    let grab_y = 88.48 + 10.0;
    viewer.dispatch_mouse_input(ElementState::Pressed, MouseButton::Left, Point::new(295.0, grab_y));
    let sy_on_down = viewer
        .compiled()
        .unwrap()
        .get_state(sv_id, "scroll_y")
        .and_then(|v| v.as_f64())
        .unwrap();
    assert!((sy_on_down - 440.0).abs() < 1e-6, "Grabbing thumb after wheel scroll must not jump");

    viewer.dispatch_cursor_moved(Point::new(295.0, grab_y + 38.4));
    let sy_after_drag = viewer
        .compiled()
        .unwrap()
        .get_state(sv_id, "scroll_y")
        .and_then(|v| v.as_f64())
        .unwrap();
    assert!(
        (sy_after_drag - 640.0).abs() < 1e-6,
        "Expected scroll_y=640.0 after dragging +38.4px, got {sy_after_drag}"
    );
    viewer.dispatch_mouse_input(ElementState::Released, MouseButton::Left, Point::new(295.0, grab_y + 38.4));
}

#[test]
fn test_nested_scroll_view_scrollbar_drag() {
    use directedtype::render::{ViewerApp, ViewerConfig};
    use winit::event::ElementState;

    // Outer ScrollView: (0, 0), 400x300, content 700px tall.
    // Inner ScrollView sits at y=200 inside outer (height 200, content 1000 -> max_scroll_y 800).
    // When outer is scrolled down by 150px, inner's visual top is 200 - 150 = 50px.
    let source = r#"
        \use "components/layout/ScrollView.dt";

        \ScrollView("outer"; x: 0px, y: 0px, width: 400px, height: 300px, padding: 0) {
            \Rect(width: 350px, height: 200px, color: #e2e8f0)
            \ScrollView("inner"; x: 20px, width: 300px, height: 200px, padding: 0) {
                \Rect(width: 260px, height: 1000px, color: #3b82f6)
            }
            \Rect(width: 350px, height: 300px, color: #cbd5e1)
        }
    "#;
    let ast = parse_document(source).expect("parse ok");
    let compiled = CompiledDocument::compile_with_registry(
        &ast,
        500.0,
        400.0,
        Path::new("."),
        &FsResolver,
        &ComponentRegistry::standard(),
    )
    .expect("compile ok");

    let mut viewer = ViewerApp::new_with_compiled(
        compiled,
        ViewerConfig {
            width: 500,
            height: 400,
            show_nav_bar: false,
            ..Default::default()
        },
    );
    let scroll_views: Vec<NodeId> = viewer
        .layout()
        .nodes
        .iter()
        .filter(|n| n.name == "ScrollView")
        .map(|n| n.id)
        .collect();
    assert_eq!(scroll_views.len(), 2);
    let outer_id = scroll_views[0];
    let inner_id = scroll_views[1];

    // Scroll outer down by 150px so inner moves visually to y = 50..250, x = 20..320 (scrollbar hit lane x = 306..320).
    viewer.set_cursor_pos(Some(Point::new(10.0, 10.0)));
    viewer.queue_scroll(0.0, -150.0);
    assert!(viewer.flush_pending_scroll());
    assert_eq!(
        viewer.compiled().unwrap().get_state(outer_id, "scroll_y"),
        Some(&Value::Distance(150.0))
    );

    // Click inner scrollbar track at visual midpoint (y = 50 + 100 = 150, x = 315) -> inner scroll_y = 400.0.
    viewer.dispatch_mouse_input(ElementState::Pressed, MouseButton::Left, Point::new(315.0, 150.0));
    let inner_sy = viewer
        .compiled()
        .unwrap()
        .get_state(inner_id, "scroll_y")
        .and_then(|v| v.as_f64())
        .unwrap();
    assert!(
        (inner_sy - 400.0).abs() < 1e-6,
        "Nested ScrollView track click at visual midpoint must scroll inner to 400.0, got {inner_sy}"
    );
    assert_eq!(
        viewer.compiled().unwrap().get_state(outer_id, "scroll_y"),
        Some(&Value::Distance(150.0)),
        "Outer ScrollView scroll_y must remain unaffected"
    );

    // Drag down by 38.4px (+200px) -> inner scroll_y = 600.0.
    viewer.dispatch_cursor_moved(Point::new(315.0, 150.0 + 38.4));
    let inner_sy = viewer
        .compiled()
        .unwrap()
        .get_state(inner_id, "scroll_y")
        .and_then(|v| v.as_f64())
        .unwrap();
    assert!(
        (inner_sy - 600.0).abs() < 1e-6,
        "Nested ScrollView scrollbar drag must reach 600.0, got {inner_sy}"
    );
    viewer.dispatch_mouse_input(ElementState::Released, MouseButton::Left, Point::new(315.0, 150.0 + 38.4));
}
