use directedtype::compiler::compiled::CompiledDocument;
use directedtype::compiler::error::CompileError;
use directedtype::component::ComponentRegistry;
use directedtype::parse;
use std::path::Path;

#[test]
fn test_center_in_explicit_bounds() {
    let input = r#"
    \use std:layout/Center

    \Rect(x: 100px, y: 100px, width: 200px, height: 100px, color: #1e293b)
    \Center(x: 100px, y: 100px, width: 200px, height: 100px) {
        \Rect(width: 80px, height: 40px, color: #3b82f6)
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

    let inner_rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect" && n.rect.width == 80.0)
        .expect("inner rect found");

    assert_eq!(inner_rect.rect.x, 160.0); // 100 + (200 - 80) / 2
    assert_eq!(inner_rect.rect.y, 130.0); // 100 + (100 - 40) / 2
}

#[test]
fn test_center_with_intrinsic_text() {
    let input = r#"
    \use std:layout/Center

    \Rect(x: 50px, y: 50px, width: 200px, height: 80px, color: #1e293b)
    \Center(x: 50px, y: 50px, width: 200px, height: 80px) {
        \Text(font: \Font(size: 20px, weight: 700)) {
            Centered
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

    let text_node = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Text")
        .expect("text node found");

    // Text width is calculated by Parley/font metrics
    assert!(text_node.rect.width > 0.0);
    let expected_x = 50.0 + (200.0 - text_node.rect.width) / 2.0;
    let expected_y = 50.0 + (80.0 - text_node.rect.height) / 2.0;

    assert_eq!(text_node.rect.x, expected_x);
    assert_eq!(text_node.rect.y, expected_y);
}

#[test]
fn test_center_explicit_spatial_bounds() {
    let input = r#"
    \use std:layout/Center

    \Center(x: 50px, y: 50px, width: 300px, height: 200px) {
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

    let rect_node = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .expect("rect found");

    assert_eq!(rect_node.rect.x, 150.0); // 50 + (300 - 100) / 2
    assert_eq!(rect_node.rect.y, 120.0); // 50 + (200 - 60) / 2
}

#[test]
fn test_center_explicit_dimensions_in_parent() {
    let input = r#"
    \use std:layout/Center

    \Rect(x: 20px, y: 40px, width: 500px, height: 400px, color: #0f172a)
    \Center(x: 20px, y: 40px, width: 200px, height: 100px) {
        \Rect(width: 50px, height: 30px, color: #3b82f6)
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

    let inner_rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect" && n.rect.width == 50.0)
        .expect("inner rect found");

    assert_eq!(inner_rect.rect.x, 95.0); // 20 + (200 - 50) / 2
    assert_eq!(inner_rect.rect.y, 75.0); // 40 + (100 - 30) / 2
}

#[test]
fn test_center_with_card() {
    let input = r#"
    \use std:layout/Center
    \use /examples/components/Card
    \use { font, card_dark } from /theme/default

    \Window(min_width: 400px, min_height: 100px)

    \Center(x: 0, y: 0, width: window.width, height: window.height) {
        \Card(width: 400px, style: card_dark) {
            \Text { Hello }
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
    .expect("compile ok: Card inside Center must not produce cyclic dependency");

    let card_node = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Card")
        .expect("Card found");
    assert_eq!(card_node.rect.width, 400.0);
    // Card centered in 800x600:
    // x = (800 - 400) / 2 = 200
    assert_eq!(card_node.rect.x, 200.0);
    assert_eq!(card_node.rect.y, (600.0 - card_node.rect.height) / 2.0);
}

#[test]
fn test_center_asserts_when_child_exceeds_container() {
    let input = r#"
    \use std:layout/Center

    \Center(x: 0, y: 0, width: 300px, height: 400px) {
        \Rect(width: 500px, height: 800px, color: #3b82f6)
    }
    "#;

    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let result = CompiledDocument::compile_with_registry(
        &doc,
        300.0,
        400.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    );

    assert!(
        matches!(
            result,
            Err(CompileError::LayoutAssertionViolated { .. })
                | Err(CompileError::AssertionFailed { .. })
        ),
        "Expected assertion violation when child exceeds Center container bounds, got {:?}",
        result
    );
}
