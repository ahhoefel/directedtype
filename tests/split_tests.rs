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
fn test_hsplit_equal_columns_alignment_and_track_locking() {
    // 3 equal columns inside VStackStretch (width=632, gap=16 -> col_w = (632 - 32)/3 = 200)
    // Includes a narrower child in column 1 to verify column 2 stays locked to its track!
    let compiled = compile_ok(
        r#"
        \use std:layout/VStackStretch
        \use std:layout/HSplit
        \use std:Align

        \VStackStretch(x: 10px, y: 20px, width: 632px, gap: 12px) {
            \HSplit(gap: 16px, min_height: 60px, align: Align.Center) {
                \Rect(height: 20px, color: #3b82f6)
                \Rect(width: 80px, height: 40px, color: #10b981)
                \Rect(height: 30px, color: #f59e0b)
            }
            \HSplit(height: 80px, gap: 16px, align: Align.Bottom) {
                \Rect(height: 30px, color: #ef4444)
                \Rect(height: 50px, color: #8b5cf6)
            }
        }
        "#,
    );

    let splits: Vec<_> = compiled.layout.nodes.iter().filter(|n| n.name == "HSplit").collect();
    assert_eq!(splits.len(), 2);
    assert_eq!(splits[0].rect.width, 632.0);
    assert_eq!(splits[0].rect.height, 60.0);
    assert_eq!(splits[1].rect.width, 632.0);
    assert_eq!(splits[1].rect.height, 80.0);

    let rects: Vec<_> = compiled.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    // Row 0 (x=10, y=20, col_w=200, gap=16, height=60, Align.Center):
    assert_eq!(rects[0].rect.x, 10.0);
    assert_eq!(rects[0].rect.width, 200.0);
    assert_eq!(rects[0].rect.y, 40.0); // 20 + (60 - 20)/2

    // Column 1 has explicit width 80px, still starts at 10 + 216 = 226
    assert_eq!(rects[1].rect.x, 226.0);
    assert_eq!(rects[1].rect.width, 80.0);
    assert_eq!(rects[1].rect.y, 30.0); // 20 + (60 - 40)/2

    // Column 2 stays locked to 226 + 216 = 442 (NOT shifted left by column 1's 80px width!)
    assert_eq!(rects[2].rect.x, 442.0);
    assert_eq!(rects[2].rect.width, 200.0);
    assert_eq!(rects[2].rect.y, 35.0); // 20 + (60 - 30)/2

    // Row 1 (y=92, 2 cols: col_w = (632 - 16)/2 = 308, height=80, Align.Bottom):
    assert_eq!(rects[3].rect.x, 10.0);
    assert_eq!(rects[3].rect.width, 308.0);
    assert_eq!(rects[3].rect.y, 142.0); // 92 + 80 - 30
    assert_eq!(rects[4].rect.x, 334.0); // 10 + 308 + 16
    assert_eq!(rects[4].rect.width, 308.0);
    assert_eq!(rects[4].rect.y, 122.0); // 92 + 80 - 50
}

#[test]
fn test_hsplit_stretch_pushes_both_axes() {
    // 3 equal tabs inside 320x44 with gap=10 -> col_w = (320 - 20)/3 = 100, height = 44
    let compiled = compile_ok(
        r#"
        \use std:layout/HSplitStretch

        \HSplitStretch(x: 15px, y: 25px, width: 320px, height: 44px, gap: 10px) {
            \Rect(color: #3b82f6)
            \Rect(color: #10b981)
            \Rect(color: #f59e0b)
        }
        "#,
    );

    let rects: Vec<_> = compiled.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 3);
    for (i, r) in rects.iter().enumerate() {
        assert_eq!(r.rect.x, 15.0 + (i as f64) * 110.0);
        assert_eq!(r.rect.y, 25.0);
        assert_eq!(r.rect.width, 100.0);
        assert_eq!(r.rect.height, 44.0);
    }
}

#[test]
fn test_vsplit_and_vsplit_stretch() {
    // VSplit intrinsic width + min_width + Align.Center + track-locking with shorter child
    // height = 320, gap = 10, 3 rows -> row_h = (320 - 20)/3 = 100
    let vsplit = compile_ok(
        r#"
        \use std:layout/VSplit
        \use std:Align

        \VSplit(x: 10px, y: 20px, height: 320px, gap: 10px, min_width: 160px, align: Align.Center) {
            \Rect(width: 80px, color: #3b82f6)
            \Rect(width: 120px, height: 40px, color: #10b981)
            \Rect(width: 100px, color: #f59e0b)
        }
        "#,
    );
    let container = vsplit.layout.nodes.iter().find(|n| n.name == "VSplit").unwrap();
    assert_eq!(container.rect.width, 160.0);
    assert_eq!(container.rect.height, 320.0);

    let rects: Vec<_> = vsplit.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects[0].rect.x, 50.0); // 10 + (160 - 80)/2
    assert_eq!(rects[0].rect.y, 20.0);
    assert_eq!(rects[0].rect.height, 100.0);

    assert_eq!(rects[1].rect.x, 30.0); // 10 + (160 - 120)/2
    assert_eq!(rects[1].rect.y, 130.0); // 20 + 110
    assert_eq!(rects[1].rect.height, 40.0);

    // Row 2 stays locked to 130 + 110 = 240 despite Row 1's 40px height override!
    assert_eq!(rects[2].rect.x, 40.0); // 10 + (160 - 100)/2
    assert_eq!(rects[2].rect.y, 240.0);
    assert_eq!(rects[2].rect.height, 100.0);

    // VSplitStretch pushes both width and row_h to every child
    let vstretch = compile_ok(
        r#"
        \use std:layout/VSplitStretch

        \VSplitStretch(x: 5px, y: 10px, width: 220px, height: 210px, gap: 10px) {
            \Rect(color: #3b82f6)
            \Rect(color: #10b981)
        }
        "#,
    );
    let rects: Vec<_> = vstretch.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].rect.x, 5.0);
    assert_eq!(rects[0].rect.y, 10.0);
    assert_eq!(rects[0].rect.width, 220.0);
    assert_eq!(rects[0].rect.height, 100.0);
    assert_eq!(rects[1].rect.x, 5.0);
    assert_eq!(rects[1].rect.y, 120.0);
    assert_eq!(rects[1].rect.width, 220.0);
    assert_eq!(rects[1].rect.height, 100.0);
}

#[test]
fn test_split_assertions_and_overload_guards() {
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

    // Missing required bounds or conflicting min_* + explicit
    assert!(compile_res(
        r#"
        \use std:layout/HSplit
        \HSplit(x: 0, y: 0) { \Rect(height: 20px, color: #000000) }
        "#,
    )
    .is_err());

    assert!(compile_res(
        r#"
        \use std:layout/HSplit
        \HSplit(x: 0, y: 0, width: 300px, height: 60px, min_height: 30px) {
            \Rect(height: 20px, color: #000000)
        }
        "#,
    )
    .is_err());

    assert!(compile_res(
        r#"
        \use std:layout/VSplit
        \VSplit(x: 0, y: 0, width: 100px, min_width: 50px, height: 300px) {
            \Rect(width: 20px, color: #000000)
        }
        "#,
    )
    .is_err());

    // Gaps exceed container width / height
    assert_layout_err(
        "HSplit gaps exceed width",
        r#"
        \use std:layout/HSplit
        \HSplit(x: 0, y: 0, width: 30px, gap: 20px) {
            \Rect(height: 20px, color: #000000)
            \Rect(height: 20px, color: #000000)
            \Rect(height: 20px, color: #000000)
        }
        "#,
    );

    assert_layout_err(
        "VSplit gaps exceed height",
        r#"
        \use std:layout/VSplit
        \VSplit(x: 0, y: 0, height: 30px, gap: 20px) {
            \Rect(width: 20px, color: #000000)
            \Rect(width: 20px, color: #000000)
            \Rect(width: 20px, color: #000000)
        }
        "#,
    );

    // Child overriding width wider than computed col_w
    assert_layout_err(
        "HSplit child overrides width wider than col_w",
        r#"
        \use std:layout/HSplit
        \HSplit(x: 0, y: 0, width: 200px, gap: 0px) {
            \Rect(width: 120px, height: 20px, color: #000000)
            \Rect(height: 20px, color: #000000)
        }
        "#,
    );

    // HSplitStretch off-axis height overflow
    assert_layout_err(
        "HSplitStretch child overrides height taller than container",
        r#"
        \use std:layout/HSplitStretch
        \HSplitStretch(x: 0, y: 0, width: 200px, height: 40px) {
            \Rect(height: 60px, color: #000000)
            \Rect(color: #000000)
        }
        "#,
    );

    // VSplitStretch off-axis width overflow & main-axis row_h overflow
    assert_layout_err(
        "VSplitStretch child overrides width wider than container",
        r#"
        \use std:layout/VSplitStretch
        \VSplitStretch(x: 0, y: 0, width: 100px, height: 200px) {
            \Rect(width: 140px, color: #000000)
            \Rect(color: #000000)
        }
        "#,
    );

    assert_layout_err(
        "VSplitStretch child overrides height taller than row_h",
        r#"
        \use std:layout/VSplitStretch
        \VSplitStretch(x: 0, y: 0, width: 100px, height: 200px) {
            \Rect(height: 120px, color: #000000)
            \Rect(color: #000000)
        }
        "#,
    );
}
