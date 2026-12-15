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
fn test_hspread_between_two_three_and_one_child() {
    // 2 children (default mode = Between): flush left and flush right
    let two = compile_ok(
        r#"
        \use std:layout/HSpread

        \HSpread(x: 20px, y: 10px, width: 400px, min_gap: 16px) {
            \Rect(width: 100px, height: 40px, color: #3b82f6)
            \Rect(width: 60px, height: 30px, color: #10b981)
        }
        "#,
    );
    let rects: Vec<_> = two.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].rect.x, 20.0);
    assert_eq!(rects[1].rect.x, 360.0); // 20 + 400 - 60
    assert_eq!(rects[1].rect.x + rects[1].rect.width, 420.0);

    let spread = two.layout.nodes.iter().find(|n| n.name == "HSpread").unwrap();
    assert_eq!(spread.rect.width, 400.0);
    assert_eq!(spread.rect.height, 40.0);

    // 3 children: equal gaps between adjacent items, flush start and end
    let three = compile_ok(
        r#"
        \use std:layout/HSpread

        \HSpread(x: 0, y: 0, width: 400px) {
            \Rect(width: 50px, height: 20px, color: #3b82f6)
            \Rect(width: 100px, height: 20px, color: #10b981)
            \Rect(width: 50px, height: 20px, color: #f59e0b)
        }
        "#,
    );
    let rects: Vec<_> = three.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 3);
    // free = 400 - 200 = 200, gap = 100
    assert_eq!(rects[0].rect.x, 0.0);
    assert_eq!(rects[1].rect.x, 150.0);
    assert_eq!(rects[2].rect.x, 350.0);

    // 1 child in Between mode: start-aligned
    let one = compile_ok(
        r#"
        \use std:layout/HSpread

        \HSpread(x: 30px, y: 15px, width: 400px, min_gap: 20px) {
            \Rect(width: 80px, height: 25px, color: #3b82f6)
        }
        "#,
    );
    let rects: Vec<_> = one.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 1);
    assert_eq!(rects[0].rect.x, 30.0);
}

#[test]
fn test_hspread_evenly_and_around_modes() {
    // Evenly with 2 children: free = 400 - 100 = 300 -> 3 equal gaps of 100
    let evenly = compile_ok(
        r#"
        \use std:layout/HSpread
        \use std:layout/Spread

        \HSpread(x: 10px, y: 0, width: 400px, mode: Spread.Evenly, min_gap: 20px) {
            \Rect(width: 50px, height: 20px, color: #3b82f6)
            \Rect(width: 50px, height: 20px, color: #10b981)
        }
        "#,
    );
    let rects: Vec<_> = evenly.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects[0].rect.x, 110.0); // 10 + 100
    assert_eq!(rects[1].rect.x, 260.0); // 110 + 50 + 100 -> right edge 310 (100 from 410)

    // Evenly with 1 child: centered (2 equal outer gaps of 150)
    let evenly_one = compile_ok(
        r#"
        \use std:layout/HSpread
        \use std:layout/Spread

        \HSpread(x: 0, y: 0, width: 400px, mode: Spread.Evenly, min_gap: 10px) {
            \Rect(width: 100px, height: 20px, color: #3b82f6)
        }
        "#,
    );
    let rects: Vec<_> = evenly_one.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects[0].rect.x, 150.0);

    // Around with 2 children: free = 400 - 100 = 300 -> step_gap = 150, outer = 75
    let around = compile_ok(
        r#"
        \use std:layout/HSpread
        \use std:layout/Spread

        \HSpread(x: 0, y: 0, width: 400px, mode: Spread.Around, min_gap: 20px) {
            \Rect(width: 50px, height: 20px, color: #3b82f6)
            \Rect(width: 50px, height: 20px, color: #10b981)
        }
        "#,
    );
    let rects: Vec<_> = around.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects[0].rect.x, 75.0);
    assert_eq!(rects[1].rect.x, 275.0); // 75 + 50 + 150 -> right edge 325 (75 from 400)

    // Around with 1 child: centered (outer margins = (400 - 100) / 2 = 150)
    let around_one = compile_ok(
        r#"
        \use std:layout/HSpread
        \use std:layout/Spread

        \HSpread(x: 0, y: 0, width: 400px, mode: Spread.Around) {
            \Rect(width: 100px, height: 20px, color: #3b82f6)
        }
        "#,
    );
    let rects: Vec<_> = around_one.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects[0].rect.x, 150.0);
}

#[test]
fn test_hspread_cross_axis_alignment_and_vstack_stretch_composition() {
    let compiled = compile_ok(
        r#"
        \use std:layout/VStackStretch
        \use std:layout/HSpread
        \use std:Align

        \VStackStretch(x: 20px, y: 10px, width: 500px, gap: 10px) {
            \HSpread(min_height: 60px, align: Align.Center) {
                \Rect(width: 100px, height: 20px, color: #3b82f6)
                \Rect(width: 80px, height: 40px, color: #10b981)
            }
            \HSpread(height: 80px, align: Align.Bottom) {
                \Rect(width: 60px, height: 30px, color: #ef4444)
                \Rect(width: 60px, height: 50px, color: #f59e0b)
            }
        }
        "#,
    );
    let hspreads: Vec<_> = compiled.layout.nodes.iter().filter(|n| n.name == "HSpread").collect();
    assert_eq!(hspreads.len(), 2);
    assert_eq!(hspreads[0].rect.width, 500.0);
    assert_eq!(hspreads[0].rect.height, 60.0);
    assert_eq!(hspreads[1].rect.width, 500.0);
    assert_eq!(hspreads[1].rect.height, 80.0);

    let rects: Vec<_> = compiled.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    // Row 0 (y = 10, height = 60, Center):
    assert_eq!(rects[0].rect.x, 20.0);
    assert_eq!(rects[0].rect.y, 30.0); // 10 + (60 - 20)/2
    assert_eq!(rects[1].rect.x, 440.0); // 20 + 500 - 80
    assert_eq!(rects[1].rect.y, 20.0); // 10 + (60 - 40)/2

    // Row 1 (y = 80, height = 80, Bottom):
    assert_eq!(rects[2].rect.x, 20.0);
    assert_eq!(rects[2].rect.y, 130.0); // 80 + 80 - 30
    assert_eq!(rects[3].rect.x, 460.0); // 20 + 500 - 60
    assert_eq!(rects[3].rect.y, 110.0); // 80 + 80 - 50
}

#[test]
fn test_vspread_modes_and_alignment() {
    // Between (2 children) with explicit width and Align.Right
    let between = compile_ok(
        r#"
        \use std:layout/VSpread
        \use std:Align

        \VSpread(x: 10px, y: 20px, width: 200px, height: 300px, align: Align.Right, min_gap: 10px) {
            \Rect(width: 80px, height: 40px, color: #3b82f6)
            \Rect(width: 120px, height: 60px, color: #10b981)
        }
        "#,
    );
    let rects: Vec<_> = between.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects[0].rect.y, 20.0);
    assert_eq!(rects[0].rect.x, 130.0); // 10 + 200 - 80
    assert_eq!(rects[1].rect.y, 260.0); // 20 + 300 - 60
    assert_eq!(rects[1].rect.x, 90.0); // 10 + 200 - 120

    // Evenly (2 children) with intrinsic width + min_width and Align.Center
    let evenly = compile_ok(
        r#"
        \use std:layout/VSpread
        \use std:layout/Spread
        \use std:Align

        \VSpread(x: 0, y: 0, height: 300px, min_width: 160px, align: Align.Center, mode: Spread.Evenly) {
            \Rect(width: 80px, height: 60px, color: #3b82f6)
            \Rect(width: 100px, height: 60px, color: #10b981)
        }
        "#,
    );
    let vspread = evenly.layout.nodes.iter().find(|n| n.name == "VSpread").unwrap();
    assert_eq!(vspread.rect.width, 160.0);
    assert_eq!(vspread.rect.height, 300.0);

    let rects: Vec<_> = evenly.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    // free = 300 - 120 = 180 -> 3 gaps of 60
    assert_eq!(rects[0].rect.y, 60.0);
    assert_eq!(rects[0].rect.x, 40.0); // (160 - 80) / 2
    assert_eq!(rects[1].rect.y, 180.0); // 60 + 60 + 60 -> bottom 240 (60 from 300)
    assert_eq!(rects[1].rect.x, 30.0); // (160 - 100) / 2

    // Around (2 children): free = 300 - 100 = 200 -> step = 100, outer = 50
    let around = compile_ok(
        r#"
        \use std:layout/VSpread
        \use std:layout/Spread

        \VSpread(x: 0, y: 0, height: 300px, mode: Spread.Around) {
            \Rect(width: 50px, height: 50px, color: #3b82f6)
            \Rect(width: 50px, height: 50px, color: #10b981)
        }
        "#,
    );
    let rects: Vec<_> = around.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects[0].rect.y, 50.0);
    assert_eq!(rects[1].rect.y, 200.0); // 50 + 50 + 100

    // 1 child in Between mode: start-aligned at top
    let one = compile_ok(
        r#"
        \use std:layout/VSpread

        \VSpread(x: 0, y: 25px, height: 300px, min_gap: 40px) {
            \Rect(width: 50px, height: 60px, color: #3b82f6)
        }
        "#,
    );
    let rects: Vec<_> = one.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects[0].rect.y, 25.0);
}

#[test]
fn test_spread_compile_and_layout_assertions() {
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

    // Missing required major-axis length is rejected at compile time
    assert!(compile_res(
        r#"
        \use std:layout/HSpread
        \HSpread(x: 0, y: 0) {
            \Rect(width: 50px, height: 20px, color: #000000)
        }
        "#,
    )
    .is_err());

    assert!(compile_res(
        r#"
        \use std:layout/VSpread
        \VSpread(x: 0, y: 0) {
            \Rect(width: 50px, height: 20px, color: #000000)
        }
        "#,
    )
    .is_err());

    // Passing both height and min_height on HSpread (or width and min_width on VSpread) is rejected
    assert!(compile_res(
        r#"
        \use std:layout/HSpread
        \HSpread(x: 0, y: 0, width: 300px, height: 60px, min_height: 40px) {
            \Rect(width: 50px, height: 20px, color: #000000)
        }
        "#,
    )
    .is_err());

    assert!(compile_res(
        r#"
        \use std:layout/VSpread
        \VSpread(x: 0, y: 0, width: 200px, min_width: 100px, height: 300px) {
            \Rect(width: 50px, height: 20px, color: #000000)
        }
        "#,
    )
    .is_err());

    // HSpread Between min_gap violation (60 + 60 + 30 = 150 > 140)
    assert_layout_err(
        "HSpread Between min_gap overflow",
        r#"
        \use std:layout/HSpread
        \HSpread(x: 0, y: 0, width: 140px, min_gap: 30px) {
            \Rect(width: 60px, height: 20px, color: #000000)
            \Rect(width: 60px, height: 20px, color: #000000)
        }
        "#,
    );

    // HSpread Evenly min_gap violation (50 + 50 + 3*20 = 160 > 150)
    assert_layout_err(
        "HSpread Evenly min_gap overflow",
        r#"
        \use std:layout/HSpread
        \use std:layout/Spread
        \HSpread(x: 0, y: 0, width: 150px, min_gap: 20px, mode: Spread.Evenly) {
            \Rect(width: 50px, height: 20px, color: #000000)
            \Rect(width: 50px, height: 20px, color: #000000)
        }
        "#,
    );

    // HSpread Around min_gap violation (50 + 50 + 2*30 = 160 > 150)
    assert_layout_err(
        "HSpread Around min_gap overflow",
        r#"
        \use std:layout/HSpread
        \use std:layout/Spread
        \HSpread(x: 0, y: 0, width: 150px, min_gap: 30px, mode: Spread.Around) {
            \Rect(width: 50px, height: 20px, color: #000000)
            \Rect(width: 50px, height: 20px, color: #000000)
        }
        "#,
    );

    // HSpread off-axis overflow
    assert_layout_err(
        "HSpread off-axis height overflow",
        r#"
        \use std:layout/HSpread
        \HSpread(x: 0, y: 0, width: 300px, height: 30px) {
            \Rect(width: 50px, height: 50px, color: #000000)
        }
        "#,
    );

    // VSpread Between min_gap violation (80 + 80 + 50 = 210 > 200)
    assert_layout_err(
        "VSpread Between min_gap overflow",
        r#"
        \use std:layout/VSpread
        \VSpread(x: 0, y: 0, height: 200px, min_gap: 50px) {
            \Rect(width: 50px, height: 80px, color: #000000)
            \Rect(width: 50px, height: 80px, color: #000000)
        }
        "#,
    );

    // VSpread off-axis overflow
    assert_layout_err(
        "VSpread off-axis width overflow",
        r#"
        \use std:layout/VSpread
        \VSpread(x: 0, y: 0, width: 80px, height: 300px) {
            \Rect(width: 120px, height: 40px, color: #000000)
        }
        "#,
    );

    // Responsive viewport assertion check: passes with sufficient min_width, fails when too narrow
    let _ = compile_ok(
        r#"
        \use std:layout/HSpread
        \Window(min_width: 240px)
        \HSpread(x: 0, y: 0, width: window.width, min_gap: 40px) {
            \Rect(width: 100px, height: 30px, color: #000000)
            \Rect(width: 100px, height: 30px, color: #000000)
        }
        "#,
    );

    assert_layout_err(
        "HSpread responsive window min_width too narrow for min_gap",
        r#"
        \use std:layout/HSpread
        \Window(min_width: 220px)
        \HSpread(x: 0, y: 0, width: window.width, min_gap: 40px) {
            \Rect(width: 100px, height: 30px, color: #000000)
            \Rect(width: 100px, height: 30px, color: #000000)
        }
        "#,
    );
}

#[test]
fn test_hspread_stretch_and_vspread_stretch() {
    // HSpreadStretch pushes height: 52px to every child while spreading horizontally
    let hstretch = compile_ok(
        r#"
        \use std:layout/HSpreadStretch
        \use std:layout/Spread

        \HSpreadStretch(x: 10px, y: 20px, width: 400px, height: 52px, min_gap: 20px, mode: Spread.Between) {
            \Rect(width: 80px, color: #3b82f6)
            \Rect(width: 100px, color: #10b981)
        }
        "#,
    );
    let rects: Vec<_> = hstretch.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].rect.x, 10.0);
    assert_eq!(rects[0].rect.y, 20.0);
    assert_eq!(rects[0].rect.width, 80.0);
    assert_eq!(rects[0].rect.height, 52.0);
    assert_eq!(rects[1].rect.x, 310.0); // 10 + 400 - 100
    assert_eq!(rects[1].rect.y, 20.0);
    assert_eq!(rects[1].rect.width, 100.0);
    assert_eq!(rects[1].rect.height, 52.0);

    // VSpreadStretch sidebar pattern: pushes width: 240px to top nav and bottom footer
    let vstretch = compile_ok(
        r#"
        \use std:layout/VSpreadStretch
        \use std:layout/VStackStretch
        \use std:layout/Spread

        \VSpreadStretch(x: 0, y: 0, width: 240px, height: 500px, min_gap: 20px, mode: Spread.Between) {
            \VStackStretch(gap: 8px) {
                \Rect(height: 30px, color: #3b82f6)
                \Rect(height: 30px, color: #6366f1)
            }
            \Rect(height: 44px, color: #10b981)
        }
        "#,
    );
    let rects: Vec<_> = vstretch.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 3);
    // Top VStackStretch children stretched to 240px
    assert_eq!(rects[0].rect.width, 240.0);
    assert_eq!(rects[0].rect.y, 0.0);
    assert_eq!(rects[1].rect.width, 240.0);
    assert_eq!(rects[1].rect.y, 38.0);
    // Bottom footer pinned to 500 - 44 = 456 and stretched to 240px
    assert_eq!(rects[2].rect.width, 240.0);
    assert_eq!(rects[2].rect.y, 456.0);

    // Overflow assertions on HSpreadStretch and VSpreadStretch (both axes)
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

    assert_layout_err(
        "HSpreadStretch off-axis height overflow",
        r#"
        \use std:layout/HSpreadStretch
        \HSpreadStretch(x: 0, y: 0, width: 400px, height: 40px) {
            \Rect(width: 80px, height: 60px, color: #000000)
            \Rect(width: 80px, color: #000000)
        }
        "#,
    );

    assert_layout_err(
        "HSpreadStretch min_gap overflow",
        r#"
        \use std:layout/HSpreadStretch
        \HSpreadStretch(x: 0, y: 0, width: 150px, height: 40px, min_gap: 20px) {
            \Rect(width: 80px, color: #000000)
            \Rect(width: 80px, color: #000000)
        }
        "#,
    );

    assert_layout_err(
        "VSpreadStretch off-axis width overflow",
        r#"
        \use std:layout/VSpreadStretch
        \VSpreadStretch(x: 0, y: 0, width: 100px, height: 400px) {
            \Rect(width: 140px, height: 40px, color: #000000)
            \Rect(height: 40px, color: #000000)
        }
        "#,
    );

    assert_layout_err(
        "VSpreadStretch min_gap overflow",
        r#"
        \use std:layout/VSpreadStretch
        \VSpreadStretch(x: 0, y: 0, width: 200px, height: 150px, min_gap: 30px) {
            \Rect(height: 70px, color: #000000)
            \Rect(height: 70px, color: #000000)
        }
        "#,
    );
}
