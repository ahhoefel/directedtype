use directedtype::compiler::compiled::CompiledDocument;
use directedtype::compiler::error::CompileError;
use directedtype::component::ComponentRegistry;
use directedtype::parse;
use std::path::Path;

fn compile_ok(input: &str) -> CompiledDocument {
    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    CompiledDocument::compile_with_registry(
        &doc,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok")
}

fn compile_res(input: &str) -> Result<CompiledDocument, CompileError> {
    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    CompiledDocument::compile_with_registry(
        &doc,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
}

#[test]
fn test_hthree_slots_asymmetric_exact_centering_and_alignment() {
    // Asymmetric widths: left=40, center=100, right=160 in width=500 at x=20
    // Required width for min_gap=20: max(40, 160) + 20 <= (500 - 100) / 2 => 180 <= 200 (ok)
    let compiled = compile_ok(
        r#"
        \use std:layout/HThreeSlots
        \use std:Align

        \HThreeSlots(x: 20px, y: 10px, width: 500px, min_height: 60px, min_gap: 20px, align: Align.Center) {
            \Rect(width: 40px, height: 20px, color: #3b82f6)
            \Rect(width: 100px, height: 40px, color: #10b981)
            \Rect(width: 160px, height: 30px, color: #f59e0b)
        }
        "#,
    );

    let container = compiled.layout.nodes.iter().find(|n| n.name == "HThreeSlots").unwrap();
    assert_eq!(container.rect.x, 20.0);
    assert_eq!(container.rect.y, 10.0);
    assert_eq!(container.rect.width, 500.0);
    assert_eq!(container.rect.height, 60.0);

    let rects: Vec<_> = compiled.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 3);

    // Left slot flush left
    assert_eq!(rects[0].rect.x, 20.0);
    assert_eq!(rects[0].rect.y, 30.0); // 10 + (60 - 20) / 2

    // Center slot dead-center regardless of asymmetric left/right widths!
    assert_eq!(rects[1].rect.x, 220.0); // 20 + (500 - 100) / 2
    assert_eq!(rects[1].rect.y, 20.0); // 10 + (60 - 40) / 2

    // Right slot flush right
    assert_eq!(rects[2].rect.x, 360.0); // 20 + 500 - 160
    assert_eq!(rects[2].rect.x + rects[2].rect.width, 520.0);
    assert_eq!(rects[2].rect.y, 25.0); // 10 + (60 - 30) / 2
}

#[test]
fn test_hthree_slots_explicit_height_and_vstack_stretch_composition() {
    let compiled = compile_ok(
        r#"
        \use std:layout/VStackStretch
        \use std:layout/HThreeSlots
        \use std:Align

        \VStackStretch(x: 10px, y: 20px, width: 600px, gap: 12px) {
            \HThreeSlots(align: Align.Center) {
                \Rect(width: 50px, height: 20px, color: #3b82f6)
                \Rect(width: 120px, height: 30px, color: #10b981)
                \Rect(width: 90px, height: 24px, color: #f59e0b)
            }
            \HThreeSlots(height: 80px, align: Align.Bottom) {
                \Rect(width: 40px, height: 20px, color: #3b82f6)
                \Rect(width: 80px, height: 40px, color: #10b981)
                \Rect(width: 60px, height: 30px, color: #f59e0b)
            }
        }
        "#,
    );

    let bars: Vec<_> = compiled.layout.nodes.iter().filter(|n| n.name == "HThreeSlots").collect();
    assert_eq!(bars.len(), 2);
    assert_eq!(bars[0].rect.width, 600.0);
    assert_eq!(bars[0].rect.height, 30.0);
    assert_eq!(bars[1].rect.width, 600.0);
    assert_eq!(bars[1].rect.height, 80.0);

    let rects: Vec<_> = compiled.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    // Row 0 (x=10, y=20, w=600, h=30)
    assert_eq!(rects[0].rect.x, 10.0);
    assert_eq!(rects[1].rect.x, 250.0); // 10 + (600 - 120) / 2
    assert_eq!(rects[2].rect.x, 520.0); // 10 + 600 - 90

    // Row 1 (x=10, y=62, w=600, h=80, Align.Bottom)
    assert_eq!(rects[3].rect.x, 10.0);
    assert_eq!(rects[3].rect.y, 122.0); // 62 + 80 - 20
    assert_eq!(rects[4].rect.x, 270.0); // 10 + (600 - 80) / 2
    assert_eq!(rects[4].rect.y, 102.0); // 62 + 80 - 40
    assert_eq!(rects[5].rect.x, 550.0); // 10 + 600 - 60
    assert_eq!(rects[5].rect.y, 112.0); // 62 + 80 - 30
}

#[test]
fn test_vthree_slots_asymmetric_exact_centering_and_alignment() {
    // Intrinsic width + min_width + Align.Center
    let intrinsic = compile_ok(
        r#"
        \use std:layout/VThreeSlots
        \use std:Align

        \VThreeSlots(x: 10px, y: 15px, height: 400px, min_width: 180px, min_gap: 10px, align: Align.Center) {
            \Rect(width: 60px, height: 30px, color: #3b82f6)
            \Rect(width: 100px, height: 80px, color: #10b981)
            \Rect(width: 120px, height: 120px, color: #f59e0b)
        }
        "#,
    );

    let container = intrinsic.layout.nodes.iter().find(|n| n.name == "VThreeSlots").unwrap();
    assert_eq!(container.rect.width, 180.0);
    assert_eq!(container.rect.height, 400.0);

    let rects: Vec<_> = intrinsic.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects[0].rect.y, 15.0);
    assert_eq!(rects[0].rect.x, 70.0); // 10 + (180 - 60) / 2
    assert_eq!(rects[1].rect.y, 175.0); // 15 + (400 - 80) / 2
    assert_eq!(rects[1].rect.x, 50.0); // 10 + (180 - 100) / 2
    assert_eq!(rects[2].rect.y, 295.0); // 15 + 400 - 120
    assert_eq!(rects[2].rect.x, 40.0); // 10 + (180 - 120) / 2

    // Explicit width + Align.Right
    let explicit = compile_ok(
        r#"
        \use std:layout/VThreeSlots
        \use std:Align

        \VThreeSlots(x: 0, y: 0, width: 200px, height: 300px, align: Align.Right) {
            \Rect(width: 50px, height: 40px, color: #3b82f6)
            \Rect(width: 80px, height: 60px, color: #10b981)
            \Rect(width: 100px, height: 40px, color: #f59e0b)
        }
        "#,
    );
    let rects: Vec<_> = explicit.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects[0].rect.x, 150.0);
    assert_eq!(rects[0].rect.y, 0.0);
    assert_eq!(rects[1].rect.x, 120.0);
    assert_eq!(rects[1].rect.y, 120.0); // (300 - 60) / 2
    assert_eq!(rects[2].rect.x, 100.0);
    assert_eq!(rects[2].rect.y, 260.0); // 300 - 40
}

#[test]
fn test_three_slots_arity_overload_and_overlap_assertions() {
    let assert_layout_err = |label: &str, input: &str| {
        let err = compile_res(input);
        assert!(
            matches!(
                err,
                Err(CompileError::LayoutAssertionViolated { .. })
                    | Err(CompileError::AssertionFailed { .. })
            ),
            "Expected layout assertion error for {}, got {:?}",
            label,
            err
        );
    };

    // Wrong arity (2 children and 4 children)
    assert_layout_err(
        "HThreeSlots with 2 children",
        r#"
        \use std:layout/HThreeSlots
        \HThreeSlots(x: 0, y: 0, width: 400px) {
            \Rect(width: 40px, height: 20px, color: #000000)
            \Rect(width: 40px, height: 20px, color: #000000)
        }
        "#,
    );
    assert_layout_err(
        "HThreeSlots with 4 children",
        r#"
        \use std:layout/HThreeSlots
        \HThreeSlots(x: 0, y: 0, width: 400px) {
            \Rect(width: 40px, height: 20px, color: #000000)
            \Rect(width: 40px, height: 20px, color: #000000)
            \Rect(width: 40px, height: 20px, color: #000000)
            \Rect(width: 40px, height: 20px, color: #000000)
        }
        "#,
    );
    assert_layout_err(
        "VThreeSlots with 2 children",
        r#"
        \use std:layout/VThreeSlots
        \VThreeSlots(x: 0, y: 0, height: 400px) {
            \Rect(width: 40px, height: 20px, color: #000000)
            \Rect(width: 40px, height: 20px, color: #000000)
        }
        "#,
    );

    // Missing required major-axis length or conflicting min_* + explicit length
    assert!(compile_res(
        r#"
        \use std:layout/HThreeSlots
        \HThreeSlots(x: 0, y: 0) {
            \Rect(width: 20px, height: 20px, color: #000000)
            \Rect(width: 20px, height: 20px, color: #000000)
            \Rect(width: 20px, height: 20px, color: #000000)
        }
        "#,
    )
    .is_err());

    assert!(compile_res(
        r#"
        \use std:layout/HThreeSlots
        \HThreeSlots(x: 0, y: 0, width: 400px, height: 60px, min_height: 30px) {
            \Rect(width: 20px, height: 20px, color: #000000)
            \Rect(width: 20px, height: 20px, color: #000000)
            \Rect(width: 20px, height: 20px, color: #000000)
        }
        "#,
    )
    .is_err());

    assert!(compile_res(
        r#"
        \use std:layout/VThreeSlots
        \VThreeSlots(x: 0, y: 0, width: 100px, min_width: 50px, height: 400px) {
            \Rect(width: 20px, height: 20px, color: #000000)
            \Rect(width: 20px, height: 20px, color: #000000)
            \Rect(width: 20px, height: 20px, color: #000000)
        }
        "#,
    )
    .is_err());

    // Exact boundary passes: width=400, center=100 => each side has 150px.
    // With min_gap=10, left=140 (exact!) and right=140 (exact!) must pass.
    let _ = compile_ok(
        r#"
        \use std:layout/HThreeSlots
        \HThreeSlots(x: 10px, y: 0, width: 400px, min_gap: 10px) {
            \Rect(width: 140px, height: 20px, color: #000000)
            \Rect(width: 100px, height: 20px, color: #000000)
            \Rect(width: 140px, height: 20px, color: #000000)
        }
        "#,
    );

    // Left-center violation by 1px (even when right side is tiny!)
    assert_layout_err(
        "HThreeSlots left-center min_gap violation",
        r#"
        \use std:layout/HThreeSlots
        \HThreeSlots(x: 10px, y: 0, width: 400px, min_gap: 10px) {
            \Rect(width: 141px, height: 20px, color: #000000)
            \Rect(width: 100px, height: 20px, color: #000000)
            \Rect(width: 20px, height: 20px, color: #000000)
        }
        "#,
    );

    // Center-right violation by 1px (even when left side is tiny!)
    assert_layout_err(
        "HThreeSlots center-right min_gap violation",
        r#"
        \use std:layout/HThreeSlots
        \HThreeSlots(x: 10px, y: 0, width: 400px, min_gap: 10px) {
            \Rect(width: 20px, height: 20px, color: #000000)
            \Rect(width: 100px, height: 20px, color: #000000)
            \Rect(width: 141px, height: 20px, color: #000000)
        }
        "#,
    );

    // VThreeSlots top-center and center-bottom violations
    assert_layout_err(
        "VThreeSlots top-center min_gap violation",
        r#"
        \use std:layout/VThreeSlots
        \VThreeSlots(x: 0, y: 10px, height: 300px, min_gap: 10px) {
            \Rect(width: 40px, height: 91px, color: #000000)
            \Rect(width: 40px, height: 100px, color: #000000)
            \Rect(width: 40px, height: 20px, color: #000000)
        }
        "#,
    );

    assert_layout_err(
        "VThreeSlots center-bottom min_gap violation",
        r#"
        \use std:layout/VThreeSlots
        \VThreeSlots(x: 0, y: 10px, height: 300px, min_gap: 10px) {
            \Rect(width: 40px, height: 20px, color: #000000)
            \Rect(width: 40px, height: 100px, color: #000000)
            \Rect(width: 40px, height: 91px, color: #000000)
        }
        "#,
    );

    // Off-axis overflow on explicit height / explicit width
    assert_layout_err(
        "HThreeSlots off-axis height overflow",
        r#"
        \use std:layout/HThreeSlots
        \HThreeSlots(x: 0, y: 0, width: 400px, height: 30px) {
            \Rect(width: 40px, height: 20px, color: #000000)
            \Rect(width: 40px, height: 50px, color: #000000)
            \Rect(width: 40px, height: 20px, color: #000000)
        }
        "#,
    );

    assert_layout_err(
        "VThreeSlots off-axis width overflow",
        r#"
        \use std:layout/VThreeSlots
        \VThreeSlots(x: 0, y: 0, width: 50px, height: 400px) {
            \Rect(width: 40px, height: 20px, color: #000000)
            \Rect(width: 80px, height: 20px, color: #000000)
            \Rect(width: 40px, height: 20px, color: #000000)
        }
        "#,
    );

    // Responsive viewport verification: center=100, right=140, min_gap=10 -> needs min_width >= 400
    let _ = compile_ok(
        r#"
        \use std:layout/HThreeSlots
        \Window(min_width: 400px)
        \HThreeSlots(x: 0, y: 0, width: window.width, min_gap: 10px) {
            \Rect(width: 40px, height: 20px, color: #000000)
            \Rect(width: 100px, height: 20px, color: #000000)
            \Rect(width: 140px, height: 20px, color: #000000)
        }
        "#,
    );

    assert_layout_err(
        "HThreeSlots responsive min_width too narrow",
        r#"
        \use std:layout/HThreeSlots
        \Window(min_width: 398px)
        \HThreeSlots(x: 0, y: 0, width: window.width, min_gap: 10px) {
            \Rect(width: 40px, height: 20px, color: #000000)
            \Rect(width: 100px, height: 20px, color: #000000)
            \Rect(width: 140px, height: 20px, color: #000000)
        }
        "#,
    );
}
