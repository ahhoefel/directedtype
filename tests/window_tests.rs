use directedtype::compiler::error::CompileError;
use directedtype::compiler::expanded::NodeId;
use directedtype::compiler::graph::VarId;
use directedtype::compiler::{
    compile_document_with_registry, evaluate_document_with_window, expand_document, FsResolver, Value,
};
use directedtype::component::ComponentRegistry;
use directedtype::parse;
use directedtype::render::{ViewerApp, ViewerConfig};
use pretty_assertions::assert_eq;

#[test]
fn test_window_declaration_sets_ports_and_evaluates() {
    let input = r#"
    \Window(vscroll: false, hscroll: false, title: "Custom Title")

    \Rect(
        x: window.vscroll ? 100px : 20px,
        y: 10px,
        width: 100px,
        height: 50px,
        color: #ff0000
    )
    "#;
    let doc = parse(input).expect("parse ok");
    let expanded = expand_document(&doc).expect("expand ok");

    // Window must NOT be inserted as a node into the DOM
    assert_eq!(expanded.roots.len(), 1);
    assert_eq!(expanded.nodes.len(), 1);
    assert_eq!(expanded.nodes[0].name, "Rect");

    let layout = evaluate_document_with_window(&doc, 800.0, 600.0).expect("eval ok");
    assert_eq!(
        layout.values.get(&VarId::new(NodeId::WINDOW, "vscroll")),
        Some(&Value::Bool(false))
    );
    assert_eq!(
        layout.values.get(&VarId::new(NodeId::WINDOW, "hscroll")),
        Some(&Value::Bool(false))
    );
    assert_eq!(
        layout.values.get(&VarId::new(NodeId::WINDOW, "title")),
        Some(&Value::String("Custom Title".to_string()))
    );

    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert_eq!(rect.rect.x, 20.0);
}

