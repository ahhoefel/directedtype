use directedtype::compiler::compiled::CompiledDocument;
use directedtype::compiler::error::CompileError;
use directedtype::component::ComponentRegistry;
use directedtype::parse;
use std::path::Path;

#[test]
fn test_hcenter_fluid_in_window() {
    let input = r#"
    \use "components/layout/HCenter.dt"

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
    \use "components/layout/HCenter.dt"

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
    \use "components/layout/HCenter.dt"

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
    \use "components/layout/VCenter.dt"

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
    \use "components/layout/VCenter.dt"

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
    \use "components/layout/VCenter.dt"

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
    \use "components/layout/VCenter.dt"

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
    \use "components/layout/VCenter.dt"
    \use "components/layout/HCenterUp.dt"

    \VCenter {
        \HCenterUp {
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
    .expect("compile ok for VCenter { HCenterUp }");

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
    \use "components/layout/HCenter.dt"
    \use "components/layout/VCenterUp.dt"

    \HCenter {
        \VCenterUp {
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
    .expect("compile ok for HCenter { VCenterUp }");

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
    \use "components/layout/HCenter.dt"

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
    \use "components/layout/VCenter.dt"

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
    \use "components/layout/PadOut.dt"
    \use "components/layout/HCenter.dt"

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
    \use "components/layout/PadIn.dt"
    \use "components/layout/VCenter.dt"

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
    \use "components/layout/PadIn.dt"
    \use "components/layout/HCenter.dt"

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
fn test_hcenter_y_offset_and_vcenter_x_offset_off_axis_defaults() {
    let input_h = r#"
    \use "components/layout/HCenter.dt"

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

    let hcenter = compiled_h.layout.nodes.iter().find(|n| n.name == "HCenter").expect("HCenter found");
    // height defaults to parent.bottom - y = 600 - 100 = 500
    assert_eq!(hcenter.rect.y, 100.0);
    assert_eq!(hcenter.rect.height, 500.0);

    let input_v = r#"
    \use "components/layout/VCenter.dt"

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

    let vcenter = compiled_v.layout.nodes.iter().find(|n| n.name == "VCenter").expect("VCenter found");
    // width defaults to parent.right - x = 800 - 100 = 700
    assert_eq!(vcenter.rect.x, 100.0);
    assert_eq!(vcenter.rect.width, 700.0);
}


