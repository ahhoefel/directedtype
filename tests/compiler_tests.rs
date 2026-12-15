use directedtype::ast::*;
use directedtype::compiler::error::CompileError;
use directedtype::compiler::{compile_to_graph, VarId};
use directedtype::parse;
use directedtype::span::Span;
use directedtype::Value;
use pretty_assertions::assert_eq;

#[test]
fn test_undefined_component_error() {
    let input = r#"
    \PadOut(padding_y: 30px) {
        \Text(size: 16px) { Hello }
    }
    "#;
    let doc = parse(input).expect("Failed to parse");
    let err = compile_to_graph(&doc).expect_err("Undefined component should fail");
    match err {
        CompileError::UndefinedComponent { name, .. } => {
            assert_eq!(name, "PadOut");
        }
        other => panic!("Expected UndefinedComponent, got {:?}", other),
    }
}

#[test]
fn test_expand_flow_recurrence_and_graph() {
    let input = r#"
    \Component Header(x: Distance = 0, y: Distance = 0, size: Distance = 32px, width: Distance = 100px) {
      \alias height = size;
    }
    \Component Paragraph(x: Distance = 0, y: Distance = 0, width: Distance = 100px, height: Distance = 20px) {}
    \Component Flow(x: Distance = 0, y: Distance = 0, gap: Distance = 16px) {
      \Children(
        x: left,
        y: prev ? prev.bottom + gap : top
      )
    }

    \Flow(gap: 24px) {
      \Header(size: 32px) { Welcome to DAG-UI }
      \Paragraph { This layout is mathematically provable. }
    }
    "#;

    let doc = parse(input).expect("Failed to parse document");
    let (expanded, graph) = compile_to_graph(&doc).expect("Failed to compile to graph");

    // We have 3 expanded nodes:
    // Node 0: \Flow container
    // Node 1: \Header
    // Node 2: \Paragraph
    assert_eq!(expanded.roots.len(), 1);
    let flow_id = expanded.roots[0];
    assert_eq!(flow_id.0, 0);

    let flow_node = expanded.get_node(flow_id).unwrap();
    assert_eq!(flow_node.name, "Flow");
    assert_eq!(flow_node.children.len(), 2);

    let header_id = flow_node.children[0];
    let para_id = flow_node.children[1];
    assert_eq!(header_id.0, 1);
    assert_eq!(para_id.0, 2);

    let header_node = expanded.get_node(header_id).unwrap();
    assert_eq!(header_node.name, "Header");
    assert_eq!(header_node.parent, Some(flow_id));
    assert_eq!(header_node.prev_sibling, None);

    let para_node = expanded.get_node(para_id).unwrap();
    assert_eq!(para_node.name, "Paragraph");
    assert_eq!(para_node.parent, Some(flow_id));
    assert_eq!(para_node.prev_sibling, Some(header_id));

    // 1. Verify Header (Child 0) Base-Case Expansion:
    // x: left -> __node_0.left
    match header_node.ports.get("x").unwrap() {
        Expr::MemberAccess(m) => {
            assert_eq!(m.member.as_str(), "left");
            match m.target.as_ref() {
                Expr::Ident(id) => assert_eq!(id.as_str(), "__node_0"),
                _ => panic!("Expected target ident"),
            }
        }
        _ => panic!("Expected MemberAccess for Header.x"),
    }

    // y: top -> __node_0.top (since prev is None, base case was chosen)
    match header_node.ports.get("y").unwrap() {
        Expr::MemberAccess(m) => {
            assert_eq!(m.member.as_str(), "top");
            match m.target.as_ref() {
                Expr::Ident(id) => assert_eq!(id.as_str(), "__node_0"),
                _ => panic!("Expected target ident"),
            }
        }
        _ => panic!("Expected MemberAccess for Header.y"),
    }

    // 2. Verify Paragraph (Child 1) Recurrence Step Expansion:
    // x: left -> __node_0.left
    // y: prev.bottom + gap -> __node_1.bottom + __node_0.gap
    let para_y = para_node.ports.get("y").unwrap();
    match para_y {
        Expr::Binary(bin) => {
            assert_eq!(bin.op, BinaryOp::Add);
            // Right is __node_0.gap
            match bin.right.as_ref() {
                Expr::MemberAccess(m) => {
                    assert_eq!(m.member.as_str(), "gap");
                    match m.target.as_ref() {
                        Expr::Ident(id) => assert_eq!(id.as_str(), "__node_0"),
                        _ => panic!("Expected target __node_0"),
                    }
                }
                _ => panic!("Expected gap member access"),
            }
            // Left is __node_1.bottom
            match bin.left.as_ref() {
                Expr::MemberAccess(m) => {
                    assert_eq!(m.member.as_str(), "bottom");
                    match m.target.as_ref() {
                        Expr::Ident(id) => assert_eq!(id.as_str(), "__node_1"),
                        _ => panic!("Expected target __node_1"),
                    }
                }
                _ => panic!("Expected member access for bottom"),
            }
        }
        _ => panic!("Expected Binary expression for Paragraph.y"),
    }

    // 3. Verify Graph Dependencies:
    let var_flow_gap = VarId::new(flow_id, "gap");
    let var_flow_left = VarId::new(flow_id, "left");
    let var_flow_top = VarId::new(flow_id, "top");
    let var_header_x = VarId::new(header_id, "x");
    let var_header_y = VarId::new(header_id, "y");
    let var_header_bottom = VarId::new(header_id, "bottom");
    let var_header_h = VarId::new(header_id, "height");
    let var_para_x = VarId::new(para_id, "x");
    let var_para_y = VarId::new(para_id, "y");

    // Header.x depends on Flow.left
    assert_eq!(graph.upstream_of(&var_header_x).unwrap(), &[var_flow_left.clone()]);
    // Header.y depends on Flow.top
    assert_eq!(graph.upstream_of(&var_header_y).unwrap(), &[var_flow_top.clone()]);

    // Paragraph.x depends on Flow.left
    assert_eq!(graph.upstream_of(&var_para_x).unwrap(), &[var_flow_left.clone()]);

    // Paragraph.y depends on Flow.gap and Header.bottom
    let para_y_upstream = graph.upstream_of(&var_para_y).unwrap();
    assert!(para_y_upstream.contains(&var_flow_gap));
    assert!(para_y_upstream.contains(&var_header_bottom));

    // Header.bottom depends on Header.y and Header.height
    let header_bottom_upstream = graph.upstream_of(&var_header_bottom).unwrap();
    assert!(header_bottom_upstream.contains(&var_header_y));
    assert!(header_bottom_upstream.contains(&var_header_h));

    // Downstream check: Flow.gap must have Paragraph.y in its downstream list!
    let flow_gap_downstream = graph.downstream_of(&var_flow_gap).unwrap();
    assert!(flow_gap_downstream.contains(&var_para_y));
}

