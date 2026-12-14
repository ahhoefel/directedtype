use directedtype::compiler::compiled::CompiledDocument;
use directedtype::compiler::error::CompileError;
use directedtype::component::ComponentRegistry;
use directedtype::parse;
use std::path::Path;

#[test]
fn test_hcenter_fluid_in_window() {
    let input = r#"
    \use std:layout/HCenter

    \HCenter {
        \Rect(width: 400px, height: 100px, color: #3b82f6)
    }
    "#;

    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled = CompiledDocument::compile_with_registry(
        &doc,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok");

    let rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .expect("rect found");

    // Centered in 800 width: x = (800 - 400) / 2 = 200
    assert_eq!(rect.rect.x, 200.0);
    // Fixed to top: y = 0
    assert_eq!(rect.rect.y, 0.0);
    assert_eq!(rect.rect.width, 400.0);
    assert_eq!(rect.rect.height, 100.0);
}

#[test]
fn test_hcenter_explicit_parameters() {
    let input = r#"
    \use std:layout/HCenter

    \HCenter(width: 500px, x: 50px, y: 30px) {
        \Rect(width: 300px, height: 80px, color: #3b82f6)
    }
    "#;

    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled = CompiledDocument::compile_with_registry(
        &doc,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok");

    let rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .expect("rect found");

    // Centered in 500 width at x=50: 50 + (500 - 300) / 2 = 150
    assert_eq!(rect.rect.x, 150.0);
    assert_eq!(rect.rect.y, 30.0);
}

#[test]
fn test_hcenter_assertion_rejects_multiple_children() {
    let input = r#"
    \use std:layout/HCenter

    \HCenter {
        \Rect(width: 100px, height: 50px, color: #ff0000)
        \Rect(width: 100px, height: 50px, color: #00ff00)
    }
    "#;

    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let result = CompiledDocument::compile_with_registry(
        &doc,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    );

    match result {
        Err(CompileError::AssertionFailed { message, .. }) => {
            assert_eq!(message, "Should have only one child.");
        }
        other => panic!("expected CompileError::AssertionFailed, got {:?}", other),
    }
}

#[test]
fn test_vcenter_fluid_in_window() {
    let input = r#"
    \use std:layout/VCenter

    \VCenter {
        \Rect(width: 200px, height: 100px, color: #10b981)
    }
    "#;

    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled = CompiledDocument::compile_with_registry(
        &doc,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok");

    let rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .expect("rect found");

    // Centered vertically in 600 height: y = (600 - 100) / 2 = 250
    assert_eq!(rect.rect.y, 250.0);
    // Fixed to left: x = 0
    assert_eq!(rect.rect.x, 0.0);
    assert_eq!(rect.rect.width, 200.0);
    assert_eq!(rect.rect.height, 100.0);
}

#[test]
fn test_vcenter_explicit_parameters() {
    let input = r#"
    \use std:layout/VCenter

    \VCenter(height: 400px, x: 40px, y: 50px) {
        \Rect(width: 150px, height: 100px, color: #10b981)
    }
    "#;

    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled = CompiledDocument::compile_with_registry(
        &doc,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok");

    let rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .expect("rect found");

    // Centered vertically in 400 height at y=50: 50 + (400 - 100) / 2 = 200
    assert_eq!(rect.rect.y, 200.0);
    assert_eq!(rect.rect.x, 40.0);
}

#[test]
fn test_vcenter_assertion_rejects_multiple_children() {
    let input = r#"
    \use std:layout/VCenter

    \VCenter {
        \Rect(width: 100px, height: 50px, color: #ff0000)
        \Rect(width: 100px, height: 50px, color: #00ff00)
    }
    "#;

    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let result = CompiledDocument::compile_with_registry(
        &doc,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    );

    match result {
        Err(CompileError::AssertionFailed { message, .. }) => {
            assert_eq!(message, "Should have only one child.");
        }
        other => panic!("expected CompileError::AssertionFailed, got {:?}", other),
    }
}

#[test]
fn test_vcenter_assertion_rejects_zero_children() {
    let input = r#"
    \use std:layout/VCenter

    \VCenter {}
    "#;

    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let result = CompiledDocument::compile_with_registry(
        &doc,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    );

    match result {
        Err(CompileError::AssertionFailed { message, .. }) => {
            assert_eq!(message, "Should have only one child.");
        }
        other => panic!("expected CompileError::AssertionFailed, got {:?}", other),
    }
}

#[test]
fn test_nesting_vcenter_and_hcenter() {
    let input_v_then_h = r#"
    \use std:layout/VCenter
    \use std:layout/HCenter

    \VCenter(width: window.width) {
        \HCenter {
            \Rect(width: 300px, height: 200px, color: #a855f7)
        }
    }
    "#;

    let doc = parse(input_v_then_h).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled = CompiledDocument::compile_with_registry(
        &doc,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok for VCenter(width) { HCenter }");

    let rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .expect("rect found");

    // Centered both horizontally and vertically in 800x600:
    // x = (800 - 300) / 2 = 250
    // y = (600 - 200) / 2 = 200
    assert_eq!(rect.rect.x, 250.0);
    assert_eq!(rect.rect.y, 200.0);
    assert_eq!(rect.rect.width, 300.0);
    assert_eq!(rect.rect.height, 200.0);

    let input_h_then_v = r#"
    \use std:layout/HCenter
    \use std:layout/VCenter

    \HCenter(height: window.height) {
        \VCenter {
            \Rect(width: 300px, height: 200px, color: #a855f7)
        }
    }
    "#;

    let doc2 = parse(input_h_then_v).expect("parse ok");
    let compiled2 = CompiledDocument::compile_with_registry(
        &doc2,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok for HCenter(height) { VCenter }");

    let rect2 = compiled2
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .expect("rect found");

    assert_eq!(rect2.rect.x, 250.0);
    assert_eq!(rect2.rect.y, 200.0);
    assert_eq!(rect2.rect.width, 300.0);
    assert_eq!(rect2.rect.height, 200.0);
}

#[test]
fn test_hcenter_width_capped_by_child_width() {
    let input = r#"
    \use std:layout/HCenter

    \let center = \HCenter {
        \Rect(width: 480px, height: 100px, color: #3b82f6)
    };
    "#;

    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    // Window width is 300, smaller than child width (480)
    let compiled = CompiledDocument::compile_with_registry(
        &doc,
        300.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok");

    let hcenter_node = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "HCenter")
        .expect("hcenter found");

    let rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .expect("rect found");

    // HCenter width must be capped on the lower end by child width: 480
    assert_eq!(hcenter_node.rect.width, 480.0);
    assert_eq!(hcenter_node.rect.x, 0.0);

    // Child is anchored at left since available width < child width
    assert_eq!(rect.rect.x, 0.0);
    assert_eq!(rect.rect.width, 480.0);
}

#[test]
fn test_vcenter_height_capped_by_child_height() {
    let input = r#"
    \use std:layout/VCenter

    \let center = \VCenter {
        \Rect(width: 200px, height: 500px, color: #10b981)
    };
    "#;

    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    // Window height is 300, smaller than child height (500)
    let compiled = CompiledDocument::compile_with_registry(
        &doc,
        800.0,
        300.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok");

    let vcenter_node = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "VCenter")
        .expect("vcenter found");

    let rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .expect("rect found");

    // VCenter height must be capped on the lower end by child height: 500
    assert_eq!(vcenter_node.rect.height, 500.0);
    assert_eq!(vcenter_node.rect.y, 0.0);

    // Child is anchored at top since available height < child height
    assert_eq!(rect.rect.y, 0.0);
    assert_eq!(rect.rect.height, 500.0);
}

#[test]
fn test_hcenter_wrapping_padout_capped_by_child_width() {
    let input = r#"
    \use std:layout/PadOut
    \use std:layout/HCenter

    \let content = \HCenter {
        \PadOut(padding_x: 40px, padding_y: 40px) {
            \Rect(width: 480px, height: 100px, color: #3b82f6)
        }
    };
    "#;

    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    // Window width is 400, smaller than card (480) + padding (80) = 560
    let compiled = CompiledDocument::compile_with_registry(
        &doc,
        400.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok");

    let padout_node = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "PadOut")
        .expect("padout found");

    let hcenter_node = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "HCenter")
        .expect("hcenter found");

    let rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .expect("rect found");

    // PadOut width wraps Rect (480) + 2 * 40 = 560
    assert_eq!(padout_node.rect.width, 560.0);
    assert_eq!(padout_node.rect.height, 180.0);

    // HCenter width is capped at 560 (since content 560 > available window width 400)
    assert_eq!(hcenter_node.rect.width, 560.0);
    assert_eq!(hcenter_node.rect.x, 0.0);

    // Rect is inside PadOut starting at x = 0 + 40 = 40
    assert_eq!(rect.rect.x, 40.0);
    assert_eq!(rect.rect.y, 40.0);
    assert_eq!(rect.rect.width, 480.0);
}

#[test]
fn test_hcenter_and_vcenter_inside_2d_padin() {
    let input_v = r#"
    \use std:layout/PadIn
    \use std:layout/VCenter

    \PadIn(padding: 20px) {
        \VCenter {
            \Rect(width: 200px, height: 100px, color: #10b981)
        }
    }
    "#;

    let doc_v = parse(input_v).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled_v = CompiledDocument::compile_with_registry(
        &doc_v,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok: VCenter inside 2D PadIn");

    let rect_v = compiled_v.layout.nodes.iter().find(|n| n.name == "Rect").expect("rect found");
    // PadIn(padding: 20px) in 800x600 => x=20, y=20, width=760, height=560
    // VCenter => x=20, y=20 + (560 - 100)/2 = 250
    assert_eq!(rect_v.rect.x, 20.0);
    assert_eq!(rect_v.rect.y, 250.0);

    let input_h = r#"
    \use std:layout/PadIn
    \use std:layout/HCenter

    \PadIn(padding: 20px) {
        \HCenter {
            \Rect(width: 200px, height: 100px, color: #3b82f6)
        }
    }
    "#;

    let doc_h = parse(input_h).expect("parse ok");
    let compiled_h = CompiledDocument::compile_with_registry(
        &doc_h,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok: HCenter inside 2D PadIn");

    let rect_h = compiled_h.layout.nodes.iter().find(|n| n.name == "Rect").expect("rect found");
    // HCenter => x=20 + (760 - 200)/2 = 300, y=20
    assert_eq!(rect_h.rect.x, 300.0);
    assert_eq!(rect_h.rect.y, 20.0);
}

#[test]
fn test_hcenter_and_vcenter_intrinsic_and_explicit_off_axis_overloads() {
    // 1. Default overload: off-axis shrinks bottom-up to child
    let input_h = r#"
    \use std:layout/HCenter

    \HCenter(y: 100px) {
        \Rect(width: 200px, height: 50px, color: #3b82f6)
    }
    "#;

    let doc_h = parse(input_h).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled_h = CompiledDocument::compile_with_registry(
        &doc_h,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok");

    let hcenter = compiled_h
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "HCenter")
        .expect("HCenter found");
    assert_eq!(hcenter.rect.y, 100.0);
    assert_eq!(hcenter.rect.height, 50.0);

    // 2. Explicit height overload on HCenter
    let input_h_fixed = r#"
    \use std:layout/HCenter

    \HCenter(y: 100px, height: 500px) {
        \Rect(width: 200px, height: 50px, color: #3b82f6)
    }
    "#;
    let compiled_h_fixed = CompiledDocument::compile_with_registry(
        &parse(input_h_fixed).unwrap(),
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok");
    let hcenter_fixed = compiled_h_fixed
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "HCenter")
        .unwrap();
    assert_eq!(hcenter_fixed.rect.y, 100.0);
    assert_eq!(hcenter_fixed.rect.height, 500.0);

    // 3. Default overload on VCenter: off-axis width shrinks bottom-up to child
    let input_v = r#"
    \use std:layout/VCenter

    \VCenter(x: 100px) {
        \Rect(width: 50px, height: 200px, color: #10b981)
    }
    "#;

    let doc_v = parse(input_v).expect("parse ok");
    let compiled_v = CompiledDocument::compile_with_registry(
        &doc_v,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok");

    let vcenter = compiled_v
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "VCenter")
        .expect("VCenter found");
    assert_eq!(vcenter.rect.x, 100.0);
    assert_eq!(vcenter.rect.width, 50.0);

    // 4. Explicit width overload on VCenter
    let input_v_fixed = r#"
    \use std:layout/VCenter

    \VCenter(x: 100px, width: 700px) {
        \Rect(width: 50px, height: 200px, color: #10b981)
    }
    "#;
    let compiled_v_fixed = CompiledDocument::compile_with_registry(
        &parse(input_v_fixed).unwrap(),
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok");
    let vcenter_fixed = compiled_v_fixed
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "VCenter")
        .unwrap();
    assert_eq!(vcenter_fixed.rect.x, 100.0);
    assert_eq!(vcenter_fixed.rect.width, 700.0);
}

#[test]
fn test_tutorial_hcenter_vcenter_layouts() {
    let registry = ComponentRegistry::standard();

    // 1. Pattern from docs/tutorial/intro.dt.md example_2:
    // HCenter at top level without explicit height shrinks vertically to CardFit.
    let intro_ex2 = r#"
    \use std:layout/HCenter
    \use { CardStyle, CardFit } from /examples/components/Card
    \use std:graphics/Arrow
    \env font = \Font(family: "Arial", size: 12pt, color: #000000);

    \let card_style = \CardStyle(
        bg: #f8fafc,
        border_color: #cbd5e1,
        border_width: 1px,
        radius: 12px,
        padding_x: 24px,
        padding_y: 20px
    );

    \let start = \HCenter(y: 0px) {
        \CardFit(style: card_style, gap: 10px) {
            \Text {
                window
            }
        }
    }

    \let end = \HCenter(y: 64px) {
        \CardFit(style: card_style, gap: 10px) {
            \Text {
                \\Text
            }
        }
    }

    \Arrow(
        x1: (start.left + start.right)/2,
        y1: start.bottom,
        x2: (start.left + start.right)/2,
        y2: end.top
    )
    "#;

    let compiled2 = CompiledDocument::compile_with_registry(
        &parse(intro_ex2).unwrap(),
        800.0,
        600.0,
        Path::new("docs/tutorial"),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile intro_ex2 ok");

    let hcenters: Vec<_> = compiled2
        .layout
        .nodes
        .iter()
        .filter(|n| n.name == "HCenter")
        .collect();
    assert_eq!(hcenters.len(), 2);
    assert!(
        hcenters[0].rect.height > 20.0 && hcenters[0].rect.height < 64.0,
        "start HCenter height should fit CardFit (not window height 600), got {}",
        hcenters[0].rect.height
    );
    let arrow = compiled2
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Arrow")
        .expect("Arrow found");
    assert!(
        (arrow.rect.y - hcenters[0].rect.height).abs() < 1e-3,
        "Arrow should start at start.bottom ({}), got y={}",
        hcenters[0].rect.height,
        arrow.rect.y
    );
    assert!(
        (arrow.rect.y + arrow.rect.height - 64.0).abs() < 1e-3,
        "Arrow should end at end.top (64.0), got {}",
        arrow.rect.y + arrow.rect.height
    );

    // 2. Pattern from docs/tutorial/modules_and_components.dt.md example_7:
    // HCenter inside VStackStretch + VCenter inside HStackStretch
    let mod_ex7 = r#"
    \use std:layout/VStackStretch
    \use std:layout/HStackStretch
    \use std:layout/Center
    \use std:layout/HCenter
    \use std:layout/VCenter
    \use std:layout/Pad

    \env font = \Font(family: "Arial", size: 10pt, color: #0f172a);

    \Component Pill(x: Distance = parent.left, y: Distance = parent.top, label: String, color: Color) {
        \env font = \Font(family: "Arial", size: 9pt, weight: 700, color: #ffffff);
        \alias width = lbl.width + 14px;
        \alias height = 20px;
        \Rect(x, y, width, height, color, radius: 10px)
        \Center(x, y, width, height) {
            \let lbl = \Text { \(label) }
        }
    }

    \let card = \Pad(x: 0, y: 0, width: 280px, padding: 12px) {
        \VStackStretch(gap: 10px) {
            \HCenter {
                \Text(font: \Font(family: "Arial", size: 11pt, weight: 700, color: #0f172a)) {
                    Centered Header (HCenter)
                }
            }

            \HStackStretch(height: 32px, gap: 8px) {
                \VCenter { \Pill(label: "NEW", color: #16a34a) }
                \VCenter { \Text { Aligned on midline (VCenter) } }
            }
        }
    }
    \Rect(x: card.x, y: card.y, width: card.width, height: card.height, color: #f8fafc, border_color: #cbd5e1, border_width: 1px, radius: 8px, z: -1)
    "#;

    let compiled7 = CompiledDocument::compile_with_registry(
        &parse(mod_ex7).unwrap(),
        800.0,
        600.0,
        Path::new("docs/tutorial"),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile mod_ex7 ok");

    let pad7 = compiled7
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Pad")
        .expect("Pad found");
    let vcenters7: Vec<_> = compiled7
        .layout
        .nodes
        .iter()
        .filter(|n| n.name == "VCenter")
        .collect();
    assert_eq!(vcenters7.len(), 2);
    assert!(
        vcenters7[0].rect.width < 100.0,
        "first VCenter width should shrink to Pill, got {}",
        vcenters7[0].rect.width
    );
    assert!(
        vcenters7[1].rect.x + vcenters7[1].rect.width <= pad7.rect.width,
        "second VCenter should stay inside 280px card, right edge = {}",
        vcenters7[1].rect.x + vcenters7[1].rect.width
    );

    // 3. Pattern from docs/tutorial/modules_and_components.dt.md example_8:
    // Multiple VCenter children separated by VDivider and Spacer inside HStackStretch
    let mod_ex8 = r#"
    \use std:layout/VStackStretch
    \use std:layout/HStackStretch
    \use std:layout/VCenter
    \use std:layout/Pad
    \use std:layout/Spacer
    \use std:layout/HDivider
    \use std:layout/VDivider

    \env font = \Font(family: "Arial", size: 10pt, color: #334155);

    \let panel = \Pad(x: 0, y: 0, width: 260px, padding: 14px) {
        \VStackStretch(gap: 8px) {
            \Text(font: \Font(family: "Arial", size: 11pt, weight: 700, color: #0f172a)) { Deployment Summary }
            \HDivider(color: #cbd5e1)
            \Text { All checks passed across 3 regions. }
            \Spacer(height: 4px)
            \HStackStretch(height: 22px, gap: 10px) {
                \VCenter { \Text(font: \Font(family: "Arial", size: 9pt, weight: 700, color: #16a34a)) { US-East: OK } }
                \VDivider(color: #cbd5e1)
                \VCenter { \Text(font: \Font(family: "Arial", size: 9pt, weight: 700, color: #2563eb)) { EU-West: OK } }
                \Spacer(width: 8px)
                \VCenter { \Text(font: \Font(family: "Arial", size: 9pt, color: #64748b)) { 42ms } }
            }
        }
    }
    \Rect(x: panel.x, y: panel.y, width: panel.width, height: panel.height, color: #ffffff, border_color: #cbd5e1, border_width: 1px, radius: 8px, z: -1)
    "#;

    let compiled8 = CompiledDocument::compile_with_registry(
        &parse(mod_ex8).unwrap(),
        800.0,
        600.0,
        Path::new("docs/tutorial"),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile mod_ex8 ok");

    let panel8 = compiled8
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Pad")
        .expect("Pad found");
    let vcenters8: Vec<_> = compiled8
        .layout
        .nodes
        .iter()
        .filter(|n| n.name == "VCenter")
        .collect();
    assert_eq!(vcenters8.len(), 3);
    assert!(
        vcenters8[0].rect.width > 0.0 && vcenters8[0].rect.width < 120.0,
        "first VCenter should shrink to text width, got {}",
        vcenters8[0].rect.width
    );
    assert!(
        vcenters8[1].rect.x > vcenters8[0].rect.x + vcenters8[0].rect.width,
        "second VCenter should follow first VCenter and VDivider"
    );
    assert!(
        vcenters8[2].rect.x > vcenters8[1].rect.x + vcenters8[1].rect.width,
        "third VCenter should not overlap second VCenter"
    );
    assert!(
        vcenters8[2].rect.x + vcenters8[2].rect.width <= panel8.rect.width,
        "third VCenter should fit inside 260px panel, right edge = {}",
        vcenters8[2].rect.x + vcenters8[2].rect.width
    );
}



