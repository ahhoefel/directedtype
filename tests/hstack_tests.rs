use directedtype::compiler::compiled::CompiledDocument;
use directedtype::component::ComponentRegistry;
use directedtype::parse;
use std::path::Path;

#[test]
fn test_hstack_default_top_alignment_and_gap() {
    let input = r#"
    \use std:layout/HStack

    \HStack(x: 10px, y: 20px, gap: 16px) {
        \Rect(width: 100px, height: 40px, color: #3b82f6)
        \Rect(width: 150px, height: 50px, color: #10b981)
        \Rect(width: 80px, height: 30px, color: #f59e0b)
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

    // Top alignment (default): inner_top = y (20)
    assert_eq!(rects[0].rect.y, 20.0);
    assert_eq!(rects[1].rect.y, 20.0);
    assert_eq!(rects[2].rect.y, 20.0);

    // Horizontal stacking with gap: 16
    // Item 1 x: x (10)
    assert_eq!(rects[0].rect.x, 10.0);
    assert_eq!(rects[0].rect.width, 100.0);

    // Item 2 x: rects[0].right (10 + 100 = 110) + gap (16) = 126
    assert_eq!(rects[1].rect.x, 126.0);
    assert_eq!(rects[1].rect.width, 150.0);

    // Item 3 x: rects[1].right (126 + 150 = 276) + gap (16) = 292
    assert_eq!(rects[2].rect.x, 292.0);
    assert_eq!(rects[2].rect.width, 80.0);

    // HStack dimensions:
    // right: last rect right (292 + 80 = 372)
    // bottom: max rect bottom (20 + 50 = 70)
    let hstack_node = compiled.layout.nodes.iter().find(|n| n.name == "HStack").expect("HStack found");
    assert_eq!(hstack_node.rect.width, 362.0); // 372 - 10 (x)
    assert_eq!(hstack_node.rect.height, 50.0); // 70 - 20 (y)
}

#[test]
fn test_hstack_center_and_centered_alignment() {
    let input = r#"
    \use std:layout/HStack
    \use std:Align

    \HStack(x: 0, y: 10px, align: Align.Center, gap: 10px) {
        \Rect(width: 100px, height: 60px, color: #3b82f6)
        \Rect(width: 120px, height: 40px, color: #10b981)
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
    assert_eq!(rects.len(), 2);

    // max_h = 60
    // top = 10
    // rect 0 (h=60): 10 + (60 - 60) / 2 = 10
    assert_eq!(rects[0].rect.y, 10.0);
    // rect 1 (h=40): 10 + (60 - 40) / 2 = 20
    assert_eq!(rects[1].rect.y, 20.0);
}

#[test]
fn test_hstack_bottom_alignment() {
    let input = r#"
    \use std:layout/HStack
    \use std:Align

    \HStack(x: 0, y: 10px, align: Align.Bottom, gap: 10px) {
        \Rect(width: 80px, height: 70px, color: #ef4444)
        \Rect(width: 80px, height: 30px, color: #3b82f6)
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
    assert_eq!(rects.len(), 2);

    // max_h = 70
    // top = 10
    // rect 0 (h=70): bottom edge = 10 + 70 = 80
    assert_eq!(rects[0].rect.y + rects[0].rect.height, 80.0);
    // rect 1 (h=30): bottom edge = 10 + 70 = 80 -> y = 50
    assert_eq!(rects[1].rect.y, 50.0);
    assert_eq!(rects[1].rect.y + rects[1].rect.height, 80.0);
}

#[test]
fn test_hstack_with_button_and_card_composition() {
    let input = r#"
    \use /examples/components/Card
    \use std:layout/HStack
    \use /examples/components/Button
    \use { card_dark, button_primary, button_secondary, button_outline } from /theme/default

    \Window(min_width: 400px)

    \Card(style: card_dark, x: 0, y: 0) {
        \HStack(gap: 12px) {
            \Button(style: button_primary, label: "First")
            \Button(style: button_secondary, label: "Second")
            \Button(style: button_outline, label: "Third")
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

    let buttons: Vec<_> = compiled.layout.nodes.iter().filter(|n| n.name == "Button").collect();
    assert_eq!(buttons.len(), 3);

    let btn0_rect = compiled.layout.nodes.iter().find(|n| n.name == "Rect" && n.parent == Some(buttons[0].id)).expect("btn 0 rect");
    let btn1_rect = compiled.layout.nodes.iter().find(|n| n.name == "Rect" && n.parent == Some(buttons[1].id)).expect("btn 1 rect");

    // Button 0 starts at card padding: 20
    assert_eq!(buttons[0].rect.x, 20.0);
    // Button 1 starts after button 0 rect width (64) + 12 = 96
    assert_eq!(buttons[1].rect.x, buttons[0].rect.x + btn0_rect.rect.width + 12.0);
    // Button 2 starts after button 1 rect width + 12
    assert_eq!(buttons[2].rect.x, buttons[1].rect.x + btn1_rect.rect.width + 12.0);
}

#[test]
fn test_hstack_nested_in_vstack() {
    let input = r#"
    \use std:layout/VStack
    \use std:layout/HStack

    \VStack(x: 10px, y: 10px, width: 300px, gap: 20px) {
        \HStack(gap: 15px) {
            \Rect(width: 60px, height: 30px, color: #3b82f6)
            \Rect(width: 80px, height: 30px, color: #10b981)
        }
        \Rect(width: 200px, height: 50px, color: #f59e0b)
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

    // HStack Rect 0
    assert_eq!(rects[0].rect.x, 10.0);
    assert_eq!(rects[0].rect.y, 10.0);
    assert_eq!(rects[0].rect.width, 60.0);

    // HStack Rect 1 (x: 10 + 60 + 15 = 85)
    assert_eq!(rects[1].rect.x, 85.0);
    assert_eq!(rects[1].rect.y, 10.0);
    assert_eq!(rects[1].rect.width, 80.0);

    // HStack dimensions:
    let hstack_node = compiled.layout.nodes.iter().find(|n| n.name == "HStack").expect("HStack found");
    assert_eq!(hstack_node.rect.width, 155.0); // 165 - 10
    assert_eq!(hstack_node.rect.height, 30.0);

    // Sibling Rect 2 in VStack: placed after HStack bottom (40) + gap (20) = 60
    assert_eq!(rects[2].rect.y, 60.0);
    assert_eq!(rects[2].rect.height, 50.0);
}

#[test]
fn test_hstack_default_zero_gap() {
    let input = r#"
    \use std:layout/HStack

    \HStack(x: 10px, y: 20px) {
        \Rect(width: 40px, height: 30px, color: #3b82f6)
        \Rect(width: 50px, height: 30px, color: #10b981)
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
    assert_eq!(rects.len(), 2);

    // Default gap is 0: rects[1].left == rects[0].right (10 + 40 = 50)
    assert_eq!(rects[0].rect.x, 10.0);
    assert_eq!(rects[1].rect.x, 50.0);
}

#[test]
fn test_hstack_stretch_alignment() {
    let input = r#"
    \use std:layout/HStackStretch

    \HStackStretch(height: 120px, x: 10px, y: 20px, gap: 16px) {
        \Rect(width: 100px, color: #3b82f6)
        \Rect(width: 150px, color: #10b981)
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
    assert_eq!(rects.len(), 2);

    // Both rects stretched to height: 120
    assert_eq!(rects[0].rect.height, 120.0);
    assert_eq!(rects[1].rect.height, 120.0);
}

#[test]
fn test_hstack_inside_center_no_cycle() {
    let input = r#"
    \use std:layout/Center
    \use std:layout/HStack

    \Window(min_width: 200px, min_height: 100px)

    \Center(x: 0, y: 0, width: window.width, height: window.height) {
        \HStack(gap: 15px) {
            \Rect(width: 100px, height: 60px, color: #ef4444)
            \Rect(width: 80px, height: 40px, color: #22c55e)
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
    .expect("compile ok: HStack inside Center must not produce cyclic dependency");

    let hstack_node = compiled.layout.nodes.iter().find(|n| n.name == "HStack").expect("HStack found");
    // Width: 100 + 80 + max(0, 2 - 1) * 15 = 195
    assert_eq!(hstack_node.rect.width, 195.0);
    // Height: max(60, 40) = 60
    assert_eq!(hstack_node.rect.height, 60.0);
    // Centered in 800x600 window:
    // x = (800 - 195) / 2 = 302.5
    // y = (600 - 60) / 2 = 270
    assert_eq!(hstack_node.rect.x, 302.5);
    assert_eq!(hstack_node.rect.y, 270.0);
}

#[test]
fn test_hstack_min_height_explicit_height_and_overload_guards() {
    let input = r#"
    \use std:layout/HStack
    \use std:Align

    \HStack("clamped"; x: 0, y: 0, min_height: 80px, gap: 10px, align: Align.Center) {
        \Rect(width: 60px, height: 30px, color: #3b82f6)
        \Rect(width: 80px, height: 40px, color: #10b981)
    }

    \HStack("fixed_height"; x: 0, y: 0, height: 100px, gap: 10px, align: Align.Bottom) {
        \Rect(width: 50px, height: 30px, color: #ef4444)
        \Rect(width: 70px, height: 40px, color: #f59e0b)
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

    let hstacks: Vec<_> = compiled.layout.nodes.iter().filter(|n| n.name == "HStack").collect();
    assert_eq!(hstacks.len(), 2);
    assert_eq!(hstacks[0].rect.width, 150.0);
    assert_eq!(hstacks[0].rect.height, 80.0);
    assert_eq!(hstacks[1].rect.width, 130.0);
    assert_eq!(hstacks[1].rect.height, 100.0);

    // Passing both height and min_height is rejected at compile time
    let both = r#"
    \use std:layout/HStack
    \HStack(x: 0, y: 0, height: 100px, min_height: 50px) {
        \Rect(width: 40px, height: 20px, color: #000000)
    }
    "#;
    assert!(CompiledDocument::compile_with_registry(
        &parse(both).unwrap(),
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .is_err());

    // Passing min_width is rejected at compile time
    let main_axis_min = r#"
    \use std:layout/HStack
    \HStack(x: 0, y: 0, min_width: 200px) {
        \Rect(width: 40px, height: 20px, color: #000000)
    }
    "#;
    assert!(CompiledDocument::compile_with_registry(
        &parse(main_axis_min).unwrap(),
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .is_err());

    // Child exceeding explicit HStack height triggers layout assertion
    let oversized = r#"
    \use std:layout/HStack
    \HStack(x: 0, y: 0, height: 30px) {
        \Rect(width: 40px, height: 60px, color: #000000)
    }
    "#;
    let err = CompiledDocument::compile_with_registry(
        &parse(oversized).unwrap(),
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
        "Expected assertion error when child exceeds explicit HStack height, got {:?}",
        err
    );
}

#[test]
fn test_hstack_and_hstack_stretch_overflow_assertions() {
    let registry = ComponentRegistry::standard();
    let assert_overflow = |label: &str, input: &str| {
        let err = CompiledDocument::compile_with_registry(
            &parse(input).unwrap(),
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
            "Expected assertion error for {}, got {:?}",
            label,
            err
        );
    };

    // HStack (intrinsic height, explicit width): major-axis overflow
    assert_overflow(
        "HStack intrinsic height major-axis overflow",
        r#"
        \use std:layout/HStack
        \HStack(x: 0, y: 0, width: 100px, gap: 10px) {
            \Rect(width: 60px, height: 30px, color: #000000)
            \Rect(width: 50px, height: 30px, color: #000000)
        }
        "#,
    );

    // HStack (explicit height, explicit width): major-axis overflow
    assert_overflow(
        "HStack explicit height major-axis overflow",
        r#"
        \use std:layout/HStack
        \HStack(x: 0, y: 0, width: 100px, height: 50px, gap: 10px) {
            \Rect(width: 60px, height: 30px, color: #000000)
            \Rect(width: 50px, height: 30px, color: #000000)
        }
        "#,
    );

    // HStackStretch (explicit width, explicit height): major-axis overflow
    assert_overflow(
        "HStackStretch explicit width major-axis overflow",
        r#"
        \use std:layout/HStackStretch
        \HStackStretch(x: 0, y: 0, width: 100px, height: 50px, gap: 10px) {
            \Rect(width: 60px, color: #000000)
            \Rect(width: 50px, color: #000000)
        }
        "#,
    );

    // HStackStretch (intrinsic width): child overriding height wider than container height
    assert_overflow(
        "HStackStretch intrinsic width off-axis overflow",
        r#"
        \use std:layout/HStackStretch
        \HStackStretch(x: 0, y: 0, height: 50px) {
            \Rect(width: 60px, height: 80px, color: #000000)
        }
        "#,
    );

    // HStackStretch (explicit width): child overriding height wider than container height
    assert_overflow(
        "HStackStretch explicit width off-axis overflow",
        r#"
        \use std:layout/HStackStretch
        \HStackStretch(x: 0, y: 0, width: 200px, height: 50px) {
            \Rect(width: 60px, height: 80px, color: #000000)
        }
        "#,
    );
}