#[test]
fn test_precedence_explicit_overrides_ambient() {
    let input = r#"
    \Component Paragraph(x: Distance = 0, y: Distance = 0, width: Distance = 100px, height: Distance = 20px) {}
    \Component Flow(x: Distance = 0, gap: Distance = 16px) {
      \Children(
        x: left
      )
    }

    \Flow {
      \Paragraph(x: 100px) { Explicit Position }
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let (expanded, _) = compile_to_graph(&doc).expect("Failed to compile");

    let para_id = expanded.nodes[0].children[0];
    let para = expanded.get_node(para_id).unwrap();

    // The explicit x: 100px should override ambient x: parent.left
    match para.ports.get("x").unwrap() {
        Expr::Literal(Literal::Distance(n, DistanceUnit::Px, _)) => assert_eq!(*n, 100.0),
        other => panic!("Expected Literal 100px for x, got {:?}", other),
    }
}

#[test]
fn test_expand_shaded_box_intrinsic_children_width() {
    let input = r#"
    \Component Button(x: Distance = 0, y: Distance = 0, width: Distance, height: Distance = 40px) {}
    \Component ShadedBox(x: Distance = 0, y: Distance = 0, height: Distance = 0, bg_color: Color, width: Distance = max(children.width) + 32px) {
      \Rect(
        x: x,
        y: y,
        width: width,
        height: height,
        color: bg_color
      )
      \Children(
        x: x + 16px,
        y: y + 16px
      )
    }

    \ShadedBox(bg_color: #333333) {
      \Button(width: 120px) { Cancel }
      \Button(width: 250px) { Confirm }
    }
    "#;

    let doc = parse(input).expect("Failed to parse ShadedBox");
    let (expanded, graph) = compile_to_graph(&doc).expect("Failed to compile");

    let box_id = expanded.roots[0];
    let box_node = expanded.get_node(box_id).unwrap();

    // Children of ShadedBox should be the 1 rect (declared first) and 2 buttons
    // Rect: Node 1
    // Button 1: Node 2
    // Button 2: Node 3
    assert_eq!(box_node.children.len(), 3);
    let rect_id = box_node.children[0];
    let btn1_id = box_node.children[1];
    let btn2_id = box_node.children[2];

    assert_eq!(expanded.get_node(rect_id).unwrap().name, "Rect");
    assert_eq!(expanded.get_node(btn1_id).unwrap().name, "Button");
    assert_eq!(expanded.get_node(btn2_id).unwrap().name, "Button");

    // ShadedBox width should be max(__node_1.width, __node_2.width) + 32px
    let box_width = box_node.ports.get("width").unwrap();
    match box_width {
        Expr::Binary(bin) => {
            assert_eq!(bin.op, BinaryOp::Add);
            match bin.left.as_ref() {
                Expr::Call(call) => {
                    assert_eq!(call.callee.as_str(), "max");
                    assert_eq!(call.args.len(), 2);
                }
                _ => panic!("Expected Call to max"),
            }
        }
        _ => panic!("Expected Binary expression for ShadedBox width"),
    }

    // Graph checks:
    let var_box_width = VarId::new(box_id, "width");
    let var_btn1_width = VarId::new(btn1_id, "width");
    let var_btn2_width = VarId::new(btn2_id, "width");
    let var_rect_width = VarId::new(rect_id, "width");

    // ShadedBox.width depends on Button 1 width and Button 2 width
    let box_w_upstream = graph.upstream_of(&var_box_width).unwrap();
    assert!(box_w_upstream.contains(&var_btn1_width));
    assert!(box_w_upstream.contains(&var_btn2_width));

    // Rect.width depends on ShadedBox.width
    let rect_w_upstream = graph.upstream_of(&var_rect_width).unwrap();
    assert!(rect_w_upstream.contains(&var_box_width));
}

#[test]
fn test_text_wrapping_default_height() {
    let input = r#"
    \Text(x: 0, y: 0, width: 200px, font: \Font(size: 16px)) { This is a long sentence for text wrapping test. }
    "#;

    let doc = parse(input).expect("Failed to parse Text");
    let (expanded, graph) = compile_to_graph(&doc).expect("Failed to compile");

    let text_node = expanded.get_node(expanded.roots[0]).unwrap();
    assert!(text_node.ports.contains_key("height"));

    let var_w = VarId::new(text_node.id, "width");
    let var_h = VarId::new(text_node.id, "height");

    // height depends on width
    let h_upstream = graph.upstream_of(&var_h).unwrap();
    assert!(h_upstream.contains(&var_w));

    let w_downstream = graph.downstream_of(&var_w).unwrap();
    assert!(w_downstream.contains(&var_h));
}

#[test]
fn test_topological_sort_acyclic() {
    let input = r#"
    \Component Header(x: Distance = 0, y: Distance = 0, size: Distance = 32px, width: Distance = 100px) {
      \alias height = size;
    }
    \Component Paragraph(x: Distance = 0, y: Distance = 0, width: Distance = 100px, height: Distance = 20px) {}
    \Component Flow(x: Distance = 0, y: Distance = 0, gap: Distance = 16px) {
      \Children(
        x: left,
        y: prev ? prev.bottom + gap : top
      )
    }

    \Flow(gap: 24px) {
      \Header(size: 32px) { Welcome to DAG-UI }
      \Paragraph { This layout is mathematically provable. }
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let (_, graph, schedule) = directedtype::compiler::compile_and_sort(&doc)
        .expect("Topological sort should succeed for acyclic graph");

    // Total variables scheduled must equal total variables in graph
    assert_eq!(schedule.len(), graph.len());

    // Map each variable to its index in the topological execution order
    let mut order_map = std::collections::HashMap::new();
    for (idx, var_id) in schedule.order.iter().enumerate() {
        order_map.insert(var_id.clone(), idx);
    }

    // Mathematical verification: For EVERY variable in the schedule,
    // all of its upstream dependencies MUST appear strictly BEFORE it!
    for var_id in &schedule.order {
        let var_idx = order_map[var_id];
        if let Some(upstream_deps) = graph.upstream_of(var_id) {
            for dep in upstream_deps {
                let dep_idx = order_map[dep];
                assert!(
                    dep_idx < var_idx,
                    "Variable {var_id} at index {var_idx} scheduled before its dependency {dep} at index {dep_idx}!"
                );
            }
        }
    }
}

#[test]
fn test_cycle_detection_fit_content_paradox() {
    // The "fit-content paradox" from SPEC.md and PDF:
    // Container width depends on child width, while child width depends on container width.
    let input = r#"
    \Component Button(width: Distance) {}
    \Component ParadoxBox(width: Distance = max(children.width)) {
      \Children(
        width: width
      )
    }

    \ParadoxBox {
      \Button { Click Me }
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let err = directedtype::compiler::compile_and_sort(&doc)
        .expect_err("Expected cyclic dependency error for fit-content paradox");

    match &err {
        directedtype::compiler::CompileError::CyclicDependency { cycle, .. } => {
            assert!(
                cycle.len() >= 2,
                "Cycle must contain at least 2 nodes, got: {:?}",
                cycle
            );
            // Cycle starts and ends on the same variable
            assert_eq!(cycle.first(), cycle.last());

            let err_msg = err.to_string();
            assert!(
                err_msg.contains("Cyclic dependency detected in layout graph:\n     "),
                "Error message should mention cyclic dependency with 5-space indent on first line: {}",
                err_msg
            );
            assert!(
                err_msg.contains("ParadoxBox#0.width (9:5)"),
                "Error message should include ParadoxBox#0.width and source position: {}",
                err_msg
            );
            assert!(
                err_msg.contains("  -> Button#1.width (10:7)"),
                "Error message should include Button#1.width and source position on indented line: {}",
                err_msg
            );
        }
        other => panic!("Expected CyclicDependency error, got: {:?}", other),
    }
}

#[test]
fn test_cycle_detection_with_file_name() {
    use directedtype::parser::parse_document_with_file;
    use std::path::Path;

    let src = "\
\\Component Button(width: Distance) {}
\\Component ParadoxBox(width: Distance = max(children.width)) {
  \\Children(width: width)
}
\\ParadoxBox {
  \\Button { Click Me }
}";

    let doc = parse_document_with_file(src, Path::new("docs/tutorial/intro.dt.md")).unwrap();
    let err = directedtype::compiler::compile_and_sort(&doc)
        .expect_err("Expected cyclic dependency error");
    let err_msg = err.to_string();

    assert!(
        err_msg.contains("Cyclic dependency detected in layout graph:\n     "),
        "First line of cycle should be indented by 5 spaces: {}",
        err_msg
    );
    assert!(
        err_msg.contains("ParadoxBox#0.width (intro.dt.md:5:1)"),
        "Cycle node should format as Type#id.port (file:line:col): {}",
        err_msg
    );
    assert!(
        err_msg.contains("  -> Button#1.width (intro.dt.md:6:3)"),
        "Subsequent cycle line should align with '  -> ' and include (file:line:col): {}",
        err_msg
    );
}

#[test]
fn test_cycle_detection_dom_application_logic_without_line_numbers() {
    use directedtype::dom::Dom;

    let mut dom = Dom::from_source(
        r#"
        \Component Button(width: Distance) {}
        \Component ParadoxBox(width: Distance = max(children.width)) {
          \Children(width: width)
        }
        "#,
    )
    .unwrap();
    let box_a = dom.create_element("ParadoxBox", Vec::new());
    let btn_b = dom.create_element("Button", Vec::new());
    dom.append_root(box_a).unwrap();
    dom.append_child(box_a, btn_b).unwrap();

    let err = dom
        .commit()
        .expect_err("Expected cyclic dependency error from programmatic DOM");
    let err_msg = err.to_string();

    assert!(
        err_msg.contains("ParadoxBox#0.width\n"),
        "Programmatic DOM nodes should include Type#id.port without line numbers: {}",
        err_msg
    );
    assert!(
        err_msg.contains("  -> Button#1.width\n"),
        "Programmatic DOM nodes should include Type#id.port on indented line: {}",
        err_msg
    );
    assert!(
        !err_msg.contains('('),
        "Programmatic DOM nodes without spans should not report location parentheses: {}",
        err_msg
    );
}

#[test]
fn test_multi_node_cycle_detection() {
    let mut graph = directedtype::compiler::VariableGraph::new();

    let node_a = directedtype::compiler::NodeId(0);
    let node_b = directedtype::compiler::NodeId(1);
    let node_c = directedtype::compiler::NodeId(2);

    let var_a = directedtype::compiler::VarId::new(node_a, "x");
    let var_b = directedtype::compiler::VarId::new(node_b, "x");
    let var_c = directedtype::compiler::VarId::new(node_c, "x");

    // A.x depends on C.x
    let eq_a = Expr::MemberAccess(MemberAccessExpr {
        target: std::sync::Arc::new(Expr::Ident(Ident::new("__node_2", Span::default()))),
        member: Ident::new("x", Span::default()),
        span: Span::default(),
    });
    // B.x depends on A.x
    let eq_b = Expr::MemberAccess(MemberAccessExpr {
        target: std::sync::Arc::new(Expr::Ident(Ident::new("__node_0", Span::default()))),
        member: Ident::new("x", Span::default()),
        span: Span::default(),
    });
    // C.x depends on B.x
    let eq_c = Expr::MemberAccess(MemberAccessExpr {
        target: std::sync::Arc::new(Expr::Ident(Ident::new("__node_1", Span::default()))),
        member: Ident::new("x", Span::default()),
        span: Span::default(),
    });

    graph.add_variable(var_a, eq_a, Span::default());
    graph.add_variable(var_b, eq_b, Span::default());
    graph.add_variable(var_c, eq_c, Span::default());

    let err = directedtype::compiler::sort_graph(&graph)
        .expect_err("3-node cycle must be detected");

    match err {
        directedtype::compiler::CompileError::CyclicDependency { cycle, .. } => {
            assert!(cycle.len() >= 3);
            assert_eq!(cycle.first(), cycle.last());
        }
        other => panic!("Expected CyclicDependency error, got: {:?}", other),
    }
}

#[test]
fn test_end_to_end_flow_math_evaluation() {
    let input = r#"
    \Component Flow(x: Distance = 0, y: Distance = 0, gap: Distance = 16px) {
      \Children(
        x: left,
        y: prev ? prev.bottom + gap : top
      )
    }

    \Flow(gap: 24px) {
      \Text(font: \Font(size: 32px)) { Welcome to DAG-UI }
      \Text(font: \Font(size: 16px)) { This layout is mathematically provable. }
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Failed to evaluate layout");

    let flow = &layout.nodes[0];
    assert_eq!(flow.name, "Flow");
    assert_eq!(flow.rect.x, 0.0);
    assert_eq!(flow.rect.y, 0.0);

    let text_nodes: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Text").collect();
    assert_eq!(text_nodes.len(), 2);

    // Header Text
    let expected_header_h = directedtype::compiler::text::measure_font_metrics(32.0, 400.0, None).cap_height;
    let header = text_nodes[0];
    assert_eq!(header.name, "Text");
    assert_eq!(header.rect.x, 0.0);
    assert_eq!(header.rect.y, 0.0);
    assert_eq!(header.rect.height, expected_header_h);
    assert_eq!(header.text_content.as_deref(), Some("Welcome to DAG-UI"));

    // Paragraph Text
    // Paragraph y = Header.bottom + gap
    let para = text_nodes[1];
    assert_eq!(para.name, "Text");
    assert_eq!(para.rect.x, 0.0);
    assert_eq!(para.rect.y, expected_header_h + 24.0);
    assert_eq!(
        para.text_content.as_deref(),
        Some("This layout is mathematically provable.")
    );
}

#[test]
fn test_end_to_end_shaded_box_bottom_up_evaluation() {
    let input = r#"
    \Component Button(x: Distance = 0, y: Distance = 0, width: Distance, height: Distance = 40px) {}
    \Component ShadedBox(x: Distance = 0, y: Distance = 0, height: Distance = 0, bg_color: Color, width: Distance = max(children.width) + 32px) {
      \Rect(
        x: x,
        y: y,
        width: width,
        height: height,
        color: bg_color
      )
      \Children(
        x: x + 16px,
        y: y + 16px
      )
    }

    \ShadedBox(bg_color: #333333) {
      \Button(width: 120px) { Cancel }
      \Button(width: 250px) { Confirm }
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Failed to evaluate layout");

    // Nodes:
    // 0: ShadedBox
    // 1: Rect (background, declared first)
    // 2: Button 1 (width 120)
    // 3: Button 2 (width 250)
    let shaded_box = &layout.nodes[0];
    let rect = &layout.nodes[1];
    let btn1 = &layout.nodes[2];
    let btn2 = &layout.nodes[3];

    // ShadedBox width = max(120, 250) + 32 = 250 + 32 = 282!
    assert_eq!(shaded_box.rect.width, 282.0);

    // Rect width matches ShadedBox width!
    assert_eq!(rect.rect.width, 282.0);
    assert_eq!(rect.rect.x, 0.0);
    assert_eq!(
        rect.properties.get("color"),
        Some(&directedtype::Value::Color("#333333".to_string()))
    );

    // Buttons are padded by 16px
    assert_eq!(btn1.rect.x, 16.0);
    assert_eq!(btn1.rect.width, 120.0);

    assert_eq!(btn2.rect.x, 16.0);
    assert_eq!(btn2.rect.width, 250.0);
}

#[test]
fn test_painters_algorithm_and_z_ordering() {
    let input = r#"
    \Rect(x: 0, y: 0, width: 100px, height: 100px, z: 0, color: #000)
    \Rect(x: 0, y: 0, width: 100px, height: 100px, z: 0, color: #000)
    \Rect(x: 0, y: 0, width: 100px, height: 100px, z: -10, color: #000)
    \Rect(x: 0, y: 0, width: 100px, height: 100px, z: 100, color: #000)
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Failed to evaluate layout");

    let render_order = layout.render_order();
    assert_eq!(render_order.len(), 4);

    // Node 2 has z: -10 -> rendered first
    assert_eq!(render_order[0].id.0, 2);
    // Node 0 has z: 0 (index 0) -> rendered second
    assert_eq!(render_order[1].id.0, 0);
    // Node 1 has z: 0 (index 1) -> rendered third
    assert_eq!(render_order[2].id.0, 1);
    // Node 3 has z: 100 -> rendered last (on top of everything)
    assert_eq!(render_order[3].id.0, 3);
}

#[test]
fn test_global_window_dimensions_access() {
    let input = r#"
    \Component Container {
        \Children(
            x: 0,
            y: 0,
            width: window.width / 2,
            height: window.height - 100px
        )
    }

    \Container {
        \Rect(color: #3b82f6)
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document_with_window(&doc, 1024.0, 768.0)
        .expect("Layout evaluation should succeed");

    assert_eq!(layout.nodes.len(), 2);
    let rect = &layout.nodes[1];
    assert_eq!(rect.name, "Rect");
    assert_eq!(rect.rect.width, 512.0); // 1024 / 2
    assert_eq!(rect.rect.height, 668.0); // 768 - 100
}

#[test]
fn test_top_level_parent_resolves_to_window() {
    let input = r#"
    \Rect(
        x: parent.left + 50px,
        y: parent.top + 30px,
        width: parent.width - 100px,
        height: parent.height - 60px,
        color: #000
    )
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document_with_window(&doc, 1440.0, 900.0)
        .expect("Layout evaluation should succeed");

    assert_eq!(layout.nodes.len(), 1);
    let rect = &layout.nodes[0];
    assert_eq!(rect.rect.x, 50.0);
    assert_eq!(rect.rect.y, 30.0);
    assert_eq!(rect.rect.width, 1340.0); // 1440 - 100
    assert_eq!(rect.rect.height, 840.0); // 900 - 60
}

#[test]
fn test_responsive_flow_clamped_formula() {
    let input = r#"
    \Component Flow {
        \Children(
            width: min(max(window.width, 400px), 700px)
        )
    }

    \Flow {
        \Text(x: 0, y: 0, font: \Font(size: 16px)) { Responsive DirectedType }
    }
    "#;

    let doc = parse(input).expect("Failed to parse");

    // Case 1: Below minimum 400 -> clamped to 400
    let layout_narrow = directedtype::evaluate_document_with_window(&doc, 300.0, 600.0)
        .expect("Evaluation should succeed");
    assert_eq!(layout_narrow.nodes[1].rect.width, 400.0);

    // Case 2: Intermediate width -> responsive
    let layout_mid = directedtype::evaluate_document_with_window(&doc, 550.0, 600.0)
        .expect("Evaluation should succeed");
    assert_eq!(layout_mid.nodes[1].rect.width, 550.0);

    // Case 3: Above maximum 700 -> clamped to 700
    let layout_wide = directedtype::evaluate_document_with_window(&doc, 1200.0, 600.0)
        .expect("Evaluation should succeed");
    assert_eq!(layout_wide.nodes[1].rect.width, 700.0);
}

#[test]
fn test_parley_text_height_wrapping_multiline() {
    let input = r#"
    \Component Flow(x: Distance = 0, y: Distance = 0, gap: Distance = 24px) {
        \Children(
            x: left,
            y: prev ? prev.bottom + gap : top,
            width: 320px
        )
    }

    \Flow {
        \Text(font: \Font(size: 36px, weight: 700)) {
            DirectedType Native Layout Engine
        }
        \Text(font: \Font(size: 18px)) {
            A pure functional reactive layout engine
        }
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    let text_nodes: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Text").collect();
    assert_eq!(text_nodes.len(), 2);
    let title = text_nodes[0];
    let subtitle = text_nodes[1];

    assert_eq!(title.name, "Text");
    assert_eq!(title.rect.x, 0.0);
    assert_eq!(title.rect.y, 0.0);
    assert_eq!(title.rect.width, 320.0);

    // Parley shapes 3 lines at size 36 bold: height is ~97.56px (not 67px for 2 lines)
    assert!(
        title.rect.height > 90.0,
        "Expected height > 90px for 3 wrapped lines of size 36, got: {}",
        title.rect.height
    );

    // Subtitle must be positioned strictly below the title + gap (y >= title.bottom + 24)
    assert!(
        subtitle.rect.y >= title.rect.bottom() + 23.9,
        "Subtitle y ({}) must be >= title.bottom + 24 ({})",
        subtitle.rect.y,
        title.rect.bottom() + 24.0
    );
}

#[test]
fn test_parley_intrinsic_text_width_unconstrained() {
    let input = r#"
    \Text(x: 0, y: 0, font: \Font(size: 20px)) { Hello World }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    let text_node = layout.nodes.iter().find(|n| n.name == "Text").unwrap();

    // Unconstrained width must be measured via Parley (> 50px, single line)
    assert!(
        text_node.rect.width > 50.0 && text_node.rect.width < 250.0,
        "Expected realistic intrinsic text width, got: {}",
        text_node.rect.width
    );
    // Height must be single line baseline height (~15px)
    assert!(
        text_node.rect.height > 14.0 && text_node.rect.height < 40.0,
        "Expected single line height, got: {}",
        text_node.rect.height
    );
}

#[test]
fn test_required_port_missing_error() {
    let input = r#"
    \Component ProgressBar(progress_percentage: Distance) {
      \Rect(width: progress_percentage, height: 20px, color: #000)
    }

    \ProgressBar()
    "#;

    let doc = parse(input).expect("Failed to parse");
    let err = directedtype::compiler::compile_to_graph(&doc)
        .expect_err("Expected compile error for missing required port");

    match err {
        directedtype::compiler::CompileError::MissingPort { node, port, .. } => {
            assert_eq!(node, "ProgressBar");
            assert_eq!(port, "progress_percentage");
        }
        other => panic!("Expected MissingPort error, got: {:?}", other),
    }
}

#[test]
fn test_required_port_provided_by_instance() {
    let input = r#"
    \Component ProgressBar(progress_percentage: Distance) {
      \Rect(x: 0, y: 0, width: progress_percentage, height: 20px, color: #000)
    }

    \ProgressBar(progress_percentage: 75px)
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    // Node 0: ProgressBar container; Node 1: Inner Rect
    let rect_node = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert_eq!(rect_node.rect.width, 75.0);
}

#[test]
fn test_required_port_provided_by_ambient_parent() {
    let input = r#"
    \Component ProgressBar(progress_percentage: Distance) {
      \Rect(x: 0, y: 0, width: progress_percentage, height: 20px, color: #000)
    }

    \Component TaskList {
      \Children(
        progress_percentage: 42px
      )
    }

    \TaskList {
      \ProgressBar()
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    let rect_node = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert_eq!(rect_node.rect.width, 42.0);
}

#[test]
fn test_required_port_ambient_overridden_by_instance() {
    let input = r#"
    \Component ProgressBar(progress_percentage: Distance) {
      \Rect(x: 0, y: 0, width: progress_percentage, height: 20px, color: #000)
    }

    \Component TaskList {
      \Children(
        progress_percentage: 42px
      )
    }

    \TaskList {
      \ProgressBar(progress_percentage: 88px)
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    // Explicit instance port (88) overrides ambient parent (42)
    let rect_node = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert_eq!(rect_node.rect.width, 88.0);
}

#[test]
fn test_precedence_3_tier_hierarchy() {
    // Tier 1: Component signature default (width: 100px)
    // Tier 2: Ambient parent (\Children( width: 200px ))
    // Tier 3: Explicit instance override (width: 300px)
    let input = r#"
    \Component Button(width: Distance = 100px) {
      \Rect(x: 0, y: 0, width: width, height: 40px, color: #000)
    }

    \Component Container {
      \Children(
        width: 200px
      )
    }

    // Instance 1: Uses Tier 1 (Component default = 100)
    \Button()

    \Container {
      // Instance 2: Uses Tier 2 (Ambient parent = 200 overrides default 100)
      \Button()
      // Instance 3: Uses Tier 3 (Explicit instance = 300 overrides ambient 200 and default 100)
      \Button(width: 300px)
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 3);
    assert_eq!(rects[0].rect.width, 100.0); // Tier 1 wins
    assert_eq!(rects[1].rect.width, 200.0); // Tier 2 wins
    assert_eq!(rects[2].rect.width, 300.0); // Tier 3 wins
}

#[test]
fn test_lexical_scope_expression_let() {
    let input = r#"
    \Component Card(padding: Distance = 16px) {
      \let inset = padding * 2
      \Rect(x: 0, y: 0, width: 400px - inset, height: 50px, color: #000)
    }

    \Card(padding: 20px)
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    // 400 - (20 * 2) = 360
    assert_eq!(rect.rect.width, 360.0);
}

#[test]
fn test_lexical_scope_node_let() {
    let input = r#"
    \Component DualBox {
      \let primary = \Rect(x: 10px, y: 15px, width: 100px, height: 40px, color: #000)
      \Rect(x: primary.right + 20px, y: primary.top, width: 80px, height: 40px, color: #000)
    }

    \DualBox()
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);
    // Primary: x: 10, y: 15, width: 100
    assert_eq!(rects[0].rect.x, 10.0);
    assert_eq!(rects[0].rect.y, 15.0);
    assert_eq!(rects[0].rect.width, 100.0);

    // Secondary: x: primary.right (10 + 100) + 20 = 130, y: primary.top (15)
    assert_eq!(rects[1].rect.x, 130.0);
    assert_eq!(rects[1].rect.y, 15.0);
    assert_eq!(rects[1].rect.width, 80.0);
}

#[test]
fn test_lexical_scope_shadowing() {
    let input = r#"
    \Component ShadowBox(x: Distance = 10px) {
      \let x = self.x + 40px
      \Rect(x: x, y: parent.x, width: 100px, height: self.x, color: #000)
    }

    \ShadowBox()
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    // `x: x` resolves to shadowed `let x = 10 + 40 = 50`
    assert_eq!(rect.rect.x, 50.0);
    // `y: parent.x` resolves to ShadowBox's public port `x = 10`
    assert_eq!(rect.rect.y, 10.0);
    // `height: self.x` resolves to Rect's own `x = 50`
    assert_eq!(rect.rect.height, 50.0);
}

#[test]
fn test_lexical_scope_in_children_directive() {
    let input = r#"
    \Component FlowWithMargin(x: Distance = 0) {
      \let margin = 35px
      \Children(
        x: left + margin,
        y: 0
      )
    }

    \FlowWithMargin {
      \Rect(width: 50px, height: 50px, color: #000)
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    // left (0) + margin (35) = 35
    assert_eq!(rect.rect.x, 35.0);
}

#[test]
fn test_top_level_let_binding() {
    let input = r#"
    \let global_pad = 45px;

    \Rect(x: global_pad, y: global_pad, width: 100px, height: 100px, color: #000)
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert_eq!(rect.rect.x, 45.0);
    assert_eq!(rect.rect.y, 45.0);
}

#[test]
fn test_top_level_node_let_binding() {
    let input = r#"
    \let sidebar = \Rect(x: 10px, y: 10px, width: 200px, height: 500px, color: #000)
    \Rect(x: sidebar.right + 20px, y: sidebar.top, width: 600px, height: 500px, color: #000)
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].rect.x, 10.0);
    assert_eq!(rects[0].rect.width, 200.0);

    // sidebar.right (10 + 200) + 20 = 230
    assert_eq!(rects[1].rect.x, 230.0);
    assert_eq!(rects[1].rect.y, 10.0);
}

#[test]
fn test_visibility_child_cannot_access_parent_private_local_via_parent_dot() {
    let input = r#"
    \Component CustomCard {
      \let card_padding = 16px
      \Children()
    }

    \CustomCard {
      \Rect(x: parent.card_padding, y: 0, width: 100px, height: 100px, color: #000)
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let result = directedtype::evaluate_document(&doc);
    assert!(result.is_err(), "Expected error when child accesses parent's private local via parent.p");
    let err_msg = result.unwrap_err().to_string();
    assert!(
        err_msg.contains("has no public property 'card_padding'"),
        "Unexpected error message: {}",
        err_msg
    );
}

#[test]
fn test_visibility_child_cannot_access_parent_private_local_via_bare_ident() {
    let input = r#"
    \Component CustomCard {
      \let card_padding = 16px
      \Children()
    }

    \CustomCard {
      \Rect(x: card_padding, y: 0, width: 100px, height: 100px, color: #000)
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let result = directedtype::evaluate_document(&doc);
    assert!(result.is_err(), "Expected error when child accesses parent's private local as bare ident");
    let err_msg = result.unwrap_err().to_string();
    assert!(
        err_msg.contains("card_padding"),
        "Unexpected error message: {}",
        err_msg
    );
}

#[test]
fn test_visibility_parent_explicit_push_via_children_directive() {
    let input = r#"
    \Component CustomCard(x: Distance = 0) {
      \let card_padding = 16px
      \Children(
        x: left + card_padding,
        y: 0
      )
    }

    \CustomCard {
      \Rect(width: 100px, height: 50px, color: #000)
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    // left (0) + card_padding (16) = 16
    assert_eq!(rect.rect.x, 16.0);
}

#[test]
fn test_visibility_child_retains_caller_lexical_scope() {
    let input = r#"
    \Component CustomCard(x: Distance = 0) {
      \let internal_padding = 10px
      \Children(
        x: left + internal_padding,
        y: 0
      )
    }

    \let caller_width = 180px;

    \CustomCard {
      \Rect(width: caller_width, height: 50px, color: #000)
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    // ambient x from parent: 10
    assert_eq!(rect.rect.x, 10.0);
    // caller width: 180
    assert_eq!(rect.rect.width, 180.0);
}

#[test]
fn test_visibility_parent_private_local_does_not_shadow_caller_local() {
    let input = r#"
    \Component CustomCard(x: Distance = 0) {
      \let my_size = 999px
      \Children(
        x: left,
        y: 0
      )
    }

    \let my_size = 42px;

    \CustomCard {
      \Rect(width: my_size, height: 50px, color: #000)
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    // width should be 42 (from caller's scope), NOT 999 (from parent's private scope)
    assert_eq!(rect.rect.width, 42.0);
}

#[test]
fn test_visibility_child_explicit_parent_port_bypasses_internal_shadow() {
    let input = r#"
    \Component CustomCard(x: Distance = 0, clip_offset: Distance = 5px) {
      \let clip_offset = 100px // internal shadow
      \Children(
        x: left,
        y: 0
      )
    }

    \CustomCard(clip_offset: 25px) {
      // Child explicitly wires to parent's public port, bypassing internal shadow
      \Rect(width: parent.clip_offset, height: 50px, color: #000)
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    // rect.width = parent.clip_offset (which was passed as 25 to CustomCard), NOT 100
    assert_eq!(rect.rect.width, 25.0);
}

#[test]
fn test_component_lexical_hermeticity_top_level_lets_vs_caller_locals() {
    // 1. Top-level \let constants (and nodes) are visible inside \Component bodies even when
    //    instantiated inside another \Component that shadows the same name locally.
    //    Caller locals STILL work in call-site port arguments and caller `{ ... }` children.
    let lexical_top_level = r#"
    \let shared_gap = 12px;
    \let shared_w = 80px;
    \let shared_font = \Font(family: "Arial", size: 14px);

    \Component Inner(extra: Distance = 0px) {
        \Rect(x: shared_gap, y: extra, width: shared_w, height: shared_font.size, color: #111)
        \Children
    }

    \Component ShadowedParam(shared_w: Distance = 200px) {
        \let shared_gap = 4px;
        \Rect(x: shared_gap, y: 0, width: shared_w, height: 10px, color: #222)
    }

    \Component Outer() {
        \let shared_gap = 999px;
        \let caller_only = 33px;
        // Inner's body must see top-level shared_gap (12px), NOT Outer's 999px.
        // Call-site arg `extra: caller_only` and consumer child `width: caller_only` DO see Outer's local.
        \Inner(extra: caller_only) {
            \Rect(x: 0, y: 0, width: caller_only, height: 10px, color: #333)
        }
        \ShadowedParam()
    }

    \Outer()
    "#;
    let layout = directedtype::evaluate_document(&parse(lexical_top_level).unwrap())
        .expect("Top-level \\let fallback with caller-local shadowing should compile");
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 3);
    // Rect 0 (inside Inner): x = top-level shared_gap (12), y = extra (33), width = shared_w (80), height = 14
    assert_eq!(rects[0].rect.x, 12.0);
    assert_eq!(rects[0].rect.y, 33.0);
    assert_eq!(rects[0].rect.width, 80.0);
    assert_eq!(rects[0].rect.height, 14.0);
    // Rect 1 (consumer child passed from Outer into Inner): width = Outer's caller_only (33)
    assert_eq!(rects[1].rect.width, 33.0);
    // Rect 2 (inside ShadowedParam): own \let (4) and param (200) shadow top-level \lets
    assert_eq!(rects[2].rect.x, 4.0);
    assert_eq!(rects[2].rect.width, 200.0);

    // 2. Caller component's private \let does NOT leak into a callee component's body.
    let leak_body = r#"
    \Component Inner() {
        \Rect(x: 0, y: 0, width: secret, height: 10px, color: #000)
    }
    \Component Outer() {
        \let secret = 100px;
        \Inner()
    }
    \Outer()
    "#;
    let err_body = directedtype::evaluate_document(&parse(leak_body).unwrap())
        .expect_err("Caller private \\let must not leak into callee body");
    assert!(
        err_body.to_string().contains("secret"),
        "Unexpected error: {}",
        err_body
    );

    // 3. Caller component's parameter does NOT leak into a callee's parameter default expression
    //    or inline node default.
    let leak_param_default = r#"
    \Component Inner(w: Distance = secret) {
        \Rect(x: 0, y: 0, width: w, height: 10px, color: #000)
    }
    \Component Outer(secret: Distance = 50px) {
        \Inner()
    }
    \Outer()
    "#;
    let err_default = directedtype::evaluate_document(&parse(leak_param_default).unwrap())
        .expect_err("Caller parameter must not leak into callee parameter default");
    assert!(
        err_default.to_string().contains("secret"),
        "Unexpected error: {}",
        err_default
    );

    let leak_node_default = r#"
    \Component Inner(f: Font = \Font(family: "Arial", size: secret_size)) {
        \Rect(x: 0, y: 0, width: f.size, height: 10px, color: #000)
    }
    \Component Outer() {
        \let secret_size = 24px;
        \Inner()
    }
    \Outer()
    "#;
    let err_node_default = directedtype::evaluate_document(&parse(leak_node_default).unwrap())
        .expect_err("Caller local must not leak into callee node parameter default");
    assert!(
        err_node_default.to_string().contains("secret_size"),
        "Unexpected error: {}",
        err_node_default
    );

    // 4. Local \let inside a top-level \match arm does NOT leak into a callee component's body,
    //    while top-level \let outside the \match DOES remain visible.
    let leak_match_arm = r#"
    \Enum Mode { A, B }
    \let mode = Mode.A;
    \Component Inner() {
        \Rect(x: 0, y: 0, width: arm_only, height: 10px, color: #000)
    }
    \match mode {
        Mode.A => {
            \let arm_only = 40px;
            \Inner()
        },
        Mode.B => {
            \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
        },
    }
    "#;
    let err_match = directedtype::evaluate_document(&parse(leak_match_arm).unwrap())
        .expect_err("Top-level \\match arm local \\let must not leak into callee component body");
    assert!(
        err_match.to_string().contains("arm_only"),
        "Unexpected error: {}",
        err_match
    );
}

#[test]
fn test_component_let_order_independence_element_before_let() {
    let input = r#"
    \Component Card {
      // Element declared BEFORE the let definition it references
      \Rect(x: 0, y: 0, width: card_width, height: 40px, color: #000)
      \let card_width = 320px
    }

    \Card()
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert_eq!(rect.rect.width, 320.0);
}

#[test]
fn test_component_let_order_independence_chained_out_of_order() {
    let input = r#"
    \Component ChainedCard {
      // 'a' references 'b' declared below it
      \let a = b + 15px
      \let b = 100px
      \Rect(x: 0, y: 0, width: a, height: 50px, color: #000)
    }

    \ChainedCard()
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    // a = 100 + 15 = 115
    assert_eq!(rect.rect.width, 115.0);
}

#[test]
fn test_component_literals_preserve_declaration_order_with_interspersed_lets() {
    let input = r#"
    \Component LayeredCard {
      \let bg_pad = 10px
      \Rect(x: 0, y: 0, width: 400px, height: 100px, z: 0, color: #000) // First node: Background (index 1)
      \let inner_pad = bg_pad * 2
      \Rect(x: 0, y: 0, width: 200px, height: 100px, z: 0, color: #000) // Second node: Foreground (index 2)
    }

    \LayeredCard()
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation failed");

    let render_order = layout.render_order();
    // Nodes in render order: LayeredCard (0), first Rect (1), second Rect (2)
    assert_eq!(render_order.len(), 3);
    assert_eq!(render_order[0].id.0, 0);
    assert_eq!(render_order[1].id.0, 1);
    assert_eq!(render_order[1].rect.width, 400.0);
    assert_eq!(render_order[2].id.0, 2);
    assert_eq!(render_order[2].rect.width, 200.0);
}

#[test]
fn test_forbidden_parent_port_on_element() {
    let input = r#"
    \Rect(parent: 10px, width: 100px, height: 100px)
    "#;

    let doc = parse(input).expect("Failed to parse");
    let err = directedtype::evaluate_document(&doc).expect_err("Should reject reserved parent port");
    match err {
        directedtype::compiler::error::CompileError::ReservedPort { node, port, .. } => {
            assert_eq!(node, "Rect");
            assert_eq!(port, "parent");
        }
        other => panic!("Expected ReservedPort error, got {:?}", other),
    }
}

#[test]
fn test_forbidden_parent_port_on_component_param() {
    let input = r#"
    \Component Container(parent: Distance, width: Distance = 100px) {
        \Rect(width: self.width)
    }
    \Container()
    "#;

    let doc = parse(input).expect("Failed to parse");
    let err = directedtype::evaluate_document(&doc).expect_err("Should reject reserved parent param");
    match err {
        directedtype::compiler::error::CompileError::ReservedPort { node, port, .. } => {
            assert_eq!(node, "Container");
            assert_eq!(port, "parent");
        }
        other => panic!("Expected ReservedPort error, got {:?}", other),
    }
}

#[test]
fn test_forbidden_parent_port_on_children_directive() {
    let input = r#"
    \Component Container {
        \Children(
            parent: 50px
        )
    }
    \Container {
        \Rect()
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let err = directedtype::evaluate_document(&doc).expect_err("Should reject reserved parent port on Children");
    match err {
        directedtype::compiler::error::CompileError::ReservedPort { node, port, .. } => {
            assert_eq!(node, "Children");
            assert_eq!(port, "parent");
        }
        other => panic!("Expected ReservedPort error, got {:?}", other),
    }
}

#[test]
fn test_clip_missing_box_port_error() {
    let input = r#"
    \let clip = \Clip()
    \Rect(clip: clip)
    "#;

    let doc = parse(input).expect("Failed to parse");
    let err = directedtype::evaluate_document(&doc).expect_err("Should fail when Clip is missing box");
    match err {
        directedtype::compiler::error::CompileError::MissingPort { node, port, .. } => {
            assert_eq!(node, "Clip");
            assert_eq!(port, "box");
        }
        other => panic!("Expected MissingPort error for box, got {:?}", other),
    }
}

#[test]
fn test_box_and_clip_non_drawing_primitives() {
    let input = r#"
    \let viewport = \Box(x: 10px, y: 10px, width: 200px, height: 100px)
    \let clip = \Clip(box: viewport)
    \Rect(clip: clip, x: 0, y: 0, width: 50px, height: 50px, color: #000)
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation should succeed");

    let box_node = layout.nodes.iter().find(|n| n.name == "Box").unwrap();
    let clip_node = layout.nodes.iter().find(|n| n.name == "Clip").unwrap();
    let rect_node = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();

    assert!(!box_node.is_paint_primitive(), "Box should not be a paint primitive");
    assert!(!clip_node.is_paint_primitive(), "Clip should not be a paint primitive");
    assert!(rect_node.is_paint_primitive(), "Rect should be a paint primitive");
}

#[test]
fn test_custom_component_with_text_param_is_not_paint_primitive() {
    let input = r#"
    \Component TextContainer(text: String) {}
    \TextContainer(text: "Should not paint itself")
    "#;
    let doc = parse(input).expect("Failed to parse");
    let (expanded, _) = compile_to_graph(&doc).expect("Should compile");
    let exp_node = expanded
        .nodes
        .iter()
        .find(|n| n.name == "TextContainer")
        .unwrap();
    assert!(
        !exp_node.is_paint_primitive(),
        "Custom component with a `text` parameter should not be an expanded paint primitive"
    );

    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation should succeed");
    let node = layout
        .nodes
        .iter()
        .find(|n| n.name == "TextContainer")
        .unwrap();
    assert!(
        !node.is_paint_primitive(),
        "Custom component with a `text` parameter should not be a resolved paint primitive"
    );
}

#[test]
fn test_clip_with_box_inline_expansion() {
    let input = r##"
    \Component ScrollView(x: Distance = 0, y: Distance = 0, width: Distance = 0, height: Distance = 0) {
        \let clip = \Clip(up: parent.clip, box: \Box(x: left + 5px, y: top + 5px, width: width - 10px, height: height - 10px))
        \Rect(clip: clip, x: 0, y: 0, width: 300px, height: 300px, color: #ff0000)
    }

    \ScrollView(width: 200px, height: 150px)
    "##;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation should succeed");

    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert!(rect.clip.is_some(), "Rect should have an assigned clip node");

    let clip_id = rect.clip.unwrap();
    let clip_node = layout.get_node(clip_id).unwrap();
    assert_eq!(clip_node.name, "Clip");

    // Check that Clip's box node was expanded and evaluated with correct dimensions
    let box_node_id = layout.get_value(clip_id, "box").and_then(|v| v.as_node()).unwrap();
    let box_node = layout.get_node(box_node_id).unwrap();
    assert_eq!(box_node.name, "Box");
    assert_eq!(box_node.rect.x, 5.0);
    assert_eq!(box_node.rect.y, 5.0);
    assert_eq!(box_node.rect.width, 190.0); // 200 - 10
    assert_eq!(box_node.rect.height, 140.0); // 150 - 10
}

#[test]
fn test_clip_unclip_with_window_clip() {
    let input = r##"
    \Component Modal {
        \let clip = \Clip(box: \Box(width: 100px, height: 100px))
        \Rect(clip: clip, x: 0, y: 0, width: 100px, height: 100px, color: #aaaaaa)
        \Rect(clip: window.clip, x: 100px, y: 0, width: 100px, height: 100px, color: #ffffff)
    }

    \Modal()
    "##;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation should succeed");

    let clipped_rect = layout.nodes.iter().find(|n| {
        n.name == "Rect" && n.properties.get("color").and_then(|v| v.as_str()) == Some("#aaaaaa")
    }).unwrap();
    let unclipped_rect = layout.nodes.iter().find(|n| {
        n.name == "Rect" && n.properties.get("color").and_then(|v| v.as_str()) == Some("#ffffff")
    }).unwrap();

    assert!(clipped_rect.clip.is_some(), "Clipped rect should have a clip NodeId");
    assert!(unclipped_rect.clip.is_none(), "Unclipped rect with window.clip should have None clip");
}

#[test]
fn test_clip_stepping_up_chain() {
    let input = r##"
    \Component MultiLevel {
        \let outer_clip = \Clip(box: \Box(width: 300px, height: 300px))
        \let inner_clip = \Clip(up: outer_clip, box: \Box(width: 150px, height: 150px))
        \Rect(clip: inner_clip, x: 0, y: 0, width: 50px, height: 50px, color: #111111)
        \Rect(clip: inner_clip.up, x: 50px, y: 0, width: 50px, height: 50px, color: #222222) // stepped up to outer_clip!
    }

    \MultiLevel()
    "##;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation should succeed");

    let inner_rect = layout.nodes.iter().find(|n| {
        n.name == "Rect" && n.properties.get("color").and_then(|v| v.as_str()) == Some("#111111")
    }).unwrap();
    let outer_rect = layout.nodes.iter().find(|n| {
        n.name == "Rect" && n.properties.get("color").and_then(|v| v.as_str()) == Some("#222222")
    }).unwrap();

    let inner_clip_id = inner_rect.clip.unwrap();
    let outer_clip_id = outer_rect.clip.unwrap();

    assert_ne!(inner_clip_id, outer_clip_id);
    let inner_up = layout.get_value(inner_clip_id, "up").and_then(|v| v.as_node()).unwrap();
    assert_eq!(inner_up, outer_clip_id);
}

#[test]
fn test_children_directive_ambient_clip() {
    let input = r##"
    \Component ScrollContainer {
        \let clip = \Clip(box: \Box(width: 150px, height: 150px))
        \Children(
            clip: clip,
            x: 0,
            y: 0,
            width: 100px,
            height: 100px
        )
    }

    \ScrollContainer {
        \Rect(color: #333333) // ambient clip
        \Rect(clip: window.clip, color: #444444) // consumer overrides to window.clip
    }
    "##;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation should succeed");

    let ambient_rect = layout.nodes.iter().find(|n| {
        n.name == "Rect" && n.properties.get("color").and_then(|v| v.as_str()) == Some("#333333")
    }).unwrap();
    let override_rect = layout.nodes.iter().find(|n| {
        n.name == "Rect" && n.properties.get("color").and_then(|v| v.as_str()) == Some("#444444")
    }).unwrap();

    assert!(ambient_rect.clip.is_some(), "Ambient rect should inherit clip from \\Children");
    assert!(override_rect.clip.is_none(), "Overridden rect should be unclipped (window.clip)");
}

#[test]
fn test_dom_tree_formatting() {
    let input = r#"
    \Component Card(x: Distance = 0, y: Distance = 0, bg: Color = #1e293b, width: Distance = 300px, height: Distance = 150px) {
        \Rect(x: left, y: top, width: width, height: height, color: bg)
        \Children(
            x: left + 16px,
            y: prev ? prev.bottom + 8px : top + 16px
        )
    }

    \Card {
        \Text(font: \Font(size: 18px)) { Hello DOM }
        \Rect(width: 100px, height: 20px, color: #3b82f6)
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation should succeed");

    let dom_str = layout.format_dom();

    assert!(dom_str.contains("\\Card("));
    assert!(dom_str.contains("{\n"));
    assert!(dom_str.contains("\\Rect("));
    assert!(dom_str.contains("\\Text("));
    assert!(dom_str.contains("{ Hello DOM }"));
    assert!(dom_str.contains("color: #1e293b"));
}

#[test]
fn test_parse_env_syntax_and_tombstones() {
    let input = r#"
    \env global_theme: String = "dark";
    \let uninit_local;
    \env uninit_env;

    \Component Box(width: Distance, env theme: String, color: Color = #ffffff) {
        \let private_gap;
        \let shadow_val = 10;
        \env local_env = #ff0000;
        \env hole_env;

        \Rect(color: color)
        \Children
    }
    "#;
    let doc = parse(input).expect("Failed to parse env syntax and tombstones");
    assert_eq!(doc.items.len(), 4);
    match &doc.items[0] {
        Item::Env(e) => {
            assert_eq!(e.name.as_str(), "global_theme");
            assert!(e.value.is_some());
        }
        _ => panic!("Expected Item::Env"),
    }
    match &doc.items[1] {
        Item::Let(l) => {
            assert_eq!(l.name.as_str(), "uninit_local");
            assert!(l.value.is_none());
        }
        _ => panic!("Expected Item::Let"),
    }
    match &doc.items[2] {
        Item::Env(e) => {
            assert_eq!(e.name.as_str(), "uninit_env");
            assert!(e.value.is_none());
        }
        _ => panic!("Expected Item::Env"),
    }
    match &doc.items[3] {
        Item::Component(c) => {
            assert_eq!(c.name.as_str(), "Box");
            assert_eq!(c.params[0].name.as_str(), "width");
            assert!(!c.params[0].is_env);
            assert_eq!(c.params[1].name.as_str(), "theme");
            assert!(c.params[1].is_env);
            assert_eq!(c.params[2].name.as_str(), "color");
            assert!(!c.params[2].is_env);

            match &c.body[0] {
                ComponentBodyItem::Let(l) => {
                    assert_eq!(l.name.as_str(), "private_gap");
                    assert!(l.value.is_none());
                }
                _ => panic!("Expected uninit let"),
            }
            match &c.body[2] {
                ComponentBodyItem::Env(e) => {
                    assert_eq!(e.name.as_str(), "local_env");
                    assert!(e.value.is_some());
                }
                _ => panic!("Expected initialized env"),
            }
            match &c.body[3] {
                ComponentBodyItem::Env(e) => {
                    assert_eq!(e.name.as_str(), "hole_env");
                    assert!(e.value.is_none());
                }
                _ => panic!("Expected uninit env hole"),
            }
        }
        _ => panic!("Expected Item::Component"),
    }
}

#[test]
fn test_env_auto_propagation_bypassing_middleman() {
    let input = r#"
    \Component Theme(color: Color) {
        \env color = self.color
        \Children
    }

    \Component Row() {
        \Children
    }

    \Component Button(env color: Color = #000000) {
        \Rect(x: 0, y: 0, width: 100px, height: 100px, color: color)
    }

    \Theme(color: #123456) {
        \Row {
            \Button()
        }
    }
    "#;
    let doc = parse(input).expect("Parse error");
    let (expanded, _) = compile_to_graph(&doc).expect("Compilation error");
    let btn_node = expanded.nodes.iter().find(|n| n.name == "Button").expect("Button not found");
    let btn_color = btn_node.ports.get("color").expect("Button missing color port");
    match btn_color {
        Expr::MemberAccess(m) => {
            assert_eq!(m.member.as_str(), "color");
            match m.target.as_ref() {
                Expr::Ident(id) => assert_eq!(id.as_str(), "__node_0"),
                _ => panic!("Expected target ident"),
            }
        }
        _ => panic!("Expected member access for Button.color, got {:?}", btn_color),
    }
}

#[test]
fn test_env_component_encapsulation_sealed_black_box() {
    let input = r#"
    \Component Theme(color: Color) {
        \env color = self.color
        \Children
    }

    \Component CustomCard() {
        \Rect(x: 0, y: 0, width: 100px, height: 100px, color: #999999)
    }

    \Theme(color: #123456) {
        \CustomCard()
    }
    "#;
    let doc = parse(input).expect("Parse error");
    let (expanded, _) = compile_to_graph(&doc).expect("Compilation error");
    let rect_node = expanded.nodes.iter().find(|n| n.name == "Rect").expect("Rect not found");
    let rect_color = rect_node.ports.get("color").expect("Rect missing color port");
    match rect_color {
        Expr::Literal(Literal::Color(c, _)) => assert_eq!(c, "#999999"),
        _ => panic!("Encapsulation violated: internal Rect received {:?}", rect_color),
    }
}

#[test]
fn test_env_4_tier_precedence_order() {
    let input = r#"
    \Component Theme(color: Color) {
        \env color = self.color
        \Children
    }

    \Component Container() {
        \Children(
            color: #333333
        )
    }

    \Component Button(env color: Color = #111111) {
        \Rect(x: 0, y: 0, width: 100px, height: 100px, color: color)
    }

    \Theme(color: #222222) {
        // Case A: Tier 4 beats 3, 2, 1
        \Container {
            \Button(color: #444444)
        }
        // Case B: Tier 3 beats 2, 1
        \Container {
            \Button()
        }
        // Case C: Tier 2 beats 1
        \Button()
    }

    // Case D: Tier 1 alone
    \Button()
    "#;
    let doc = parse(input).expect("Parse error");
    let (expanded, _) = compile_to_graph(&doc).expect("Compilation error");
    let buttons: Vec<_> = expanded.nodes.iter().filter(|n| n.name == "Button").collect();
    assert_eq!(buttons.len(), 4);

    // Case A: Button 0 has explicit color #444444
    assert!(matches!(buttons[0].ports.get("color").unwrap(), Expr::Literal(Literal::Color(c, _)) if c == "#444444"));

    // Case B: Button 1 has Tier 3 container color #333333
    assert!(matches!(buttons[1].ports.get("color").unwrap(), Expr::Literal(Literal::Color(c, _)) if c == "#333333"));

    // Case C: Button 2 inherits Tier 2 Theme color
    match buttons[2].ports.get("color").unwrap() {
        Expr::MemberAccess(m) => {
            assert_eq!(m.member.as_str(), "color");
            match m.target.as_ref() {
                Expr::Ident(id) => assert_eq!(id.as_str(), "__node_0"),
                _ => panic!("Expected target ident"),
            }
        }
        _ => panic!("Expected Theme.color member access"),
    }

    // Case D: Button 3 has Tier 1 default #111111
    assert!(matches!(buttons[3].ports.get("color").unwrap(), Expr::Literal(Literal::Color(c, _)) if c == "#111111"));
}

#[test]
fn test_env_interceptor() {
    let input = r#"
    \Component Surface(env color: Color) {
        \env color = #abcdef
        \Children
    }

    \Component Button(env color: Color = #000000) {
        \Rect(x: 0, y: 0, width: 100px, height: 100px, color: color)
    }

    \Surface(color: #123456) {
        \Button()
    }
    "#;
    let doc = parse(input).expect("Parse error");
    let (expanded, _) = compile_to_graph(&doc).expect("Compilation error");
    let btn_node = expanded.nodes.iter().find(|n| n.name == "Button").expect("Button not found");
    let btn_color = btn_node.ports.get("color").unwrap();
    assert!(matches!(btn_color, Expr::Literal(Literal::Color(c, _)) if c == "#abcdef"));
}

#[test]
fn test_env_translator_provider() {
    let input = r#"
    \Component ThemeProvider(theme: String) {
        \env color = (theme == "dark") ? #000000 : #ffffff
        \Children
    }

    \Component Button(env color: Color = #888888) {
        \Rect(x: 0, y: 0, width: 100px, height: 100px, color: color)
    }

    \ThemeProvider(theme: "dark") {
        \Button()
    }
    "#;
    let doc = parse(input).expect("Parse error");
    let (expanded, _) = compile_to_graph(&doc).expect("Compilation error");
    let btn_node = expanded.nodes.iter().find(|n| n.name == "Button").expect("Button not found");
    let btn_color = btn_node.ports.get("color").unwrap();
    assert!(matches!(btn_color, Expr::Ternary(_)));
}

#[test]
fn test_env_shield_swallower() {
    let input = r#"
    \Component AlertBadge(env color: Color) {
        \Rect(x: 0, y: 0, width: 100px, height: 100px, color: self.color)
        \let color = #000000;
        \Children
    }

    \Component Button(env color: Color = #888888) {
        \Rect(x: 0, y: 0, width: 100px, height: 100px, color: color)
    }

    \AlertBadge(color: #ff0000) {
        \Button()
    }
    "#;
    let doc = parse(input).expect("Parse error");
    let (expanded, _) = compile_to_graph(&doc).expect("Compilation error");
    let btn_node = expanded.nodes.iter().find(|n| n.name == "Button").expect("Button not found");
    let btn_color = btn_node.ports.get("color").unwrap();
    assert!(matches!(btn_color, Expr::Literal(Literal::Color(c, _)) if c == "#888888"));
}

#[test]
fn test_let_tombstone_firewall() {
    let input = r#"
    \Component Shield(env color: Color) {
        \let color;
        \Children
    }

    \Component Button(env color: Color = #888888) {
        \Rect(x: 0, y: 0, width: 100px, height: 100px, color: color)
    }

    \Shield(color: #ff0000) {
        \Button()
    }
    "#;
    let doc = parse(input).expect("Parse error");
    let (expanded, _) = compile_to_graph(&doc).expect("Compilation error");
    let btn_node = expanded.nodes.iter().find(|n| n.name == "Button").expect("Button not found");
    let btn_color = btn_node.ports.get("color").unwrap();
    assert!(matches!(btn_color, Expr::Literal(Literal::Color(c, _)) if c == "#888888"));
}

#[test]
fn test_env_tombstone_hole() {
    let input = r#"
    \Component Theme(color: Color) {
        \env color = self.color
        \Children
    }

    \Component Hole() {
        \env color;
        \Children
    }

    \Component Button(env color: Color = #888888) {
        \Rect(x: 0, y: 0, width: 100px, height: 100px, color: color)
    }

    \Theme(color: #123456) {
        \Hole {
            \Button()
        }
    }
    "#;
    let doc = parse(input).expect("Parse error");
    let (expanded, _) = compile_to_graph(&doc).expect("Compilation error");
    let btn_node = expanded.nodes.iter().find(|n| n.name == "Button").expect("Button not found");
    let btn_color = btn_node.ports.get("color").unwrap();
    assert!(matches!(btn_color, Expr::Literal(Literal::Color(c, _)) if c == "#888888"));
}

#[test]
fn test_uninitialized_variable_use_error() {
    let input = r#"
    \Component Bad() {
        \let color;
        \Rect(x: 0, y: 0, width: 100px, height: 100px, color: color)
    }

    \Bad()
    "#;
    let doc = parse(input).expect("Parse error");
    let res = compile_to_graph(&doc);
    assert!(res.is_err());
    match res.unwrap_err() {
        directedtype::compiler::error::CompileError::UninitializedVariableUse { name, .. } => {
            assert_eq!(name, "color");
        }
        other => panic!("Expected UninitializedVariableUse, got {:?}", other),
    }
}

#[test]
fn test_env_clip_universal_base_trait() {
    let input = r#"
    \Component ScrollView() {
        \env clip = \Clip(box: \Box(width: 200px, height: 200px))
        \Children
    }

    \ScrollView {
        \Rect(x: 0, y: 0, width: 50px, height: 50px, color: #ff0000)
    }
    "#;
    let doc = parse(input).expect("Parse error");
    let (expanded, _) = compile_to_graph(&doc).expect("Compilation error");
    let rect_node = expanded.nodes.iter().find(|n| n.name == "Rect").expect("Rect not found");
    let rect_clip = rect_node.ports.get("clip").expect("Rect missing clip");
    match rect_clip {
        Expr::Ident(id) => assert!(id.as_str().starts_with("__node_")),
        _ => panic!("Expected clip ident, got {:?}", rect_clip),
    }
}

#[test]
fn test_env_does_not_bind_to_non_env_parameter_missing_port_error() {
    let input = r#"
    \Component Foo(env color: Color) {
        \Children
    }

    \Component Bar(color: Color) {
        \Children(
            color: color
        )
    }

    \Foo(color: #F00) {
        \Bar() {
            \Rect(x: 100px, y: 100px, width: 100px, height: 100px)
        }
    }
    "#;
    let doc = parse(input).expect("Parse error");
    let err = compile_to_graph(&doc).expect_err("Should fail with missing port for Bar.color");
    match err {
        directedtype::compiler::error::CompileError::MissingPort { node, port, .. } => {
            assert_eq!(node, "Bar");
            assert_eq!(port, "color");
        }
        other => panic!("Expected MissingPort, got {:?}", other),
    }
}

#[test]
fn test_rect_missing_color_port_error() {
    let input = r#"
    \Rect(x: 10px, y: 10px, width: 100px, height: 100px)
    "#;
    let doc = parse(input).expect("Parse error");
    let err = directedtype::evaluate_document(&doc).expect_err("Should fail without color port on Rect");
    match err {
        directedtype::compiler::error::CompileError::MissingPort { node, port, .. } => {
            assert_eq!(node, "Rect");
            assert_eq!(port, "color");
        }
        other => panic!("Expected MissingPort for Rect color, got {:?}", other),
    }
}

#[test]
fn test_rect_missing_x_port_error() {
    let input = r#"
    \Rect(y: 10px, width: 100px, height: 100px, color: #000)
    "#;
    let doc = parse(input).expect("Parse error");
    let err = directedtype::evaluate_document(&doc).expect_err("Should fail without x port on Rect");
    match err {
        directedtype::compiler::error::CompileError::MissingPort { node, port, .. } => {
            assert_eq!(node, "Rect");
            assert_eq!(port, "x");
        }
        other => panic!("Expected MissingPort for Rect x, got {:?}", other),
    }
}

#[test]
fn test_rect_missing_y_port_error() {
    let input = r#"
    \Rect(x: 10px, width: 100px, height: 100px, color: #000)
    "#;
    let doc = parse(input).expect("Parse error");
    let err = directedtype::evaluate_document(&doc).expect_err("Should fail without y port on Rect");
    match err {
        directedtype::compiler::error::CompileError::MissingPort { node, port, .. } => {
            assert_eq!(node, "Rect");
            assert_eq!(port, "y");
        }
        other => panic!("Expected MissingPort for Rect y, got {:?}", other),
    }
}

#[test]
fn test_rect_missing_width_port_error() {
    let input = r#"
    \Rect(x: 10px, y: 10px, height: 100px, color: #000)
    "#;
    let doc = parse(input).expect("Parse error");
    let err = directedtype::evaluate_document(&doc).expect_err("Should fail without width port on Rect");
    match err {
        directedtype::compiler::error::CompileError::MissingPort { node, port, .. } => {
            assert_eq!(node, "Rect");
            assert_eq!(port, "width");
        }
        other => panic!("Expected MissingPort for Rect width, got {:?}", other),
    }
}

#[test]
fn test_rect_missing_height_port_error() {
    let input = r#"
    \Rect(x: 10px, y: 10px, width: 100px, color: #000)
    "#;
    let doc = parse(input).expect("Parse error");
    let err = directedtype::evaluate_document(&doc).expect_err("Should fail without height port on Rect");
    match err {
        directedtype::compiler::error::CompileError::MissingPort { node, port, .. } => {
            assert_eq!(node, "Rect");
            assert_eq!(port, "height");
        }
        other => panic!("Expected MissingPort for Rect height, got {:?}", other),
    }
}

#[test]
fn test_env_manual_wiring_to_component_param() {
    let input = r#"
    \Component Theme(env color: Color) {
        \Children
    }

    \Component Card(bg: Color) {
        \Rect(x: 0, y: 0, width: 100px, height: 100px, color: bg)
    }

    \Theme(color: #ff0000) {
        \Card(bg: env.color)
    }
    "#;
    let doc = parse(input).expect("Parse error");
    let (expanded, _) = compile_to_graph(&doc).expect("Compilation error");
    let card = expanded.nodes.iter().find(|n| n.name == "Card").expect("Card not found");
    match card.ports.get("bg").unwrap() {
        Expr::MemberAccess(m) => {
            assert_eq!(m.member.as_str(), "color");
        }
        _ => panic!("Expected member access to Theme.color"),
    }
}

#[test]
fn test_env_manual_wiring_to_primitive_rect() {
    let input = r#"
    \Component Theme(env color: Color) {
        \Children
    }

    \Theme(color: #00ff00) {
        \Rect(x: 10px, y: 20px, width: 200px, height: 100px, color: env.color)
    }
    "#;
    let doc = parse(input).expect("Parse error");
    let (expanded, _) = compile_to_graph(&doc).expect("Compilation error");
    let rect = expanded.nodes.iter().find(|n| n.name == "Rect").expect("Rect not found");
    match rect.ports.get("color").unwrap() {
        Expr::MemberAccess(m) => {
            assert_eq!(m.member.as_str(), "color");
        }
        _ => panic!("Expected member access to Theme.color"),
    }
}

#[test]
fn test_env_manual_wiring_in_children_directive() {
    let input = r#"
    \Component Theme(env accent: Color) {
        \Children
    }

    \Component Container {
        \Children(
            border_color: env.accent
        )
    }

    \Component Box(border_color: Color) {
        \Rect(x: 0, y: 0, width: 50px, height: 50px, color: border_color)
    }

    \Theme(accent: #123456) {
        \Container {
            \Box()
        }
    }
    "#;
    let doc = parse(input).expect("Parse error");
    let (expanded, _) = compile_to_graph(&doc).expect("Compilation error");
    let box_node = expanded.nodes.iter().find(|n| n.name == "Box").expect("Box not found");
    match box_node.ports.get("border_color").unwrap() {
        Expr::MemberAccess(m) => {
            assert_eq!(m.member.as_str(), "accent");
        }
        _ => panic!("Expected member access to Theme.accent"),
    }
}

#[test]
fn test_env_blocked_by_shield_firewall_error() {
    let input = r#"
    \Component Theme(env color: Color) {
        \Children
    }

    \Component Shield(env color: Color) {
        \let color;
        \Children
    }

    \Component Card(bg: Color) {
        \Rect(x: 0, y: 0, width: 100px, height: 100px, color: bg)
    }

    \Theme(color: #ff0000) {
        \Shield {
            \Card(bg: env.color)
        }
    }
    "#;
    let doc = parse(input).expect("Parse error");
    let err = directedtype::evaluate_document(&doc).expect_err("Should fail due to firewalled env variable");
    match err {
        directedtype::compiler::error::CompileError::BlockedEnvVariable { name, .. } => {
            assert_eq!(name, "color");
        }
        other => panic!("Expected BlockedEnvVariable, got {:?}", other),
    }
}

#[test]
fn test_env_undefined_variable_error() {
    let input = r#"
    \Component Card(bg: Color) {
        \Rect(x: 0, y: 0, width: 100px, height: 100px, color: bg)
    }

    \Card(bg: env.missing_var)
    "#;
    let doc = parse(input).expect("Parse error");
    let err = directedtype::evaluate_document(&doc).expect_err("Should fail due to undefined env variable");
    match err {
        directedtype::compiler::error::CompileError::UndefinedEnvVariable { name, .. } => {
            assert_eq!(name, "missing_var");
        }
        other => panic!("Expected UndefinedEnvVariable, got {:?}", other),
    }
}

#[test]
fn test_env_component_internal_body_hermeticity_error() {
    let input = r#"
    \Component Theme(env color: Color) {
        \Children
    }

    \Component SneakyCard {
        \Rect(x: 0, y: 0, width: 100px, height: 100px, color: env.color)
    }

    \Theme(color: #ff0000) {
        \SneakyCard()
    }
    "#;
    let doc = parse(input).expect("Parse error");
    let err = directedtype::evaluate_document(&doc).expect_err("Should fail: component body cannot access undeclared env");
    match err {
        directedtype::compiler::error::CompileError::UndefinedEnvVariable { name, .. } => {
            assert_eq!(name, "color");
        }
        other => panic!("Expected UndefinedEnvVariable, got {:?}", other),
    }
}

#[test]
fn test_bare_env_expression_error() {
    let input = r#"
    \let x = env;
    "#;
    let doc = parse(input).expect("Parse error");
    let err = directedtype::evaluate_document(&doc).expect_err("Should fail on bare env");
    match err {
        directedtype::compiler::error::CompileError::BareEnvUse { .. } => {}
        other => panic!("Expected BareEnvUse, got {:?}", other),
    }
}

#[test]
fn test_font_primitive_metrics_and_sharing() {
    let input = r#"
    \let f = \Font(size: 20px, weight: 700);
    \let t1 = \Text(x: 0, y: 0, font: f) { First };
    \let t2 = \Text(x: 0, y: 0, font: f) { Second };
    \let r1 = \Rect(x: 0, y: 0, width: 100px, height: t1.font.cap_height + 10px, color: #000000);
    \let r2 = \Rect(x: 0, y: 50px, width: 100px, height: t2.font.cap_height + 10px, color: #000000);
    "#;
    let doc = parse(input).expect("Failed to parse");
    let (expanded, _graph) = compile_to_graph(&doc).expect("Failed to compile to graph");

    // Verify DAG minimization: t1 and t2 do NOT have metric ports in expanded node.ports!
    let t1_node = expanded.get_node(expanded.roots[1]).unwrap();
    assert_eq!(t1_node.name, "Text");
    assert!(!t1_node.ports.contains_key("size"), "Text node should NOT duplicate size port in DAG");
    assert!(!t1_node.ports.contains_key("weight"), "Text node should NOT duplicate weight port in DAG");
    assert!(!t1_node.ports.contains_key("family"), "Text node should NOT duplicate family port in DAG");
    assert!(!t1_node.ports.contains_key("cap_height"), "Text node should NOT duplicate cap_height port in DAG");
    assert!(!t1_node.ports.contains_key("x_height"), "Text node should NOT duplicate x_height port in DAG");
    assert!(!t1_node.ports.contains_key("descent"), "Text node should NOT duplicate descent port in DAG");

    // The shared \Font node holds the metric ports
    let f_node = expanded.get_node(expanded.roots[0]).unwrap();
    assert_eq!(f_node.name, "Font");
    assert!(f_node.ports.contains_key("cap_height"));
    assert!(f_node.ports.contains_key("x_height"));
    assert!(f_node.ports.contains_key("descent"));
    assert!(f_node.ports.contains_key("ascent"));
    assert!(f_node.ports.contains_key("line_height"));

    // Evaluate layout
    let layout = directedtype::evaluate_document(&doc).expect("Failed to evaluate layout");
    let expected_cap = directedtype::compiler::text::measure_font_metrics(20.0, 700.0, None).cap_height;
    let expected_rect_h = expected_cap + 10.0;

    let r1_h = layout.get_value(expanded.roots[3], "height").and_then(|v| v.as_f64()).unwrap();
    let r2_h = layout.get_value(expanded.roots[4], "height").and_then(|v| v.as_f64()).unwrap();

    assert!((r1_h - expected_rect_h).abs() < 1e-4, "r1.height should match t1.font.cap_height + 10");
    assert!((r2_h - expected_rect_h).abs() < 1e-4, "r2.height should match t2.font.cap_height + 10");
}

#[test]
fn test_text_ambient_font_inheritance() {
    let input = r#"
    \let my_font = \Font(size: 24px, weight: 600);
    \env font = my_font;
    \let label = \Text(x: 0, y: 0) { Ambient text };
    \let box = \Rect(x: 0, y: 0, width: 200px, height: label.font.cap_height + 16px, color: #111111);
    "#;
    let doc = parse(input).expect("Failed to parse");
    let (expanded, _graph) = compile_to_graph(&doc).expect("Failed to compile to graph");

    let font_id = expanded.roots[0];
    let label_id = expanded.roots[1];
    let box_id = expanded.roots[2];

    let label_node = expanded.get_node(label_id).unwrap();
    assert_eq!(label_node.font, Some(font_id), "Label should inherit ambient font node");

    let layout = directedtype::evaluate_document(&doc).expect("Failed to evaluate layout");
    let expected_cap = directedtype::compiler::text::measure_font_metrics(24.0, 600.0, None).cap_height;
    let expected_box_h = expected_cap + 16.0;

    let box_h = layout.get_value(box_id, "height").and_then(|v| v.as_f64()).unwrap();
    assert!((box_h - expected_box_h).abs() < 1e-4, "box.height should match label.font.cap_height + 16");

    let font_size = layout.get_value(font_id, "size").and_then(|v| v.as_f64()).unwrap();
    assert_eq!(font_size, 24.0, "Ambient font node should have size 24");
}

#[test]
fn test_font_backward_compatible_string_family() {
    let input = r#"
    \let t = \Text(font: "Menlo", size: 18px) { Code };
    "#;
    let doc = parse(input).expect("Failed to parse");
    let err = compile_to_graph(&doc).expect_err("Direct size on Text must be rejected");
    assert!(
        err.to_string().contains("Node 'Text' does not accept property 'size'"),
        "Unexpected error: {}",
        err
    );
}

#[test]
fn test_font_metrics_algebraic_calculations() {
    let input = r#"
    \let f = \Font(size: 20px);
    \let t = \Text(x: 0, y: 0, font: f) { Metrics Test };
    \let r = \Rect(x: 0, y: 0, width: f.line_height, height: t.font.ascent + t.font.descent, color: #ffffff);
    "#;
    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation");
    let (expanded, _) = compile_to_graph(&doc).expect("Graph compilation");

    let r_id = expanded.roots[2];
    let r_w = layout.get_value(r_id, "width").and_then(|v| v.as_f64()).unwrap();
    let r_h = layout.get_value(r_id, "height").and_then(|v| v.as_f64()).unwrap();

    let f_node = expanded.roots[0];
    let f_lh = layout.get_value(f_node, "line_height").and_then(|v| v.as_f64()).unwrap();
    let f_ascent = layout.get_value(f_node, "ascent").and_then(|v| v.as_f64()).unwrap();
    let f_descent = layout.get_value(f_node, "descent").and_then(|v| v.as_f64()).unwrap();

    assert!((r_w - f_lh).abs() < 1e-4);
    assert!((r_h - (f_ascent + f_descent)).abs() < 1e-4);
}

#[test]
fn test_component_custom_alias_declaration_and_evaluation() {
    let input = r#"
    \Component Card(x: Distance = 10px, y: Distance = 20px, width: Distance = 100px, height: Distance = 50px) {
        \alias right = x + width;
        \alias bottom = y + height;
        \Rect(x: x, y: y, width: width, height: height, color: #ff0000)
    }

    \Card(x: 30px, width: 200px)
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation");
    let (expanded, graph) = compile_to_graph(&doc).expect("Graph compilation");

    let card_id = expanded.roots[0];
    let card_node = expanded.get_node(card_id).unwrap();

    // Check authored expressions
    assert_eq!(
        card_node.authored_ports.get("right").map(|e| e.to_string()),
        Some("x + width".to_string())
    );
    assert_eq!(
        card_node.authored_ports.get("bottom").map(|e| e.to_string()),
        Some("y + height".to_string())
    );

    // Check evaluated layout values
    let right_val = layout.get_value(card_id, "right").and_then(|v| v.as_f64()).unwrap();
    let bottom_val = layout.get_value(card_id, "bottom").and_then(|v| v.as_f64()).unwrap();
    assert_eq!(right_val, 230.0); // 30 + 200
    assert_eq!(bottom_val, 70.0);  // 20 + 50

    // Check resolved node in layout
    let resolved_card = layout.get_node(card_id).unwrap();
    assert_eq!(resolved_card.formulas.get("right").map(String::as_str), Some("x + width"));
    assert_eq!(resolved_card.formulas.get("bottom").map(String::as_str), Some("y + height"));
    assert_eq!(resolved_card.properties.get("right"), Some(&directedtype::compiler::Value::Distance(230.0)));
    assert_eq!(resolved_card.properties.get("bottom"), Some(&directedtype::compiler::Value::Distance(70.0)));

    // Check graph dependencies
    let var_right = VarId::new(card_id, "right");
    let var_x = VarId::new(card_id, "x");
    let var_width = VarId::new(card_id, "width");
    assert_eq!(graph.upstream_of(&var_right).unwrap(), &[var_width, var_x]);
}

#[test]
fn test_component_immutable_alias_error() {
    let input = r#"
    \Component Card(x: Distance = 0, y: Distance = 0, width: Distance = 100px, height: Distance = 50px) {
        \alias right = x + width;
        \Rect(x: x, y: y, width: width, height: height, color: #ff0000)
    }

    \Card(right: 300px)
    "#;

    let doc = parse(input).expect("Failed to parse");
    let err = compile_to_graph(&doc).expect_err("Should fail when passing alias port");
    match err {
        directedtype::compiler::CompileError::ImmutableAliasPort { node, port, .. } => {
            assert_eq!(node, "Card");
            assert_eq!(port, "right");
        }
        _ => panic!("Expected ImmutableAliasPort error, got {:?}", err),
    }
}

#[test]
fn test_primitive_immutable_alias_error() {
    let input = r#"
    \Rect(x: 10px, y: 10px, width: 100px, height: 50px, right: 110px, color: #ff0000)
    "#;

    let doc = parse(input).expect("Failed to parse");
    let err = compile_to_graph(&doc).expect_err("Should fail when passing spatial alias to primitive");
    match err {
        directedtype::compiler::CompileError::ImmutableAliasPort { node, port, .. } => {
            assert_eq!(node, "Rect");
            assert_eq!(port, "right");
        }
        _ => panic!("Expected ImmutableAliasPort error, got {:?}", err),
    }
}

#[test]
fn test_alias_interdependency_and_downstream_dependency() {
    let input = r#"
    \Component Card(x: Distance = 10px, width: Distance = 100px) {
        \alias right = x + width;
        \alias center_x = (x + right) / 2;
        \Rect(x: x, y: 0, width: width, height: 50px, color: #00ff00)
    }

    \let c = \Card(x: 20px, width: 80px);
    \Rect(x: c.center_x, y: 100px, width: 50px, height: 50px, color: #0000ff)
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation");

    let card_node = layout.nodes.iter().find(|n| n.name == "Card").expect("Card node");
    let target_rect = layout.nodes.iter().find(|n| n.rect.y == 100.0).expect("Rect node");

    let right = card_node.properties.get("right").and_then(|v| v.as_f64()).unwrap();
    let center_x = card_node.properties.get("center_x").and_then(|v| v.as_f64()).unwrap();

    assert_eq!(right, 100.0); // 20 + 80
    assert_eq!(center_x, 60.0); // (20 + 100) / 2
    assert_eq!(target_rect.rect.x, 60.0);
}

#[test]
fn test_duplicate_alias_error() {
    // Alias shadows parameter
    let input1 = r#"
    \Component Card(width: Distance = 100px) {
        \alias width = 200px;
        \Rect(x: 0, y: 0, width: width, height: 50px, color: #ff0000)
    }
    \Card
    "#;
    let doc1 = parse(input1).expect("parse ok");
    let err1 = compile_to_graph(&doc1).expect_err("Should error on alias shadowing parameter");
    match err1 {
        directedtype::compiler::CompileError::DuplicatePort { port, .. } => assert_eq!(port, "width"),
        _ => panic!("Expected DuplicatePort, got {:?}", err1),
    }

    // Duplicate alias declarations
    let input2 = r#"
    \Component Card(w: Distance = 100px) {
        \alias right = w;
        \alias right = w + 10px;
        \Rect(x: 0, y: 0, width: w, height: 50px, color: #ff0000)
    }
    \Card
    "#;
    let doc2 = parse(input2).expect("parse ok");
    let err2 = compile_to_graph(&doc2).expect_err("Should error on duplicate alias");
    match err2 {
        directedtype::compiler::CompileError::DuplicatePort { port, .. } => assert_eq!(port, "right"),
        _ => panic!("Expected DuplicatePort, got {:?}", err2),
    }
}

#[test]
fn test_reserved_parent_alias_error() {
    let input = r#"
    \Component Card() {
        \alias parent = 10px;
        \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #ff0000)
    }
    \Card
    "#;
    let doc = parse(input).expect("parse ok");
    let err = compile_to_graph(&doc).expect_err("Should error on reserved alias 'parent'");
    match err {
        directedtype::compiler::CompileError::ReservedPort { port, .. } => assert_eq!(port, "parent"),
        _ => panic!("Expected ReservedPort, got {:?}", err),
    }
}

#[test]
fn test_component_key_purity_rejects_spatial_port_error() {
    let input = r#"
    \Rect(width / 2; x: 0, y: 0, width: 100px, height: 50px, color: #ff0000)
    "#;
    let doc = parse(input).expect("parse ok");
    let err = directedtype::evaluate_document(&doc).expect_err("Should reject spatial port in key");
    match err {
        directedtype::compiler::CompileError::InvalidComponentKeyDependency { node, name, .. } => {
            assert_eq!(node, "Rect");
            assert_eq!(name, "width");
        }
        _ => panic!("Expected InvalidComponentKeyDependency, got {:?}", err),
    }

    let input_member = r#"
    \Rect(self.height; x: 0, y: 0, width: 100px, height: 50px, color: #ff0000)
    "#;
    let doc_member = parse(input_member).expect("parse ok");
    let err_member = directedtype::evaluate_document(&doc_member).expect_err("Should reject self.height in key");
    match err_member {
        directedtype::compiler::CompileError::InvalidComponentKeyDependency { node, name, .. } => {
            assert_eq!(node, "Rect");
            assert_eq!(name, "height");
        }
        _ => panic!("Expected InvalidComponentKeyDependency, got {:?}", err_member),
    }

    let input_parent = r#"
    \Component Container {
        \Rect(parent.x; x: 0, y: 0, width: 50px, height: 50px, color: #000000)
    }
    \Container
    "#;
    let doc_parent = parse(input_parent).expect("parse ok");
    let err_parent = directedtype::evaluate_document(&doc_parent).expect_err("Should reject parent.x in key");
    match err_parent {
        directedtype::compiler::CompileError::InvalidComponentKeyDependency { node, name, .. } => {
            assert_eq!(node, "Rect");
            assert_eq!(name, "x");
        }
        _ => panic!("Expected InvalidComponentKeyDependency, got {:?}", err_parent),
    }
}

#[test]
fn test_component_key_purity_rejects_lexical_let_formula_error() {
    let input = r#"
    \Component Grid {
        \let cell_width = 50px;
        \Rect(cell_width; x: 0, y: 0, width: 50px, height: 50px, color: #ffffff)
    }
    \Grid
    "#;
    let doc = parse(input).expect("parse ok");
    let err = directedtype::evaluate_document(&doc).expect_err("Should reject let variable in key");
    match err {
        directedtype::compiler::CompileError::InvalidComponentKeyDependency { node, name, .. } => {
            assert_eq!(node, "Rect");
            assert_eq!(name, "cell_width");
        }
        _ => panic!("Expected InvalidComponentKeyDependency, got {:?}", err),
    }
}

#[test]
fn test_component_private_state_port_rejected() {
    let input = r#"
    \Component Counter {
        \state count: Integer = 0;
        \Rect(x: 0, y: 0, width: 100px, height: 40px, color: #000000)
    }
    \Counter(count: 10)
    "#;
    let doc = parse(input).expect("parse ok");
    let err = directedtype::evaluate_document(&doc).expect_err("Should reject caller passing private state port");
    match err {
        directedtype::compiler::CompileError::PrivateStatePort { node, port, .. } => {
            assert_eq!(node, "Counter");
            assert_eq!(port, "count");
        }
        _ => panic!("Expected PrivateStatePort, got {:?}", err),
    }
}

#[test]
fn test_component_state_evaluates_initial_defaults_in_layout_dag() {
    let input = r#"
    \Component Counter {
        \state count: Integer = 5;
        \state is_active: Boolean = true;
        \Rect(
            x: 0,
            y: 0,
            width: count * 20px,
            height: 40px,
            color: is_active ? #3b82f6 : #1e293b
        )
    }
    \Counter
    "#;
    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation should succeed");

    assert_eq!(layout.nodes.len(), 2);
    let counter_node = &layout.nodes[0];
    let rect_node = &layout.nodes[1];

    assert_eq!(counter_node.name, "Counter");
    assert_eq!(rect_node.name, "Rect");

    // Rect width should be count (5) * 20px = 100.0
    assert_eq!(rect_node.rect.width, 100.0);
    // Rect color should be "#3b82f6"
    assert_eq!(
        rect_node.properties.get("color"),
        Some(&Value::Color("#3b82f6".to_string()))
    );

    // Counter state values in layout values
    assert_eq!(
        layout.get_value(counter_node.id, "count"),
        Some(&Value::Integer(5))
    );
    assert_eq!(
        layout.get_value(counter_node.id, "is_active"),
        Some(&Value::Bool(true))
    );
}

#[test]
fn test_top_level_state_evaluates_in_window() {
    let input = r#"
    \state global_margin: Distance = 30px;
    \Rect(x: global_margin, y: global_margin, width: 200px, height: 100px, color: #ff0000)
    "#;
    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation should succeed");

    assert_eq!(layout.nodes.len(), 1);
    let rect_node = &layout.nodes[0];
    assert_eq!(rect_node.rect.x, 30.0);
    assert_eq!(rect_node.rect.y, 30.0);

    assert_eq!(
        layout.get_value(directedtype::compiler::NodeId::WINDOW, "global_margin"),
        Some(&Value::Distance(30.0))
    );
}

#[test]
fn test_structured_key_lookup_and_evaluation() {
    let input = r#"
    \Component TableView {
        \state selected_row: Integer = 1;
        \Rect("header"; x: 0, y: 0, width: 100px, height: 30px, color: #ffffff)
        \Rect(0, 0; x: 0, y: 30px, width: 50px, height: 30px, color: #ffffff)
        \Rect(selected_row, 0; x: 0, y: 60px, width: 50px, height: 30px, color: #ffffff)
    }
    \TableView
    "#;
    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("Layout evaluation should succeed");

    let table_id = layout.roots[0];

    // Find header by string key
    let header_node = layout.find_by_key(Some(table_id), &ComponentKey::string("header"));
    assert!(header_node.is_some());
    assert_eq!(header_node.unwrap().rect.y, 0.0);

    // Find cell (0, 0) by tuple key
    let cell_0_0 = layout.find_by_key(
        Some(table_id),
        &ComponentKey::tuple(&[Expr::integer(0), Expr::integer(0)]),
    );
    assert!(cell_0_0.is_some());
    assert_eq!(cell_0_0.unwrap().rect.y, 30.0);

    // Find cell (selected_row, 0) which evaluated to (1, 0)
    let cell_1_0 = layout.find_by_key(
        Some(table_id),
        &ComponentKey::tuple(&[Expr::integer(1), Expr::integer(0)]),
    );
    assert!(cell_1_0.is_some());
    assert_eq!(cell_1_0.unwrap().rect.y, 60.0);
}

#[test]
fn test_state_reserved_parent_and_duplicate_error() {
    let input_reserved = r#"
    \Component TestComp {
        \state parent: Integer = 0;
        \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #ff0000)
    }
    \TestComp
    "#;
    let doc_res = parse(input_reserved).expect("parse ok");
    let err_res = directedtype::evaluate_document(&doc_res).expect_err("Should reject reserved state 'parent'");
    match err_res {
        directedtype::compiler::CompileError::ReservedPort { port, .. } => assert_eq!(port, "parent"),
        _ => panic!("Expected ReservedPort, got {:?}", err_res),
    }

    let input_dup = r#"
    \Component TestComp {
        \state count: Integer = 0;
        \state count: Integer = 1;
        \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #ff0000)
    }
    \TestComp
    "#;
    let doc_dup = parse(input_dup).expect("parse ok");
    let err_dup = directedtype::evaluate_document(&doc_dup).expect_err("Should reject duplicate state");
    match err_dup {
        directedtype::compiler::CompileError::DuplicatePort { port, .. } => assert_eq!(port, "count"),
        _ => panic!("Expected DuplicatePort, got {:?}", err_dup),
    }
}

#[test]
fn test_raw_text_passed_directly_to_component_children() {
    let input = r#"
    \env font = \Font(size: 16px);

    \Component Card(x: Distance = 0, y: Distance = 0, padding_x: Distance = 24px, padding_y: Distance = 18px) {
        \Rect(x: 10px, y: 10px, width: 300px, height: 100px, color: #1e293b)
        \Children(
            x: left + padding_x,
            y: top + padding_y
        )
    }

    \Card { Hello world! }
    "#;

    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("evaluate ok");

    let text_node = layout.nodes.iter().find(|n| n.name == "Text").expect("Text node found");
    assert_eq!(text_node.text_content.as_deref(), Some("Hello world!"));
    assert_eq!(text_node.rect.x, 24.0); // left (0) + 24
    assert_eq!(text_node.rect.y, 18.0); // top (0) + 18
}

#[test]
fn test_component_def_param_helpers() {
    let input = r#"
    \Component TestComp(a: String, b: Distance = 10px, c: Color) {
        \Rect(width: 100px, height: 100px)
    }
    "#;
    let doc = parse(input).expect("parse ok");
    let comp = match &doc.items[0] {
        directedtype::ast::Item::Component(c) => c,
        _ => panic!("Expected component"),
    };

    let all_params = comp.param_names();
    assert_eq!(all_params.len(), 3);
    assert!(all_params.contains("a"));
    assert!(all_params.contains("b"));
    assert!(all_params.contains("c"));

    let req_params = comp.required_param_names();
    assert_eq!(req_params.len(), 2);
    assert!(req_params.contains("a"));
    assert!(req_params.contains("c"));
    assert!(!req_params.contains("b"));

    let opt_params = comp.optional_param_names();
    assert_eq!(opt_params.len(), 1);
    assert!(opt_params.contains("b"));

    assert!(comp.has_defaults());
}

#[test]
fn test_overload_error_formatting() {
    use directedtype::compiler::error::{AmbiguousOverloadDetails, CompileError, NoMatchingOverloadDetails};
    use directedtype::span::Span;

    let err1 = CompileError::PotentiallyAmbiguousOverloads(Box::new(AmbiguousOverloadDetails {
        name: "Card".to_string(),
        signature_a: vec!["text".to_string(), "width".to_string()],
        signature_b: vec!["text".to_string(), "height".to_string()],
        witness_overlap: vec!["text".to_string()],
        span: Span::new(10, 20),
        second_span: Span::new(30, 40),
    }));
    assert_eq!(err1.span(), Span::new(10, 20));
    assert!(err1.to_string().contains("Potentially ambiguous overloads for component 'Card'"));

    let err2 = CompileError::NoMatchingOverload(Box::new(NoMatchingOverloadDetails {
        name: "Card".to_string(),
        provided_ports: vec!["width".to_string()],
        available_signatures: vec![vec!["height".to_string()]],
        span: Span::new(5, 15),
    }));
    assert_eq!(err2.span(), Span::new(5, 15));
    assert!(err2.to_string().contains("No matching overload for component 'Card'"));

    let err3 = CompileError::DuplicateOverloadSignature {
        name: "Card".to_string(),
        signature: vec!["width".to_string()],
        span: Span::new(1, 10),
        second_span: Span::new(20, 30),
    };
    assert_eq!(err3.span(), Span::new(1, 10));
    assert!(err3.to_string().contains("Duplicate overload signature for component 'Card'"));
}

#[test]
fn test_overload_definition_time_ambiguity_rejected() {
    let input = r#"
    \Component Card(text: String, width: Distance = 0) {
        \Rect(width: width, height: 100px)
    }
    \Component Card(text: String, height: Distance = 0) {
        \Rect(width: 100px, height: height)
    }
    \Card(text: "Hello")
    "#;
    let doc = parse(input).expect("Failed to parse");
    let err = directedtype::evaluate_document(&doc).expect_err("Ambiguous overloads should fail at definition time");
    match err {
        CompileError::PotentiallyAmbiguousOverloads(details) => {
            assert_eq!(details.name, "Card");
            assert_eq!(details.witness_overlap, vec!["text"]);
        }
        other => panic!("Expected PotentiallyAmbiguousOverloads, got {:?}", other),
    }
}

#[test]
fn test_overload_subset_ambiguity_rejected() {
    let input = r#"
    \Component Box(width: Distance = 100px) {
        \Rect(width: width, height: 100px)
    }
    \Component Box() {
        \Rect(width: 50px, height: 50px)
    }
    \Box()
    "#;
    let doc = parse(input).expect("Failed to parse");
    let err = directedtype::evaluate_document(&doc).expect_err("Subset overlap should fail at definition time");
    match err {
        CompileError::PotentiallyAmbiguousOverloads(details) => {
            assert_eq!(details.name, "Box");
            assert!(details.witness_overlap.is_empty());
        }
        other => panic!("Expected PotentiallyAmbiguousOverloads, got {:?}", other),
    }
}

#[test]
fn test_overload_duplicate_signature_rejected() {
    let input = r#"
    \Component Foo(x: Distance) {
        \Rect(width: x, height: 10px)
    }
    \Component Foo(x: Distance) {
        \Rect(width: x, height: 20px)
    }
    \Foo(x: 10px)
    "#;
    let doc = parse(input).expect("Failed to parse");
    let err = directedtype::evaluate_document(&doc).expect_err("Duplicate signature should fail at definition time");
    match err {
        CompileError::DuplicateOverloadSignature { name, signature, .. } => {
            assert_eq!(name, "Foo");
            assert_eq!(signature, vec!["x"]);
        }
        other => panic!("Expected DuplicateOverloadSignature, got {:?}", other),
    }
}

#[test]
fn test_overload_non_overlapping_defaults_allowed() {
    let input = r#"
    \Component Card(text: String = "Default", width: Distance) {
        \Rect(x: 0, y: 0, width: width, height: 50px, color: #111111)
    }
    \Component Card(text: String = "Default", height: Distance) {
        \Rect(x: 0, y: 0, width: 50px, height: height, color: #222222)
    }

    \Card(width: 200px)
    \Card(height: 120px)
    "#;
    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Disjoint overloads should compile and evaluate");
    assert_eq!(layout.roots.len(), 2);

    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].rect.width, 200.0);
    assert_eq!(rects[0].rect.height, 50.0);
    assert_eq!(rects[1].rect.width, 50.0);
    assert_eq!(rects[1].rect.height, 120.0);
}

#[test]
fn test_overload_no_matching_overload_diagnostic() {
    let input = r#"
    \Component Card(width: Distance) {
        \Rect(width: width, height: 50px)
    }
    \Component Card(height: Distance) {
        \Rect(width: 50px, height: height)
    }

    \Card(color: #ffffff)
    "#;
    let doc = parse(input).expect("Failed to parse");
    let err = directedtype::evaluate_document(&doc).expect_err("Missing matching overload should return NoMatchingOverload");
    match err {
        CompileError::NoMatchingOverload(details) => {
            assert_eq!(details.name, "Card");
            assert_eq!(details.provided_ports, vec!["color"]);
            assert_eq!(details.available_signatures.len(), 2);
        }
        other => panic!("Expected NoMatchingOverload, got {:?}", other),
    }
}

#[test]
fn test_overload_dom_integration() {
    use directedtype::dom::Dom;

    let valid_input = r#"
    \Component Card(width: Distance) { \Rect(x: 0, y: 0, width: width, height: 50px, color: #000) }
    \Component Card(height: Distance) { \Rect(x: 0, y: 0, width: 50px, height: height, color: #000) }
    \Card(width: 100px)
    "#;
    let doc = parse(valid_input).expect("Failed to parse");
    let dom = Dom::from_document(&doc).expect("Dom should register disjoint overloads");
    let roundtrip_doc = dom.to_document().expect("Dom to_document roundtrip");

    let comp_count = roundtrip_doc.items.iter().filter(|i| matches!(i, directedtype::ast::Item::Component(_))).count();
    assert_eq!(comp_count, 2, "Roundtripped document should preserve both overloads");

    let invalid_input = r#"
    \Component Card(width: Distance = 10px) { \Rect(x: 0, y: 0, width: width, height: 50px, color: #000) }
    \Component Card(height: Distance = 20px) { \Rect(x: 0, y: 0, width: 50px, height: height, color: #000) }
    "#;
    let doc_bad = parse(invalid_input).expect("Failed to parse");
    assert!(Dom::from_document(&doc_bad).is_err(), "Dom should reject ambiguous overloads");
}

#[test]
fn test_overload_exact_selection_at_call_site() {
    let input = r#"
    \Component Badge(text: String) {
        \Rect(x: 0, y: 0, width: 100px, height: 20px, color: #111111)
    }
    \Component Badge(text: String, count: Distance) {
        \Rect(x: 0, y: 0, width: 150px, height: count, color: #222222)
    }
    \Component Badge(icon: String, count: Distance) {
        \Rect(x: 0, y: 0, width: 200px, height: count, color: #333333)
    }

    \Badge(text: "Simple")
    \Badge(text: "Counted", count: 35px)
    \Badge(icon: "star", count: 45px)
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Overload selection should succeed");
    assert_eq!(layout.roots.len(), 3);

    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 3);
    assert_eq!(rects[0].rect.width, 100.0);
    assert_eq!(rects[0].rect.height, 20.0);
    assert_eq!(rects[1].rect.width, 150.0);
    assert_eq!(rects[1].rect.height, 35.0);
    assert_eq!(rects[2].rect.width, 200.0);
    assert_eq!(rects[2].rect.height, 45.0);
}

#[test]
fn test_overload_env_parameter_satisfaction() {
    let input = r#"
    \let theme_val = "dark";
    \env theme = theme_val;

    \Component ThemedBox(env theme: String, width: Distance) {
        \Rect(x: 0, y: 0, width: width, height: 40px, color: #101010)
    }
    \Component ThemedBox(width: Distance, height: Distance) {
        \Rect(x: 0, y: 0, width: width, height: height, color: #202020)
    }

    \ThemedBox(width: 80px)
    \ThemedBox(width: 80px, height: 60px)
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Env-satisfied overload should resolve cleanly");
    assert_eq!(layout.roots.len(), 2);

    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);
    // Overload 1 (env theme)
    assert_eq!(rects[0].rect.width, 80.0);
    assert_eq!(rects[0].rect.height, 40.0);
    // Overload 2 (width + height)
    assert_eq!(rects[1].rect.width, 80.0);
    assert_eq!(rects[1].rect.height, 60.0);
}

#[test]
fn test_overload_card_in_hstack_no_cycle() {
    let input = r#"
    \Component HBox(x: Distance = 0) {
        \alias width = max(children.right);
        \alias right = x + width;
        \Rect(x: 0, y: 0, width: width, height: 60px, color: #000000)
        \Children(
            x: prev ? prev.right + 10px : left
        )
    }

    \Component Card(x: Distance = 0, y: Distance = 0, width: Distance) {
        \alias right = x + width;
        \Rect(x: x, y: y, width: width, height: 50px, color: #111111)
    }

    \Component Card(x: Distance = 0, y: Distance = 0) {
        \let resolved_width = parent.width;
        \alias right = x + resolved_width;
        \Rect(x: x, y: y, width: resolved_width, height: 50px, color: #222222)
    }

    \HBox() {
        \Card(width: 150px)
        \Card(width: 200px)
    }
    "#;

    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc)
        .expect("Fixed Card overload in HBox should not produce cyclic dependency");
    assert_eq!(layout.roots.len(), 1);

    let hbox_node = &layout.nodes[layout.roots[0].0];
    assert_eq!(hbox_node.name, "HBox");
    // HBox width should be 150 + 10 + 200 = 360
    assert_eq!(hbox_node.rect.width, 360.0);
}

#[test]
fn test_text_with_inline_link_spans() {
    let input = r#"
    \Text(x: 0, y: 0, width: 400px, font: \Font(size: 16px)) {
        Visit \Link(url: "https://www.google.com"){Google} today
    }
    "#;
    let doc = parse(input).expect("Failed to parse Text with Link");
    let layout = directedtype::evaluate_document(&doc).expect("Failed to evaluate layout");
    assert_eq!(layout.roots.len(), 1);

    let text_node = &layout.nodes[layout.roots[0].0];
    assert_eq!(text_node.name, "Text");
    assert_eq!(text_node.text_content.as_deref(), Some("Visit Google today"));

    // Verify text spans
    assert_eq!(text_node.text_spans.len(), 3);

    // Span 0: "Visit "
    assert_eq!(text_node.text_spans[0].range, 0..6);
    assert_eq!(text_node.text_spans[0].node_id, None);
    assert_eq!(text_node.text_spans[0].style.url, None);

    // Span 1: "Google" (associated with Link node)
    assert_eq!(text_node.text_spans[1].range, 6..12);
    let link_node_id = text_node.text_spans[1].node_id.expect("Expected Link node ID on span");
    assert_eq!(text_node.text_spans[1].style.url.as_deref(), Some("https://www.google.com"));
    assert_eq!(text_node.text_spans[1].style.color.as_deref(), Some("#1a73e8"));
    assert!(text_node.text_spans[1].style.underline);
    assert_eq!(text_node.text_spans[1].style.cursor, Some(directedtype::compiler::CursorKind::Pointer));

    // Span 2: " today"
    assert_eq!(text_node.text_spans[2].range, 12..18);
    assert_eq!(text_node.text_spans[2].node_id, None);

    // Verify Link child node in hierarchy
    assert!(text_node.children.contains(&link_node_id));
    let link_node = &layout.nodes[link_node_id.0];
    assert_eq!(link_node.name, "Link");
    assert_eq!(link_node.text_content.as_deref(), Some("Google"));

    // Verify span lookup helper
    assert_eq!(text_node.span_for_node(link_node_id), Some(&text_node.text_spans[1]));
}

#[test]
fn test_text_with_custom_styled_link_span() {
    let input = r#"
    \Text(x: 0, y: 0, font: \Font(size: 16px)) {
        Check \Link(url: "https://github.com", color: #2563eb, underline: false){GitHub}
    }
    "#;
    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Failed to evaluate");

    let text_node = &layout.nodes[layout.roots[0].0];
    assert_eq!(text_node.text_content.as_deref(), Some("Check GitHub"));
    assert_eq!(text_node.text_spans.len(), 2);

    let link_span = &text_node.text_spans[1];
    assert_eq!(link_span.range, 6..12);
    assert_eq!(link_span.style.url.as_deref(), Some("https://github.com"));
    assert_eq!(link_span.style.color.as_deref(), Some("#2563eb"));
    assert!(!link_span.style.underline);
    assert_eq!(link_span.style.cursor, Some(directedtype::compiler::CursorKind::Pointer));
}

#[test]
fn test_plain_text_has_default_span() {
    let input = r#"\Text(x: 0, y: 0, font: \Font(size: 16px)) { Plain text here }"#;
    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Failed to evaluate");

    let text_node = &layout.nodes[layout.roots[0].0];
    assert_eq!(text_node.text_content.as_deref(), Some("Plain text here"));
    assert_eq!(text_node.text_spans.len(), 1);
    assert_eq!(text_node.text_spans[0].range, 0..15);
    assert_eq!(text_node.text_spans[0].node_id, None);
    assert_eq!(text_node.text_spans[0].style, directedtype::compiler::SpanStyle::default());
}

#[test]
fn test_rect_bounding_union() {
    use directedtype::compiler::Rect;

    assert_eq!(Rect::bounding_union(&[]), None);

    let r1 = Rect::new(10.0, 5.0, 100.0, 20.0);
    assert_eq!(Rect::bounding_union(&[r1]), Some(r1));

    let r2 = Rect::new(0.0, 30.0, 80.0, 25.0);
    // Combined: min_x = 0, min_y = 5, max_x = 110, max_y = 55
    // width = 110, height = 50
    let union = Rect::bounding_union(&[r1, r2]).expect("Expected union");
    assert_eq!(union.x, 0.0);
    assert_eq!(union.y, 5.0);
    assert_eq!(union.width, 110.0);
    assert_eq!(union.height, 50.0);
}

#[test]
fn test_single_line_link_fragments_projection() {
    let input = r#"\Text(x: 0, y: 0, width: 500px, font: \Font(size: 16px)) { Visit \Link(url: "https://google.com"){Google} now }"#;
    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Failed to evaluate");

    let text_node = &layout.nodes[layout.roots[0].0];
    assert_eq!(text_node.text_spans.len(), 3);

    let link_child_id = text_node.text_spans[1].node_id.expect("Expected child node id");
    let link_node = layout.get_node(link_child_id).expect("Link node should exist");

    assert_eq!(link_node.fragments.len(), 1);
    let frag = link_node.fragments[0];
    assert!(frag.x > 0.0, "Expected positive x, got {}", frag.x);
    assert!(frag.width > 20.0, "Expected positive width, got {}", frag.width);
    assert!(frag.height > 10.0, "Expected positive height, got {}", frag.height);

    assert_eq!(link_node.rect, frag);
    assert_eq!(link_node.properties.get("url").and_then(|v| v.as_str()), Some("https://google.com"));
    assert_eq!(link_node.properties.get("cursor").and_then(|v| v.as_str()), Some("Pointer"));
}

#[test]
fn test_multiline_wrapped_link_fragments_projection() {
    // Narrow width forces the link phrase to wrap across line boundaries
    let input = r#"\Text(x: 0, y: 0, width: 160px, font: \Font(size: 16px)) { Welcome and visit our \Link(url: "https://example.com"){comprehensive guide to documentation} today }"#;
    let doc = parse(input).expect("Failed to parse");
    let layout = directedtype::evaluate_document(&doc).expect("Failed to evaluate");

    let text_node = &layout.nodes[layout.roots[0].0];
    let link_span = text_node.text_spans.iter().find(|s| s.node_id.is_some()).expect("Expected link span");
    let link_node = layout.get_node(link_span.node_id.unwrap()).expect("Link node should exist");

    assert!(
        link_node.fragments.len() >= 2,
        "Expected multi-line link to produce at least 2 fragments, got {}",
        link_node.fragments.len()
    );

    let frag1 = link_node.fragments[0];
    let frag2 = link_node.fragments[1];

    // Frag 1 is on line 1, Frag 2 is on line 2 (strictly below)
    assert!(frag1.y < frag2.y, "Frag 1 y ({}) should be < Frag 2 y ({})", frag1.y, frag2.y);
    assert!(frag1.width > 0.0);
    assert!(frag2.width > 0.0);

    // Bounding union contains both fragments
    assert_eq!(link_node.rect, directedtype::compiler::Rect::bounding_union(&link_node.fragments).unwrap());
    assert!(link_node.rect.height >= frag1.height + frag2.height);
}

#[test]
fn test_missing_size_on_text_yields_compile_error() {
    let input = r#"\Text { Hello missing font }"#;
    let doc = parse(input).expect("parse ok");
    let err = compile_to_graph(&doc).unwrap_err();
    match err {
        directedtype::compiler::CompileError::MissingPort { node, port, .. } => {
            assert_eq!(node, "Text");
            assert_eq!(port, "font");
        }
        other => panic!("Expected MissingPort on Text font, got: {:?}", other),
    }
}

#[test]
fn test_missing_size_on_font_yields_compile_error() {
    let input = r#"\let f = \Font(weight: 500);"#;
    let doc = parse(input).expect("parse ok");
    let err = compile_to_graph(&doc).unwrap_err();
    match err {
        directedtype::compiler::CompileError::MissingPort { node, port, .. } => {
            assert_eq!(node, "Font");
            assert_eq!(port, "size");
        }
        other => panic!("Expected MissingPort on Font size, got: {:?}", other),
    }
}

#[test]
fn test_font_rejects_name_port_error() {
    let input = r#"\let f = \Font(name: "Times New Roman", size: 16px);"#;
    let doc = parse(input).expect("parse ok");
    let err = compile_to_graph(&doc).expect_err("Expected compile error for name on Font");
    match err {
        directedtype::compiler::CompileError::NoMatchingOverload(details) => {
            assert_eq!(details.name, "Font");
            assert!(details.provided_ports.contains(&"name".to_string()));
            assert!(details.available_signatures.iter().any(|sig| sig.contains(&"family".to_string())));
        }
        other => panic!("Expected NoMatchingOverload CompileError, got: {:?}", other),
    }
}

#[test]
fn test_env_font_rejects_name_port_error() {
    let input = r#"\env font = \Font(name: "Arial", size: 12px);"#;
    let doc = parse(input).expect("parse ok");
    let err = compile_to_graph(&doc).expect_err("Expected compile error for name on env font");
    match err {
        directedtype::compiler::CompileError::NoMatchingOverload(details) => {
            assert_eq!(details.name, "Font");
            assert!(details.provided_ports.contains(&"name".to_string()));
        }
        other => panic!("Expected NoMatchingOverload CompileError, got: {:?}", other),
    }
}

#[test]
fn test_font_rejects_unknown_ports() {
    let input = r#"\let f = \Font(size: 16px, bogus: #ff0000);"#;
    let doc = parse(input).expect("parse ok");
    let err = compile_to_graph(&doc).expect_err("Expected compile error for bogus port on Font");
    match err {
        directedtype::compiler::CompileError::NoMatchingOverload(details) => {
            assert_eq!(details.name, "Font");
            assert!(details.provided_ports.contains(&"bogus".to_string()));
        }
        other => panic!("Expected NoMatchingOverload CompileError, got: {:?}", other),
    }
}

#[test]
fn test_font_color_default_and_inheritance() {
    let input = r#"
    \let f0 = \Font(size: 16px);
    \let f1 = \Font(size: 16px, color: #dc2626);
    \let f2 = \Font(font: f1, size: 20px);
    \env font = f1;
    \let f3 = \Font(weight: 700);
    \let f4 = \Font(font: f1, color: #1d4ed8);
    "#;
    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("layout ok");
    let font_nodes: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Font").collect();
    assert_eq!(font_nodes.len(), 5);
    assert_eq!(
        font_nodes[0].properties.get("color"),
        Some(&Value::Color("#000000".to_string()))
    );
    assert_eq!(
        font_nodes[1].properties.get("color"),
        Some(&Value::Color("#dc2626".to_string()))
    );
    assert_eq!(
        font_nodes[2].properties.get("color"),
        Some(&Value::Color("#dc2626".to_string()))
    );
    assert_eq!(
        font_nodes[3].properties.get("color"),
        Some(&Value::Color("#dc2626".to_string()))
    );
    assert_eq!(
        font_nodes[4].properties.get("color"),
        Some(&Value::Color("#1d4ed8".to_string()))
    );
}

#[test]
fn test_text_rejects_color_port() {
    let input = r#"\Text(font: \Font(size: 16px), color: #ff0000) { hi }"#;
    let doc = parse(input).expect("parse ok");
    let err = compile_to_graph(&doc).expect_err("Expected Text to reject color port");
    let msg = err.to_string();
    assert!(
        msg.contains("Node 'Text' does not accept property 'color'"),
        "Unexpected error message: {msg}"
    );
}

#[test]
fn test_span_font_color_and_link_with_italic() {
    let input = r#"
    \Span Red(env font: Font) {
        \env font = \Font(font: parent.font, color: #dc2626);
        \Children
    }
    \Span Italic(env font: Font) {
        \env font = \Font(font: parent.font, italic: true);
        \Children
    }
    \Span StyledLink(env font: Font, link_color: Color = #1a73e8) {
        \alias color = link_color;
        \alias current_color = link_color;
        \Children
    }
    \Text(x: 0, y: 0, width: 400px, font: \Font(size: 16px, color: #111111)) {
        Base \Red { red \Italic { red-italic } } \StyledLink { \Italic { link-italic } }
    }
    "#;
    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("layout ok");
    let text_node = layout.nodes.iter().find(|n| n.name == "Text").expect("Text node");
    let full = text_node.text_content.as_deref().unwrap();

    let base_span = text_node
        .text_spans
        .iter()
        .find(|s| &full[s.range.clone()] == "Base ")
        .expect("Base span");
    assert_eq!(base_span.style.color, None);

    let red_span = text_node
        .text_spans
        .iter()
        .find(|s| &full[s.range.clone()] == "red ")
        .expect("red span");
    assert_eq!(red_span.style.color.as_deref(), Some("#dc2626"));

    let red_italic = text_node
        .text_spans
        .iter()
        .find(|s| &full[s.range.clone()] == "red-italic")
        .expect("red-italic span");
    assert!(red_italic.style.italic);
    assert_eq!(red_italic.style.color.as_deref(), Some("#dc2626"));

    let link_italic = text_node
        .text_spans
        .iter()
        .find(|s| &full[s.range.clone()] == "link-italic")
        .expect("link-italic span");
    assert!(link_italic.style.italic);
    assert_eq!(link_italic.style.color.as_deref(), Some("#1a73e8"));
}

#[test]
fn test_font_accepts_line_height_port() {
    let input = r#"
    \let f = \Font(family: "Arial", size: 32px, line_height: 48px);
    \let r = \Rect(x: 0, y: 0, width: 100px, height: f.line_height, color: #ffffff);
    "#;
    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("layout ok");
    let r_node = layout.nodes.iter().find(|n| n.name == "Rect").expect("rect found");
    assert_eq!(r_node.rect.height, 48.0);
}

#[test]
fn test_font_line_height_forwarded_from_text() {
    let input = r#"
    \env font = \Font(family: "Arial", size: 32px, line_height: 52px);
    \let t = \Text(x: 0, y: 0) { Hello };
    \let r = \Rect(x: 0, y: 0, width: 100px, height: t.font.line_height, color: #ffffff);
    "#;
    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("layout ok");
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 1);
    assert_eq!(rects[0].rect.height, 52.0);
}


#[test]
fn test_missing_dimensions_on_child_rect_yields_compile_error() {
    let input = r#"
    \Box(x: 0, y: 0, width: 400px, height: 300px) {
        \Rect(x: 0, y: 0, color: #ff0000)
    }
    "#;
    let doc = parse(input).expect("parse ok");
    let err = compile_to_graph(&doc).unwrap_err();
    match err {
        directedtype::compiler::CompileError::MissingPort { node, port, .. } => {
            assert_eq!(node, "Rect");
            assert!(port == "width" || port == "height");
        }
        other => panic!("Expected MissingPort on Rect width/height, got: {:?}", other),
    }
}

#[test]
fn test_rect_rejects_children_block() {
    let input = r#"
    \Rect(x: 0, y: 0, width: 400px, height: 300px, color: #ffffff) {
        \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #ff0000)
    }
    "#;
    let doc = parse(input).expect("parse ok");
    let err = compile_to_graph(&doc).unwrap_err();
    assert!(
        err.to_string().contains("does not accept a { ... } content slot"),
        "Expected child-rejection error on Rect, got: {err:?}"
    );
}

#[test]
fn test_text_baseline_and_text_font_baseline() {
    let input = r#"
    \env font = \Font(size: 32px, family: "Arial");
    \let t = \Text(x: 10px, y: 50px, text_bounds: \TextBounds(start_at: TextStart.Ascender, end_at: TextEnd.Descender)) {
        Typography
    };
    \let guide_direct = \Rect(x: 0, y: t.baseline, width: 100px, height: 1px, color: #ff0000);
    \let guide_via_font = \Rect(x: 0, y: t.font.baseline, width: 100px, height: 1px, color: #00ff00);
    \let cap_y = \Rect(x: 0, y: t.font.baseline - t.font.cap_height, width: 100px, height: 1px, color: #0000ff);
    "#;
    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("layout ok");
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 3);
    // Both t.baseline and t.font.baseline evaluate to the exact same y coordinate
    assert_eq!(rects[0].rect.y, rects[1].rect.y);
    assert!(rects[0].rect.y > 50.0);
    // Cap height guide is above the baseline
    let expected_cap = directedtype::compiler::text::measure_font_metrics(32.0, 400.0, Some("Arial")).cap_height;
    assert!(rects[2].rect.y < rects[0].rect.y);
    assert!((rects[2].rect.y - (rects[0].rect.y - expected_cap)).abs() < 1e-4);
}

#[test]
fn test_font_family_not_found_in_font_static() {
    let input = r#"
    \Font(family: "NonExistentFontXYZ", size: 16px)
    "#;
    let doc = parse(input).expect("parse ok");
    let err = directedtype::evaluate_document(&doc).unwrap_err();
    match err {
        CompileError::FontFamilyNotFound { family, .. } => {
            assert_eq!(family, "NonExistentFontXYZ");
        }
        other => panic!("Expected FontFamilyNotFound, got: {:?}", other),
    }
}

#[test]
fn test_font_family_not_found_in_text_family_static() {
    let input = r#"
    \Text(font: \Font(family: "NonExistentFontXYZ", size: 16px)) { Hello }
    "#;
    let doc = parse(input).expect("parse ok");
    let err = directedtype::evaluate_document(&doc).unwrap_err();
    match err {
        CompileError::FontFamilyNotFound { family, .. } => {
            assert_eq!(family, "NonExistentFontXYZ");
        }
        other => panic!("Expected FontFamilyNotFound, got: {:?}", other),
    }
}

#[test]
fn test_font_family_not_found_in_text_font_static() {
    let input = r#"
    \env font = \Font(family: "NonExistentFontXYZ", size: 16px);
    \Text { Hello }
    "#;
    let doc = parse(input).expect("parse ok");
    let err = directedtype::evaluate_document(&doc).unwrap_err();
    match err {
        CompileError::FontFamilyNotFound { family, .. } => {
            assert_eq!(family, "NonExistentFontXYZ");
        }
        other => panic!("Expected FontFamilyNotFound, got: {:?}", other),
    }
}

#[test]
fn test_font_family_not_found_dynamic() {
    let input = r#"
    \let fam = "NonExistentFontXYZ";
    \Font(family: fam, size: 16px)
    "#;
    let doc = parse(input).expect("parse ok");
    let err = directedtype::evaluate_document(&doc).unwrap_err();
    match err {
        CompileError::FontFamilyNotFound { family, .. } => {
            assert_eq!(family, "NonExistentFontXYZ");
        }
        other => panic!("Expected FontFamilyNotFound, got: {:?}", other),
    }
}

#[test]
fn test_font_family_generic_and_valid_fonts_succeed() {
    let input = r#"
    \Font(family: "sans-serif", size: 16px)
    \Font(family: "serif", size: 16px)
    \Font(family: "monospace", size: 16px)
    \Font(family: "Arial", size: 16px)
    \Font(size: 16px)
    \Text(x: 0, y: 0, font: \Font(family: "sans-serif", size: 16px)) { Test }
    "#;
    let doc = parse(input).expect("parse ok");
    assert!(directedtype::evaluate_document(&doc).is_ok());
}

#[test]
fn test_dag_backed_let_over_children_and_inspector_visibility() {
    let input = r#"
    \Component Container(x: Distance = 0, y: Distance = 0) {
        \let max_w = max(children.width);
        \let total_h = sum(children.height);
        \Children(
            x: x + max_w,
            y: prev ? prev.bottom + 5px : y,
        )
        \alias width = max_w * 2;
        \alias height = total_h;
    }

    \Container {
        \Rect(width: 40px, height: 10px, color: #ff0000)
        \Rect(width: 60px, height: 20px, color: #00ff00)
    }
    "#;
    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("layout ok");

    let container = layout.nodes.iter().find(|n| n.name == "Container").expect("Container node");
    // Verify let bindings exist in properties and have evaluated values
    assert_eq!(
        container.properties.get("max_w"),
        Some(&directedtype::Value::Distance(60.0)),
        "max_w should evaluate to max(40px, 60px) = 60px"
    );
    assert_eq!(
        container.properties.get("total_h"),
        Some(&directedtype::Value::Distance(30.0)),
        "total_h should evaluate to sum(10px, 20px) = 30px"
    );
    // Verify formulas are preserved for inspector
    assert_eq!(
        container.formulas.get("max_w").map(|s| s.as_str()),
        Some("max(children.width)")
    );
    assert_eq!(
        container.formulas.get("total_h").map(|s| s.as_str()),
        Some("sum(children.height)")
    );

    // Verify children received x = container.x + max_w = 0 + 60 = 60
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].rect.x, 60.0);
    assert_eq!(rects[1].rect.x, 60.0);
}

#[test]
fn test_dag_backed_let_rejects_external_access() {
    let input = r#"
    \Component Container(x: Distance = 0, y: Distance = 0) {
        \let max_w = max(children.width);
        \Children()
    }

    \let my_container = \Container {
        \Rect(x: 0, y: 0, width: 50px, height: 50px, color: #000)
    };
    \Rect(x: my_container.max_w, y: 0, width: 20px, height: 20px, color: #fff)
    "#;
    let doc = parse(input).expect("parse ok");
    let err = directedtype::evaluate_document(&doc).unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("Node 'Container' has no public property 'max_w'"),
        "Expected error rejecting external access to private let port, got: {}",
        msg
    );
}

#[test]
fn test_dag_backed_let_rejects_child_parent_dot_access() {
    let input = r#"
    \Component Container(x: Distance = 0, y: Distance = 0) {
        \let max_w = max(children.width);
        \Children()
    }

    \Container {
        \Rect(x: parent.max_w, y: 0, width: 50px, height: 50px, color: #000)
    }
    "#;
    let doc = parse(input).expect("parse ok");
    let err = directedtype::evaluate_document(&doc).unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("Node 'Container' has no public property 'max_w'"),
        "Expected error rejecting consumer child parent.max_w, got: {}",
        msg
    );
}

#[test]
fn test_dag_backed_let_rejects_caller_override() {
    let input = r#"
    \Component Container(x: Distance = 0, y: Distance = 0) {
        \let max_w = 42px;
        \Children()
    }

    \Container(max_w: 100px) {
        \Rect(width: 10px, height: 10px, color: #000)
    }
    "#;
    let doc = parse(input).expect("parse ok");
    let err = directedtype::evaluate_document(&doc).unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("Node 'Container' has no public property 'max_w'"),
        "Expected error rejecting caller override of private let, got: {}",
        msg
    );
}

#[test]
fn test_number_to_string_builtins() {
    let input = r#"
    \let pi = 3.14159265;
    \let n1 = 123.456;
    \let small = 0.0012345;
    \let whole = 42;

    \Text(
        x: 0, y: 0,
        font: \Font(size: 14px, color: #fff), width: 100px
    ) { \(to_fixed(pi, 2)) }
    \Text(
        x: 0, y: 0,
        font: \Font(size: 14px, color: #fff), width: 100px
    ) { \(pi.to_fixed(4)) }
    \Text(
        x: 0, y: 0,
        font: \Font(size: 14px, color: #fff), width: 100px
    ) { \(whole.to_fixed(0)) }
    \Text(
        x: 0, y: 0,
        font: \Font(size: 14px, color: #fff), width: 100px
    ) { \(to_precision(n1, 4)) }
    \Text(
        x: 0, y: 0,
        font: \Font(size: 14px, color: #fff), width: 100px
    ) { \(small.to_precision(2)) }
    \Text(
        x: 0, y: 0,
        font: \Font(size: 14px, color: #fff), width: 100px
    ) { \(n1.to_precision(2)) }
    "#;

    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("evaluate ok");
    let texts: Vec<Option<String>> = layout
        .nodes
        .iter()
        .filter(|n| n.name == "Text")
        .map(|n| directedtype::compiler::text::resolve_active_rich_text(n, &layout).0)
        .collect();
    assert_eq!(texts.len(), 6);

    assert_eq!(texts[0].as_deref(), Some("3.14"));
    assert_eq!(texts[1].as_deref(), Some("3.1416"));
    assert_eq!(texts[2].as_deref(), Some("42"));
    assert_eq!(texts[3].as_deref(), Some("123.5"));
    assert_eq!(texts[4].as_deref(), Some("0.0012"));
    assert_eq!(texts[5].as_deref(), Some("120"));
}

#[test]
fn test_list_component_custom_bullet_port() {
    let input = r#"
    \use { List, Item, BulletType } from std:text/List;
    \use { Align } from std:Align;

    \env font = \Font(family: "Arial", size: 16px);

    \List(x: 10px, y: 10px, inset: 20px, width: 200px, gap: 10px, item_gap: 10px, bullet_type: BulletType.Bullet) {
        \Item{Default Bullet}
    }
    \List(x: 10px, y: 60px, inset: 20px, width: 200px, gap: 10px, item_gap: 10px, bullet_type: BulletType.Bullet, bullet: "↑") {
        \Item{Upstream}
    }
    \List(x: 10px, y: 110px, inset: 20px, width: 200px, gap: 10px, item_gap: 10px, bullet_type: BulletType.Bullet, bullet: "↓") {
        \Item{Downstream}
    }
    "#;

    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("evaluate ok");
    let texts: Vec<String> = layout
        .nodes
        .iter()
        .filter(|n| n.name == "Text")
        .filter_map(|n| directedtype::compiler::text::resolve_active_rich_text(n, &layout).0)
        .collect();

    assert!(texts.contains(&"•".to_string()), "Expected default bullet '•', got: {:?}", texts);
    assert!(texts.contains(&"↑".to_string()), "Expected custom bullet '↑', got: {:?}", texts);
    assert!(texts.contains(&"↓".to_string()), "Expected custom bullet '↓', got: {:?}", texts);
}

#[test]
fn test_component_conditional_spatial_ports() {
    let input = r#"
    \Component StyleOnly(color: Color = #112233) {
        \Children
    }

    \Component HorizontalOnly(x: Distance = 10px, width: Distance = 100px) {
        \Children
    }

    \Component CustomRight(x: Distance = 10px, width: Distance = 100px) {
        \alias right = x + width + 5px;
        \Children
    }

    \StyleOnly()
    \HorizontalOnly()
    \CustomRight()
    "#;

    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("evaluate ok");

    let style_node = layout.nodes.iter().find(|n| n.name == "StyleOnly").unwrap();
    for geom in ["x", "y", "width", "height", "z", "left", "top", "right", "bottom"] {
        assert!(
            !style_node.properties.contains_key(geom),
            "StyleOnly should not have port '{}'",
            geom
        );
    }

    let horiz_node = layout.nodes.iter().find(|n| n.name == "HorizontalOnly").unwrap();
    assert_eq!(layout.get_value(horiz_node.id, "left"), Some(&Value::Distance(10.0)));
    assert_eq!(layout.get_value(horiz_node.id, "right"), Some(&Value::Distance(110.0)));
    for missing in ["y", "height", "z", "top", "bottom"] {
        assert!(
            !horiz_node.properties.contains_key(missing),
            "HorizontalOnly should not have port '{}'",
            missing
        );
    }

    let custom_node = layout.nodes.iter().find(|n| n.name == "CustomRight").unwrap();
    assert_eq!(layout.get_value(custom_node.id, "left"), Some(&Value::Distance(10.0)));
    assert_eq!(layout.get_value(custom_node.id, "right"), Some(&Value::Distance(115.0)));
}

#[test]
fn test_distance_units_px_and_pt_and_conversions() {
    let input = r#"
    \let d_px = 16px;
    \let d_pt = 12pt;
    \let sum_d = d_px + d_pt;
    \let diff_d = d_px - 4px;
    \let scaled_d = d_px * 2.5;
    \let scaled_d2 = 3 * d_pt;
    \let ratio = sum_d / 16px;

    \let px_num = d_pt.to_px();
    \let pt_num = d_px.to_pt();
    \let px_fn = to_px(24pt);
    \let pt_fn = to_pt(32px);

    \Rect(
        x: d_pt,
        y: sum_d,
        width: scaled_d,
        height: scaled_d2,
        z: ratio.to_integer(),
        color: #000
    )
    \Text(
        x: 0,
        y: 0,
        font: \Font(size: 12pt)
    ) { \(px_num.to_fixed(0)),\(pt_num.to_fixed(0)),\(px_fn.to_fixed(0)),\(pt_fn.to_fixed(0)) }
    "#;

    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("evaluate ok");

    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    // 12pt == 12 * (96/72) = 16px
    assert_eq!(rect.rect.x, 16.0);
    // 16px + 12pt = 32px
    assert_eq!(rect.rect.y, 32.0);
    // 16px * 2.5 = 40px
    assert_eq!(rect.rect.width, 40.0);
    // 3 * 12pt = 48px
    assert_eq!(rect.rect.height, 48.0);
    // ratio = 32px / 16px = 2.0 -> to_integer() = 2
    assert_eq!(rect.z, 2.0);
    assert_eq!(rect.properties.get("z"), Some(&Value::Integer(2)));

    let text = layout.nodes.iter().find(|n| n.name == "Text").unwrap();
    assert_eq!(
        directedtype::compiler::text::resolve_active_rich_text(text, &layout).0.as_deref(),
        Some("16,12,32,24")
    );
}

#[test]
fn test_integer_vs_number_vs_distance_typing_and_conversions() {
    let input = r#"
    \Component TypedBox(
        count: Integer = 3,
        scale: Float = 1.5,
        pad: Distance = 8px
    ) {
        \let int_div = 7 / 2;
        \let as_int = int_div.to_integer();
        \let as_num = count.to_number();
        \Rect(
            x: 0,
            y: 0,
            width: pad * count * scale,
            height: (pad + 0) * as_int,
            z: count + as_int,
            color: #000
        )
    }

    \TypedBox(count: 4, scale: 2, pad: 10px)
    "#;

    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("evaluate ok");

    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    // width = 10px * 4 * 2.0 = 80px
    assert_eq!(rect.rect.width, 80.0);
    // 7 / 2 = 3.5 -> to_integer() = 3 -> height = 10px * 3 = 30px
    assert_eq!(rect.rect.height, 30.0);
    // z = 4 + 3 = 7
    assert_eq!(rect.z, 7.0);
    assert_eq!(rect.properties.get("z"), Some(&Value::Integer(7)));
}

#[test]
fn test_dimensional_analysis_rejects_invalid_operations() {
    // 1. Adding Distance and non-zero bare Integer fails
    let err_add = directedtype::evaluate_document(&parse(r#"\Rect(x: 10px + 5, y: 0, width: 10px, height: 10px, color: #000)"#).unwrap()).unwrap_err();
    assert!(
        matches!(err_add, CompileError::TypeMismatch { .. } | CompileError::Custom { .. }),
        "Expected error for 10px + 5, got: {:?}",
        err_add
    );

    // 2. Multiplying Distance by Distance fails
    let err_mul = directedtype::evaluate_document(&parse(r#"\Rect(x: 0, y: 0, width: 10px * 2px, height: 10px, color: #000)"#).unwrap()).unwrap_err();
    assert!(
        matches!(err_mul, CompileError::TypeMismatch { .. } | CompileError::Custom { .. }),
        "Expected error for 10px * 2px, got: {:?}",
        err_mul
    );

    // 3. Dividing scalar by Distance fails
    let err_div = directedtype::evaluate_document(&parse(r#"\Rect(x: 0, y: 0, width: 10 / 2px, height: 10px, color: #000)"#).unwrap()).unwrap_err();
    assert!(
        matches!(err_div, CompileError::TypeMismatch { .. } | CompileError::Custom { .. }),
        "Expected error for 10 / 2px, got: {:?}",
        err_div
    );

    // 4. Passing non-zero bare Integer to Distance port fails
    let err_port = directedtype::evaluate_document(&parse(r#"\Rect(x: 10, y: 0, width: 10px, height: 10px, color: #000)"#).unwrap()).unwrap_err();
    assert!(matches!(err_port, CompileError::TypeMismatch { .. }), "Expected TypeMismatch for x: 10, got: {:?}", err_port);

    // 5. Passing Distance to Integer port (z) fails
    let err_z = directedtype::evaluate_document(&parse(r#"\Rect(x: 0, y: 0, width: 10px, height: 10px, z: 5px, color: #000)"#).unwrap()).unwrap_err();
    assert!(matches!(err_z, CompileError::TypeMismatch { .. }), "Expected TypeMismatch for z: 5px, got: {:?}", err_z);

    // 6. Passing float Number to Integer parameter fails
    let err_int = directedtype::evaluate_document(&parse(r#"
        \Component NeedsInt(n: Integer) { \Rect(x: 0, y: 0, width: 10px, height: 10px, z: n, color: #000) }
        \NeedsInt(n: 3.5)
    "#).unwrap()).unwrap_err();
    assert!(matches!(err_int, CompileError::TypeMismatch { .. }), "Expected TypeMismatch for n: 3.5, got: {:?}", err_int);
}

#[test]
fn test_em_units_and_distance_to_float() {
    let input = r#"
    \env font = \Font(size: 20px);

    \let pad = 1.5em + 6pt;
    \let in_em = distance_to_float(pad, em);
    \let in_px = distance_to_float(pad, px);

    \Rect(
        x: 1em,
        y: pad,
        width: in_px * 1px,
        height: in_em * 10px,
        color: #000
    )
    "#;

    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("evaluate ok");
    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    // 1em = 20px
    assert_eq!(rect.rect.x, 20.0);
    // 1.5em (30px) + 6pt (8px) = 38px
    assert_eq!(rect.rect.y, 38.0);
    assert_eq!(rect.rect.width, 38.0);
    // 38px / 20px = 1.9em -> 1.9 * 10px = 19px
    assert!((rect.rect.height - 19.0).abs() < 1e-6);
}

#[test]
fn test_font_em_top_line_gap_and_gap_bottom_with_text_start_end() {
    let input = r#"
    \env font = \Font(family: "Arial", size: 120px, weight: 700);

    \let t_em = \Text(x: 0, y: 0, text_bounds: \TextBounds(start_at: TextStart.EmTop, end_at: TextEnd.Descender)) {
        Typography
    };
    \let t_gap = \Text(x: 0, y: 0, text_bounds: \TextBounds(start_at: TextStart.EmTop, end_at: TextEnd.GapBottom)) {
        Typography
    };
    \let r = \Rect(
        x: t_em.font.em_top,
        y: t_em.font.line_gap,
        width: t_em.font.gap_bottom,
        height: t_em.font.em_top + t_em.font.descent,
        color: #000
    );
    "#;

    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("evaluate ok");

    let text_nodes: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Text").collect();
    let t_em = text_nodes[0];
    let t_gap = text_nodes[1];
    let r = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();

    // EmTop to Descender has height exactly 1em (120px)
    assert!((t_em.rect.height - 120.0).abs() < 1e-4);
    assert!((r.rect.height - 120.0).abs() < 1e-4);

    // EmTop to GapBottom has height 1em + line_gap
    assert!((t_gap.rect.height - (120.0 + r.rect.y)).abs() < 1e-4);
    // gap_bottom == descent + line_gap
    let descent = 120.0 - r.rect.x;
    assert!((r.rect.width - (descent + r.rect.y)).abs() < 1e-4);
}

#[test]
fn test_children_len_and_removed_child_count_aliases() {
    // 1. children.len works in signature default, \let, and \Children
    let valid = r#"
    \Component EqualCols(x: Distance = 0, y: Distance = 0, width: Distance = 300px, count: Integer = children.len) {
        \let n = children.len;
        \Children(
            x: prev ? prev.right : left,
            y: top,
            width: width / children.len
        )
    }
    \EqualCols {
        \Rect(height: 20px, color: #111111)
        \Rect(height: 20px, color: #222222)
        \Rect(height: 20px, color: #333333)
    }
    "#;
    let doc = parse(valid).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("children.len should evaluate");
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 3);
    assert_eq!(rects[0].rect.width, 100.0);
    assert_eq!(rects[1].rect.x, 100.0);
    assert_eq!(rects[2].rect.x, 200.0);

    // 2. Removed aliases (num_children, children.count, parent.num_children) must fail
    let bad_num_children = r#"
    \Component Bad(width: Distance = 100px) {
        \Children( width: width / num_children )
    }
    \Bad { \Rect(x: 0, y: 0, height: 10px, color: #000) }
    "#;
    assert!(directedtype::evaluate_document(&parse(bad_num_children).unwrap()).is_err());

    let bad_children_count = r#"
    \Component Bad(width: Distance = 100px) {
        \Children( width: width / children.count )
    }
    \Bad { \Rect(x: 0, y: 0, height: 10px, color: #000) }
    "#;
    let err_count = directedtype::evaluate_document(&parse(bad_children_count).unwrap()).unwrap_err();
    assert!(err_count.to_string().contains("use 'children.len' for the child count"));
}

#[test]
fn test_self_in_children_and_child_keyword_removed() {
    // 1. Inside \Children(...), `self.<prop>` refers to each child receiving the ambient ports
    let centered = r#"
    \Component CenteredCol(x: Distance = 0, y: Distance = 0, width: Distance = 200px) {
        \Children(
            x: x + (width - self.width) / 2,
            y: prev ? prev.bottom + 10px : y
        )
    }
    \CenteredCol {
        \Rect(width: 60px, height: 20px, color: #111)
        \Rect(width: 120px, height: 30px, color: #222)
    }
    "#;
    let layout = directedtype::evaluate_document(&parse(centered).unwrap())
        .expect("self.<prop> inside \\Children(...) should refer to each child");
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].rect.x, 70.0); // (200 - 60) / 2
    assert_eq!(rects[0].rect.y, 0.0);
    assert_eq!(rects[1].rect.x, 40.0); // (200 - 120) / 2
    assert_eq!(rects[1].rect.y, 30.0);

    // 2. `child` is no longer a reserved keyword: referencing `child.width` without a binding fails
    let bad_child = r#"
    \Component Bad(width: Distance = 100px) {
        \Children(x: (width - child.width) / 2, y: 0)
    }
    \Bad { \Rect(width: 50px, height: 50px, color: #111) }
    "#;
    assert!(
        directedtype::evaluate_document(&parse(bad_child).unwrap()).is_err(),
        "Unbound `child.width` should fail now that `child` is no longer a keyword"
    );

    // 3. `child` can now be used as an ordinary variable name
    let let_child = r#"
    \let child = \Rect(x: 10px, y: 20px, width: 50px, height: 30px, color: #111);
    \Rect(x: child.right, y: child.y, width: 20px, height: 30px, color: #222)
    "#;
    let layout_var = directedtype::evaluate_document(&parse(let_child).unwrap())
        .expect("`child` should be usable as an ordinary variable name");
    let rects_var: Vec<_> = layout_var.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects_var[1].rect.x, 60.0);
}

#[test]
fn test_parent_in_children_and_internal_elements() {
    // 1. Allowed in component parameter default and \let
    let valid_parent = r#"
    \Component FillBox(x: Distance = parent.left, y: Distance = parent.top) {
        \let w = parent.width;
        \let h = parent.height;
        \Rect(x: x, y: y, width: w, height: h, color: #000)
    }
    \FillBox()
    "#;
    directedtype::evaluate_document(&parse(valid_parent).unwrap())
        .expect("parent in signature default and \\let should succeed");

    // 2. \Component MyComp() { \Children(x: parent.x) } -> parent refers to MyComp
    let comp_children_parent = r#"
    \Component MyComp(x: Distance = 35px, y: Distance = 10px) {
        \Children(x: parent.x + 5px, y: parent.y)
    }
    \MyComp(x: 35px, y: 10px) {
        \Rect(width: 20px, height: 20px, color: #000)
    }
    "#;
    let layout = directedtype::evaluate_document(&parse(comp_children_parent).unwrap())
        .expect("parent inside \\Children should refer to enclosing component");
    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert_eq!(rect.rect.x, 40.0);
    assert_eq!(rect.rect.y, 10.0);

    // 3. \Component MyComp() { \Children(x: parent.parent.x) } -> parent.parent refers to parent of MyComp
    let comp_children_grandparent = r#"
    \Component Outer(x: Distance = 100px, y: Distance = 50px) {
        \Children()
    }
    \Component MyComp(x: Distance = 10px, y: Distance = 0) {
        \Children(x: parent.parent.x + 12px, y: parent.parent.y)
    }
    \Outer(x: 100px, y: 50px) {
        \MyComp(x: 10px) {
            \Rect(width: 20px, height: 20px, color: #000)
        }
    }
    "#;
    let layout = directedtype::evaluate_document(&parse(comp_children_grandparent).unwrap())
        .expect("parent.parent inside \\Children should refer to parent of MyComp");
    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert_eq!(rect.rect.x, 112.0);
    assert_eq!(rect.rect.y, 50.0);

    // 4. \Component MyComp() { \Bar { \Children(x: parent.x) } } -> parent refers to \Bar (component and primitive)
    let nested_bar_children = r#"
    \Component Bar(x: Distance = 0, y: Distance = 0) {
        \Children()
    }
    \Component MyComp(x: Distance = 10px, y: Distance = 20px) {
        \Bar(x: 60px, y: 70px) {
            \Children(x: parent.x + 4px, y: parent.parent.y + 3px)
        }
    }
    \MyComp(x: 10px, y: 20px) {
        \Rect(width: 15px, height: 15px, color: #000)
    }
    "#;
    let layout = directedtype::evaluate_document(&parse(nested_bar_children).unwrap())
        .expect("parent inside nested \\Bar { \\Children(...) } should refer to Bar, and parent.parent to MyComp");
    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert_eq!(rect.rect.x, 64.0);
    assert_eq!(rect.rect.y, 23.0);

    // 5. \Component MyComp() { \Bar { \Foo(x: parent.x) } } and direct internal element \Foo(x: parent.x)
    let internal_elements_parent = r#"
    \Component Bar(x: Distance = 0, y: Distance = 0) {
        \Children()
    }
    \Component Foo(x: Distance = 0, y: Distance = 0) {
        \Rect(x: parent.x, y: parent.y, width: 10px, height: 10px, color: #000)
    }
    \Component MyComp(x: Distance = 15px, y: Distance = 25px) {
        \Bar(x: 80px, y: 90px) {
            \Foo(x: parent.x + 2px, y: parent.parent.y + 5px)
        }
    }
    \MyComp()
    "#;
    let layout = directedtype::evaluate_document(&parse(internal_elements_parent).unwrap())
        .expect("parent on internal elements should refer to their enclosing parent node");
    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert_eq!(rect.rect.x, 82.0);
    assert_eq!(rect.rect.y, 30.0);
}

#[test]
fn test_self_requires_shadowed_port_or_event_handler() {
    // 1. Unshadowed self.<port> or self.<method> at \Component directive/signature level produces a clear compile error
    let unshadowed_dir = r#"
    \Component Bad(x: Distance = 0, y: Distance = 0, width: Distance = 100px, height: Distance = 50px) {
        \let h = self.bottom;
        \Rect(x: x, y: y, width: width, height: h, color: #000)
    }
    \Bad()
    "#;
    let err = directedtype::evaluate_document(&parse(unshadowed_dir).unwrap()).unwrap_err();
    assert!(
        err.to_string().contains("Cannot use 'self.bottom' because property 'bottom' is not shadowed by a local '\\let' or '\\env' binding; use 'bottom' directly"),
        "Unexpected error: {}",
        err
    );

    let unshadowed_handler = r#"
    \Component BadHandler(on_click: Handler = self.click) {
        \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
    }
    \BadHandler()
    "#;
    let err_h = directedtype::evaluate_document(&parse(unshadowed_handler).unwrap()).unwrap_err();
    assert!(
        err_h.to_string().contains("Cannot use 'self.click' because property 'click' is not shadowed by a local '\\let' or '\\env' binding; use 'click' directly"),
        "Unexpected error: {}",
        err_h
    );

    // 2. Shadowed port via \let or \env allows self.<port> at component directive level;
    //    inside child literals, parent.<port> accesses the enclosing component's public port.
    let shadowed = r#"
    \Component Good(x: Distance = 10px, y: Distance = 20px, width: Distance = 100px, height: Distance = 50px, color: Color = #123456) {
        \let bottom = 999px;
        \let orig_bottom = self.bottom;
        \env color = self.color;
        \Rect(x: x, y: y, width: orig_bottom, height: parent.bottom - y, color: color)
    }
    \Good()
    "#;
    let layout = directedtype::evaluate_document(&parse(shadowed).unwrap())
        .expect("Shadowed self.bottom and self.color should succeed");
    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    // self.bottom / parent.bottom is y (20) + height (50) = 70; height = 70 - 20 = 50
    assert_eq!(rect.rect.width, 70.0);
    assert_eq!(rect.rect.height, 50.0);

    // 3. Event handlers on contained components distinguish bare `act` (enclosing component) vs `self.act` (contained component)
    let callbacks = r#"
    \Component Inner(x: Distance = 0, y: Distance = 0, width: Distance = 50px, height: Distance = 20px, on_click: Handler = act) {
        \Rect(x: x, y: y, width: width, height: height, color: #111)
    }
    \Component Outer(x: Distance = 0, y: Distance = 0) {
        \Inner(x: x, y: y, on_click: act)
        \Inner(x: x, y: y + 30px, on_click: self.act)
    }
    \Outer()
    "#;
    let layout_cb = directedtype::evaluate_document(&parse(callbacks).unwrap())
        .expect("Event handlers with bare act and self.act should compile");
    let inners: Vec<_> = layout_cb.nodes.iter().filter(|n| n.name == "Inner").collect();
    let outer = layout_cb.nodes.iter().find(|n| n.name == "Outer").unwrap();
    assert_eq!(inners.len(), 2);

    // First Inner had `on_click: act` -> bound to Outer's NodeId
    assert_eq!(
        inners[0].event_handlers.get("on_click"),
        Some(&directedtype::component::EventHandlerBinding {
            name: "on_click".to_string(),
            target: directedtype::component::EventHandlerTarget::Component(outer.id),
            method: "act".to_string(),
        })
    );
    // Second Inner had `on_click: self.act` -> bound to Inner's own NodeId!
    assert_eq!(
        inners[1].event_handlers.get("on_click"),
        Some(&directedtype::component::EventHandlerBinding {
            name: "on_click".to_string(),
            target: directedtype::component::EventHandlerTarget::Component(inners[1].id),
            method: "act".to_string(),
        })
    );
    assert_eq!(
        inners[1].default_event_handlers.get("on_click"),
        Some(&directedtype::component::EventHandlerBinding {
            name: "on_click".to_string(),
            target: directedtype::component::EventHandlerTarget::Component(inners[1].id),
            method: "act".to_string(),
        })
    );

    // 4. In `\Component Foo(x) { \Bar(x: 50px, y: x) }`, `y: x` resolves to Foo's `x` (not Bar's `50px`).
    let foo_bar = r#"
    \Component Bar(x: Distance, y: Distance) {
        \Rect(x: x, y: y, width: 10px, height: 10px, color: #000)
    }
    \Component Foo(x: Distance) {
        \Bar(x: 50px, y: x)
    }
    \Foo(x: 12px)
    "#;
    let layout_fb = directedtype::evaluate_document(&parse(foo_bar).unwrap())
        .expect("Bar(x: 50px, y: x) inside Foo should compile");
    let rect_fb = layout_fb.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert_eq!(rect_fb.rect.x, 50.0);
    assert_eq!(rect_fb.rect.y, 12.0);

    // 5. Shadowed `x` in Foo + Bar literal: `x` is local shadow (10), `parent.x` is Foo's port (24), `self.x` is Bar's port (50).
    let foo_bar_shadow = r#"
    \Component Bar(x: Distance, y: Distance, width: Distance, height: Distance) {
        \Rect(x: x, y: y, width: width, height: height, color: #000)
    }
    \Component Foo(x: Distance) {
        \let x = 10px;
        \Bar(x: 50px, y: x, width: parent.x, height: self.x)
    }
    \Foo(x: 24px)
    "#;
    let layout_fbs = directedtype::evaluate_document(&parse(foo_bar_shadow).unwrap())
        .expect("Bar with x, parent.x, and self.x should compile");
    let rect_fbs = layout_fbs.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert_eq!(rect_fbs.rect.x, 50.0);
    assert_eq!(rect_fbs.rect.y, 10.0);
    assert_eq!(rect_fbs.rect.width, 24.0);
    assert_eq!(rect_fbs.rect.height, 50.0);

    // 6. Top-level `self.x` outside any component or element literal is rejected.
    let top_level_self = r#"
    \let a = self.x;
    \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
    "#;
    let err_top = directedtype::evaluate_document(&parse(top_level_self).unwrap()).unwrap_err();
    assert!(
        err_top.to_string().contains("Cannot use 'self.x' outside of a component or element"),
        "Unexpected error: {}",
        err_top
    );

    // 7. Inside any literal (including top-level), `self.<port>` refers to the literal itself (same as `\let b = \Bar(x: 50px, y: b.x)`).
    let literal_self_ref = r#"
    \Component Bar(x: Distance, y: Distance) {
        \Rect(x: x, y: y, width: 10px, height: 10px, color: #000)
    }
    \Bar(x: 50px, y: self.x)
    \Text(x: (parent.width - self.width) / 2, y: 20px, font: \Font(size: 16px)) { Hello }
    "#;
    let layout_lit = directedtype::evaluate_document(&parse(literal_self_ref).unwrap())
        .expect("Top-level literal self references should compile");
    let rect_lit = layout_lit.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert_eq!(rect_lit.rect.x, 50.0);
    assert_eq!(rect_lit.rect.y, 50.0);
    let text_lit = layout_lit.nodes.iter().find(|n| n.name == "Text").unwrap();
    assert!(text_lit.rect.width > 0.0);
    assert!((text_lit.rect.x - (800.0 - text_lit.rect.width) / 2.0).abs() < 1e-3);

    // 8. Unified rule in literal `{ ... }` body directives (both top-level AND inside a \Component!):
    //    `parent` = literal's parent, `self` = literal itself; inside nested child literal, `parent` = outer literal, `self` = child literal.
    let literal_body_scope = r#"
    \Component Outer(x: Distance) {
        \Children
    }
    \Component Mid(x: Distance) {
        \Children
    }
    \Component Leaf(x: Distance, y: Distance, width: Distance, height: Distance) {
        \Rect(x: x, y: y, width: width, height: height, color: #000)
    }
    \Component Host(x: Distance) {
        \Outer(x: 100px) {
            \Mid(x: 30px) {
                \let a = parent.x;
                \let b = self.x;
                \Leaf(x: 50px, y: self.x, width: a, height: b)
                \Leaf(x: 60px, y: parent.x, width: 10px, height: 10px)
            }
        }
    }
    \Host(x: 7px)
    "#;
    let layout_body = directedtype::evaluate_document(&parse(literal_body_scope).unwrap())
        .expect("Literal body parent/self directives should compile");
    let rects: Vec<_> = layout_body.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);
    // Leaf 0: x=50, y=self.x=50, width=a=Outer.x=100, height=b=Mid.x=30
    assert_eq!(rects[0].rect.x, 50.0);
    assert_eq!(rects[0].rect.y, 50.0);
    assert_eq!(rects[0].rect.width, 100.0);
    assert_eq!(rects[0].rect.height, 30.0);
    // Leaf 1: x=60, y=parent.x=Mid.x=30
    assert_eq!(rects[1].rect.x, 60.0);
    assert_eq!(rects[1].rect.y, 30.0);

    // 9. Inline value nodes in port lists follow the exact same parent/self rule:
    //    bare `font` still resolves lexically to Foo's `font`, and `parent.parent.font` walks \Font -> \Text -> Foo.
    let inline_port_node = r#"
    \Component Styled(env font: Font) {
        \Text(x: 0, y: 0, font: \Font(font: font, italic: true)) { One }
        \Text(x: 0, y: 30px, font: \Font(font: parent.parent.font, size: parent.parent.font.size * 2)) { Two }
    }
    \env font = \Font(family: "Arial", size: 14px);
    \Styled()
    "#;
    let layout_ipn = directedtype::evaluate_document(&parse(inline_port_node).unwrap())
        .expect("Inline \\Font inside \\Text port list should resolve bare font and parent.parent.font");
    let texts: Vec<_> = layout_ipn.nodes.iter().filter(|n| n.name == "Text").collect();
    assert_eq!(texts.len(), 2);
    assert!(texts[1].rect.height > texts[0].rect.height * 1.5);
}

#[test]
fn test_definition_time_unshadowed_self_validation() {
    // Unshadowed `self.<member>` in parameter defaults and direct body directives must fail
    // at component registration time—even when the component is never instantiated or the default is overridden.
    for (src, expected_member) in [
        (
            r#"\Component Foo(width: Distance, height: Distance = self.width) {}"#,
            "width",
        ),
        (
            r#"
            \Component Foo(width: Distance, height: Distance = self.width) {}
            \Foo(width: 10px, height: 20px)
            "#,
            "width",
        ),
        (
            r#"
            \Component BadLet(width: Distance) {
                \let h = self.width;
            }
            "#,
            "width",
        ),
        (
            r#"
            \Component BadAlias(width: Distance) {
                \alias h = self.width;
            }
            "#,
            "width",
        ),
        (
            r#"
            \Component BadAssert(width: Distance) {
                \assert self.width > 0px;
            }
            "#,
            "width",
        ),
        (
            r#"\Component BadHandler(on_click: Handler = self.click) {}"#,
            "click",
        ),
    ] {
        let doc = parse(src).expect("Should parse");
        let err = directedtype::evaluate_document(&doc).expect_err("Should reject unshadowed self.<member>");
        let expected_msg = format!(
            "Cannot use 'self.{expected_member}' because property '{expected_member}' is not shadowed by a local '\\let' or '\\env' binding; use '{expected_member}' directly"
        );
        assert!(
            err.to_string().contains(&expected_msg),
            "For source:\n{}\nExpected error containing '{}', got: {}",
            src,
            expected_msg,
            err
        );
    }

    // Valid uninstantiated uses of `self.<member>` must still pass definition-time validation:
    // - shadowed via direct `\let` or `\env`
    // - inside nested element/value literals (including inline node parameter defaults)
    // - inside `\Children(...)`
    // - inside `\Expr` bodies (where `self` binds at the call site)
    let valid_uninstantiated = r#"
    \Component ShadowedLet(width: Distance) {
        \let width = 30px;
        \let orig = self.width;
    }
    \Component ShadowedEnv(env font: Font) {
        \env font = self.font;
    }
    \Component LiteralSelf(width: Distance) {
        \Rect(x: 0, y: 0, width: 30px, height: self.width, color: #000)
        \Children(x: (width - self.width) / 2)
    }
    \Component InlineNodeDefault(font: Font = \Font(size: 16px, line_height: self.size * 1.5)) {}
    \Component ExprSelfHelper() {
        \let half_self = \Expr() { self.width / 2 };
    }
    "#;
    let doc_ok = parse(valid_uninstantiated).expect("Valid defs should parse");
    directedtype::evaluate_document(&doc_ok)
        .expect("Valid uninstantiated self.<member> patterns should compile");
}

#[test]
fn test_strict_static_typing_and_number_removal() {
    // 1. `Number` type annotation is rejected with helpful guidance
    let bad_number = r#"
    \Component Box(scale: Number = 1.0) {
        \Rect(x: 0, y: 0, width: 10px * scale, height: 10px, color: #000)
    }
    \Box()
    "#;
    let err_num = directedtype::evaluate_document(&parse(bad_number).unwrap()).unwrap_err();
    assert!(
        err_num.to_string().contains("Type 'Number' has been removed"),
        "Expected Number removal error, got: {}",
        err_num
    );

    // 2. Local \let without explicit type infers type from expression and type-checks downstream usage
    let bad_inferred_let = r#"
    \let spacing = 12px;
    \let bad_sum = spacing + 5.0;
    \Rect(x: bad_sum, y: 0, width: 10px, height: 10px, color: #000)
    "#;
    let err_let = directedtype::evaluate_document(&parse(bad_inferred_let).unwrap()).unwrap_err();
    assert!(
        matches!(err_let, CompileError::TypeMismatch { .. }),
        "Expected compile-time TypeMismatch for Distance + Float, got: {:?}",
        err_let
    );

    // 3. Explicit type mismatch on \let, \env, \alias is caught at compile time
    let bad_let_annot = r#"
    \let count: Integer = 10px;
    \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
    "#;
    let err_annot = directedtype::evaluate_document(&parse(bad_let_annot).unwrap()).unwrap_err();
    assert!(
        matches!(err_annot, CompileError::TypeMismatch { .. }),
        "Expected TypeMismatch for \\let count: Integer = 10px, got: {:?}",
        err_annot
    );

    // 4. Handler and ViewPort types work as expected
    let valid_handler_viewport = r#"
    \Component ViewBox(viewport: ViewPort = window, on_click: Handler = unset) {
        \Rect(x: viewport.left, y: viewport.top, width: 100px, height: 50px, color: #000, on_click: on_click)
    }
    \ViewBox(viewport: window)
    "#;
    let layout = directedtype::evaluate_document(&parse(valid_handler_viewport).unwrap())
        .expect("ViewPort and Handler types should compile and evaluate");
    assert_eq!(layout.nodes.len(), 2);
}

#[test]
fn test_let_redefinition_errors() {
    // 1. Top-level node \let redefinition
    let dup_top_node_let = r#"
    \let end = \Rect(x: 0, y: 64px, width: 100px, height: 40px, color: #000)
    \let end = \Rect(x: 0, y: 128px, width: 100px, height: 40px, color: #000)
    "#;
    let err1 = compile_to_graph(&parse(dup_top_node_let).unwrap())
        .expect_err("Should reject duplicate top-level node \\let");
    assert!(
        matches!(err1, CompileError::DuplicatePort { ref node, ref port, .. } if node == "Document" && port == "end"),
        "Expected DuplicatePort for 'end' on 'Document', got: {:?}",
        err1
    );

    // 2. Top-level scalar \let redefinition
    let dup_top_expr_let = r#"
    \let spacing = 10px;
    \let spacing = 20px;
    \Rect(x: spacing, y: 0, width: 50px, height: 50px, color: #000)
    "#;
    let err2 = compile_to_graph(&parse(dup_top_expr_let).unwrap())
        .expect_err("Should reject duplicate top-level expr \\let");
    assert!(
        matches!(err2, CompileError::DuplicatePort { ref node, ref port, .. } if node == "Document" && port == "spacing"),
        "Expected DuplicatePort for 'spacing' on 'Document', got: {:?}",
        err2
    );

    // 3. Top-level \let redefined inside nested content block
    let dup_nested_doc_let = r#"
    \Component Container {
        \Children(x: 0, y: 0)
    }
    \let item = \Rect(x: 0, y: 0, width: 50px, height: 50px, color: #000)
    \Container {
        \let item = \Rect(x: 0, y: 60px, width: 50px, height: 50px, color: #000)
    }
    "#;
    let err3 = compile_to_graph(&parse(dup_nested_doc_let).unwrap())
        .expect_err("Should reject nested \\let redefining top-level \\let");
    assert!(
        matches!(err3, CompileError::DuplicatePort { ref node, ref port, .. } if node == "Document" && port == "item"),
        "Expected DuplicatePort for 'item' on 'Document', got: {:?}",
        err3
    );

    // 4. Component local \let redefinition (even when component is not instantiated)
    let dup_comp_let = r#"
    \Component Card() {
        \let pad = 10px;
        \let pad = 20px;
        \Rect(x: pad, y: 0, width: 50px, height: 50px, color: #000)
    }
    "#;
    let err4 = compile_to_graph(&parse(dup_comp_let).unwrap())
        .expect_err("Should reject duplicate \\let inside component");
    assert!(
        matches!(err4, CompileError::DuplicatePort { ref node, ref port, .. } if node == "Card" && port == "pad"),
        "Expected DuplicatePort for 'pad' on 'Card', got: {:?}",
        err4
    );

    // 5. Shadowing a component parameter once with \let is allowed, but redefining it a second time is an error
    let dup_param_shadow_let = r#"
    \Component Box(x: Distance = 10px) {
        \let x = self.x + 10px;
        \let x = 50px;
        \Rect(x: x, y: 0, width: 50px, height: 50px, color: #000)
    }
    \Box()
    "#;
    let err5 = compile_to_graph(&parse(dup_param_shadow_let).unwrap())
        .expect_err("Should reject shadowing parameter twice with \\let");
    assert!(
        matches!(err5, CompileError::DuplicatePort { ref node, ref port, .. } if node == "Box" && port == "x"),
        "Expected DuplicatePort for 'x' on 'Box', got: {:?}",
        err5
    );
}

#[test]
fn test_next_sibling_reference_in_children_directive() {
    let input = r#"
    \Component Row(x: Distance = 0, y: Distance = 0) {
        \Children(
            x: prev ? prev.right : x,
            y: y,
            height: next ? next.width : 10px
        )
    }
    \Row(x: 0, y: 0) {
        \Rect(width: 20px, color: #ff0000)
        \Rect(width: 35px, color: #00ff00)
        \Rect(width: 50px, color: #0000ff)
    }
    "#;
    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("Should evaluate next.width");
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 3);
    assert_eq!(rects[0].rect.height, 35.0);
    assert_eq!(rects[1].rect.height, 50.0);
    assert_eq!(rects[2].rect.height, 10.0);
}

#[test]
fn test_rect_per_side_and_per_corner_radii() {
    let input = r#"
    \Rect(x: 0, y: 0, width: 50px, height: 30px, radius_left: 6px, radius_right: 0px, color: #ff0000)
    \Rect(x: 60px, y: 0, width: 50px, height: 30px, radius_top_left: 4px, radius_bottom_right: 8px, color: #00ff00)
    "#;
    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("Should evaluate per-side and per-corner radii");
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);

    let r0 = directedtype::compiler::layout::extract_corner_radii(&rects[0].properties);
    assert_eq!(r0, (6.0, 0.0, 0.0, 6.0));

    let r1 = directedtype::compiler::layout::extract_corner_radii(&rects[1].properties);
    assert_eq!(r1, (4.0, 0.0, 8.0, 0.0));
}

#[test]
fn test_area_type_and_operations() {
    let input = r#"
    \Component Rectangle(area: Area, width: Distance) {
        \alias height = area / width;
        \Rect(x: 0, y: 0, width: width, height: height, color: #ff0000)
    }

    \Component Rectangle(area: Area, height: Distance) {
        \alias width = area / height;
        \Rect(x: 0, y: 0, width: width, height: height, color: #00ff00)
    }

    \let r1 = \Rectangle(area: 100px * 1px, width: 20px);
    \let r2 = \Rectangle(area: 200px * 1px, height: 10px);
    \let sq_side = sqrt(r1.area + 125px * 1px);
    \Rect(x: 0, y: 0, width: sq_side, height: (r2.area / r1.area) * 10px, color: #0000ff)
    "#;
    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("Should evaluate Area operations");
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 3);
    assert_eq!(rects[0].rect.width, 20.0);
    assert_eq!(rects[0].rect.height, 5.0);
    assert_eq!(rects[1].rect.width, 20.0);
    assert_eq!(rects[1].rect.height, 10.0);
    assert_eq!(rects[2].rect.width, 15.0);
    assert_eq!(rects[2].rect.height, 20.0);

    // Passing Distance where Area is expected is a TypeMismatch
    let err_dist = directedtype::evaluate_document(
        &parse(
            r#"
            \Component Box(area: Area) { \Rect(x: 0, y: 0, width: area / 10px, height: 10px, color: #000) }
            \Box(area: 100px)
            "#,
        )
        .unwrap(),
    )
    .unwrap_err();
    assert!(
        matches!(err_dist, CompileError::TypeMismatch { .. }),
        "Expected TypeMismatch when passing Distance to Area parameter, got: {:?}",
        err_dist
    );
}

#[test]
fn test_rounding_and_float_math_reject_dimensional_types() {
    // Rounding functions accept Float / Integer and return Integer
    let ok_src = r#"
    \let a: Integer = round(10.6);
    \let b: Integer = floor(10.6);
    \let c: Integer = ceil(10.2);
    \let d: Distance = round((12.4pt).to_pt()) * 1pt;
    \Rect(x: 0, y: 0, width: d, height: a * 1px, color: #000)
    "#;
    let layout = directedtype::evaluate_document(&parse(ok_src).unwrap())
        .expect("round/floor/ceil on Float and converted Distance should compile");
    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert!((rect.rect.height - 11.0).abs() < 1e-6);

    // round/floor/ceil must reject Distance, Area, and Duration
    for bad_expr in [
        "round(10.5px)",
        "floor(10.5px)",
        "ceil(10.5px)",
        "round(10px * 2px)",
        "floor(10px * 2px)",
        "ceil(10px * 2px)",
        "round(500ms)",
        "sin(10px)",
        "tan(10px)",
        "atan2(10px, 5px)",
        "sqrt(10px)",
    ] {
        let src = format!("\\let bad = {bad_expr};");
        let err = directedtype::evaluate_document(&parse(&src).unwrap()).unwrap_err();
        assert!(
            matches!(err, CompileError::TypeMismatch { .. }),
            "Expected TypeMismatch for `{bad_expr}`, got: {:?}",
            err
        );
    }
}

#[test]
fn test_children_refers_to_enclosing_component_while_parent_is_context_sensitive() {
    let input = r##"
    \Component Outline() {
        \assert children.len == 1 as "Should only have one child."
        \Rect(
            x: only(children.x),
            y: only(children.y),
            width: only(children.width),
            height: only(children.height),
            color: #00000000,
            border_width: 1px,
            border_color: #000000,
        )
        \Children
    }

    \Component Wrapper(x: Distance = 0, y: Distance = 0, pad: Distance = 8px) {
        \alias width = sum(children.width);
        \alias height = max(children.height);
        \Children(x: parent.x + pad, y: parent.y + pad)
        \Rect(
            x: only(children.x),
            y: only(children.y),
            width: sum(children.width),
            height: max(children.height),
            color: #ff0000,
        )
    }

    \Outline {
        \Wrapper(x: 10px, y: 20px, pad: 5px) {
            \Rect(width: 40px, height: 30px, color: #00ff00)
        }
    }
    "##;

    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc)
        .expect("Should evaluate children in internal element ports before and after \\Children");

    // Outline's internal Rect should match Wrapper's x, y, width, height (10, 20, 40, 30)
    // Wrapper's child Rect has x = 10 + 5 = 15, y = 20 + 5 = 25, width = 40, height = 30
    // Wrapper's internal Rect has x = 15, y = 25, width = 40, height = 30
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 3);
    // Outline's internal Rect (evaluated before \Children):
    assert_eq!(rects[0].rect.x, 10.0);
    assert_eq!(rects[0].rect.y, 20.0);
    assert_eq!(rects[0].rect.width, 40.0);
    assert_eq!(rects[0].rect.height, 30.0);
    // Child Rect inside Wrapper:
    assert_eq!(rects[1].rect.x, 15.0);
    assert_eq!(rects[1].rect.y, 25.0);
    assert_eq!(rects[1].rect.width, 40.0);
    assert_eq!(rects[1].rect.height, 30.0);
    // Wrapper's internal Rect (evaluated after \Children):
    assert_eq!(rects[2].rect.x, 15.0);
    assert_eq!(rects[2].rect.y, 25.0);
    assert_eq!(rects[2].rect.width, 40.0);
    assert_eq!(rects[2].rect.height, 30.0);
}

#[test]
fn test_stage2_derived_font_from_ambient_env_font() {
    let input = r#"
    \env font = \Font(family: "Arial", size: 20px, weight: 400, line_height: 30px);
    \let bold_font = \Font(weight: 700);
    \let sub_font = \Font(size: 0.75em);

    \let r_bold = \Rect(
        x: bold_font.size,
        y: bold_font.line_height,
        width: bold_font.weight * 1px,
        height: 10px,
        color: #000000
    );
    \let r_sub = \Rect(
        x: sub_font.size,
        y: 0,
        width: sub_font.weight * 1px,
        height: 10px,
        color: #000000
    );
    "#;

    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("layout ok");
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);

    // bold_font inherits size: 20px, line_height: 30px, overrides weight: 700
    assert_eq!(rects[0].rect.x, 20.0);
    assert_eq!(rects[0].rect.y, 30.0);
    assert_eq!(rects[0].rect.width, 700.0);

    // sub_font resolves 0.75em against base font (20px -> 15px) and inherits weight: 400
    assert_eq!(rects[1].rect.x, 15.0);
    assert_eq!(rects[1].rect.width, 400.0);
}

#[test]
fn test_stage2_derived_font_explicit_font_port_and_shadowed_self_font() {
    let input = r#"
    \Component SupBox(env font: Font, x: Distance = 0, y: Distance = 0) {
        \env font = \Font(font: parent.font, size: 0.75em, weight: 600);
        \alias baseline_shift = self.font.size * 0.35;
        \Rect(
            x: font.size,
            y: baseline_shift,
            width: font.weight * 1px,
            height: parent.font.size,
            color: #000000
        )
    }

    \env font = \Font(family: "Arial", size: 20px, weight: 400);
    \SupBox()
    "#;

    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("layout ok");
    let rect = layout.nodes.iter().find(|n| n.name == "Rect").expect("Rect found");

    // Local `font` has size = 0.75 * 20 = 15px, weight = 600
    assert_eq!(rect.rect.x, 15.0);
    assert_eq!(rect.rect.width, 600.0);
    // `self.font` still refers to the incoming 20px font parameter (not the 15px shadow)
    assert!((rect.rect.y - 7.0).abs() < 1e-5);
    assert_eq!(rect.rect.height, 20.0);
}

#[test]
fn test_stage2_text_explicit_font_forwards_env_font_to_children() {
    let input = r#"
    \Span FontProbe(env font: Font) {
        \Children
    }

    \Component H1(x: Distance = 0, y: Distance = 0) {
        \Text(x: x, y: y, font: \Font(family: "Arial", size: 32px, weight: 700)) {
            \Children
        }
    }

    \env font = \Font(family: "Arial", size: 16px, weight: 400);

    \Text(x: 0, y: 0, font: \Font(family: "Arial", size: 24px, weight: 600)) {
        Hello \let p1 = \FontProbe { probe1 }
    }

    \H1(x: 0, y: 50px) {
        Heading \let p2 = \FontProbe { probe2 }
    }

    \Rect(x: p1.font.size, y: 0, width: p1.font.weight * 1px, height: 10px, color: #000000)
    \Rect(x: p2.font.size, y: 0, width: p2.font.weight * 1px, height: 10px, color: #000000)
    "#;

    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("layout ok");
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);

    // Direct child inside \Text(font: \Font(size: 24px, weight: 600)) receives 24px, weight 600
    assert_eq!(rects[0].rect.x, 24.0);
    assert_eq!(rects[0].rect.width, 600.0);

    // Consumer child passed through \H1's \Text(font: \Font(size: 32px, weight: 700)) { \Children } receives 32px, weight 700
    assert_eq!(rects[1].rect.x, 32.0);
    assert_eq!(rects[1].rect.width, 700.0);
}

#[test]
fn test_stage3_span_body_and_call_site_validation() {
    // 1. Visual primitive directly inside \Span body must fail
    let bad_body_node = r#"
    \Span BadSpan(env font: Font) {
        \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #ff0000)
        \Children
    }
    \Text(font: \Font(size: 16px)) { \BadSpan { hello } }
    "#;
    let doc = parse(bad_body_node).expect("parse ok");
    let err = directedtype::evaluate_document(&doc).expect_err("Expected error for visual node in Span body");
    assert!(
        err.to_string().contains("is not allowed inside a \\Span definition ('BadSpan')"),
        "Unexpected error: {}",
        err
    );

    // 2. Non-Font \let node inside \Span body must fail
    let bad_body_let = r#"
    \Span BadLetSpan(env font: Font) {
        \let r = \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #ff0000);
        \Children
    }
    \Text(font: \Font(size: 16px)) { \BadLetSpan { hello } }
    "#;
    let doc2 = parse(bad_body_let).expect("parse ok");
    let err2 = directedtype::evaluate_document(&doc2).expect_err("Expected error for non-Font let node in Span body");
    assert!(
        err2.to_string().contains("is not allowed inside a \\Span definition ('BadLetSpan')"),
        "Unexpected error: {}",
        err2
    );

    // 3. Block \Component placed inside \Span call site must fail
    let bad_call_site_block = r#"
    \Component BlockBox() {
        \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #ff0000)
    }
    \Span Bold(env font: Font) {
        \env font = \Font(font: parent.font, weight: 700);
        \Children
    }
    \Text(font: \Font(size: 16px)) {
        \Bold { text \BlockBox() }
    }
    "#;
    let doc3 = parse(bad_call_site_block).expect("parse ok");
    let err3 = directedtype::evaluate_document(&doc3).expect_err("Expected error for block component inside Span call site");
    assert!(
        err3.to_string().contains("Cannot place non-span component 'BlockBox' inside inline \\Span 'Bold'"),
        "Unexpected error: {}",
        err3
    );

    // 4. Paragraph break (blank line) inside \Span call site must fail
    let bad_call_site_para = r#"
    \Span Bold(env font: Font) {
        \env font = \Font(font: parent.font, weight: 700);
        \Children
    }
    \Text(font: \Font(size: 16px)) {
        \Bold {
            First line

            Second paragraph
        }
    }
    "#;
    let doc4 = parse(bad_call_site_para).expect("parse ok");
    let err4 = directedtype::evaluate_document(&doc4).expect_err("Expected error for paragraph break inside Span");
    assert!(
        err4.to_string().contains("Paragraph break (blank line) is not permitted inside inline \\Span 'Bold'"),
        "Unexpected error: {}",
        err4
    );
}

#[test]
fn test_stage3_nested_spans_flattening_and_combined_styles() {
    let input = r#"
    \Span Bold(env font: Font, weight: Integer = 700) {
        \env font = \Font(font: parent.font, weight: weight);
        \Children
    }
    \Span Italic(env font: Font) {
        \env font = \Font(font: parent.font, italic: true);
        \Children
    }

    \env font = \Font(family: "Arial", size: 16px, weight: 400);

    \Text(x: 0, y: 0, width: 400px) {
        Plain \Bold { bold \Italic { both } }
    }
    "#;

    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("layout ok");
    let text_node = layout.nodes.iter().find(|n| n.name == "Text").expect("Text node");

    assert_eq!(text_node.text_content.as_deref(), Some("Plain bold both"));
    assert_eq!(text_node.text_spans.len(), 3);

    // Span 0: "Plain " (0..6)
    assert_eq!(text_node.text_spans[0].range, 0..6);
    assert_eq!(text_node.text_spans[0].node_id, None);

    // Span 1: "bold " (6..11) -> Bold only
    assert_eq!(text_node.text_spans[1].range, 6..11);
    assert_eq!(text_node.text_spans[1].style.font_weight, Some(700.0));
    assert!(!text_node.text_spans[1].style.italic);

    // Span 2: "both" (11..15) -> Bold + Italic combined
    assert_eq!(text_node.text_spans[2].range, 11..15);
    assert_eq!(text_node.text_spans[2].style.font_weight, Some(700.0));
    assert!(text_node.text_spans[2].style.italic);

    let bold_node = layout.nodes.iter().find(|n| n.name == "Bold").expect("Bold node");
    let italic_node = layout.nodes.iter().find(|n| n.name == "Italic").expect("Italic node");

    // Bold covers "bold both" so its width is strictly greater than Italic ("both")
    assert!(bold_node.rect.width > italic_node.rect.width);
    assert!(italic_node.rect.x > bold_node.rect.x);
}

#[test]
fn test_stage3_span_post_shaping_output_ports_in_dag() {
    let input = r#"
    \Span Bold(env font: Font) {
        \env font = \Font(font: parent.font, weight: 700);
        \Children
    }

    \env font = \Font(family: "Arial", size: 20px, weight: 400);

    \Text(x: 10px, y: 20px, width: 400px) {
        Prefix \let b = \Bold { target } suffix
    }

    \Rect(
        x: b.x,
        y: b.y,
        width: b.width,
        height: b.height,
        color: #ff0000
    )

    \Rect(
        x: b.right,
        y: b.baseline,
        width: b.left,
        height: b.bottom,
        color: #00ff00
    )
    "#;

    let doc = parse(input).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("layout ok");

    let bold_node = layout.nodes.iter().find(|n| n.name == "Bold").expect("Bold node");
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);

    // Bold span starts after "Prefix " at x > 10.0 and has positive dimensions
    assert!(bold_node.rect.x > 10.0, "Expected b.x > 10.0, got {}", bold_node.rect.x);
    assert!(bold_node.rect.width > 20.0, "Expected b.width > 20.0, got {}", bold_node.rect.width);
    assert!(bold_node.rect.height > 10.0, "Expected b.height > 10.0, got {}", bold_node.rect.height);

    // Rect 0 mirrors b.x, b.y, b.width, b.height via DAG equations
    assert!((rects[0].rect.x - bold_node.rect.x).abs() < 1e-3);
    assert!((rects[0].rect.y - bold_node.rect.y).abs() < 1e-3);
    assert!((rects[0].rect.width - bold_node.rect.width).abs() < 1e-3);
    assert!((rects[0].rect.height - bold_node.rect.height).abs() < 1e-3);

    // Rect 1 mirrors b.right, b.baseline, b.left, b.bottom
    let b_baseline = bold_node.properties.get("baseline").and_then(|v| v.as_f64()).unwrap();
    assert!((rects[1].rect.x - (bold_node.rect.x + bold_node.rect.width)).abs() < 1e-3);
    assert!((rects[1].rect.y - b_baseline).abs() < 1e-3);
    assert!((rects[1].rect.width - bold_node.rect.x).abs() < 1e-3);
    assert!((rects[1].rect.height - (bold_node.rect.y + bold_node.rect.height)).abs() < 1e-3);
}

#[test]
fn test_stage3_standard_library_spans_bold_italic_code_sup() {
    let input = r#"
    \use std:text/Bold;
    \use std:text/Italic;
    \use std:text/Code;
    \use std:text/Sup;

    \env font = \Font(family: "Arial", size: 20px, weight: 400);

    \Text(x: 0, y: 20px, width: 500px) {
        Normal \let b = \Bold { bold } \let i = \Italic { italic } \let c = \Code { code() } word\let s = \Sup { 1 }
    }
    "#;

    let doc = parse(input).expect("parse ok");
    let layout = directedtype::compiler::evaluate_document_with_base_dir(&doc, std::path::Path::new("."))
        .expect("layout ok");

    let text_node = layout.nodes.iter().find(|n| n.name == "Text").expect("Text node");
    let bold_node = layout.nodes.iter().find(|n| n.name == "Bold").expect("Bold node");
    let sup_node = layout.nodes.iter().find(|n| n.name == "Sup").expect("Sup node");

    // Verify Code span style has monospace family and background highlight
    let code_span = text_node
        .text_spans
        .iter()
        .find(|ts| ts.style.font_family.as_deref() == Some("monospace"))
        .expect("Code span with monospace family");
    assert_eq!(code_span.style.bg_color.as_deref(), Some("#e9e9e9"));
    assert_eq!(code_span.style.font_size, Some(18.0)); // 20px * 0.9

    // Verify Sup span has scaled font size (15px) and negative baseline shift (-7px)
    let sup_span = text_node
        .text_spans
        .iter()
        .find(|ts| ts.node_id == Some(sup_node.id))
        .expect("Sup span");
    assert_eq!(sup_span.style.font_size, Some(15.0)); // 20px * 0.75
    assert!((sup_span.style.baseline_shift - (-7.0)).abs() < 1e-5); // -20px * 0.35

    // Sup baseline is shifted above Bold baseline by 7px
    let bold_baseline = bold_node.properties.get("baseline").and_then(|v| v.as_f64()).unwrap();
    let sup_baseline = sup_node.properties.get("baseline").and_then(|v| v.as_f64()).unwrap();
    assert!((sup_baseline - (bold_baseline - 7.0)).abs() < 1e-3);
}

#[test]
fn test_stage4_block_components_not_wrapped_in_paragraphs() {
    let input = r#"
    \use std:layout/VStack;

    \Component BoxA(x: Distance = parent.left, y: Distance = parent.top, width: Distance = 100px, height: Distance = 30px) {
        \Rect(x: x, y: y, width: width, height: height, color: #ff0000)
    }

    \Component BoxB(x: Distance = parent.left, y: Distance = parent.top, width: Distance = 100px, height: Distance = 40px) {
        \Rect(x: x, y: y, width: width, height: height, color: #0000ff)
    }

    \VStack(x: 0, y: 0, width: 200px, gap: 10px) {
        \BoxA()
        \BoxB()
    }
    "#;

    let doc = parse(input).expect("parse ok");
    let layout = directedtype::compiler::evaluate_document_with_base_dir(&doc, std::path::Path::new("."))
        .expect("layout ok");

    let vstack = layout.nodes.iter().find(|n| n.name == "VStack").expect("VStack node");
    assert_eq!(vstack.children.len(), 2, "Expected exactly 2 direct children in VStack");
    assert_eq!(layout.nodes[vstack.children[0].0].name, "BoxA");
    assert_eq!(layout.nodes[vstack.children[1].0].name, "BoxB");

    // Zero synthetic \Text nodes should exist anywhere in the document
    assert!(
        !layout.nodes.iter().any(|n| n.name == "Text"),
        "Expected no synthetic Text nodes when only block components are placed in VStack"
    );
    assert_eq!(vstack.rect.height, 80.0); // 30 + 10 + 40
}

#[test]
fn test_stage4_contiguous_inline_runs_coalesce_and_paragraph_breaks_split() {
    let input = r#"
    \use std:layout/VStack;
    \use std:text/Bold;
    \use std:text/Sup;

    \env font = \Font(family: "Arial", size: 20px, weight: 400);

    \VStack(x: 40px, y: 40px, width: 500px, gap: 16px) {
        Paragraph one has \Bold { bold text } and a \let n1 = \Sup { [1] }
        reference marker.

        Paragraph two flows below as a separate paragraph.
    }

    \let note = \Text(x: 560px, baseline: n1.baseline, width: 180px) {
        [1] Margin note
    };
    "#;

    let doc = parse(input).expect("parse ok");
    let layout = directedtype::compiler::evaluate_document_with_base_dir(&doc, std::path::Path::new("."))
        .expect("layout ok");

    let vstack = layout.nodes.iter().find(|n| n.name == "VStack").expect("VStack node");
    assert_eq!(vstack.children.len(), 2, "Expected 2 coalesced paragraph Text children in VStack");

    let para1 = &layout.nodes[vstack.children[0].0];
    let para2 = &layout.nodes[vstack.children[1].0];
    assert_eq!(para1.name, "Text");
    assert_eq!(para2.name, "Text");

    assert_eq!(
        para1.text_content.as_deref(),
        Some("Paragraph one has bold text and a [1] reference marker.")
    );
    assert_eq!(
        para2.text_content.as_deref(),
        Some("Paragraph two flows below as a separate paragraph.")
    );

    // Verify vertical stacking with 16px gap
    assert!((para2.rect.y - (para1.rect.y + para1.rect.height + 16.0)).abs() < 1e-3);

    // Verify external margin note baseline aligns with inline \let n1 = \Sup { [1] }
    let sup_node = layout.nodes.iter().find(|n| n.name == "Sup").expect("Sup node");
    let note_node = layout
        .nodes
        .iter()
        .find(|n| n.var_name.as_deref() == Some("note"))
        .expect("note node");
    let sup_baseline = sup_node.properties.get("baseline").and_then(|v| v.as_f64()).unwrap();
    let note_baseline = note_node.properties.get("baseline").and_then(|v| v.as_f64()).unwrap();
    assert!((note_baseline - sup_baseline).abs() < 1e-3);
}

#[test]
fn test_stage4_mixed_headings_paragraphs_and_cards_in_container() {
    let input = r#"
    \use std:layout/VStack;
    \use std:text/Bold;

    \Component H1(env font: Font, x: Distance = parent.left, y: Distance = parent.top, width: Distance = parent.width) {
        \let t = \Text(x: x, y: y, width: width, font: \Font(size: 32px, weight: 700)) { \Children };
        \alias height = t.height;
    }

    \Component Divider(x: Distance = parent.left, y: Distance = parent.top, width: Distance = parent.width, height: Distance = 2px) {
        \Rect(x: x, y: y, width: width, height: height, color: #cbd5e1)
    }

    \env font = \Font(family: "Arial", size: 16px, weight: 400);

    \VStack(x: 0, y: 0, width: 400px, gap: 12px) {
        \H1 { DirectedType \Bold { Flow } }
        First paragraph after heading.

        Second paragraph after blank line.
        \Divider()
    }
    "#;

    let doc = parse(input).expect("parse ok");
    let layout = directedtype::compiler::evaluate_document_with_base_dir(&doc, std::path::Path::new("."))
        .expect("layout ok");

    let vstack = layout.nodes.iter().find(|n| n.name == "VStack").expect("VStack node");
    assert_eq!(vstack.children.len(), 4, "Expected [H1, Text(Para 1), Text(Para 2), Divider]");

    let child0 = &layout.nodes[vstack.children[0].0];
    let child1 = &layout.nodes[vstack.children[1].0];
    let child2 = &layout.nodes[vstack.children[2].0];
    let child3 = &layout.nodes[vstack.children[3].0];

    assert_eq!(child0.name, "H1");
    assert_eq!(child1.name, "Text");
    assert_eq!(child1.text_content.as_deref(), Some("First paragraph after heading."));
    assert_eq!(child2.name, "Text");
    assert_eq!(child2.text_content.as_deref(), Some("Second paragraph after blank line."));
    assert_eq!(child3.name, "Divider");

    // Verify H1 inner Text preserved the space before \Bold { Flow }
    let h1_text = &layout.nodes[child0.children[0].0];
    assert_eq!(h1_text.name, "Text");
    assert_eq!(h1_text.text_content.as_deref(), Some("DirectedType Flow"));
}

#[test]
fn test_stage4_single_text_context_rejects_block_components_and_paragraph_breaks() {
    // 1. Block component inside \Text must fail
    let bad_text_block = r#"
    \Component Box() {
        \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #ff0000)
    }
    \Text(font: \Font(size: 16px)) {
        Hello \Box()
    }
    "#;
    let doc1 = parse(bad_text_block).expect("parse ok");
    let err1 = directedtype::evaluate_document(&doc1).expect_err("Expected error for block component in Text");
    assert!(
        err1.to_string().contains("Block component 'Box' cannot be placed inside \\Text"),
        "Unexpected error: {}",
        err1
    );

    // 2. Block component inside single-text component (\H1) must fail
    let bad_h1_block = r#"
    \Component Box() {
        \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #ff0000)
    }
    \Component H1(x: Distance = 0, y: Distance = 0) {
        \Text(x: x, y: y, font: \Font(size: 32px, weight: 700)) { \Children }
    }
    \H1 {
        Title \Box()
    }
    "#;
    let doc2 = parse(bad_h1_block).expect("parse ok");
    let err2 = directedtype::evaluate_document(&doc2).expect_err("Expected error for block component in H1");
    assert!(
        err2.to_string().contains("Block component 'Box' cannot be placed inside single-text component 'H1'"),
        "Unexpected error: {}",
        err2
    );

    // 3. Paragraph break inside \Text must fail
    let bad_text_para = r#"
    \Text(font: \Font(size: 16px)) {
        Para 1

        Para 2
    }
    "#;
    let doc3 = parse(bad_text_para).expect("parse ok");
    let err3 = directedtype::evaluate_document(&doc3).expect_err("Expected error for paragraph break in Text");
    assert!(
        err3.to_string().contains("Paragraph break (blank line) is not permitted inside single \\Text element"),
        "Unexpected error: {}",
        err3
    );

    // 4. Paragraph break inside single-text component (\H1) must fail
    let bad_h1_para = r#"
    \Component H1(x: Distance = 0, y: Distance = 0) {
        \Text(x: x, y: y, font: \Font(size: 32px, weight: 700)) { \Children }
    }
    \H1 {
        Para 1

        Para 2
    }
    "#;
    let doc4 = parse(bad_h1_para).expect("parse ok");
    let err4 = directedtype::evaluate_document(&doc4).expect_err("Expected error for paragraph break in H1");
    assert!(
        err4.to_string().contains("Paragraph break (blank line) is not permitted inside single-text component 'H1'"),
        "Unexpected error: {}",
        err4
    );
}

#[test]
fn test_stage5_inline_box_requires_width_and_height() {
    let missing_width = r#"
    \InlineBox BadBox() {
        \alias height = 20px;
    }
    \BadBox()
    "#;
    let doc1 = parse(missing_width).expect("parse ok");
    let err1 = directedtype::evaluate_document(&doc1).expect_err("Expected missing width error");
    assert!(
        err1.to_string().contains("InlineBox 'BadBox' must define 'width'"),
        "Unexpected error: {}",
        err1
    );

    let missing_height = r#"
    \InlineBox BadBox() {
        \alias width = 40px;
    }
    \BadBox()
    "#;
    let doc2 = parse(missing_height).expect("parse ok");
    let err2 = directedtype::evaluate_document(&doc2).expect_err("Expected missing height error");
    assert!(
        err2.to_string().contains("InlineBox 'BadBox' must define 'height'"),
        "Unexpected error: {}",
        err2
    );

    let manual_baseline = r#"
    \InlineBox BadBox(x: Distance = parent.left, y: Distance = parent.top) {
        \alias width = 40px;
        \alias height = 20px;
        \alias baseline = y + 10px;
    }
    \BadBox()
    "#;
    let doc3 = parse(manual_baseline).expect("parse ok");
    let err3 = directedtype::evaluate_document(&doc3).expect_err("Expected manual baseline error");
    assert!(
        err3.to_string()
            .contains("must not define 'baseline' directly; define 'baseline_offset' instead"),
        "Unexpected error: {}",
        err3
    );
}

#[test]
fn test_inline_box_baseline_offset_and_auto_baseline() {
    let source = r#"
    \InlineBox FloatingDash(
        width: Distance = 24px,
        height: Distance = 2px,
        x: Distance = parent.left,
        y: Distance = parent.top
    ) {
        \Line(x1: x, y1: y + 0.5 * height, x2: x + width, y2: y + 0.5 * height, thickness: height, color: #000000)
        \alias baseline_offset: Distance = 8px;
    }

    \InlineBox DefaultBox(
        width: Distance = 16px,
        height: Distance = 10px,
        x: Distance = parent.left,
        y: Distance = parent.top
    ) {
        \Rect(x: x, y: y, width: width, height: height, color: #000000)
    }

    \env font = \Font(family: "Arial", size: 16px, line_height: 24px);
    \Text(x: 10px, y: 20px, width: 300px) {
        A \let dash = \FloatingDash{} B \let def = \DefaultBox{} C
    }
    "#;
    let doc = parse(source).expect("parse ok");
    let compiled = directedtype::compiler::CompiledDocument::compile(&doc).expect("compile ok");
    let layout = compiled.layout();

    let dash = layout
        .nodes
        .iter()
        .find(|n| n.var_name.as_deref() == Some("dash"))
        .expect("dash node");
    let def = layout
        .nodes
        .iter()
        .find(|n| n.var_name.as_deref() == Some("def"))
        .expect("def node");

    let dash_off = dash.properties.get("baseline_offset").and_then(|v| v.as_f64()).unwrap();
    let dash_base = dash.properties.get("baseline").and_then(|v| v.as_f64()).unwrap();
    let def_off = def.properties.get("baseline_offset").and_then(|v| v.as_f64()).unwrap();
    let def_base = def.properties.get("baseline").and_then(|v| v.as_f64()).unwrap();

    assert!((dash_off - 8.0).abs() < 1e-4, "dash_off={dash_off}");
    assert!((dash_base - (dash.rect.y + 8.0)).abs() < 1e-4, "dash_base={dash_base}, y={}", dash.rect.y);
    assert!((def_off - 10.0).abs() < 1e-4, "def_off={def_off}");
    assert!((def_base - (def.rect.y + 10.0)).abs() < 1e-4, "def_base={def_base}, y={}", def.rect.y);
    assert!(
        (dash_base - def_base).abs() < 0.5,
        "Both inline boxes on the same line should share the same baseline: dash={dash_base}, def={def_base}"
    );
}

#[test]
fn test_stage5_inline_box_in_text_positions_and_advances_glyphs() {
    let source = r#"
    \use /examples/components/Kbd
    \use std:text/Bold

    \env font = \Font(family: "Arial", size: 16px, line_height: 24px);

    \let para = \Text(x: 20px, y: 40px, width: 400px) {
        Press \let kbd = \Kbd { Cmd } to \let after = \Bold { search }
    };
    "#;
    let doc = parse(source).expect("parse ok");
    let registry = directedtype::component::ComponentRegistry::standard();
    let compiled = directedtype::compiler::CompiledDocument::compile_with_registry(
        &doc,
        800.0,
        600.0,
        std::path::Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok");

    let para_node = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.var_name.as_deref() == Some("para"))
        .expect("para node");
    let kbd_node = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.var_name.as_deref() == Some("kbd"))
        .expect("kbd node");
    let after_node = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.var_name.as_deref() == Some("after"))
        .expect("after node");

    // 1. InlineBox must have positive intrinsic dimensions and be positioned to the right of "Press "
    assert!(kbd_node.rect.width > 20.0, "kbd width: {}", kbd_node.rect.width);
    assert!(kbd_node.rect.height > 10.0, "kbd height: {}", kbd_node.rect.height);
    assert!(
        kbd_node.rect.x > para_node.rect.x + 25.0,
        "kbd.x ({}) should be positioned after 'Press ' ({})",
        kbd_node.rect.x,
        para_node.rect.x
    );

    // 2. Span after InlineBox must be advanced past the right edge of the InlineBox
    assert!(
        after_node.rect.x >= kbd_node.rect.x + kbd_node.rect.width,
        "after.x ({}) must be >= kbd.right ({})",
        after_node.rect.x,
        kbd_node.rect.x + kbd_node.rect.width
    );

    // 3. Internal Rect of Kbd must be positioned at kbd.x, kbd.y with kbd.width, kbd.height
    let kbd_rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(kbd_node.id) && n.name == "Rect")
        .expect("internal Rect inside Kbd");
    assert!((kbd_rect.rect.x - kbd_node.rect.x).abs() < 0.01);
    assert!((kbd_rect.rect.y - kbd_node.rect.y).abs() < 0.01);
    assert!((kbd_rect.rect.width - kbd_node.rect.width).abs() < 0.01);
    assert!((kbd_rect.rect.height - kbd_node.rect.height).abs() < 0.01);

    // 4. Internal label Text of Kbd must have its baseline aligned with the single-line paragraph's baseline
    let kbd_label = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(kbd_node.id) && n.name == "Text")
        .expect("internal label Text inside Kbd");
    let kbd_baseline = compiled
        .layout
        .get_value(kbd_label.id, "baseline")
        .and_then(|v| v.as_f64())
        .expect("kbd_label baseline");
    let after_baseline = compiled
        .layout
        .get_value(after_node.id, "baseline")
        .and_then(|v| v.as_f64())
        .expect("after baseline");
    assert!(
        (kbd_baseline - after_baseline).abs() < 1.0,
        "kbd_label.baseline ({}) should align with line baseline ({})",
        kbd_baseline,
        after_baseline
    );
}

#[test]
fn test_stage5_inline_box_standalone_in_hstack() {
    let source = r#"
    \use std:layout/HStack
    \use /examples/components/Kbd

    \env font = \Font(family: "Arial", size: 15px);

    \let row = \HStack(x: 30px, y: 50px, gap: 10px) {
        \let k1 = \Kbd { Cmd }
        \let k2 = \Kbd { K }
    };
    "#;
    let doc = parse(source).expect("parse ok");
    let registry = directedtype::component::ComponentRegistry::standard();
    let compiled = directedtype::compiler::CompiledDocument::compile_with_registry(
        &doc,
        800.0,
        600.0,
        std::path::Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok");

    let k1 = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.var_name.as_deref() == Some("k1"))
        .expect("k1");
    let k2 = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.var_name.as_deref() == Some("k2"))
        .expect("k2");

    assert!((k1.rect.x - 30.0).abs() < 0.01);
    assert!((k1.rect.y - 50.0).abs() < 0.01);
    assert!(
        (k2.rect.x - (k1.rect.x + k1.rect.width + 10.0)).abs() < 0.01,
        "k2.x ({}) should be k1.right + 10px ({})",
        k2.rect.x,
        k1.rect.x + k1.rect.width + 10.0
    );
    assert!((k2.rect.y - 50.0).abs() < 0.01);
}

#[test]
fn test_strict_child_port_acceptance() {
    // 1. Passing an unaccepted port via \Children(...) to a single-overload component is rejected
    let unaccepted_single_overload = r#"
    \Component Row(x: Distance = 0, y: Distance = 0) {
        \Children(x: x, y: y, foo: 10px)
    }
    \Component BoxItem(x: Distance = 0, y: Distance = 0) {
        \Rect(x: x, y: y, width: 20px, height: 20px, color: #000)
    }
    \Row() {
        \BoxItem()
    }
    "#;
    let err1 = compile_to_graph(&parse(unaccepted_single_overload).unwrap())
        .expect_err("Should reject unaccepted port passed via \\Children to single-overload component");
    assert!(
        err1.to_string().contains("Node 'BoxItem' does not accept property 'foo'"),
        "Expected 'does not accept property' error, got: {}",
        err1
    );

    // 2. Passing a port via \Children(...) that collides with a child's \alias is rejected
    let alias_collision = r#"
    \Component Column(x: Distance = 0, y: Distance = 0, width: Distance = 100px) {
        \Children(x: x, y: y, width: width)
    }
    \Component FixedPill(x: Distance = 0, y: Distance = 0) {
        \alias width = 50px;
        \alias height = 20px;
        \Rect(x: x, y: y, width: 50px, height: 20px, color: #000)
    }
    \Column() {
        \FixedPill()
    }
    "#;
    let err2 = compile_to_graph(&parse(alias_collision).unwrap())
        .expect_err("Should reject \\Children port colliding with child \\alias");
    assert!(
        matches!(err2, CompileError::ImmutableAliasPort { ref node, ref port, .. } if node == "FixedPill" && port == "width"),
        "Expected ImmutableAliasPort for 'width' on 'FixedPill', got: {:?}",
        err2
    );

    // 3. Passing an unaccepted port via \Children(...) to an overloaded component is rejected
    let unaccepted_overloaded = r#"
    \Component Container(x: Distance = 0, y: Distance = 0) {
        \Children(x: x, y: y, extra: 5px)
    }
    \Component Widget(x: Distance = 0, y: Distance = 0, width: Distance = 10px) {
        \Rect(x: x, y: y, width: width, height: 10px, color: #000)
    }
    \Component Widget(x: Distance = 0, y: Distance = 0, size: Distance) {
        \Rect(x: x, y: y, width: size, height: size, color: #000)
    }
    \Container() {
        \Widget(width: 20px)
    }
    "#;
    let err3 = compile_to_graph(&parse(unaccepted_overloaded).unwrap())
        .expect_err("Should reject unaccepted port passed via \\Children to overloaded component");
    assert!(
        matches!(err3, CompileError::NoMatchingOverload(_)),
        "Expected NoMatchingOverload for 'Widget', got: {:?}",
        err3
    );

    // 4. Passing x/y via \Children(...) to \Line is rejected as an immutable alias port
    let line_in_stack = r#"
    \Component Stack(x: Distance = 0, y: Distance = 0) {
        \Children(x: x, y: y)
    }
    \Stack() {
        \Line(x1: 0, y1: 0, x2: 10px, y2: 10px)
    }
    "#;
    let err4 = compile_to_graph(&parse(line_in_stack).unwrap())
        .expect_err("Should reject x/y passed via \\Children to \\Line");
    assert!(
        matches!(err4, CompileError::ImmutableAliasPort { ref node, ref port, .. } if node == "Line" && (port == "x" || port == "y")),
        "Expected ImmutableAliasPort on 'Line', got: {:?}",
        err4
    );

    // 5. Passing an unaccepted port via \Children(...) to \Rect or \Text is rejected
    let rect_unaccepted = r#"
    \Component Stack(x: Distance = 0, y: Distance = 0) {
        \Children(x: x, y: y, gap: 8px)
    }
    \Stack() {
        \Rect(width: 20px, height: 20px, color: #000)
    }
    "#;
    let err5 = compile_to_graph(&parse(rect_unaccepted).unwrap())
        .expect_err("Should reject unaccepted port passed via \\Children to \\Rect");
    assert!(
        err5.to_string().contains("Node 'Rect' does not accept property 'gap'"),
        "Expected 'Node Rect does not accept property gap', got: {}",
        err5
    );

    // 6. Removed port synonyms on \Rect, \Line, and \Text are rejected
    for (src, expected_msg) in [
        (
            r#"\Rect(x: 0, y: 0, width: 10px, height: 10px, bg_color: #000)"#,
            "Node 'Rect' does not accept property 'bg_color'",
        ),
        (
            r#"\Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000, corner_radius: 4px)"#,
            "Node 'Rect' does not accept property 'corner_radius'",
        ),
        (
            r#"\Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000, top_left_radius: 4px)"#,
            "Node 'Rect' does not accept property 'top_left_radius'",
        ),
        (
            r#"\Line(start_x: 0, start_y: 0, end_x: 10px, end_y: 10px)"#,
            "Node 'Line' does not accept property 'start_x'",
        ),
        (
            r#"\Line(x1: 0, y1: 0, x2: 10px, y2: 10px, stroke_width: 2px)"#,
            "Node 'Line' does not accept property 'stroke_width'",
        ),
        (
            r#"\Text(x: 0, y: 0, content: "hello")"#,
            "Node 'Text' does not accept property 'content'",
        ),
        (
            r#"\Text(x: 0, y: 0, font: \Font(size: 16px), size: 16px) { "hello" }"#,
            "Node 'Text' does not accept property 'size'",
        ),
        (
            r#"\Text(x: 0, y: 0, font: \Font(size: 16px), family: "Menlo") { "hello" }"#,
            "Node 'Text' does not accept property 'family'",
        ),
        (
            r#"\Text(x: 0, y: 0, font: \Font(size: 16px), weight: 700) { "hello" }"#,
            "Node 'Text' does not accept property 'weight'",
        ),
        (
            r#"\Text(x: 0, y: 0, font: \Font(size: 16px), line_height: 24px) { "hello" }"#,
            "Node 'Text' does not accept property 'line_height'",
        ),
        (
            r#"\Text(x: 0, y: 0, font: \Font(size: 16px), italic: true) { "hello" }"#,
            "Node 'Text' does not accept property 'italic'",
        ),
        (
            r#"\Text(x: 0, y: 0, font: "Menlo") { "hello" }"#,
            "Type mismatch: expected 'Font', found 'String'",
        ),
        (
            r#"
            \let f = "Menlo";
            \Text(x: 0, y: 0, font: f) { "hello" }
            "#,
            "Type mismatch: expected 'Font', found 'String'",
        ),
        (
            r#"
            \use std:Align
            \Text(x: 0, y: 0, font: \Font(size: 16px), text_align: Align.Center) { "hello" }
            "#,
            "Node 'Text' does not accept property 'text_align'",
        ),
        (
            r#"
            \use std:Align
            \Text(x: 0, y: 0, font: \Font(size: 16px), align: Align.Center) { "hello" }
            "#,
            "Node 'Text' does not accept property 'align'",
        ),
        (
            r#"
            \Text(x: 0, y: 0, font: \Font(size: 16px), indent: 16pt) { "hello" }
            "#,
            "Node 'Text' does not accept property 'indent'",
        ),
        (
            r#"
            \use std:Align
            \ParagraphStyle(align: "center")
            "#,
            "Type mismatch: expected 'Align', found 'String'",
        ),
    ] {
        let err = compile_to_graph(&parse(src).unwrap()).expect_err(expected_msg);
        assert!(
            err.to_string().contains(expected_msg),
            "Expected '{}', got: {}",
            expected_msg,
            err
        );
    }
}

#[test]
fn test_text_align_port_and_span_metrics() {
    let src = r#"
    \use std:Align
    \use std:text/Bold
    \env font = \Font(size: 16px);

    \let t_left = \Text(x: 0, y: 0, width: 300px, paragraph_style: \ParagraphStyle(align: Align.Left)) {
        \let s_left = \Bold { Hello }
    };
    \let t_center = \Text(x: 0, y: 40px, width: 300px, paragraph_style: \ParagraphStyle(align: Align.Center)) {
        \let s_center = \Bold { Hello }
    };
    \let t_right = \Text(x: 0, y: 80px, width: 300px, paragraph_style: \ParagraphStyle(align: Align.Right)) {
        \let s_right = \Bold { Hello }
    };
    "#;

    let doc = parse(src).unwrap();
    let layout = directedtype::evaluate_document(&doc).expect("Text with paragraph_style align: Align.* should compile");

    let s_left = layout
        .nodes
        .iter()
        .find(|n| n.var_name.as_deref() == Some("s_left"))
        .unwrap();
    let s_center = layout
        .nodes
        .iter()
        .find(|n| n.var_name.as_deref() == Some("s_center"))
        .unwrap();
    let s_right = layout
        .nodes
        .iter()
        .find(|n| n.var_name.as_deref() == Some("s_right"))
        .unwrap();

    assert!(s_left.rect.x.abs() < 1.0, "Left-aligned span should start at x=0, got {}", s_left.rect.x);
    assert!(
        s_center.rect.x > 100.0 && s_center.rect.x < 200.0,
        "Center-aligned span in 300px box should be centered, got x={}",
        s_center.rect.x
    );
    assert!(
        s_right.rect.x > s_center.rect.x,
        "Right-aligned span should be further right than center-aligned span, got right={} center={}",
        s_right.rect.x,
        s_center.rect.x
    );
}

#[test]
fn test_paragraph_style_defaults_derivation_and_env_propagation() {
    let src = r#"
    \use std:Align
    \use std:layout/VStackStretch
    \env font = \Font(size: 16px);

    \let ps_default = \ParagraphStyle();
    \let ps_base = \ParagraphStyle(align: Align.Justify, indent: 24px);
    \let ps_derived = \ParagraphStyle(paragraph_style: ps_base, indent: 0pt);

    \Component H1(env font: Font, x: Distance = parent.left, y: Distance = parent.top, width: Distance = parent.width) {
        \let h_text = \Text("h1_text"; x: x, y: y, width: width) {
            \Children
        };
        \alias height = h_text.height;
    }

    \env paragraph_style = \ParagraphStyle(indent: 1em, align: Align.Justify);
    \VStackStretch(x: 0, y: 0, width: 320px) {
        \H1 { Hermetic heading }
        Bare prose paragraph here.
        \Text("explicit_para";) { Explicit paragraph here. }
    }
    "#;

    let doc = parse(src).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("layout ok");

    let ps_nodes: Vec<_> = layout.nodes.iter().filter(|n| n.name == "ParagraphStyle").collect();
    let ps_default = ps_nodes.iter().find(|n| n.var_name.as_deref() == Some("ps_default")).unwrap();
    assert_eq!(
        ps_default.properties.get("align"),
        Some(&Value::Enum {
            enum_name: "Align".to_string(),
            variant: "Left".to_string(),
        })
    );
    assert_eq!(ps_default.properties.get("indent"), Some(&Value::Distance(0.0)));

    let ps_derived = ps_nodes.iter().find(|n| n.var_name.as_deref() == Some("ps_derived")).unwrap();
    assert_eq!(
        ps_derived.properties.get("align"),
        Some(&Value::Enum {
            enum_name: "Align".to_string(),
            variant: "Justify".to_string(),
        })
    );
    assert_eq!(ps_derived.properties.get("indent"), Some(&Value::Distance(0.0)));

    let bare_text = layout
        .nodes
        .iter()
        .find(|n| n.text_content.as_deref() == Some("Bare prose paragraph here."))
        .expect("bare prose Text node");
    let explicit_text = layout
        .nodes
        .iter()
        .find(|n| n.text_content.as_deref() == Some("Explicit paragraph here."))
        .expect("explicit Text node");
    let h1_text = layout
        .nodes
        .iter()
        .find(|n| n.text_content.as_deref() == Some("Hermetic heading"))
        .expect("H1 internal Text node");

    for para_node in [bare_text, explicit_text] {
        assert_eq!(
            para_node.properties.get("align"),
            Some(&Value::Enum {
                enum_name: "Align".to_string(),
                variant: "Justify".to_string(),
            })
        );
        assert_eq!(para_node.properties.get("indent"), Some(&Value::Distance(16.0)));
    }
    assert_eq!(
        h1_text.properties.get("align"),
        Some(&Value::Enum {
            enum_name: "Align".to_string(),
            variant: "Left".to_string(),
        })
    );
    assert_eq!(h1_text.properties.get("indent"), Some(&Value::Distance(0.0)));
}

#[test]
fn test_paragraph_style_indent_wraps_and_splits_across_pages() {
    use directedtype::compiler::module::FsResolver;
    use directedtype::compiler::paginate::paginate_compiled_document;
    use directedtype::compiler::CompiledDocument;
    use directedtype::component::ComponentRegistry;
    use std::path::Path;

    let wrap_src = r#"
    \Span Mark(id: String = "") { \Children }

    \env font = \Font(family: "Arial", size: 12px, line_height: 16px);

    \Text(
        id: "plain",
        x: 0,
        y: 0,
        width: 110px,
        paragraph_style: \ParagraphStyle()
    ) {
        \Mark(id: "plain_lead") { "Book" } " Page Line Word Text Note"
    }

    \Text(
        id: "indented",
        x: 0,
        y: 120px,
        width: 110px,
        paragraph_style: \ParagraphStyle(indent: 32px)
    ) {
        \Mark(id: "indented_body") {
            \Mark(id: "indented_lead") { "Book" } " Page Line Word Text Note"
        }
    }
    "#;

    let doc = parse(wrap_src).expect("parse wrap_src");
    let layout = directedtype::evaluate_document(&doc).expect("evaluate wrap_src");

    let by_id = |target: &str| {
        layout
            .nodes
            .iter()
            .find(|n| n.properties.get("id").and_then(|v| v.as_str()) == Some(target))
            .unwrap_or_else(|| panic!("missing node id '{target}'"))
    };

    let plain_text = by_id("plain");
    let plain_lead = by_id("plain_lead");
    let indented_text = by_id("indented");
    let indented_lead = by_id("indented_lead");
    let indented_body = by_id("indented_body");

    assert!(
        plain_lead.rect.x < 2.0,
        "unindented line 0 span should start near x=0, got {}",
        plain_lead.rect.x
    );
    assert!(
        (indented_lead.rect.x - 32.0).abs() <= 2.0,
        "32px indented line 0 span should start near x=32, got {}",
        indented_lead.rect.x
    );
    assert!(
        indented_text.rect.height > plain_text.rect.height,
        "indent: 32px should push line 0 overflow onto an extra wrapped line: indented={}, plain={}",
        indented_text.rect.height,
        plain_text.rect.height
    );
    assert!(
        indented_body.fragments.len() >= 3,
        "expected >= 3 wrapped fragments on indented paragraph, got {:?}",
        indented_body.fragments
    );
    assert!(
        (indented_body.fragments[0].x - 32.0).abs() <= 2.0,
        "line 0 fragment should be indented near x=32, got {}",
        indented_body.fragments[0].x
    );
    for (idx, frag) in indented_body.fragments.iter().enumerate().skip(1) {
        assert!(
            frag.x < 2.0,
            "wrapped line {idx} fragment should be unindented (x < 2.0), got {}",
            frag.x
        );
    }

    let words = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega alpha beta gamma delta";
    let flow_src = format!(
        r#"
        \env font = \Font(family: "Arial", size: 12pt, line_height: 16pt);
        \env paragraph_style = \ParagraphStyle(indent: 32pt);

        \Component SmallPage(width: Distance = 200pt, height: Distance = 80pt) {{
            \FlowBody(x: 20pt, y: 10pt, width: 160pt, height: 50pt)
        }}

        \PagedFlow(page: \SmallPage(), orphans: 2, widows: 2) {{
            \Text(id: "split_para") {{ {words} }}
        }}
        "#
    );

    let flow_doc = parse(&flow_src).expect("parse flow_src");
    let registry = ComponentRegistry::standard();
    let compiled = CompiledDocument::compile_with_registry_and_dpi(
        &flow_doc,
        200.0,
        80.0,
        72.0,
        Path::new("."),
        &FsResolver,
        &registry,
    )
    .expect("compile flow_src");
    let paginated = paginate_compiled_document(&compiled, 200.0, 80.0, 72.0)
        .expect("paginate flow_src");
    assert!(
        paginated.page_count >= 2,
        "expected split across >= 2 pages, got {}",
        paginated.page_count
    );

    let para_node = paginated
        .layout
        .nodes
        .iter()
        .find(|n| n.properties.get("id").and_then(|v| v.as_str()) == Some("split_para"))
        .expect("split_para present");
    let slice_p1 = paginated.pages[0]
        .text_line_slices
        .get(&para_node.id)
        .expect("page 1 slice");
    let slice_p2 = paginated.pages[1]
        .text_line_slices
        .get(&para_node.id)
        .expect("page 2 slice");

    assert_eq!(slice_p1.line_range.start, 0);
    assert!(slice_p1.line_range.end >= 2);
    assert_eq!(slice_p2.line_range.start, slice_p1.line_range.end);
    assert!(slice_p2.line_range.start > 0);

    let shaped = directedtype::compiler::text::shape_paragraph_lines(
        words,
        12.0,
        400.0,
        Some("Arial"),
        Some(160.0),
        None,
        None,
        None,
        None,
        32.0,
        false,
        false,
        &[],
        &[],
    );
    assert!(shaped.lines.len() > slice_p2.line_range.start);

    #[cfg(feature = "pdf")]
    {
        let pdf_bytes = directedtype::pdf::render_pages_to_pdf(
            &paginated.pages,
            None,
            &directedtype::pdf::PdfOptions {
                compressed: false,
                deterministic: true,
                ..Default::default()
            },
        )
        .expect("render paginated indented paragraph to PDF");
        assert!(pdf_bytes.starts_with(b"%PDF-"));
    }
}

#[test]
fn test_duration_units_arithmetic_and_conversions() {
    let src = r#"
    \Component TimedBox(
        x: Distance = 0,
        y: Distance = 0,
        duration: Duration = 2s,
        delay: Duration = 0
    ) {
        \let total: Duration = duration + 500ms + delay;
        \let diff: Duration = total - 250ms;
        \let scaled: Duration = 2 * (diff / 2);
        \let ratio: Float = 500ms / 2s;
        \let clamped: Duration = clamp(scaled, 1s, 5s);
        \let secs: Float = clamped.to_seconds();
        \let ms_val: Float = (1.5s).to_ms();
        \let zero_tern: Duration = (duration > 0) ? duration : 0;
        \let micro_check: Boolean = (0.001ms == 0.000001s);
        \let is_equal: Boolean = (1000ms == 1s) && (0s == 0) && (zero_tern == 2s) && micro_check;

        \Rect(
            x: secs * 10px,
            y: ratio * 100px,
            width: ms_val * 0.1px,
            height: is_equal ? ((250ms).to_ms() * 0.1px) : 0,
            color: #000
        )
    }

    \TimedBox()
    "#;

    let doc = parse(src).expect("Failed to parse Duration document");
    let layout = directedtype::evaluate_document(&doc).expect("Duration evaluation should succeed");
    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();

    // total = 2s + 0.5s + 0s = 2.5s
    // diff = 2.5s - 0.25s = 2.25s
    // scaled = 2 * (2.25s / 2) = 2.25s
    // clamped = clamp(2.25s, 1s, 5s) = 2.25s
    // secs = 2.25 -> x = 22.5
    assert!((rect.rect.x - 22.5).abs() < 1e-6, "Expected x=22.5, got {}", rect.rect.x);
    // ratio = 0.5s / 2.0s = 0.25 -> y = 25.0
    assert!((rect.rect.y - 25.0).abs() < 1e-6, "Expected y=25.0, got {}", rect.rect.y);
    // ms_val = 1500.0 -> width = 150.0
    assert!((rect.rect.width - 150.0).abs() < 1e-6, "Expected width=150.0, got {}", rect.rect.width);
    // is_equal = true -> height = 250.0 * 0.1 = 25.0
    assert!((rect.rect.height - 25.0).abs() < 1e-6, "Expected height=25.0, got {}", rect.rect.height);
}

#[test]
fn test_duration_typecheck_errors() {
    for (src, expected_msg) in [
        (
            r#"
            \let bad = 5s + 10px;
            \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
            "#,
            "Type mismatch: expected 'Duration', found 'Distance'",
        ),
        (
            r#"
            \let bad = 5s + 10;
            \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
            "#,
            "Type mismatch: expected 'Duration', found 'Integer'",
        ),
        (
            r#"
            \let d = 10px;
            \let bad = d.to_seconds();
            \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
            "#,
            "Type mismatch: expected 'Duration', found 'Distance'",
        ),
        (
            r#"
            \let d = 10px;
            \let bad = d.to_ms();
            \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
            "#,
            "Type mismatch: expected 'Duration', found 'Distance'",
        ),
        (
            r#"
            \Rect(x: 0, y: 0, width: 5s, height: 10px, color: #000)
            "#,
            "Type mismatch: expected 'Distance', found 'Duration'",
        ),
    ] {
        let doc = parse(src).expect("Should parse");
        let err = compile_to_graph(&doc).expect_err(expected_msg);
        assert!(
            err.to_string().contains(expected_msg),
            "Expected '{}', got: {}",
            expected_msg,
            err
        );
    }
}

#[test]
fn test_timer_fixed_and_indefinite_lifecycle_and_advancement() {
    let src = r#"
    \env font = \Font(size: 20px);
    \let t = \Timer(duration: 2s);
    \let inf = \IndefiniteTimer();
    \let inf2: IndefiniteTimer = \IndefiniteTimer();
    \let d = t ? t.elapsed * 5em : 0;
    \let rem = t ? t.duration - t.time : 0s;
    \let fps = inf.dt > 0s ? 1s / inf.dt : 0.0;
    \let avg_fps = inf.time > 0s ? inf.frames / inf.time.to_seconds() : 0.0;
    \Rect(
        x: d,
        y: fps * 1px,
        width: avg_fps * 1px + 10px,
        height: rem.to_ms() * 1px + 10px,
        color: #3b82f6
    )
    "#;
    let doc = parse(src).expect("Should parse timer document");
    let mut compiled = directedtype::compiler::compile_document(&doc)
        .expect("Should compile timer document");

    assert!(compiled.has_active_timers());
    let rect_id = compiled
        .layout()
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .unwrap()
        .id;

    // Initial frame (t = 0s, dt = 0s, frames = 0)
    let r0 = compiled.layout().get_node(rect_id).unwrap();
    assert!((r0.rect.x - 0.0).abs() < 1e-6);
    assert!((r0.rect.y - 0.0).abs() < 1e-6);
    assert!((r0.rect.width - 10.0).abs() < 1e-6);
    assert!((r0.rect.height - 2010.0).abs() < 1e-6);

    // Advance by 500ms (500_000 us):
    // t.time = 0.5s, t.elapsed = 0.25, d = 0.25 * 100px = 25px, rem = 1500ms
    // inf.dt = 0.5s => fps = 2.0, inf.frames = 1, inf.time = 0.5s => avg_fps = 2.0
    compiled
        .advance_timers(500_000)
        .expect("Should advance timers by 500ms");
    assert!(compiled.has_active_timers());
    let r1 = compiled.layout().get_node(rect_id).unwrap();
    assert!((r1.rect.x - 25.0).abs() < 1e-6);
    assert!((r1.rect.y - 2.0).abs() < 1e-6);
    assert!((r1.rect.width - 12.0).abs() < 1e-6);
    assert!((r1.rect.height - 1510.0).abs() < 1e-6);

    // Advance by 1500ms (1_500_000 us):
    // Fixed timer `t` reaches 2s and automatically unsets itself!
    // `d` falls back to `: 0` (0px) and `rem` falls back to `: 0s` (0ms -> height 10px).
    // Indefinite timers `inf` and `inf2` continue counting (time = 2s, frames = 2, dt = 1.5s).
    compiled
        .advance_timers(1_500_000)
        .expect("Should advance timers by 1500ms");
    assert!(compiled.has_active_timers());
    assert_eq!(
        compiled.get_state(directedtype::compiler::NodeId::WINDOW, "t"),
        Some(&Value::Unset)
    );
    let r2 = compiled.layout().get_node(rect_id).unwrap();
    assert!((r2.rect.x - 0.0).abs() < 1e-6);
    assert!((r2.rect.height - 10.0).abs() < 1e-6);
    // inf.frames = 2, inf.time = 2.0s => avg_fps = 1.0 => width = 11.0
    assert!((r2.rect.width - 11.0).abs() < 1e-6);
}

#[test]
fn test_timer_state_variable_and_sdk_set_state() {
    let src = r#"
    \Component AnimatedBar(x: Distance = 0, y: Distance = 0) {
        \state anim: Timer = unset;
        \let w = anim ? 50px + anim.elapsed * 150px : 50px;
        \Rect(x: x, y: y, width: w, height: 20px, color: #10b981)
    }
    \AnimatedBar()
    "#;
    let doc = parse(src).expect("Should parse component with Timer state");
    let mut compiled = directedtype::compiler::compile_document(&doc)
        .expect("Should compile component with Timer state");

    // Initially `anim` is unset, so no timers are active
    assert!(!compiled.has_active_timers());
    let comp_id = compiled
        .layout()
        .nodes
        .iter()
        .find(|n| n.name == "AnimatedBar")
        .unwrap()
        .id;
    let rect_id = compiled
        .layout()
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .unwrap()
        .id;
    assert_eq!(compiled.layout().get_node(rect_id).unwrap().rect.width, 50.0);

    // Start a 1s timer from Rust/SDK via set_state
    compiled
        .set_state(comp_id, "anim", directedtype::Timer::from_millis(1000).into())
        .expect("Should set Timer state");
    assert!(compiled.has_active_timers());
    assert_eq!(compiled.layout().get_node(rect_id).unwrap().rect.width, 50.0);

    // Advance by 400ms -> elapsed = 0.4 -> width = 50 + 60 = 110px
    compiled.advance_timers(400_000).unwrap();
    assert!(compiled.has_active_timers());
    assert!(
        (compiled.layout().get_node(rect_id).unwrap().rect.width - 110.0).abs() < 1e-6
    );

    // Advance by 600ms -> reaches 1000ms -> auto-unsets -> width returns to 50px and no active timers remain
    compiled.advance_timers(600_000).unwrap();
    assert!(!compiled.has_active_timers());
    assert_eq!(compiled.get_state(comp_id, "anim"), Some(&Value::Unset));
    assert_eq!(compiled.layout().get_node(rect_id).unwrap().rect.width, 50.0);
}

#[test]
fn test_timer_typecheck_errors() {
    for (src, expected_msg) in [
        (
            r#"
            \let t = \Timer();
            \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
            "#,
            "Node 'Timer' is missing required property 'duration'",
        ),
        (
            r#"
            \let t = \IndefiniteTimer();
            \let bad = t.elapsed;
            \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
            "#,
            "Node 'IndefiniteTimer' has no public property 'elapsed'",
        ),
        (
            r#"
            \let t = \IndefiniteTimer();
            \let bad = t.duration;
            \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
            "#,
            "Node 'IndefiniteTimer' has no public property 'duration'",
        ),
        (
            r#"
            \let t = \Timer(duration: 10px);
            \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
            "#,
            "Type mismatch: expected 'Duration', found 'Distance'",
        ),
        (
            r#"
            \let t: Timer = \IndefiniteTimer();
            \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
            "#,
            "Type mismatch: expected 'Timer', found 'IndefiniteTimer'",
        ),
        (
            r#"
            \let t: IndefiniteTimer = \Timer(duration: 5s);
            \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
            "#,
            "Type mismatch: expected 'IndefiniteTimer', found 'Timer'",
        ),
        (
            r#"
            \let t = \Timer(foo: 5s);
            \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
            "#,
            "Node 'Timer' does not accept property 'foo'",
        ),
    ] {
        let doc = parse(src).expect("Should parse");
        let err = compile_to_graph(&doc).expect_err(expected_msg);
        assert!(
            err.to_string().contains(expected_msg),
            "Expected '{}', got: {}",
            expected_msg,
            err
        );
    }
}

#[test]
fn test_timer_fps_example_compiles_and_runs() {
    let src = std::fs::read_to_string("examples/timer_fps.dt")
        .expect("Should read examples/timer_fps.dt");
    let doc = parse(&src).expect("Should parse examples/timer_fps.dt");
    let mut compiled = directedtype::compiler::compile_document(&doc)
        .expect("Should compile examples/timer_fps.dt");

    assert!(compiled.has_active_timers());

    // Simulate a 60 FPS frame (16_667 us)
    compiled
        .advance_timers(16_667)
        .expect("Should advance timers by 1 frame");
    assert!(compiled.has_active_timers());

    // Advance past 5s so `intro` auto-unsets while `clock` stays active
    compiled
        .advance_timers(5_000_000)
        .expect("Should advance timers past 5s");
    assert!(compiled.has_active_timers());
    assert_eq!(
        compiled.get_state(directedtype::compiler::NodeId::WINDOW, "intro"),
        Some(&Value::Unset)
    );
}

#[test]
fn test_expr_def_zero_param_and_parameterized() {
    use directedtype::compiler::NodeId;
    let src = r#"
    \let half_w: Expr = \Expr { parent.width * 0.5 };
    \let quarter_h: Expression = \Expr() { parent.height * 0.25 };
    \let offset_y: Expr = \Expr(y: Distance, extra: Distance = 10px) { parent.y + y + extra };

    \Component Container(
        x: Distance = 0px,
        y: Distance = 20px,
        width: Distance = 200px,
        height: Distance = 100px
    ) {
        \Children
    }

    \Container {
        \let child = \Rect(
            x: 15px,
            y: offset_y(15px),
            width: half_w(),
            height: quarter_h(),
            color: #ff0000
        );
        \let child2 = \Rect(
            x: 15px,
            y: offset_y(15px, 30px),
            width: half_w(),
            height: quarter_h(),
            color: #00ff00
        );
    }
    "#;

    let doc = parse(src).expect("Should parse \\Expr definitions");
    let layout = directedtype::evaluate_document_with_window(&doc, 800.0, 600.0)
        .expect("Should evaluate \\Expr definitions");

    // Container is NodeId(0), child is NodeId(1), child2 is NodeId(2)
    let child = layout.get_node(NodeId(1)).unwrap();
    // child.y = parent.y (20) + 15 + default extra (10) = 45
    assert_eq!(child.rect.y, 45.0);
    // child.width = parent.width (200) * 0.5 = 100
    assert_eq!(child.rect.width, 100.0);
    // child.height = parent.height (100) * 0.25 = 25
    assert_eq!(child.rect.height, 25.0);

    let child2 = layout.get_node(NodeId(2)).unwrap();
    // child2.y = parent.y (20) + 15 + extra (30) = 65
    assert_eq!(child2.rect.y, 65.0);
}

#[test]
fn test_expr_def_outer_vs_call_site_capture() {
    use directedtype::compiler::NodeId;
    let src = r#"
    \Component OuterBox(
        x: Distance = 0px,
        y: Distance = 100px,
        width: Distance = 400px,
        height: Distance = 300px
    ) {
        \let factor: Float = 2;

        // `outer.y` and `outer.factor` capture OuterBox's scope (y=100, factor=2),
        // while `parent.y` captures the evaluation site's scope (InnerBox y=50).
        \alias calc_y: Expr = \Expr(delta: Distance) {
            outer.y + parent.y * outer.factor + delta
        };

        // Nested \Expr testing `outer.outer.factor`
        \let make_nested: Expr = \Expr {
            \Expr(v: Distance) { v * outer.outer.factor + outer.y }
        };
        \alias nested_fn: Expr = make_nested();

        \Children
    }

    \Component InnerBox(
        x: Distance = 0px,
        y: Distance = 50px,
        width: Distance = 200px,
        height: Distance = 150px
    ) {
        \Children
    }

    \let ob = \OuterBox {
        \InnerBox {
            \Rect(
                x: 7px,
                y: ob.calc_y(10px),
                width: ob.nested_fn(10px),
                height: 20px,
                color: #0000ff
            )
        }
    };
    "#;

    let doc = parse(src).expect("Should parse outer. capture test");
    let layout = directedtype::evaluate_document_with_window(&doc, 800.0, 600.0)
        .expect("Should evaluate outer. capture test");

    // ob = NodeId(0), InnerBox = NodeId(1), Rect = NodeId(2)
    let rect = layout.get_node(NodeId(2)).unwrap();
    // Rect.y = outer.y (100) + parent.y (50) * outer.factor (2) + delta (10) = 210
    assert_eq!(rect.rect.y, 210.0);
    // Rect.width = v (10) * outer.outer.factor (2) + outer.y (100) = 120
    assert_eq!(rect.rect.width, 120.0);
}

#[test]
fn test_expr_def_passed_to_component_and_port_access() {
    use directedtype::compiler::NodeId;
    let src = r#"
    \Component ThemedItem(
        idx: Float,
        x: Distance = 0px,
        y: Distance = 0px,
        height: Distance = 20px,
        size_fn: Expr = \Expr(i: Float) { 10px + i * 5px }
    ) {
        \let index: Float = idx;
        \alias width: Distance = size_fn(index);
        \alias exported_fn: Expr = \Expr(mult: Float) { outer.width * mult };
        \Rect(x: x, y: y, width: width, height: height, color: #123456)
    }

    \let custom_size: Expr = \Expr(i: Float) { parent.width * 0.1 * i };

    \let item_default = \ThemedItem(idx: 3);
    \let item_custom = \ThemedItem(idx: 2, size_fn: custom_size);
    \let follower = \Rect(
        x: 0px,
        y: 50px,
        width: item_custom.exported_fn(3),
        height: 10px,
        color: #654321
    );
    "#;

    let doc = parse(src).expect("Should parse component Expr param test");
    let layout = directedtype::evaluate_document_with_window(&doc, 800.0, 600.0)
        .expect("Should evaluate component Expr param test");

    // item_default is NodeId(0) (its inner Rect is NodeId(1)): width = 10 + 3 * 5 = 25
    assert_eq!(layout.get_node(NodeId(0)).unwrap().rect.width, 25.0);
    // item_custom is NodeId(2) (its inner Rect is NodeId(3)):
    // parent is window (width=800), so width = 800 * 0.1 * 2 = 160
    assert_eq!(layout.get_node(NodeId(2)).unwrap().rect.width, 160.0);
    // follower is NodeId(4): width = item_custom.exported_fn(3) = 160 * 3 = 480
    assert_eq!(layout.get_node(NodeId(4)).unwrap().rect.width, 480.0);
}

#[test]
fn test_expr_def_dag_materialization_and_nested_diamond() {
    use directedtype::compiler::NodeId;
    let src = r#"
    \let e1: Expr = \Expr(v: Distance) { parent.y + v * 2 };
    \let e2: Expr = \Expr(z: Distance) { e1(z) + e1(z) };

    \Component Box(
        x: Distance = 0px,
        y: Distance = 10px,
        width: Distance = 100px,
        height: Distance = 100px
    ) {
        \Children
    }

    \Component ChildItem(
        x: Distance = 5px,
        y: Distance = 0px,
        width: Distance = e2(x),
        height: Distance = 20px
    ) {
        \Rect(x: x, y: y, width: width, height: height, color: #abcdef)
    }

    \Box {
        \ChildItem()
    }
    "#;

    let doc = parse(src).expect("Should parse diamond \\Expr test");
    let (expanded, graph) = compile_to_graph(&doc).expect("Should compile diamond \\Expr test");
    let layout = directedtype::evaluate_document_with_window(&doc, 800.0, 600.0)
        .expect("Should evaluate diamond \\Expr test");

    // Box is NodeId(0), ChildItem is NodeId(1) (its inner Rect is NodeId(2)).
    // e1(x) = parent.y (10) + 5 * 2 = 20 -> materialized as NodeId(1).__expr_0
    // e2(x) = __expr_0 + __expr_0 = 40 -> materialized as NodeId(1).__expr_1
    let item_id = NodeId(1);
    assert_eq!(layout.get_node(item_id).unwrap().rect.width, 40.0);

    // Verify that __expr_0 and __expr_1 were materialized on NodeId(1) and deduplicated (no __expr_2)
    let item_node = &expanded.nodes[item_id.0];
    assert!(
        item_node.ports.contains_key("__expr_0"),
        "Expected __expr_0 to be materialized on ChildItem"
    );
    assert!(
        item_node.ports.contains_key("__expr_1"),
        "Expected __expr_1 to be materialized on ChildItem"
    );
    assert!(
        !item_node.ports.contains_key("__expr_2"),
        "Expected duplicate e1(z) call to share __expr_0 rather than creating __expr_2"
    );

    // Verify DAG dependencies:
    // ChildItem.width depends ONLY on ChildItem.__expr_1
    let width_var = VarId::new(item_id, "width");
    let expr1_var = VarId::new(item_id, "__expr_1");
    let expr0_var = VarId::new(item_id, "__expr_0");
    let item_x_var = VarId::new(item_id, "x");
    let box_y_var = VarId::new(NodeId(0), "y");

    let width_deps = graph
        .upstream_of(&width_var)
        .expect("ChildItem.width should be in graph");
    assert_eq!(width_deps, &[expr1_var]);

    // ChildItem.__expr_1 depends ONLY on ChildItem.__expr_0
    let expr1_deps = graph
        .upstream_of(&expr1_var)
        .expect("ChildItem.__expr_1 should be in graph");
    assert_eq!(expr1_deps, &[expr0_var]);

    // ChildItem.__expr_0 depends on Box.y (parent.y) and ChildItem.x (x)
    let expr0_deps = graph
        .upstream_of(&expr0_var)
        .expect("ChildItem.__expr_0 should be in graph");
    assert!(expr0_deps.contains(&box_y_var));
    assert!(expr0_deps.contains(&item_x_var));
}

#[test]
fn test_expr_def_parse_and_compile_errors() {
    // 1. Parse errors for invalid \Expr bodies
    for (bad_src, expected_parse_err) in [
        (
            r#"
            \let e: Expr = \Expr { };
            \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
            "#,
            "\\Expr body cannot be empty; expected an expression inside '{ ... }'",
        ),
        (
            r#"
            \let e: Expr = \Expr { \let a = 10px; a };
            \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
            "#,
            "\\Expr body must be a single expression, not a statement or directive",
        ),
        (
            r#"
            \let e: Expr = \Expr { \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000) };
            \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
            "#,
            "\\Expr body must be a single expression, not element node '\\Rect'",
        ),
        (
            r#"
            \let e: Expr = \Expr { 10px; };
            \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
            "#,
            "\\Expr body must be a single expression without a trailing ';'",
        ),
    ] {
        let err = parse(bad_src).expect_err(expected_parse_err);
        assert!(
            err.to_string().contains(expected_parse_err),
            "Expected parse error containing '{}', got: {}",
            expected_parse_err,
            err
        );
    }

    // 2. Compile errors for invalid \Expr usage, types, arity, and outer scoping
    for (bad_src, expected_compile_err) in [
        (
            r#"
            \let e: Expr = \Expr { 10px };
            \Rect(x: 0, y: 0, width: e, height: 10px, color: #000)
            "#,
            "Type mismatch: expected 'Distance', found 'Expr'",
        ),
        (
            r#"
            \let e: Expr = \Expr { 10px };
            \Rect(x: 0, y: 0, width: e(5px), height: 10px, color: #000)
            "#,
            "'\\Expr' expects 0 argument(s), got 1",
        ),
        (
            r#"
            \let e: Expr = \Expr(x: Distance) { x * 2 };
            \Rect(x: 0, y: 0, width: e(), height: 10px, color: #000)
            "#,
            "'\\Expr' expects 1 argument(s), got 0",
        ),
        (
            r#"
            \let e: Expr = \Expr(x: Distance) { x * 2 };
            \Rect(x: 0, y: 0, width: e(#ff0000), height: 10px, color: #000)
            "#,
            "Type mismatch: expected 'Distance', found 'Color'",
        ),
        (
            r#"
            \let not_expr: Distance = 10px;
            \Rect(x: 0, y: 0, width: not_expr(), height: 10px, color: #000)
            "#,
            "is not an '\\Expr' and cannot be called",
        ),
        (
            r#"
            \let x: Distance = outer.width;
            \Rect(x: 0, y: 0, width: x, height: 10px, color: #000)
            "#,
            "'outer' can only be used inside an '\\Expr' literal",
        ),
        (
            r#"
            \let e: Expr = \Expr { outer.outer.width };
            \Rect(x: 0, y: 0, width: e(), height: 10px, color: #000)
            "#,
            "Too many 'outer.' prefixes for the current '\\Expr' nesting depth",
        ),
    ] {
        let doc = parse(bad_src).expect("Should parse");
        let err = compile_to_graph(&doc).expect_err(expected_compile_err);
        assert!(
            err.to_string().contains(expected_compile_err),
            "Expected compile error containing '{}', got: {}",
            expected_compile_err,
            err
        );
    }
}

#[test]
fn test_enum_and_boolean_match_expressions() {
    use directedtype::compiler::NodeId;
    let src = r#"
    \Enum Role {
        H1,
        H2,
        H3,
        Body,
        Caption,
    }

    \let role_size: Expr = \Expr(r: Role) {
        match r {
            H1 => 96px,
            H2 | H3 => 48px,
            _ => 16px,
        }
    };

    \let exhaustive_weight: Expr = \Expr(r: Role) {
        match r {
            H1 | H2 => 300,
            H3 => 400,
            Body | Caption => 500,
        }
    };

    \Component Badge(
        role: Role = Role.H2,
        score: Distance = 150px,
        x: Distance = 0px,
        y: Distance = 0px
    ) {
        \let w: Distance = role_size(role);
        \let weight_px: Distance = exhaustive_weight(role) * 1px;
        \let h: Distance = match {
            score < 100px => 10px,
            score < 200px => 20px,
            _ => 30px,
        };
        \Rect(x: x, y: y, width: w + weight_px, height: h, color: #000)
    }

    \let b1 = \Badge(role: Role.H1, score: 50px);
    \let b2 = \Badge(role: Role.H3, score: 150px);
    \let b3 = \Badge(role: Role.Caption, score: 250px);
    "#;

    let doc = parse(src).expect("Failed to parse match test");
    let _ = compile_to_graph(&doc).expect("Failed to compile match test");
    let layout = directedtype::evaluate_document_with_window(&doc, 800.0, 600.0)
        .expect("Failed to evaluate");

    // b1 is NodeId(0) (its inner Rect is NodeId(1))
    // b2 is NodeId(2) (its inner Rect is NodeId(3))
    // b3 is NodeId(4) (its inner Rect is NodeId(5))
    // b1: H1 -> 96 + 300 = 396, score 50px -> 10px
    assert_eq!(layout.get_node(NodeId(1)).unwrap().rect.width, 396.0);
    assert_eq!(layout.get_node(NodeId(1)).unwrap().rect.height, 10.0);
    // b2: H3 -> 48 + 400 = 448, score 150px -> 20px
    assert_eq!(layout.get_node(NodeId(3)).unwrap().rect.width, 448.0);
    assert_eq!(layout.get_node(NodeId(3)).unwrap().rect.height, 20.0);
    // b3: Caption -> 16 + 500 = 516, score 250px -> 30px
    assert_eq!(layout.get_node(NodeId(5)).unwrap().rect.width, 516.0);
    assert_eq!(layout.get_node(NodeId(5)).unwrap().rect.height, 30.0);
}

#[test]
fn test_match_compile_errors() {
    for (bad_src, expected_err) in [
        // 1. Non-exhaustive enum match (missing variant)
        (
            r#"
            \Enum ColorMode { Light, Dark, System }
            \let m = ColorMode.Light;
            \let w = match m {
                Light => 10px,
                Dark => 20px,
            };
            \Rect(x: 0, y: 0, width: w, height: 10px, color: #000)
            "#,
            "Non-exhaustive 'match' on enum 'ColorMode': missing variant(s) System",
        ),
        // 2. Unknown enum variant in match pattern
        (
            r#"
            \Enum ColorMode { Light, Dark }
            \let m = ColorMode.Light;
            \let w = match m {
                Light => 10px,
                Neon => 20px,
                _ => 30px,
            };
            \Rect(x: 0, y: 0, width: w, height: 10px, color: #000)
            "#,
            "Unknown variant 'Neon' on enum 'ColorMode'",
        ),
        // 3. Duplicate enum variant across arms
        (
            r#"
            \Enum ColorMode { Light, Dark }
            \let m = ColorMode.Light;
            \let w = match m {
                Light => 10px,
                Light | Dark => 20px,
            };
            \Rect(x: 0, y: 0, width: w, height: 10px, color: #000)
            "#,
            "Duplicate enum variant 'ColorMode.Light' in match expression",
        ),
        // 4. Unreachable arm after `_`
        (
            r#"
            \Enum ColorMode { Light, Dark }
            \let m = ColorMode.Light;
            \let w = match m {
                _ => 10px,
                Light => 20px,
            };
            \Rect(x: 0, y: 0, width: w, height: 10px, color: #000)
            "#,
            "Unreachable match arm after wildcard '_'",
        ),
        // 5. Missing `_` wildcard arm in boolean match
        (
            r#"
            \let x = 50px;
            \let w = match {
                x < 100px => 10px,
                x < 200px => 20px,
            };
            \Rect(x: 0, y: 0, width: w, height: 10px, color: #000)
            "#,
            "Boolean 'match' expression must end with a wildcard '_ => ...' catch-all arm",
        ),
        // 6. Non-boolean condition in boolean match
        (
            r#"
            \let x = 50px;
            \let w = match {
                x + 10px => 10px,
                _ => 20px,
            };
            \Rect(x: 0, y: 0, width: w, height: 10px, color: #000)
            "#,
            "Type mismatch: expected 'Boolean', found 'Distance'",
        ),
        // 7. Type mismatch across match arm bodies
        (
            r#"
            \let x = 50px;
            \let w = match {
                x < 100px => 10px,
                _ => #ff0000,
            };
            \Rect(x: 0, y: 0, width: w, height: 10px, color: #000)
            "#,
            "Type mismatch: expected 'Distance', found 'Color'",
        ),
    ] {
        let doc = parse(bad_src).expect("Should parse");
        let err = compile_to_graph(&doc).expect_err(expected_err);
        assert!(
            err.to_string().contains(expected_err),
            "Expected compile error containing '{}', got: {}",
            expected_err,
            err
        );
    }
}

#[test]
fn test_no_truthy_coercion_on_primitives_and_shorthand_for_handlers_timers_siblings() {
    // 1. Primitive, String, Color, Enum, and Node values are rejected in boolean contexts and \assert
    for (bad_src, expected_err) in [
        (
            r#"
            \let w = 1 ? 10px : 20px;
            \Rect(x: 0, y: 0, width: w, height: 10px, color: #000)
            "#,
            "Type mismatch: expected 'Boolean', found 'Integer'",
        ),
        (
            r#"
            \let w = "nonempty" ? 10px : 20px;
            \Rect(x: 0, y: 0, width: w, height: 10px, color: #000)
            "#,
            "Type mismatch: expected 'Boolean', found 'String'",
        ),
        (
            r#"
            \let b = !0;
            \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
            "#,
            "Type mismatch: expected 'Boolean or Timer', found 'Integer'",
        ),
        (
            r#"
            \let b = true && 10px;
            \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
            "#,
            "Type mismatch: expected 'Boolean', found 'Distance'",
        ),
        (
            r#"
            \Box(x: 0, y: 0, width: 10px, height: 10px) {
                \assert 42 as "should reject integer condition";
                \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
            }
            "#,
            "Type mismatch: expected 'Boolean', found 'Integer'",
        ),
        (
            r#"
            \Component BoxWithBadAssert(w: Distance = 10px) {
                \assert w as "should reject distance condition";
                \Rect(x: 0, y: 0, width: w, height: 10px, color: #000)
            }
            \BoxWithBadAssert()
            "#,
            "Type mismatch: expected 'Boolean', found 'Distance'",
        ),
    ] {
        let doc = parse(bad_src).expect("Should parse");
        let err = compile_to_graph(&doc).expect_err(expected_err);
        assert!(
            err.to_string().contains(expected_err),
            "Expected compile error containing '{}', got: {}",
            expected_err,
            err
        );
    }

    // 2. Shorthand truthiness checks work for Handler, Timer, and prev/next
    let valid_src = r#"
    \Component ActionItem(
        x: Distance = parent.left,
        y: Distance = parent.top,
        disabled: Boolean = false,
        clickable: Boolean = false,
        on_click: Handler = click,
        width: Distance = (!disabled && (clickable || on_click)) ? 120px : (!on_click ? 60px : 80px),
        height: Distance = 30px
    ) {
        \let has_handler: Boolean = on_click ? true : false;
        \Rect(x: x, y: y, width: width, height: height, color: has_handler ? #2563eb : #64748b)
    }

    \Component Row(x: Distance = 0px, y: Distance = 0px) {
        \Children(
            x: prev ? prev.right + 10px : x,
            y: y
        )
    }

    \Component HostApp() {
        \let t = \Timer(duration: 2s);
        \Row(x: 5px, y: t ? 10px : 0px) {
            \ActionItem()
            \ActionItem(clickable: true)
            \ActionItem(on_click: handle_click)
        }
    }
    \HostApp()
    "#;
    let doc = parse(valid_src).expect("Should parse valid shorthand truthiness document");
    let compiled = directedtype::compiler::compile_document(&doc)
        .expect("Should compile shorthand truthiness for Handler, Timer, and prev");
    let rects: Vec<_> = compiled
        .layout()
        .nodes
        .iter()
        .filter(|n| n.name == "Rect")
        .collect();
    assert_eq!(rects.len(), 3);
    assert_eq!(rects[0].rect.width, 60.0);
    assert_eq!(rects[1].rect.width, 120.0);
    assert_eq!(rects[2].rect.width, 120.0);
    assert_eq!(rects[0].rect.x, 5.0);
    assert_eq!(rects[1].rect.x, 75.0);
    assert_eq!(rects[2].rect.x, 205.0);
}

#[test]
fn test_compile_time_guard_checks_for_timers_and_siblings() {
    for (bad_src, expected_err) in [
        (
            r#"
            \let t = \Timer(duration: 2s);
            \let w = t.elapsed * 100px;
            \Rect(x: 0px, y: 0px, width: w, height: 20px, color: #000000)
            "#,
            "Cannot access property 'elapsed' on unguarded 'Timer'; guard with 'timer ? ... : ...'",
        ),
        (
            r#"
            \Component AnimBox() {
                \state anim: Timer = unset;
                \let w = anim.elapsed * 100px;
                \Rect(x: 0px, y: 0px, width: w, height: 20px, color: #000000)
            }
            \AnimBox()
            "#,
            "Cannot access property 'elapsed' on unguarded 'Timer'; guard with 'timer ? ... : ...'",
        ),
        (
            r#"
            \Component ClockBox() {
                \state clock: IndefiniteTimer = unset;
                \let f = clock.frames;
                \Rect(x: 0px, y: 0px, width: 20px, height: 20px, color: #000000, z: f)
            }
            \ClockBox()
            "#,
            "Cannot access property 'frames' on unguarded 'IndefiniteTimer'; guard with 'timer ? ... : ...'",
        ),
        (
            r#"
            \let t = \Timer(duration: 2s);
            \let bad = !t ? t.elapsed : 0.0;
            \Rect(x: 0px, y: 0px, width: 20px, height: 20px, color: #000000, opacity: bad)
            "#,
            "Cannot access property 'elapsed' on unguarded 'Timer'; guard with 'timer ? ... : ...'",
        ),
        (
            r#"
            \let t = \Timer(duration: 2s);
            \let bad = (t == unset) ? t.elapsed : 0.0;
            \Rect(x: 0px, y: 0px, width: 20px, height: 20px, color: #000000, opacity: bad)
            "#,
            "Cannot access property 'elapsed' on unguarded 'Timer'; guard with 'timer ? ... : ...'",
        ),
        (
            r#"
            \Component BadStack() {
                \Children(y: prev.bottom)
            }
            \Rect(x: 0px, y: 0px, width: 10px, height: 10px, color: #000000)
            "#,
            "Cannot access 'prev' without a guard in '\\Children'; guard with 'prev ? ... : ...'",
        ),
        (
            r#"
            \Component BadNextRow() {
                \Children(width: next.width)
            }
            \Rect(x: 0px, y: 0px, width: 10px, height: 10px, color: #000000)
            "#,
            "Cannot access 'next' without a guard in '\\Children'; guard with 'next ? ... : ...'",
        ),
        (
            r#"
            \Component BadNegStack() {
                \Children(y: !prev ? prev.bottom : 0px)
            }
            \BadNegStack()
            "#,
            "Cannot access 'prev' without a guard in '\\Children'; guard with 'prev ? ... : ...'",
        ),
        (
            r#"
            \Rect(x: prev.right, y: 0px, width: 10px, height: 10px, color: #000000)
            "#,
            "Cannot access 'prev' without a guard; no previous sibling exists (guard with 'prev ? ... : ...')",
        ),
    ] {
        let doc = parse(bad_src).expect("Should parse");
        let err = compile_to_graph(&doc).expect_err(expected_err);
        assert!(
            err.to_string().contains(expected_err),
            "Expected compile error containing '{}', got: {}",
            expected_err,
            err
        );
    }

    // Valid guarded forms for Timer, IndefiniteTimer, and prev/next
    let valid_src = r#"
    \let t = \Timer(duration: 2s);
    \let clock = \IndefiniteTimer();
    \let a = t ? t.elapsed : 0.0;
    \let b = !t ? 0.0 : t.elapsed;
    \let c = (t != unset) ? t.elapsed : 0.0;
    \let d = (t == unset) ? 0.0 : t.elapsed;
    \let e = (t && t.elapsed > 0.1) ? t.elapsed : 0.0;
    \let f = (!t || t.elapsed < 0.1) ? 0.0 : t.elapsed;
    \let g = match {
        t => t.elapsed,
        _ => 0.0,
    };
    \let h = match {
        !t => 0.0,
        _ => t.elapsed,
    };
    \let frames = clock.frames;

    \Component GuardedStack(x: Distance = 0px, y: Distance = 0px) {
        \Children(
            x: match {
                !prev => x,
                _ => prev.right,
            },
            y: (prev != unset) ? prev.bottom : y
        )
    }

    \GuardedStack() {
        \Rect(width: 20px, height: 10px, color: #000000, opacity: a + b + c + d + e + f + g + h, z: frames)
        \Rect(width: 20px, height: 10px, color: #000000)
    }
    "#;
    let doc = parse(valid_src).expect("Should parse valid guarded timers and siblings");
    directedtype::compiler::compile_document(&doc)
        .expect("Should compile valid guarded timers and siblings");
}

#[test]
fn test_physical_print_units_and_72_dpi() {
    use directedtype::compiler::CompiledDocument;
    use directedtype::compiler::module::FsResolver;
    use std::path::Path;

    let src = r#"
    \let r_in = \Rect(x: 0pt, y: 0pt, width: 1in, height: 1pc, color: #000000);
    \let r_mm = \Rect(x: 0pt, y: 0pt, width: 25.4mm, height: 2.54cm, color: #000000);
    \let conv = (8.5in).to_pt() + (12pt).to_pc() + (72pt).to_in() + (25.4mm).to_cm();
    \Rect(x: 0pt, y: 0pt, width: conv * 1px, height: 72pt, color: #112233)
    "#;
    let doc = parse(src).expect("Physical print units should parse");

    // 72.0 DPI (PDF / print native): 1in == 72.0, 1pc == 12.0, 25.4mm == 72.0, 2.54cm == 72.0
    let compiled_72 = CompiledDocument::compile_with_resolver_and_dpi(
        &doc,
        612.0,
        792.0,
        72.0,
        Path::new("."),
        &FsResolver,
    )
    .expect("72 DPI compilation should succeed");

    let rects_72: Vec<_> = compiled_72
        .layout()
        .nodes
        .iter()
        .filter(|n| n.name == "Rect")
        .collect();
    assert_eq!(rects_72.len(), 3);
    assert!((rects_72[0].rect.width - 72.0).abs() < 1e-6);
    assert!((rects_72[0].rect.height - 12.0).abs() < 1e-6);
    assert!((rects_72[1].rect.width - 72.0).abs() < 1e-6);
    assert!((rects_72[1].rect.height - 72.0).abs() < 1e-6);
    // 8.5in -> 612pt, 12pt -> 1pc, 72pt -> 1in, 25.4mm -> 2.54cm => 612 + 1 + 1 + 2.54 = 616.54
    assert!((rects_72[2].rect.width - 616.54).abs() < 1e-4);
    assert!((rects_72[2].rect.height - 72.0).abs() < 1e-6);

    // 96.0 DPI (Screen viewer): 1in == 96.0, 72pt == 96.0, while to_pt()/to_in()/to_cm()/to_pc() invariants hold
    let compiled_96 = CompiledDocument::compile_with_resolver_and_dpi(
        &doc,
        800.0,
        600.0,
        96.0,
        Path::new("."),
        &FsResolver,
    )
    .expect("96 DPI compilation should succeed");
    let rects_96: Vec<_> = compiled_96
        .layout()
        .nodes
        .iter()
        .filter(|n| n.name == "Rect")
        .collect();
    assert!((rects_96[0].rect.width - 96.0).abs() < 1e-6);
    assert!((rects_96[0].rect.height - 16.0).abs() < 1e-6);
    assert!((rects_96[1].rect.width - 96.0).abs() < 1e-6);
    assert!((rects_96[1].rect.height - 96.0).abs() < 1e-6);
    assert!((rects_96[2].rect.width - 616.54).abs() < 1e-4);
    assert!((rects_96[2].rect.height - 96.0).abs() < 1e-6);
}

#[test]
fn test_font_small_caps_inheritance_override_and_stdlib_span() {
    let src = r#"
    \use std:text/SmallCaps
    \use std:text/Italic

    \Span NormalCaps(env font: Font) {
        \env font = \Font(font: parent.font, small_caps: false);
        \Children
    }

    \let f_norm = \Font(family: "Arial", size: 16px);
    \let f_sc = \Font(font: f_norm, small_caps: true);

    \let t_span = \Text(x: 0, y: 0, font: f_norm) { \let sc = \SmallCaps{Hello} }
    \let t_direct = \Text(x: 0, y: 40px, font: f_sc) { Hello }
    \let t_allcaps = \Text(x: 0, y: 80px, font: f_norm) { HELLO }
    \let t_normal = \Text(x: 0, y: 120px, font: f_norm) { Hello }
    \let t_nested = \Text(x: 0, y: 160px, font: f_norm) { \SmallCaps{Hello \let it = \Italic{world}} }
    \let t_override = \Text(x: 0, y: 200px, font: f_sc) { Hello \NormalCaps{world} }
    \let t_full_sc = \Text(x: 0, y: 240px, font: f_sc) { Hello world }
    \let t_manual_mix = \Text(x: 0, y: 280px, font: f_norm) { \SmallCaps{Hello} world }
    "#;

    let doc = parse(src).expect("small_caps test doc should parse");
    let layout = directedtype::compiler::evaluate_document_with_base_dir(&doc, std::path::Path::new("."))
        .expect("small_caps test doc should compile");

    let text_width_by_content = |needle: &str| -> f64 {
        layout
            .nodes
            .iter()
            .find(|n| n.name == "Text" && n.text_content.as_deref() == Some(needle))
            .map(|n| n.rect.width)
            .unwrap_or_else(|| panic!("Missing Text node with content {:?}", needle))
    };

    let sc_span_node = layout
        .nodes
        .iter()
        .find(|n| n.name == "SmallCaps")
        .expect("SmallCaps span node");
    let sc_span_w = sc_span_node.rect.width;
    let w_allcaps = text_width_by_content("HELLO");
    let w_norm_hello = layout
        .nodes
        .iter()
        .filter(|n| n.name == "Text" && n.text_content.as_deref() == Some("Hello"))
        .map(|n| (n.rect.y, n.rect.width))
        .collect::<Vec<_>>();
    assert_eq!(w_norm_hello.len(), 3, "Expected t_span, t_direct, t_normal");
    let w_direct_sc = layout
        .nodes
        .iter()
        .find(|n| n.name == "Text" && n.text_content.as_deref() == Some("Hello") && (n.rect.y - 40.0).abs() < 20.0)
        .expect("t_direct")
        .rect
        .width;
    let w_plain_hello = layout
        .nodes
        .iter()
        .find(|n| n.name == "Text" && n.text_content.as_deref() == Some("Hello") && (n.rect.y - 120.0).abs() < 20.0)
        .expect("t_normal")
        .rect
        .width;

    assert!(sc_span_w > 0.0, "SmallCaps span width must be positive");
    assert!(
        sc_span_w < w_allcaps,
        "SmallCaps('Hello') ({}) should be narrower than all-caps 'HELLO' ({})",
        sc_span_w,
        w_allcaps
    );
    assert!(
        (sc_span_w - w_plain_hello).abs() > 0.1,
        "SmallCaps('Hello') ({}) should differ from normal 'Hello' ({})",
        sc_span_w,
        w_plain_hello
    );
    assert!(
        (sc_span_w - w_direct_sc).abs() < 1e-3,
        "Span SmallCaps ({}) and Font(small_caps: true) ({}) should match",
        sc_span_w,
        w_direct_sc
    );

    // Derived font inheritance across nested \SmallCaps { ... \Italic { ... } }
    let italic_node = layout
        .nodes
        .iter()
        .find(|n| n.name == "Italic")
        .expect("Italic span node inside SmallCaps");
    let italic_font_id = italic_node
        .font
        .or_else(|| italic_node.properties.get("font").and_then(|v| v.as_node()))
        .expect("Italic span font node");
    let italic_font = &layout.nodes[italic_font_id.0];
    assert_eq!(
        italic_font.properties.get("italic").and_then(|v| v.as_bool()),
        Some(true)
    );
    assert_eq!(
        italic_font.properties.get("small_caps").and_then(|v| v.as_bool()),
        Some(true),
        "Italic derived font inside SmallCaps must inherit small_caps: true"
    );

    // Explicit small_caps: false override inside a small_caps: true Text
    let w_override = layout
        .nodes
        .iter()
        .find(|n| n.name == "Text" && n.text_content.as_deref() == Some("Hello world") && (n.rect.y - 200.0).abs() < 20.0)
        .expect("t_override")
        .rect
        .width;
    let w_full_sc = layout
        .nodes
        .iter()
        .find(|n| n.name == "Text" && n.text_content.as_deref() == Some("Hello world") && (n.rect.y - 240.0).abs() < 20.0)
        .expect("t_full_sc")
        .rect
        .width;
    let w_manual_mix = layout
        .nodes
        .iter()
        .find(|n| n.name == "Text" && n.text_content.as_deref() == Some("Hello world") && (n.rect.y - 280.0).abs() < 20.0)
        .expect("t_manual_mix")
        .rect
        .width;
    assert!(
        (w_override - w_manual_mix).abs() < 1e-3,
        "Overriding small_caps: false on 'world' ({}) should match manual mix ({})",
        w_override,
        w_manual_mix
    );
    assert!(
        (w_override - w_full_sc).abs() > 0.1,
        "Overridden 'Hello world' ({}) should differ from full small-caps 'Hello world' ({})",
        w_override,
        w_full_sc
    );

    // Type error on non-boolean small_caps
    let bad_type_doc = parse(r#"\let f = \Font(size: 16px, small_caps: "yes"); \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000000)"#).unwrap();
    assert!(
        directedtype::compiler::compile_document(&bad_type_doc).is_err(),
        "Expected type error when passing non-Boolean small_caps to Font"
    );

    // Reject small_caps directly on Text
    let bad_port_doc = parse(r#"\Text(x: 0, y: 0, small_caps: true) { Hello }"#).unwrap();
    assert!(
        directedtype::compiler::compile_document(&bad_port_doc).is_err(),
        "Expected compile error when passing small_caps directly to Text"
    );
}

#[test]
fn test_timer_on_mount_false_declarative_scroll_trigger() {
    let src = r#"
    \Window(min_width: 400px, min_height: 400px)

    \let past_header = window.scroll_y > 380px;
    \let slide_in  = past_header  ? \Timer(duration: 200ms, on_mount: false) : unset;
    \let slide_out = !past_header ? \Timer(duration: 200ms, on_mount: false) : unset;

    \let p = past_header
        ? (slide_in  ? slide_in.elapsed        : 1.0)
        : (slide_out ? 1.0 - slide_out.elapsed : 0.0);

    \Rect(
        id: "sticky_bar",
        x: 0px,
        y: -52px + p * 52px,
        width: window.width,
        height: 52px,
        color: #ffffff
    )
    "#;

    let doc = parse(src).expect("parse ok");
    let mut compiled =
        directedtype::compiler::compile_document(&doc).expect("compile on_mount: false ok");

    let bar_y = |c: &directedtype::compiler::CompiledDocument| {
        c.layout()
            .nodes
            .iter()
            .find(|n| {
                n.properties.get("id")
                    == Some(&directedtype::compiler::Value::String(
                        "sticky_bar".to_string(),
                    ))
            })
            .unwrap()
            .rect
            .y
    };

    // 1. On mount (scroll_y = 0): neither timer runs (no initial flash!), bar rests hidden at -52px
    assert!(!compiled.has_active_timers());
    assert!((bar_y(&compiled) - (-52.0)).abs() < 1e-6);

    // 2. Scroll within 0..380px: past_header stays false -> no timer triggered
    compiled.set_window_scroll(0.0, 200.0).expect("scroll 200");
    assert!(!compiled.has_active_timers());
    assert!((bar_y(&compiled) - (-52.0)).abs() < 1e-6);

    // 3. Cross threshold (400px): slide_in starts and animates -52 -> 0 over 200ms
    compiled.set_window_scroll(0.0, 400.0).expect("scroll 400");
    assert!(compiled.has_active_timers());
    assert!((bar_y(&compiled) - (-52.0)).abs() < 1e-6);

    compiled.advance_timers(100_000).expect("tick 100ms");
    assert!(compiled.has_active_timers());
    assert!((bar_y(&compiled) - (-26.0)).abs() < 1e-4);

    compiled.advance_timers(100_000).expect("tick 200ms");
    assert!(!compiled.has_active_timers());
    assert!(bar_y(&compiled).abs() < 1e-6);

    // 4. Keep scrolling past threshold (550px): past_header stays true -> slide_in does NOT restart
    compiled.set_window_scroll(0.0, 550.0).expect("scroll 550");
    assert!(!compiled.has_active_timers());
    assert!(bar_y(&compiled).abs() < 1e-6);

    // 5. Scroll back above threshold (250px): slide_out starts and animates 0 -> -52 over 200ms
    compiled.set_window_scroll(0.0, 250.0).expect("scroll 250");
    assert!(compiled.has_active_timers());
    assert!(bar_y(&compiled).abs() < 1e-6);

    compiled.advance_timers(100_000).expect("tick out 100ms");
    assert!(compiled.has_active_timers());
    assert!((bar_y(&compiled) - (-26.0)).abs() < 1e-4);

    compiled.advance_timers(100_000).expect("tick out 200ms");
    assert!(!compiled.has_active_timers());
    assert!((bar_y(&compiled) - (-52.0)).abs() < 1e-6);

    // 6. Typechecking rejects non-Boolean on_mount
    let bad_doc = parse(
        r#"\let t = \Timer(duration: 200ms, on_mount: 1); \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)"#,
    )
    .unwrap();
    assert!(
        directedtype::compiler::compile_document(&bad_doc).is_err(),
        "Expected type error for non-Boolean on_mount on Timer"
    );
}

#[test]
fn test_deep_multilevel_children_forwarding_across_custom_components() {
    // 4 levels of custom component nesting before reaching `\Children`:
    // Shell -> Level1 -> Level2 -> Level3 -> \Children,
    // verifying accumulated coordinates, caller `\let` bindings, and `\env` propagation.
    let src = r#"
        \Component Level3(x: Distance, y: Distance) {
            \alias width = max(children.width);
            \alias height = sum(children.height);
            \Children(x: x + 4px, y: prev ? prev.bottom + 6px : y + 3px)
        }

        \Component Level2(x: Distance, y: Distance) {
            \alias width = only(children.width) + 10px;
            \alias height = only(children.height) + 10px;
            \Children(x: x + 5px, y: y + 5px)
        }

        \Component Level1(x: Distance, y: Distance) {
            \alias width = only(children.width);
            \alias height = only(children.height);
            \Children(x: x + 10px, y: y + 20px)
        }

        \Component Shell(x: Distance, y: Distance) {
            \alias width = inner.width;
            \alias height = inner.height;
            \let inner = \Level1(x: x, y: y) {
                \Level2 {
                    \Level3 {
                        \Children
                    }
                }
            }
        }

        \let caller_w = 120px;
        \env accent = #ef4444;

        \Shell(x: 10px, y: 10px) {
            \Rect(width: caller_w, height: 25px, color: env.accent)
            \Rect(width: 80px, height: 35px, color: #2563eb)
        }
    "#;

    let doc = parse(src).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("eval ok");

    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2, "both consumer children must be forwarded through 4 levels");

    // Accumulated x offset: Shell(10) + Level1(+10) + Level2(+5) + Level3(+4) = 29
    // Accumulated y offset: Shell(10) + Level1(+20) + Level2(+5) + Level3(+3) = 38
    assert_eq!(rects[0].rect.x, 29.0);
    assert_eq!(rects[0].rect.y, 38.0);
    assert_eq!(rects[0].rect.width, 120.0);
    assert_eq!(rects[0].rect.height, 25.0);

    // Second child stacked by Level3 with gap 6: 38 + 25 + 6 = 69
    assert_eq!(rects[1].rect.x, 29.0);
    assert_eq!(rects[1].rect.y, 69.0);
    assert_eq!(rects[1].rect.width, 80.0);
    assert_eq!(rects[1].rect.height, 35.0);
}

#[test]
fn test_nested_forwarding_wrappers_preserve_lexical_children_scope() {
    // Outer forwards its children into `Inner { \Mid { \Children } }`,
    // while `Inner` itself forwards its children 3 levels deep (`WrapA { \WrapB { \Children } }`).
    // Verifies each `\Children` resolves strictly to its own lexically enclosing component
    // with no cross-scope leakage or infinite recursion.
    let src = r#"
        \Component WrapB(x: Distance, y: Distance) {
            \alias width = max(children.width);
            \alias height = sum(children.height);
            \Children(x: x + 2px, y: y + 3px)
        }

        \Component WrapA(x: Distance, y: Distance) {
            \alias width = only(children.width);
            \alias height = only(children.height);
            \Children(x: x + 4px, y: y + 5px)
        }

        \Component Inner(x: Distance, y: Distance) {
            \alias width = a.width;
            \alias height = a.height;
            \let a = \WrapA(x: x, y: y) {
                \WrapB {
                    \Children
                }
            }
        }

        \Component Mid(x: Distance, y: Distance) {
            \assert children.len == 2 as "Mid must receive Outer's 2 consumer children";
            \alias width = max(children.width);
            \alias height = sum(children.height);
            \Children(x: x + 10px, y: prev ? prev.bottom + 8px : y + 10px)
        }

        \Component Outer(x: Distance, y: Distance) {
            \alias width = i.width;
            \alias height = i.height;
            \let i = \Inner(x: x, y: y) {
                \Mid {
                    \Children
                }
            }
        }

        \Outer(x: 0, y: 0) {
            \Rect(width: 50px, height: 20px, color: #16a34a)
            \Rect(width: 70px, height: 30px, color: #9333ea)
        }
    "#;

    let doc = parse(src).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("eval ok");

    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);

    // x: Outer(0) + WrapA(+4) + WrapB(+2) + Mid(+10) = 16
    // y: Outer(0) + WrapA(+5) + WrapB(+3) + Mid(+10) = 18
    assert_eq!(rects[0].rect.x, 16.0);
    assert_eq!(rects[0].rect.y, 18.0);
    assert_eq!(rects[0].rect.width, 50.0);
    assert_eq!(rects[0].rect.height, 20.0);

    // Second child stacked in Mid with gap 8: 18 + 20 + 8 = 46
    assert_eq!(rects[1].rect.x, 16.0);
    assert_eq!(rects[1].rect.y, 46.0);
    assert_eq!(rects[1].rect.width, 70.0);
    assert_eq!(rects[1].rect.height, 30.0);
}

#[test]
fn test_multilevel_children_forwarding_through_structural_match() {
    // Structural `\match` nested inside a wrapper component forwarding `\Children`
    // into distinct inner layout wrappers depending on a parameter.
    let src = r#"
        \Component SlotHost(x: Distance, y: Distance, dx: Distance) {
            \alias width = max(children.width);
            \alias height = sum(children.height);
            \Children(x: x + dx, y: prev ? prev.bottom + 5px : y)
        }

        \Component Wrapper(x: Distance, y: Distance) {
            \alias width = only(children.width);
            \alias height = only(children.height);
            \Children(x: x + 10px, y: y + 10px)
        }

        \Component SwitchBox(x: Distance, y: Distance, shifted: Boolean) {
            \alias width = w.width;
            \alias height = w.height;
            \let w = \Wrapper(x: x, y: y) {
                \match shifted {
                    true => \SlotHost(dx: 30px) { \Children },
                    false => \SlotHost(dx: 5px) { \Children },
                }
            }
        }

        \SwitchBox(x: 0, y: 0, shifted: true) {
            \Rect(width: 40px, height: 15px, color: #3b82f6)
        }
        \SwitchBox(x: 0, y: 100px, shifted: false) {
            \Rect(width: 40px, height: 15px, color: #10b981)
        }
    "#;

    let doc = parse(src).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("eval ok");

    let active_rects: Vec<_> = layout
        .nodes
        .iter()
        .filter(|n| n.active && n.name == "Rect")
        .collect();
    assert_eq!(active_rects.len(), 2);

    // First SwitchBox (shifted=true): Wrapper(+10) + SlotHost(+30) = 40
    assert_eq!(active_rects[0].rect.x, 40.0);
    assert_eq!(active_rects[0].rect.y, 10.0);

    // Second SwitchBox (shifted=false): Wrapper(+10) + SlotHost(+5) = 15
    assert_eq!(active_rects[1].rect.x, 15.0);
    assert_eq!(active_rects[1].rect.y, 110.0);
}

#[test]
fn test_multilevel_children_forwarding_through_nested_spans() {
    // Multi-level `\Children` forwarding from a block wrapper through an intermediate block
    // component, into `\Text`, and through two nested `\Span`s before reaching `\Children`.
    let src = r#"
        \env font = \Font(family: "Arial", size: 12px, color: #111111);

        \Span BoldSpan(env font: Font) {
            \env font = \Font(font: parent.font, weight: 700);
            \Children
        }

        \Span ItalicSpan(env font: Font) {
            \env font = \Font(font: parent.font, italic: true);
            \Children
        }

        \Component Frame(x: Distance, y: Distance) {
            \alias width = only(children.width);
            \alias height = only(children.height);
            \Children(x: x + 8px, y: y + 4px)
        }

        \Component Callout(x: Distance, y: Distance, env font: Font) {
            \alias width = f.width;
            \alias height = f.height;
            \let f = \Frame(x: x, y: y) {
                \Text {
                    Note: \BoldSpan { \ItalicSpan { \Children } }!
                }
            }
        }

        \Callout(x: 10px, y: 20px) {
            Deeply Forwarded
        }
    "#;

    let doc = parse(src).expect("parse ok");
    let layout = directedtype::evaluate_document(&doc).expect("eval ok");

    let text_node = layout
        .nodes
        .iter()
        .find(|n| n.name == "Text")
        .expect("Text node found");
    assert_eq!(text_node.rect.x, 18.0);
    assert_eq!(text_node.rect.y, 24.0);
    let content = text_node.text_content.as_deref().unwrap_or("");
    assert!(
        content.contains("Note:") && content.contains("Deeply Forwarded") && content.contains("!"),
        "expected full forwarded inline text, got {:?}",
        content
    );
    assert!(
        text_node.rect.width > 100.0,
        "expected non-empty shaped text width, got {}",
        text_node.rect.width
    );
}







