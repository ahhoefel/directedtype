use directedtype::compiler::compiled::CompiledDocument;
use directedtype::compiler::error::CompileError;
use directedtype::component::ComponentRegistry;
use directedtype::parse;
use std::path::Path;

fn compile_ok(input: &str) -> CompiledDocument {
    compile_at(input, 800.0, 600.0)
}

fn compile_at(input: &str, w: f64, h: f64) -> CompiledDocument {
    let doc = parse(input).expect("parse ok");
    let registry = ComponentRegistry::standard();
    CompiledDocument::compile_with_registry(
        &doc,
        w,
        h,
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
fn test_max_width_clamping_alignment_and_composition() {
    // 1. Wide container (800px > max_width 500px): clamps to 500px and centers by default
    let wide = compile_ok(
        r#"
        \use std:layout/MaxWidth
        \use std:layout/VStackStretch

        \MaxWidth(x: 20px, y: 10px, width: 800px, max_width: 500px) {
            \VStackStretch(gap: 10px) {
                \Rect(height: 30px, color: #3b82f6)
                \Rect(height: 40px, color: #10b981)
            }
        }
        "#,
    );
    let mw = wide.layout.nodes.iter().find(|n| n.name == "MaxWidth").unwrap();
    assert_eq!(mw.rect.x, 20.0);
    assert_eq!(mw.rect.y, 10.0);
    assert_eq!(mw.rect.width, 800.0);
    assert_eq!(mw.rect.height, 80.0); // 30 + 10 + 40

    let rects: Vec<_> = wide.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects[0].rect.x, 170.0); // 20 + (800 - 500) / 2
    assert_eq!(rects[0].rect.width, 500.0);
    assert_eq!(rects[1].rect.x, 170.0);
    assert_eq!(rects[1].rect.width, 500.0);

    // 2. Narrow container (360px < max_width 500px): passes full 360px without clamping
    let narrow = compile_ok(
        r#"
        \use std:layout/MaxWidth

        \MaxWidth(x: 20px, y: 10px, width: 360px, max_width: 500px) {
            \Rect(height: 30px, color: #3b82f6)
        }
        "#,
    );
    let rect = narrow.layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert_eq!(rect.rect.x, 20.0);
    assert_eq!(rect.rect.width, 360.0);

    // 3. Align.Left and Align.Right
    let aligned = compile_ok(
        r#"
        \use std:layout/MaxWidth
        \use std:Align

        \MaxWidth(x: 10px, y: 0, width: 400px, max_width: 200px, align: Align.Left) {
            \Rect(height: 20px, color: #3b82f6)
        }
        \MaxWidth(x: 10px, y: 40px, width: 400px, max_width: 200px, align: Align.Right) {
            \Rect(height: 20px, color: #10b981)
        }
        "#,
    );
    let rects: Vec<_> = aligned.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects[0].rect.x, 10.0);
    assert_eq!(rects[0].rect.width, 200.0);
    assert_eq!(rects[1].rect.x, 210.0); // 10 + 400 - 200
    assert_eq!(rects[1].rect.width, 200.0);

    // 4. Overload 2 (explicit height): PadIn -> MaxWidth -> HSpread navbar composition
    let navbar = compile_at(
        r#"
        \use std:Align
        \use std:layout/PadIn
        \use std:layout/MaxWidth
        \use std:layout/HSpread

        \Window(min_width: 400px)

        \PadIn(x: 0, y: 0, width: window.width, height: 52px, padding_x: 16px) {
            \MaxWidth(max_width: 600px) {
                \HSpread(min_gap: 12px, align: Align.Center) {
                    \Rect(width: 80px, height: 24px, color: #3b82f6)
                    \Rect(width: 120px, height: 32px, color: #10b981)
                }
            }
        }
        "#,
        1000.0,
        600.0,
    );
    // PadIn inner width = 968 at x = 16 -> MaxWidth clamps to 600 at x = 16 + (968 - 600)/2 = 200
    let rects: Vec<_> = navbar.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects[0].rect.x, 200.0);
    assert_eq!(rects[0].rect.y, 14.0); // (52 - 24) / 2
    assert_eq!(rects[1].rect.x, 680.0); // 200 + 600 - 120
    assert_eq!(rects[1].rect.y, 10.0); // (52 - 32) / 2
}

#[test]
fn test_max_height_clamping_alignment_and_overloads() {
    // 1. Overload 1 (intrinsic width, bottom-up): tall container clamped to max_height, centered
    let tall = compile_ok(
        r#"
        \use std:layout/MaxHeight

        \MaxHeight(x: 15px, y: 20px, height: 500px, max_height: 300px) {
            \Rect(width: 120px, color: #3b82f6)
        }
        "#,
    );
    let mh = tall.layout.nodes.iter().find(|n| n.name == "MaxHeight").unwrap();
    assert_eq!(mh.rect.width, 120.0);
    assert_eq!(mh.rect.height, 500.0);

    let rect = tall.layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert_eq!(rect.rect.x, 15.0);
    assert_eq!(rect.rect.y, 120.0); // 20 + (500 - 300) / 2
    assert_eq!(rect.rect.height, 300.0);

    // 2. Short container (200px < max_height 300px): passes full 200px
    let short = compile_ok(
        r#"
        \use std:layout/MaxHeight

        \MaxHeight(x: 0, y: 10px, height: 200px, max_height: 300px) {
            \Rect(width: 80px, color: #3b82f6)
        }
        "#,
    );
    let rect = short.layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert_eq!(rect.rect.y, 10.0);
    assert_eq!(rect.rect.height, 200.0);

    // 3. Overload 2 (explicit width pass-through) with Align.Top and Align.Bottom
    let aligned = compile_ok(
        r#"
        \use std:layout/MaxHeight
        \use std:Align

        \MaxHeight(x: 0, y: 10px, width: 140px, height: 400px, max_height: 150px, align: Align.Top) {
            \Rect(color: #3b82f6)
        }
        \MaxHeight(x: 200px, y: 10px, width: 140px, height: 400px, max_height: 150px, align: Align.Bottom) {
            \Rect(color: #10b981)
        }
        "#,
    );
    let rects: Vec<_> = aligned.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects[0].rect.width, 140.0);
    assert_eq!(rects[0].rect.y, 10.0);
    assert_eq!(rects[0].rect.height, 150.0);
    assert_eq!(rects[1].rect.width, 140.0);
    assert_eq!(rects[1].rect.y, 260.0); // 10 + 400 - 150
    assert_eq!(rects[1].rect.height, 150.0);
}

#[test]
fn test_max_width_and_max_height_assertions() {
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

    // Arity != 1
    assert_layout_err(
        "MaxWidth with 2 children",
        r#"
        \use std:layout/MaxWidth
        \MaxWidth(x: 0, y: 0, width: 400px, max_width: 300px) {
            \Rect(height: 20px, color: #000000)
            \Rect(height: 20px, color: #000000)
        }
        "#,
    );
    assert_layout_err(
        "MaxHeight with 2 children",
        r#"
        \use std:layout/MaxHeight
        \MaxHeight(x: 0, y: 0, height: 400px, max_height: 300px) {
            \Rect(width: 20px, color: #000000)
            \Rect(width: 20px, color: #000000)
        }
        "#,
    );

    // Negative max_width / max_height
    assert_layout_err(
        "MaxWidth negative max_width",
        r#"
        \use std:layout/MaxWidth
        \MaxWidth(x: 0, y: 0, width: 400px, max_width: -10px) {
            \Rect(height: 20px, color: #000000)
        }
        "#,
    );
    assert_layout_err(
        "MaxHeight negative max_height",
        r#"
        \use std:layout/MaxHeight
        \MaxHeight(x: 0, y: 0, height: 400px, max_height: -10px) {
            \Rect(width: 20px, color: #000000)
        }
        "#,
    );

    // Child overriding width wider than clamped inner_width
    assert_layout_err(
        "MaxWidth child width exceeds clamped width",
        r#"
        \use std:layout/MaxWidth
        \MaxWidth(x: 0, y: 0, width: 500px, max_width: 300px) {
            \Rect(width: 350px, height: 20px, color: #000000)
        }
        "#,
    );

    // MaxWidth Overload 2: child overriding height taller than container height
    assert_layout_err(
        "MaxWidth explicit height overflow",
        r#"
        \use std:layout/MaxWidth
        \MaxWidth(x: 0, y: 0, width: 500px, height: 40px, max_width: 300px) {
            \Rect(height: 60px, color: #000000)
        }
        "#,
    );

    // Child overriding height taller than clamped inner_height
    assert_layout_err(
        "MaxHeight child height exceeds clamped height",
        r#"
        \use std:layout/MaxHeight
        \MaxHeight(x: 0, y: 0, height: 500px, max_height: 250px) {
            \Rect(width: 50px, height: 300px, color: #000000)
        }
        "#,
    );

    // MaxHeight Overload 2: child overriding width wider than container width
    assert_layout_err(
        "MaxHeight explicit width overflow",
        r#"
        \use std:layout/MaxHeight
        \MaxHeight(x: 0, y: 0, width: 100px, height: 500px, max_height: 250px) {
            \Rect(width: 140px, color: #000000)
        }
        "#,
    );
}

#[test]
fn test_max_width_breaks_across_pages_in_paged_flow() {
    let src = r#"
        \use std:layout/MaxWidth
        \use std:layout/VStackStretch

        \Component SimplePage(width: Distance = 300pt, height: Distance = 200pt) {
            \FlowBody(x: 20pt, y: 20pt, width: 260pt, height: 160pt)
        }

        \PagedFlow(page: \SimplePage(), start_page: 1) {
            \MaxWidth(max_width: 200pt) {
                \VStackStretch(gap: 10pt) {
                    \Rect(height: 100pt, color: #3b82f6)
                    \Rect(height: 100pt, color: #10b981)
                }
            }
        }
    "#;

    let doc = parse(src).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled = CompiledDocument::compile_with_registry_and_dpi(
        &doc,
        612.0,
        792.0,
        72.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok");
    let paginated =
        directedtype::compiler::paginate::paginate_compiled_document(&compiled, 612.0, 792.0, 72.0)
            .expect("MaxWidth breaks across pages cleanly");
    assert_eq!(
        paginated.page_count,
        2,
        "Expected 2 pages when MaxWidth wraps 200pt of rects inside a 160pt FlowBody"
    );
}