#[test]
fn test_window_order_independence() {
    // Window declared at the top
    let input1 = r#"
    \Window(vscroll: false, hscroll: false, title: "Order Test")

    \let w = 250px;
    \Rect(x: window.vscroll ? 50px : 20px, y: 0, width: w, height: 100px, color: #ff0000)
    "#;

    // Window declared at the bottom
    let input2 = r#"
    \let w = 250px;
    \Rect(x: window.vscroll ? 50px : 20px, y: 0, width: w, height: 100px, color: #ff0000)

    \Window(vscroll: false, hscroll: false, title: "Order Test")
    "#;

    let doc1 = parse(input1).expect("parse 1 ok");
    let doc2 = parse(input2).expect("parse 2 ok");

    let layout1 = evaluate_document_with_window(&doc1, 800.0, 600.0).expect("eval 1 ok");
    let layout2 = evaluate_document_with_window(&doc2, 800.0, 600.0).expect("eval 2 ok");

    assert_eq!(layout1.roots.len(), layout2.roots.len());
    assert_eq!(layout1.nodes.len(), layout2.nodes.len());
    assert_eq!(layout1.nodes[0].rect, layout2.nodes[0].rect);
    assert_eq!(
        layout1.values.get(&VarId::new(NodeId::WINDOW, "vscroll")),
        layout2.values.get(&VarId::new(NodeId::WINDOW, "vscroll"))
    );
    assert_eq!(
        layout1.values.get(&VarId::new(NodeId::WINDOW, "hscroll")),
        layout2.values.get(&VarId::new(NodeId::WINDOW, "hscroll"))
    );
    assert_eq!(
        layout1.values.get(&VarId::new(NodeId::WINDOW, "title")),
        layout2.values.get(&VarId::new(NodeId::WINDOW, "title"))
    );
}

#[test]
fn test_window_disallows_spatial_geometry_ports() {
    let spatial_ports = ["x", "y", "z", "width", "height", "left", "top", "right", "bottom", "clip"];
    for port in spatial_ports {
        let input = format!(r#"\Window({port}: 100)"#);
        let doc = parse(&input).expect("parse ok");
        let err = expand_document(&doc).unwrap_err();
        match err {
            CompileError::DisallowedWindowPort { port: p, .. } => {
                assert_eq!(p, port);
            }
            other => panic!("Expected DisallowedWindowPort for '{port}', got: {other:?}"),
        }
    }
}

#[test]
fn test_window_disallows_arbitrary_custom_ports() {
    let custom_ports = ["pad", "gutter", "breakpoint", "theme", "foo", "my_var"];
    for port in custom_ports {
        let input = format!(r#"\Window({port}: 100)"#);
        let doc = parse(&input).expect("parse ok");
        let err = expand_document(&doc).unwrap_err();
        match err {
            CompileError::DisallowedWindowPort { port: p, .. } => {
                assert_eq!(p, port);
            }
            other => panic!("Expected DisallowedWindowPort for '{port}', got: {other:?}"),
        }
    }
}

#[test]
fn test_window_disallows_duplicate_declaration() {
    let input = r#"
    \Window(vscroll: false)
    \Window(hscroll: false)
    "#;
    let doc = parse(input).expect("parse ok");
    let err = expand_document(&doc).unwrap_err();
    match err {
        CompileError::DuplicateWindowDeclaration { .. } => {}
        other => panic!("Expected DuplicateWindowDeclaration, got: {other:?}"),
    }
}

#[test]
fn test_window_disallows_children_content_block() {
    let input = r#"
    \Window(vscroll: false) {
        \Rect(width: 100, height: 100)
    }
    "#;
    let doc = parse(input).expect("parse ok");
    let err = expand_document(&doc).unwrap_err();
    match err {
        CompileError::WindowContentNotAllowed { .. } => {}
        other => panic!("Expected WindowContentNotAllowed, got: {other:?}"),
    }
}

#[test]
fn test_window_disallows_key() {
    let input = r#"
    \Window("my_key"; vscroll: false)
    "#;
    let doc = parse(input).expect("parse ok");
    let err = expand_document(&doc).unwrap_err();
    match err {
        CompileError::Custom { message, .. } => {
            assert!(message.contains("key"));
        }
        other => panic!("Expected Custom error about key, got: {other:?}"),
    }
}

#[test]
fn test_window_disallows_nesting_in_component() {
    let input = r#"
    \Component MyCard() {
        \Window(vscroll: false)
    }

    \MyCard()
    "#;
    let doc = parse(input).expect("parse ok");
    let err = expand_document(&doc).unwrap_err();
    match err {
        CompileError::NestedWindowDeclaration { .. } => {}
        other => panic!("Expected NestedWindowDeclaration, got: {other:?}"),
    }
}

#[test]
fn test_window_disallows_nesting_in_element() {
    let input = r#"
    \Rect(width: 100, height: 100, color: #000) {
        \Window(vscroll: false)
    }
    "#;
    let doc = parse(input).expect("parse ok");
    let err = expand_document(&doc).unwrap_err();
    match err {
        CompileError::NestedWindowDeclaration { .. } => {}
        other => panic!("Expected NestedWindowDeclaration, got: {other:?}"),
    }
}

#[test]
fn test_window_disallows_let_binding() {
    let input = r#"
    \let w = \Window(vscroll: false);
    "#;
    let doc = parse(input).expect("parse ok");
    let err = expand_document(&doc).unwrap_err();
    match err {
        CompileError::NestedWindowDeclaration { .. } => {}
        other => panic!("Expected NestedWindowDeclaration, got: {other:?}"),
    }
}

#[test]
fn test_window_disallows_defining_component_named_window() {
    let input = r#"
    \Component Window() {
        \Rect(width: 100, height: 100)
    }
    "#;
    let doc = parse(input).expect("parse ok");
    let err = expand_document(&doc).unwrap_err();
    match err {
        CompileError::Custom { message, .. } => {
            assert!(message.contains("reserved"));
        }
        other => panic!("Expected Custom error about reserved component name, got: {other:?}"),
    }
}

#[test]
fn test_window_disallows_duplicate_or_reserved_ports() {
    // Duplicate port
    let input_dup = r#"\Window(vscroll: false, vscroll: true)"#;
    let doc_dup = parse(input_dup).expect("parse ok");
    assert!(matches!(
        expand_document(&doc_dup).unwrap_err(),
        CompileError::DuplicatePort { .. }
    ));

    // Conflict with state
    let input_state = r#"
    \state vscroll: Boolean = false;
    \Window(vscroll: true)
    "#;
    let doc_state = parse(input_state).expect("parse ok");
    assert!(matches!(
        expand_document(&doc_state).unwrap_err(),
        CompileError::DuplicatePort { .. }
    ));
}

#[test]
fn test_window_vscroll_disables_scrolling_in_viewer() {
    let input = r#"
    \Window(vscroll: false)

    \Rect(x: 0, y: 0, width: 400px, height: 2000px, color: #112233)
    "#;
    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled = compile_document_with_registry(
        &doc,
        800.0,
        600.0,
        std::path::Path::new("."),
        &FsResolver,
        &registry,
    )
    .expect("compile ok");

    let mut app = ViewerApp::new_with_compiled(
        compiled,
        ViewerConfig {
            width: 800,
            height: 600,
            show_nav_bar: false,
            ..Default::default()
        },
    );

    assert!(!app.is_vscroll_enabled());
    assert_eq!(app.scroll_y(), 0.0);

    // Attempting to scroll must have no effect:
    app.dispatch_scroll(0.0, -100.0);
    assert_eq!(app.scroll_y(), 0.0);

    app.set_scroll_y(500.0);
    assert_eq!(app.scroll_y(), 0.0);

    app.scroll_to_y(300.0);
    assert_eq!(app.scroll_y(), 0.0);
}

#[test]
fn test_window_vscroll_true_allows_scrolling_in_viewer() {
    let input = r#"
    \Window(vscroll: true)

    \Rect(x: 0, y: 0, width: 400px, height: 2000px, color: #112233)
    "#;
    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled = compile_document_with_registry(
        &doc,
        800.0,
        600.0,
        std::path::Path::new("."),
        &FsResolver,
        &registry,
    )
    .expect("compile ok");

    let mut app = ViewerApp::new_with_compiled(
        compiled,
        ViewerConfig {
            width: 800,
            height: 600,
            show_nav_bar: false,
            ..Default::default()
        },
    );

    assert!(app.is_vscroll_enabled());
    assert_eq!(app.scroll_y(), 0.0);

    // Scrolling down by 100
    app.dispatch_scroll(0.0, -100.0);
    assert_eq!(app.scroll_y(), 100.0);

    app.set_scroll_y(300.0);
    assert_eq!(app.scroll_y(), 300.0);
}

#[test]
fn test_window_hscroll_disables_scrolling_in_viewer() {
    let input = r#"
    \Window(hscroll: false)

    \Rect(x: 0, y: 0, width: 2500px, height: 400px, color: #112233)
    "#;
    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled = compile_document_with_registry(
        &doc,
        800.0,
        600.0,
        std::path::Path::new("."),
        &FsResolver,
        &registry,
    )
    .expect("compile ok");

    let mut app = ViewerApp::new_with_compiled(
        compiled,
        ViewerConfig {
            width: 800,
            height: 600,
            show_nav_bar: false,
            ..Default::default()
        },
    );

    assert!(!app.is_hscroll_enabled());
    assert_eq!(app.scroll_x(), 0.0);
    assert!(!app.is_dragging_h_scrollbar());

    // Attempting to scroll horizontally must have no effect:
    app.dispatch_scroll(-100.0, 0.0);
    assert_eq!(app.scroll_x(), 0.0);

    app.set_scroll_x(500.0);
    assert_eq!(app.scroll_x(), 0.0);

    app.scroll_to_x(300.0);
    assert_eq!(app.scroll_x(), 0.0);
}

#[test]
fn test_window_hscroll_true_allows_scrolling_in_viewer() {
    let input = r#"
    \Window(hscroll: true)

    \Rect(x: 0, y: 0, width: 2000px, height: 400px, color: #112233)
    "#;
    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled = compile_document_with_registry(
        &doc,
        800.0,
        600.0,
        std::path::Path::new("."),
        &FsResolver,
        &registry,
    )
    .expect("compile ok");

    let mut app = ViewerApp::new_with_compiled(
        compiled,
        ViewerConfig {
            width: 800,
            height: 600,
            show_nav_bar: false,
            ..Default::default()
        },
    );

    assert!(app.is_hscroll_enabled());
    assert_eq!(app.scroll_x(), 0.0);
    assert!(!app.is_dragging_h_scrollbar());

    // Content is 2000, viewport is 800 -> max_scroll_x is 1200
    assert_eq!(app.max_scroll_x(800.0), 1200.0);

    // Scroll right by 150
    app.dispatch_scroll(-150.0, 0.0);
    assert_eq!(app.scroll_x(), 150.0);

    app.set_scroll_x(500.0);
    assert_eq!(app.scroll_x(), 500.0);

    app.scroll_to_x(800.0);
    assert_eq!(app.scroll_x(), 800.0);

    // Clamps to max_scroll_x
    app.scroll_to_x(5000.0);
    assert_eq!(app.scroll_x(), 1200.0);

    // Clamps to 0
    app.scroll_to_x(-500.0);
    assert_eq!(app.scroll_x(), 0.0);
}

#[test]
fn test_window_both_vscroll_and_hscroll_supported() {
    let input = r#"
    \Window(vscroll: true, hscroll: true)

    \Rect(x: 0, y: 0, width: 2000px, height: 3000px, color: #112233)
    "#;
    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled = compile_document_with_registry(
        &doc,
        800.0,
        600.0,
        std::path::Path::new("."),
        &FsResolver,
        &registry,
    )
    .expect("compile ok");

    let mut app = ViewerApp::new_with_compiled(
        compiled,
        ViewerConfig {
            width: 800,
            height: 600,
            show_nav_bar: false,
            ..Default::default()
        },
    );

    assert!(app.is_vscroll_enabled());
    assert!(app.is_hscroll_enabled());

    app.set_scroll_offset(300.0, 500.0);
    assert_eq!(app.scroll_offset(), (300.0, 500.0));

    assert_eq!(app.max_scroll_x(800.0), 1200.0);
    assert_eq!(app.max_scroll_y(600.0), 2400.0);
}

#[test]
fn test_window_min_width_and_min_height_defaults_and_clamping() {
    // 1. Default min_width and min_height are 0px
    let default_input = r#"
    \Rect(x: 0, y: 0, width: window.min_width + 10px, height: window.min_height + 20px, color: #000)
    "#;
    let default_doc = parse(default_input).expect("parse ok");
    let default_layout = evaluate_document_with_window(&default_doc, 500.0, 400.0).expect("eval ok");
    assert_eq!(
        default_layout.values.get(&VarId::new(NodeId::WINDOW, "min_width")),
        Some(&Value::Distance(0.0))
    );
    assert_eq!(
        default_layout.values.get(&VarId::new(NodeId::WINDOW, "min_height")),
        Some(&Value::Distance(0.0))
    );
    assert_eq!(default_layout.nodes[0].rect.width, 10.0);
    assert_eq!(default_layout.nodes[0].rect.height, 20.0);

    // 2. Clamps when viewport is smaller than declared floor
    let input = r#"
    \Window(min_width: 480px, min_height: 360px)

    \Rect(x: 0, y: 0, width: window.width, height: window.height, color: #3b82f6)
    "#;
    let doc = parse(input).expect("parse ok");

    let small_layout = evaluate_document_with_window(&doc, 300.0, 200.0).expect("eval small ok");
    assert_eq!(
        small_layout.values.get(&VarId::new(NodeId::WINDOW, "width")),
        Some(&Value::Distance(480.0))
    );
    assert_eq!(
        small_layout.values.get(&VarId::new(NodeId::WINDOW, "right")),
        Some(&Value::Distance(480.0))
    );
    assert_eq!(
        small_layout.values.get(&VarId::new(NodeId::WINDOW, "height")),
        Some(&Value::Distance(360.0))
    );
    assert_eq!(
        small_layout.values.get(&VarId::new(NodeId::WINDOW, "bottom")),
        Some(&Value::Distance(360.0))
    );
    assert_eq!(small_layout.nodes[0].rect.width, 480.0);
    assert_eq!(small_layout.nodes[0].rect.height, 360.0);

    // 3. Passes through normally when viewport exceeds declared floor
    let large_layout = evaluate_document_with_window(&doc, 800.0, 600.0).expect("eval large ok");
    assert_eq!(large_layout.nodes[0].rect.width, 800.0);
    assert_eq!(large_layout.nodes[0].rect.height, 600.0);
}

#[test]
fn test_window_min_dimensions_clamp_across_resize_window() {
    let input = r#"
    \Window(min_width: 400px, min_height: 300px)

    \Rect(x: 0, y: 0, width: window.width, height: window.height, color: #10b981)
    "#;
    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let mut compiled = compile_document_with_registry(
        &doc,
        800.0,
        600.0,
        std::path::Path::new("."),
        &FsResolver,
        &registry,
    )
    .expect("compile ok");

    assert_eq!(compiled.window_min_width(), 400.0);
    assert_eq!(compiled.window_min_height(), 300.0);
    assert_eq!(compiled.layout().nodes[0].rect.width, 800.0);
    assert_eq!(compiled.layout().nodes[0].rect.height, 600.0);

    // Shrink below floor -> clamps to 400x300
    compiled.resize_window(250.0, 180.0).expect("resize small ok");
    assert_eq!(compiled.layout().nodes[0].rect.width, 400.0);
    assert_eq!(compiled.layout().nodes[0].rect.height, 300.0);
    assert_eq!(
        compiled.layout().values.get(&VarId::new(NodeId::WINDOW, "right")),
        Some(&Value::Distance(400.0))
    );
    assert_eq!(
        compiled.layout().values.get(&VarId::new(NodeId::WINDOW, "bottom")),
        Some(&Value::Distance(300.0))
    );

    // Expand above floor -> grows to 920x710
    compiled.resize_window(920.0, 710.0).expect("resize large ok");
    assert_eq!(compiled.layout().nodes[0].rect.width, 920.0);
    assert_eq!(compiled.layout().nodes[0].rect.height, 710.0);
}

#[test]
fn test_window_min_dimensions_physical_units_and_validation() {
    // Physical units respect window.dpi
    let phys_input = r#"
    \Window(min_width: 4in, dpi: 96.0)
    \Rect(x: 0, y: 0, width: window.width, height: 100px, color: #000)
    "#;
    let phys_doc = parse(phys_input).expect("parse ok");
    let phys_layout = evaluate_document_with_window(&phys_doc, 200.0, 200.0).expect("eval ok");
    assert_eq!(phys_layout.nodes[0].rect.width, 384.0); // 4 * 96

    // Negative min_width is rejected
    let neg_input = r#"
    \Window(min_width: -50px)
    \Rect(x: 0, y: 0, width: 100px, height: 100px, color: #000)
    "#;
    let neg_doc = parse(neg_input).expect("parse ok");
    let neg_err = evaluate_document_with_window(&neg_doc, 800.0, 600.0).unwrap_err();
    match neg_err {
        CompileError::Custom { message, .. } => {
            assert!(
                message.contains("non-negative"),
                "expected non-negative error, got: {message}"
            );
        }
        other => panic!("expected Custom error for negative min_width, got: {other:?}"),
    }

    // Self-referential min_width: window.width triggers cycle error
    let cyc_input = r#"
    \Window(min_width: window.width)
    \Rect(x: 0, y: 0, width: 100px, height: 100px, color: #000)
    "#;
    let cyc_doc = parse(cyc_input).expect("parse ok");
    let cyc_err = evaluate_document_with_window(&cyc_doc, 800.0, 600.0).unwrap_err();
    assert!(
        matches!(cyc_err, CompileError::CyclicDependency { .. }),
        "expected CyclicDependency, got: {cyc_err:?}"
    );
}

#[test]
fn test_window_min_dimensions_force_scrolling_when_viewport_below_floor() {
    let input = r#"
    \Window(min_width: 600px, min_height: 500px, hscroll: false, vscroll: false)

    \Rect(x: 0, y: 0, width: window.width, height: window.height, color: #112233)
    "#;
    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();

    // Viewport 400x300 is smaller than 600x500 floor -> forced scrolling activates!
    let compiled_small = compile_document_with_registry(
        &doc,
        400.0,
        300.0,
        std::path::Path::new("."),
        &FsResolver,
        &registry,
    )
    .expect("compile small ok");

    let mut app_small = ViewerApp::new_with_compiled(
        compiled_small,
        ViewerConfig {
            width: 400,
            height: 300,
            show_nav_bar: false,
            ..Default::default()
        },
    );

    assert!(!app_small.is_hscroll_enabled());
    assert!(!app_small.is_vscroll_enabled());
    assert!(app_small.is_hscroll_active());
    assert!(app_small.is_vscroll_active());
    assert_eq!(app_small.max_scroll_x(400.0), 200.0);
    assert_eq!(app_small.max_scroll_y(300.0), 200.0);

    app_small.dispatch_scroll(-80.0, -50.0);
    assert_eq!(app_small.scroll_x(), 80.0);
    assert_eq!(app_small.scroll_y(), 50.0);

    app_small.set_scroll_x(150.0);
    app_small.set_scroll_y(120.0);
    assert_eq!(app_small.scroll_x(), 150.0);
    assert_eq!(app_small.scroll_y(), 120.0);

    // Viewport 800x700 is above 600x500 floor -> scrolling remains disabled
    let compiled_large = compile_document_with_registry(
        &doc,
        800.0,
        700.0,
        std::path::Path::new("."),
        &FsResolver,
        &registry,
    )
    .expect("compile large ok");

    let mut app_large = ViewerApp::new_with_compiled(
        compiled_large,
        ViewerConfig {
            width: 800,
            height: 700,
            show_nav_bar: false,
            ..Default::default()
        },
    );

    assert!(!app_large.is_hscroll_active());
    assert!(!app_large.is_vscroll_active());
    app_large.dispatch_scroll(-80.0, -50.0);
    assert_eq!(app_large.scroll_x(), 0.0);
    assert_eq!(app_large.scroll_y(), 0.0);
}

#[test]
fn test_window_os_min_inner_size_hinting() {
    let registry = ComponentRegistry::standard();

    // 1. Both scroll flags false -> hints both min_width and min_height
    let input_both = r#"
    \Window(min_width: 480px, min_height: 360px, hscroll: false, vscroll: false)
    \Rect(x: 0, y: 0, width: window.width, height: window.height, color: #000)
    "#;
    let doc_both = parse(input_both).expect("parse ok");
    let compiled_both = compile_document_with_registry(
        &doc_both,
        800.0,
        600.0,
        std::path::Path::new("."),
        &FsResolver,
        &registry,
    )
    .expect("compile ok");
    let app_no_nav = ViewerApp::new_with_compiled(
        compiled_both,
        ViewerConfig {
            width: 800,
            height: 600,
            show_nav_bar: false,
            ..Default::default()
        },
    );
    assert_eq!(app_no_nav.os_min_inner_size(), Some((480.0, 360.0)));

    // With nav bar visible, min_height includes nav bar height
    let compiled_nav = compile_document_with_registry(
        &doc_both,
        800.0,
        600.0,
        std::path::Path::new("."),
        &FsResolver,
        &registry,
    )
    .expect("compile ok");
    let app_with_nav = ViewerApp::new_with_compiled(
        compiled_nav,
        ViewerConfig {
            width: 800,
            height: 600,
            show_nav_bar: true,
            ..Default::default()
        },
    );
    let expected_h = 360.0 + app_with_nav.nav_bar_height();
    assert_eq!(app_with_nav.os_min_inner_size(), Some((480.0, expected_h)));

    // 2. Only hscroll disabled -> hints min_width only
    let input_h_only = r#"
    \Window(min_width: 480px, min_height: 360px, hscroll: false, vscroll: true)
    \Rect(x: 0, y: 0, width: window.width, height: window.height, color: #000)
    "#;
    let doc_h_only = parse(input_h_only).expect("parse ok");
    let compiled_h_only = compile_document_with_registry(
        &doc_h_only,
        800.0,
        600.0,
        std::path::Path::new("."),
        &FsResolver,
        &registry,
    )
    .expect("compile ok");
    let app_h_only = ViewerApp::new_with_compiled(
        compiled_h_only,
        ViewerConfig {
            width: 800,
            height: 600,
            show_nav_bar: false,
            ..Default::default()
        },
    );
    assert_eq!(app_h_only.os_min_inner_size(), Some((480.0, 1.0)));

    // 3. Both scroll flags true (default) -> no OS window lock, user can shrink and scroll
    let input_scroll = r#"
    \Window(min_width: 480px, min_height: 360px)
    \Rect(x: 0, y: 0, width: window.width, height: window.height, color: #000)
    "#;
    let doc_scroll = parse(input_scroll).expect("parse ok");
    let compiled_scroll = compile_document_with_registry(
        &doc_scroll,
        800.0,
        600.0,
        std::path::Path::new("."),
        &FsResolver,
        &registry,
    )
    .expect("compile ok");
    let app_scroll = ViewerApp::new_with_compiled(
        compiled_scroll,
        ViewerConfig {
            width: 800,
            height: 600,
            show_nav_bar: false,
            ..Default::default()
        },
    );
    assert_eq!(app_scroll.os_min_inner_size(), None);
}

#[test]
fn test_viewer_content_bounds_ignore_inactive_structural_match_branches() {
    let input = r#"
    \Window(min_width: 400px, min_height: 400px)

    \match {
        window.width < 700px => \Rect(x: 0px, y: 0px, width: 350px, height: 1800px, color: #ff0000),
        _ => \Rect(x: 0px, y: 0px, width: 900px, height: 500px, color: #00ff00),
    }
    "#;
    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled = compile_document_with_registry(
        &doc,
        1000.0,
        600.0,
        std::path::Path::new("."),
        &FsResolver,
        &registry,
    )
    .expect("compile ok");

    let mut app = ViewerApp::new_with_compiled(
        compiled,
        ViewerConfig {
            width: 1000,
            height: 600,
            show_nav_bar: false,
            ..Default::default()
        },
    );

    // Wide layout: 900x500 -> fits in 1000x600 viewport (no scroll)
    assert_eq!(app.content_width(), 900.0);
    assert_eq!(app.content_height(), 500.0);
    assert_eq!(app.max_scroll_y(600.0), 0.0);

    // Shrink into narrow layout: 350x1800 -> scrollable vertically
    app.compiled_mut()
        .expect("compiled doc")
        .resize_window(500.0, 600.0)
        .expect("resize narrow");
    assert_eq!(app.content_width(), 350.0);
    assert_eq!(app.content_height(), 1800.0);
    assert_eq!(app.max_scroll_y(600.0), 1200.0);

    // Scroll down while narrow
    app.set_scroll_y(900.0);
    assert_eq!(app.scroll_y(), 900.0);

    // Widen back to 1000x600: stale 1800px height from inactive narrow branch must NOT persist
    app.compiled_mut()
        .expect("compiled doc")
        .resize_window(1000.0, 600.0)
        .expect("resize wide");
    app.clamp_scroll();
    assert_eq!(app.content_width(), 900.0);
    assert_eq!(app.content_height(), 500.0);
    assert_eq!(app.max_scroll_y(600.0), 0.0);
    assert_eq!(app.scroll_y(), 0.0);
}

#[test]
fn test_window_scroll_ports_anchor_overlay_without_feedback_loop() {
    let input = r#"
    \Window(min_width: 400px, min_height: 400px)

    \match {
        window.width < 700px => \Rect(x: 0px, y: 0px, width: 380px, height: 1800px, color: #dddddd),
        _ => \Rect(x: 0px, y: 0px, width: 900px, height: 900px, color: #eeeeee),
    }

    // Bottom-right floating overlay anchored via window.scroll_x / window.scroll_y
    \Rect(
        id: "float_bar",
        x: window.scroll_x + window.width - 200px,
        y: window.scroll_y + window.height - 48px,
        width: 200px,
        height: 48px,
        color: #ffffff,
        z: 50
    )
    "#;
    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled = compile_document_with_registry(
        &doc,
        1000.0,
        600.0,
        std::path::Path::new("."),
        &FsResolver,
        &registry,
    )
    .expect("compile ok");

    let mut app = ViewerApp::new_with_compiled(
        compiled,
        ViewerConfig {
            width: 1000,
            height: 600,
            show_nav_bar: false,
            ..Default::default()
        },
    );

    let find_float = |app: &ViewerApp| {
        app.layout()
            .nodes
            .iter()
            .find(|n| {
                n.properties.get("id") == Some(&Value::String("float_bar".to_string()))
            })
            .cloned()
            .expect("float_bar present")
    };

    // Initially at scroll (0, 0): overlay sits at y = 600 - 48 = 552, marked scroll-dependent
    let bar = find_float(&app);
    assert!(bar.scroll_x_dependent);
    assert!(bar.scroll_y_dependent);
    assert_eq!(bar.rect.x, 800.0);
    assert_eq!(bar.rect.y, 552.0);
    assert_eq!(app.content_height(), 900.0);
    assert_eq!(app.max_scroll_y(600.0), 300.0);

    // Scroll down 200px: overlay follows window.scroll_y, content_height stays 900px
    app.set_scroll_y(200.0);
    let bar = find_float(&app);
    assert_eq!(bar.rect.y, 752.0);
    assert_eq!(app.content_height(), 900.0);
    assert_eq!(app.max_scroll_y(600.0), 300.0);

    // Shrink to narrow tall branch (1800px) and scroll down to 1000px
    app.compiled_mut()
        .expect("compiled")
        .resize_window(500.0, 600.0)
        .expect("resize narrow");
    app.clamp_scroll();
    app.set_scroll_y(1000.0);
    let bar = find_float(&app);
    assert_eq!(bar.rect.y, 1552.0);
    assert_eq!(app.content_height(), 1800.0);

    // Widen back to 1000x600 (900px tall): scroll_y must clamp cleanly to 300px (no stuck scroll!)
    app.compiled_mut()
        .expect("compiled")
        .resize_window(1000.0, 600.0)
        .expect("resize wide");
    app.clamp_scroll();
    assert_eq!(app.content_height(), 900.0);
    assert_eq!(app.scroll_y(), 300.0);
    let bar = find_float(&app);
    assert_eq!(bar.rect.x, 800.0);
    assert_eq!(bar.rect.y, 852.0); // 300 + 600 - 48
}
