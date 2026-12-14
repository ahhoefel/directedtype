use directedtype::compiler::compiled::CompiledDocument;
use directedtype::component::ComponentRegistry;
use directedtype::parse;
use std::path::Path;

#[test]
fn test_padout_uniform_wrapping_rect() {
    let input = r#"
    \use std:layout/PadOut

    \PadOut(padding: 20px, x: 10px, y: 15px) {
        \Rect(width: 100px, height: 60px, color: #3b82f6)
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

    let rect = compiled.layout.nodes.iter().find(|n| n.name == "Rect").expect("Rect found");
    assert_eq!(rect.rect.x, 30.0); // 10 + 20
    assert_eq!(rect.rect.y, 35.0); // 15 + 20
    assert_eq!(rect.rect.width, 100.0);
    assert_eq!(rect.rect.height, 60.0);

    let padout_node = compiled.layout.nodes.iter().find(|n| n.name == "PadOut").expect("PadOut found");
    assert_eq!(padout_node.rect.width, 140.0); // 100 + 2 * 20
    assert_eq!(padout_node.rect.height, 100.0); // 60 + 2 * 20
}

#[test]
fn test_padin_uniform_insetting_child() {
    let input = r#"
    \use std:layout/PadIn

    \PadIn(padding: 20px, x: 10px, y: 15px, width: 780px, height: 570px) {
        \Rect(color: #3b82f6)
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

    let rect = compiled.layout.nodes.iter().find(|n| n.name == "Rect").expect("Rect found");
    assert_eq!(rect.rect.x, 30.0); // 10 + 20
    assert_eq!(rect.rect.y, 35.0); // 15 + 20
    // available_width = 800 - 2 * 10 = 780; inner_width = 780 - 40 = 740
    assert_eq!(rect.rect.width, 740.0);
    // available_height = 600 - 2 * 15 = 570; inner_height = 570 - 40 = 530
    assert_eq!(rect.rect.height, 530.0);

    let padin_node = compiled.layout.nodes.iter().find(|n| n.name == "PadIn").expect("PadIn found");
    assert_eq!(padin_node.rect.width, 780.0);
    assert_eq!(padin_node.rect.height, 570.0);
}

#[test]
fn test_padout_asymmetric_wrapping_hstack() {
    let input = r#"
    \use std:layout/PadOut
    \use std:layout/HStack

    \PadOut(padding_x: 20px, padding_y: 24px, x: 10px, y: 20px) {
        \HStack(gap: 16px) {
            \Rect(width: 100px, height: 40px, color: #3b82f6)
            \Rect(width: 150px, height: 50px, color: #10b981)
            \Rect(width: 80px, height: 30px, color: #f59e0b)
        }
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

    let rects: Vec<_> = compiled.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 3);

    assert_eq!(rects[0].rect.x, 30.0);
    assert_eq!(rects[0].rect.y, 44.0);

    // rect 1: 30 + 100 + 16 = 146
    assert_eq!(rects[1].rect.x, 146.0);
    assert_eq!(rects[1].rect.y, 44.0);

    // rect 2: 146 + 150 + 16 = 312
    assert_eq!(rects[2].rect.x, 312.0);
    assert_eq!(rects[2].rect.y, 44.0);

    let padout_node = compiled.layout.nodes.iter().find(|n| n.name == "PadOut").expect("PadOut found");
    // HStack width = 100 + 150 + 80 + 32 = 362. PadOut width = 362 + 40 = 402.
    assert_eq!(padout_node.rect.width, 402.0);
    // HStack height = 50. PadOut height = 50 + 48 = 98.
    assert_eq!(padout_node.rect.height, 98.0);
}

#[test]
fn test_padin_asymmetric_insetting_vstack() {
    let input = r#"
    \use std:layout/PadIn
    \use std:layout/VStackStretch

    \PadIn(padding_x: 20px, padding_y: 24px, x: 10px, y: 20px, width: 780px, height: 560px) {
        \VStackStretch(gap: 16px) {
            \Rect(height: 40px, color: #3b82f6)
            \Rect(height: 50px, color: #10b981)
            \Rect(height: 30px, color: #f59e0b)
        }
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

    let rects: Vec<_> = compiled.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 3);

    // Inner width: 800 - 20 (2*x) - 40 (2*padding_x) = 740
    assert_eq!(rects[0].rect.x, 30.0);
    assert_eq!(rects[0].rect.y, 44.0);

    // rect 1: 44 + 40 + 16 = 100
    assert_eq!(rects[1].rect.x, 30.0);
    assert_eq!(rects[1].rect.y, 100.0);

    // rect 2: 100 + 50 + 16 = 166
    assert_eq!(rects[2].rect.x, 30.0);
    assert_eq!(rects[2].rect.y, 166.0);

    let padin_node = compiled.layout.nodes.iter().find(|n| n.name == "PadIn").expect("PadIn found");
    assert_eq!(padin_node.rect.width, 780.0);
    assert_eq!(padin_node.rect.height, 560.0);
}

#[test]
fn test_padout_assertion_rejects_multiple_children() {
    let input = r#"
    \use std:layout/PadOut

    \PadOut(padding: 20px, x: 0, y: 0) {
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
        Err(directedtype::compiler::error::CompileError::AssertionFailed { message, .. }) => {
            assert!(
                message.contains("Should have only one child.") || message.contains("only() expected exactly one child"),
                "unexpected assertion message: {}", message
            );
        }
        other => panic!("expected CompileError::AssertionFailed, got {:?}", other),
    }
}

#[test]
fn test_padin_assertion_rejects_multiple_children() {
    let input = r#"
    \use std:layout/PadIn

    \PadIn(padding: 20px, x: 0, y: 0, width: window.width, height: window.height) {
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
        Err(directedtype::compiler::error::CompileError::AssertionFailed { message, .. }) => {
            assert!(
                message.contains("Should have only one child.") || message.contains("only() expected exactly one child"),
                "unexpected assertion message: {}", message
            );
        }
        other => panic!("expected CompileError::AssertionFailed, got {:?}", other),
    }
}

#[test]
fn test_padin_horizontal_inside_material_card() {
    let input = r#"
    \use {Card} from material:Card
    \use std:layout/PadIn
    \env font = \Font(family: "Arial", size: 14pt, line_height: 18pt);

    \Card(x: 60px, y: 60px, width: 400px, padding_x: 16px, padding_y: 12px) {
        \PadIn(padding_x: 20px) {
            \Text {
                DirectedType lays out documents in a single pass over a directed acyclic graph.
            }
        }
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

    let padin = compiled.layout.nodes.iter().find(|n| n.name == "PadIn").expect("PadIn found");
    let text = compiled.layout.nodes.iter().find(|n| n.name == "Text").expect("Text found");

    // Card inner width = 400 - 32 = 368, x = 60 + 16 = 76
    assert_eq!(padin.rect.x, 76.0);
    assert_eq!(padin.rect.width, 368.0);
    // Text inside PadIn(padding_x: 20px): x = 76 + 20 = 96, width = 368 - 40 = 328
    assert_eq!(text.rect.x, 96.0);
    assert_eq!(text.rect.width, 328.0);
    assert_eq!(padin.rect.height, text.rect.height);
}

#[test]
fn test_padin_nested_inside_padin() {
    let input = r#"
    \use std:layout/PadIn

    \Window(min_width: 60px, min_height: 60px)

    \PadIn(padding: 20px, x: 0, y: 0, width: window.width, height: window.height) {
        \PadIn(padding: 10px) {
            \Rect(color: #3b82f6)
        }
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

    let rect = compiled.layout.nodes.iter().find(|n| n.name == "Rect").expect("Rect found");
    assert_eq!(rect.rect.x, 30.0);
    assert_eq!(rect.rect.y, 30.0);
    assert_eq!(rect.rect.width, 740.0);
    assert_eq!(rect.rect.height, 540.0);
}

#[test]
fn test_padin_explicit_width_inside_padout_no_cycle() {
    let input = r#"
    \use std:layout/PadIn
    \use std:layout/PadOut
    \env font = \Font(family: "Arial", size: 12pt);

    \PadOut(padding: 16px, x: 0, y: 0) {
        \PadIn(padding_x: 20px, width: 240px) {
            \Text {
                Hello world!
            }
        }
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
    .expect("compile ok: explicit width on PadIn must not depend on parent.width");

    let padout = compiled.layout.nodes.iter().find(|n| n.name == "PadOut").expect("PadOut found");
    let text = compiled.layout.nodes.iter().find(|n| n.name == "Text").expect("Text found");
    assert_eq!(padout.rect.width, 272.0); // 240 + 32
    assert_eq!(text.rect.width, 200.0);   // 240 - 40
}

#[test]
fn test_padout_vertical_passthrough_inside_material_card() {
    let input = r#"
    \use {Card} from material:Card
    \use std:layout/PadOut
    \env font = \Font(family: "Arial", size: 14pt, line_height: 18pt);

    \Card(x: 60px, y: 60px, width: 400px, padding_x: 16px) {
        \PadOut(padding_y: 32px) {
            \Text {
                DirectedType lays out documents in a single pass over a directed acyclic graph.
            }
        }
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
    .expect("compile ok: PadOut(padding_y:) accepts width pushed by Card");

    let card = compiled.layout.nodes.iter().find(|n| n.name == "Card").expect("Card found");
    let padout = compiled.layout.nodes.iter().find(|n| n.name == "PadOut").expect("PadOut found");
    let text = compiled.layout.nodes.iter().find(|n| n.name == "Text").expect("Text found");

    // Card inner width = 400 - 32 = 368; PadOut passes width straight to Text
    assert_eq!(padout.rect.width, 368.0);
    assert_eq!(text.rect.width, 368.0);
    assert_eq!(text.rect.y, 60.0 + 32.0);
    assert_eq!(padout.rect.height, text.rect.height + 64.0);
    assert_eq!(card.rect.height, text.rect.height + 64.0);
}

#[test]
fn test_padin_horizontal_composing_with_padout_vertical() {
    let input = r#"
    \use std:layout/PadIn
    \use std:layout/PadOut
    \env font = \Font(family: "Arial", size: 14pt, line_height: 18pt);

    \Window(min_width: 40px)

    \PadIn(padding_x: 20px, x: 0, y: 0, width: window.width) {
        \PadOut(padding_y: 16px) {
            \Text {
                DirectedType lays out documents in a single pass over a directed acyclic graph.
            }
        }
    }
    "#;

    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled = CompiledDocument::compile_with_registry(
        &doc,
        400.0,
        300.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok: PadIn(padding_x:) composes with PadOut(padding_y:)");

    let padin = compiled.layout.nodes.iter().find(|n| n.name == "PadIn").expect("PadIn found");
    let padout = compiled.layout.nodes.iter().find(|n| n.name == "PadOut").expect("PadOut found");
    let text = compiled.layout.nodes.iter().find(|n| n.name == "Text").expect("Text found");

    assert_eq!(padin.rect.width, 400.0);
    assert_eq!(padout.rect.width, 360.0);
    assert_eq!(text.rect.width, 360.0);
    assert_eq!(text.rect.x, 20.0);
    assert_eq!(text.rect.y, 16.0);
    assert_eq!(padout.rect.height, text.rect.height + 32.0);
    assert_eq!(padin.rect.height, text.rect.height + 32.0);
}

#[test]
fn test_padout_horizontal_passthrough_inside_hstack_stretch() {
    let input = r#"
    \use std:layout/HStackStretch
    \use std:layout/PadOut

    \HStackStretch(x: 0, y: 0, height: 120px) {
        \PadOut(padding_x: 16px) {
            \Rect(width: 80px, color: #3b82f6)
        }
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
    .expect("compile ok: PadOut(padding_x:) accepts height pushed by HStackStretch");

    let hstack = compiled.layout.nodes.iter().find(|n| n.name == "HStackStretch").expect("HStackStretch found");
    let padout = compiled.layout.nodes.iter().find(|n| n.name == "PadOut").expect("PadOut found");
    let rect = compiled.layout.nodes.iter().find(|n| n.name == "Rect").expect("Rect found");

    assert_eq!(rect.rect.x, 16.0);
    assert_eq!(rect.rect.width, 80.0);
    assert_eq!(rect.rect.height, 120.0);
    assert_eq!(padout.rect.width, 112.0);
    assert_eq!(padout.rect.height, 120.0);
    assert_eq!(hstack.rect.width, 112.0);
}

#[test]
fn test_pad_uniform_and_partial_overrides() {
    let input = r#"
    \use std:layout/Pad
    \env font = \Font(family: "Arial", size: 14pt, line_height: 18pt);

    \Window(min_width: 40px)

    \Pad(x: 0, y: 0, width: window.width, padding: 20px) {
        \Text {
            DirectedType lays out documents in a single pass over a directed acyclic graph.
        }
    }
    "#;

    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled = CompiledDocument::compile_with_registry(
        &doc,
        400.0,
        300.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok: Pad uniform padding");

    let pad = compiled.layout.nodes.iter().find(|n| n.name == "Pad").expect("Pad found");
    let text = compiled.layout.nodes.iter().find(|n| n.name == "Text").expect("Text found");

    assert_eq!(pad.rect.x, 0.0);
    assert_eq!(pad.rect.y, 0.0);
    assert_eq!(pad.rect.width, 400.0);
    assert_eq!(text.rect.x, 20.0);
    assert_eq!(text.rect.y, 20.0);
    assert_eq!(text.rect.width, 360.0);
    assert_eq!(pad.rect.height, text.rect.height + 40.0);
}

#[test]
fn test_pad_single_axis_and_asymmetric_defaults() {
    let input = r#"
    \use std:layout/Pad

    \Window(min_width: 60px)

    \Pad(x: 0, y: 0px, width: window.width, padding_x: 24px) {
        \Rect(height: 50px, color: #3b82f6)
    }
    \Pad(x: 0, y: 100px, width: window.width, padding_y: 16px) {
        \Rect(height: 50px, color: #10b981)
    }
    \Pad(x: 0, y: 200px, width: window.width, padding: 12px, padding_x: 30px) {
        \Rect(height: 50px, color: #f59e0b)
    }
    "#;

    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled = CompiledDocument::compile_with_registry(
        &doc,
        400.0,
        400.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok: Pad axis defaults and overrides");

    let pads: Vec<_> = compiled.layout.nodes.iter().filter(|n| n.name == "Pad").collect();
    let rects: Vec<_> = compiled.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(pads.len(), 3);
    assert_eq!(rects.len(), 3);

    // 1. padding_x only (padding_y = 0)
    assert_eq!(pads[0].rect.width, 400.0);
    assert_eq!(pads[0].rect.height, 50.0);
    assert_eq!(rects[0].rect.x, 24.0);
    assert_eq!(rects[0].rect.y, 0.0);
    assert_eq!(rects[0].rect.width, 352.0);

    // 2. padding_y only (padding_x = 0)
    assert_eq!(pads[1].rect.width, 400.0);
    assert_eq!(pads[1].rect.height, 82.0);
    assert_eq!(rects[1].rect.x, 0.0);
    assert_eq!(rects[1].rect.y, 116.0);
    assert_eq!(rects[1].rect.width, 400.0);

    // 3. padding + padding_x override (padding_x = 30, padding_y = 12)
    assert_eq!(pads[2].rect.width, 400.0);
    assert_eq!(pads[2].rect.height, 74.0);
    assert_eq!(rects[2].rect.x, 30.0);
    assert_eq!(rects[2].rect.y, 212.0);
    assert_eq!(rects[2].rect.width, 340.0);
}

#[test]
fn test_dag_flow_example_with_pad() {
    let source = std::fs::read_to_string("examples/dag_flow.dt").expect("read examples/dag_flow.dt");
    let doc = parse(&source).expect("parse dag_flow.dt");
    let registry = ComponentRegistry::standard();
    let compiled = CompiledDocument::compile_with_registry(
        &doc,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile dag_flow.dt");

    let paper = compiled.layout.nodes.iter().find(|n| n.name == "Paper").expect("Paper found");
    let pad = compiled.layout.nodes.iter().find(|n| n.name == "Pad").expect("Pad found");
    let text = compiled.layout.nodes.iter().find(|n| n.name == "Text").expect("Text found");

    // Paper width = 800 * 0.5 = 400; Pad pushes 400 - 64 = 336 down to Text
    assert_eq!(paper.rect.width, 400.0);
    assert_eq!(pad.rect.width, 400.0);
    assert_eq!(text.rect.width, 336.0);
    assert_eq!(text.rect.x, paper.rect.x + 32.0);
    assert_eq!(pad.rect.height, text.rect.height + 64.0);
    assert_eq!(paper.rect.height, (600.0_f64 * 0.5).max(pad.rect.height));
}

#[test]
fn test_per_side_asymmetric_padding_across_pad_padin_padout() {
    let registry = ComponentRegistry::standard();

    // 1. Pad: uniform base + per-side overrides
    let pad_src = r#"
    \use std:layout/Pad

    \Pad(x: 10px, y: 20px, width: 200px, padding: 8px, padding_left: 24px, padding_bottom: 18px) {
        \Rect(height: 40px, color: #3b82f6)
    }
    "#;
    let pad_compiled = CompiledDocument::compile_with_registry(
        &parse(pad_src).unwrap(),
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("Pad per-side compile ok");
    let pad = pad_compiled.layout.nodes.iter().find(|n| n.name == "Pad").unwrap();
    let pad_rect = pad_compiled.layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    // padding_left=24, padding_right=8, padding_top=8, padding_bottom=18
    assert_eq!(pad_rect.rect.x, 34.0); // 10 + 24
    assert_eq!(pad_rect.rect.y, 28.0); // 20 + 8
    assert_eq!(pad_rect.rect.width, 168.0); // 200 - 24 - 8
    assert_eq!(pad.rect.height, 66.0); // 40 + 8 + 18

    // 2. PadIn: 2D partial overrides, 1D horizontal per-side, 1D vertical per-side
    let padin_src = r#"
    \use std:layout/PadIn

    \PadIn(x: 0, y: 0, width: 200px, height: 100px, padding: 10px, padding_left: 30px, padding_top: 20px) {
        \Rect(color: #3b82f6)
    }
    \PadIn(x: 0, y: 120px, width: 200px, padding_left: 24px, padding_right: 6px) {
        \Rect(height: 30px, color: #10b981)
    }
    \PadIn(x: 0, y: 180px, height: 100px, padding_top: 12px, padding_bottom: 28px) {
        \Rect(width: 80px, color: #f59e0b)
    }
    "#;
    let padin_compiled = CompiledDocument::compile_with_registry(
        &parse(padin_src).unwrap(),
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("PadIn per-side compile ok");
    let rects: Vec<_> = padin_compiled
        .layout
        .nodes
        .iter()
        .filter(|n| n.name == "Rect")
        .collect();
    assert_eq!(rects.len(), 3);
    // 2D: left=30, right=10 -> w=160; top=20, bottom=10 -> h=70
    assert_eq!(rects[0].rect.x, 30.0);
    assert_eq!(rects[0].rect.y, 20.0);
    assert_eq!(rects[0].rect.width, 160.0);
    assert_eq!(rects[0].rect.height, 70.0);
    // 1D horizontal: left=24, right=6 -> w=170
    assert_eq!(rects[1].rect.x, 24.0);
    assert_eq!(rects[1].rect.y, 120.0);
    assert_eq!(rects[1].rect.width, 170.0);
    assert_eq!(rects[1].rect.height, 30.0);
    // 1D vertical: top=12, bottom=28 -> h=60
    assert_eq!(rects[2].rect.x, 0.0);
    assert_eq!(rects[2].rect.y, 192.0);
    assert_eq!(rects[2].rect.width, 80.0);
    assert_eq!(rects[2].rect.height, 60.0);

    // 3. PadOut: 2D per-side, 1D horizontal + height pass-through, 1D vertical + width pass-through
    let padout_src = r#"
    \use std:layout/PadOut

    \PadOut(x: 10px, y: 10px, padding: 6px, padding_left: 20px, padding_bottom: 14px) {
        \Rect(width: 100px, height: 40px, color: #3b82f6)
    }
    \PadOut(x: 10px, y: 100px, height: 80px, padding_left: 12px, padding_right: 4px) {
        \Rect(width: 50px, color: #10b981)
    }
    \PadOut(x: 10px, y: 200px, width: 160px, padding_top: 8px, padding_bottom: 22px) {
        \Rect(height: 30px, color: #f59e0b)
    }
    "#;
    let padout_compiled = CompiledDocument::compile_with_registry(
        &parse(padout_src).unwrap(),
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("PadOut per-side compile ok");
    let padouts: Vec<_> = padout_compiled
        .layout
        .nodes
        .iter()
        .filter(|n| n.name == "PadOut")
        .collect();
    let prects: Vec<_> = padout_compiled
        .layout
        .nodes
        .iter()
        .filter(|n| n.name == "Rect")
        .collect();
    assert_eq!(padouts.len(), 3);
    // 2D: w = 100 + 20 + 6 = 126, h = 40 + 6 + 14 = 60
    assert_eq!(padouts[0].rect.width, 126.0);
    assert_eq!(padouts[0].rect.height, 60.0);
    assert_eq!(prects[0].rect.x, 30.0);
    assert_eq!(prects[0].rect.y, 16.0);
    // 1D horizontal + height: w = 50 + 12 + 4 = 66, h = 80
    assert_eq!(padouts[1].rect.width, 66.0);
    assert_eq!(padouts[1].rect.height, 80.0);
    assert_eq!(prects[1].rect.x, 22.0);
    assert_eq!(prects[1].rect.height, 80.0);
    // 1D vertical + width: w = 160, h = 30 + 8 + 22 = 60
    assert_eq!(padouts[2].rect.width, 160.0);
    assert_eq!(padouts[2].rect.height, 60.0);
    assert_eq!(prects[2].rect.y, 208.0);
    assert_eq!(prects[2].rect.width, 160.0);
}

#[test]
fn test_pad_and_padin_assert_when_padding_exceeds_bounds() {
    let registry = ComponentRegistry::standard();
    let over_pad = r#"
    \use std:layout/Pad
    \Pad(x: 0, y: 0, width: 100px, padding_left: 60px, padding_right: 50px) {
        \Rect(height: 20px, color: #000000)
    }
    "#;
    let err = CompiledDocument::compile_with_registry(
        &parse(over_pad).unwrap(),
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    );
    assert!(
        matches!(
            err,
            Err(directedtype::compiler::error::CompileError::LayoutAssertionViolated { .. })
                | Err(directedtype::compiler::error::CompileError::AssertionFailed { .. })
        ),
        "Expected assertion error when Pad horizontal padding exceeds width, got {:?}",
        err
    );
}
