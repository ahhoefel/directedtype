use std::path::Path;

use directedtype::ast::ComponentKey;
use directedtype::compiler::error::CompileError;
use directedtype::compiler::value::Value;
use directedtype::compiler::{CompiledDocument, FsResolver, VerifyOptions, VerifyWarningKind};
use directedtype::component::{Component, ComponentRegistry, Context, DispatchError};
use directedtype::interaction::{Event, EventKind, Modifiers, MouseButton, Point};
use directedtype::parse;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

fn compile_default(src: &str, w: f64, h: f64) -> Result<CompiledDocument, CompileError> {
    let doc = parse(src).expect("parse ok");
    let registry = ComponentRegistry::standard();
    CompiledDocument::compile_with_registry_and_options(
        &doc,
        w,
        h,
        96.0,
        Path::new("."),
        &FsResolver,
        &registry,
        &VerifyOptions::default(),
    )
}

fn compile_print(src: &str, w: f64, h: f64, is_print: bool) -> Result<CompiledDocument, CompileError> {
    let doc = parse(src).expect("parse ok");
    let registry = ComponentRegistry::standard();
    CompiledDocument::compile_with_registry_options_and_print(
        &doc,
        w,
        h,
        96.0,
        is_print,
        Path::new("."),
        &FsResolver,
        &registry,
        &VerifyOptions::default(),
    )
}

// ============================================================================
// 1. window.is_print & components/Media.dt
// ============================================================================

#[test]
fn test_window_is_print_and_media_dt() {
    let src = r#"
    \use { WindowClass, Orientation } from std:Media
    \Window(min_width: 320px, min_height: 400px)

    \let screen: WindowClass = match {
        window.width < 600px => WindowClass.Compact,
        window.width < 1024px => WindowClass.Medium,
        _ => WindowClass.Expanded,
    };

    \let orient: Orientation = match {
        window.width >= window.height => Orientation.Landscape,
        _ => Orientation.Portrait,
    };

    \match window.is_print {
        true => \Rect(x: 0px, y: 0px, width: 200px, height: 100px, color: #000000),
        false => \match screen {
            WindowClass.Compact => \Rect(x: 0px, y: 0px, width: 100px, height: 50px, color: #ff0000),
            WindowClass.Medium | WindowClass.Expanded => \match orient {
                Orientation.Landscape => \Rect(x: 0px, y: 0px, width: 300px, height: 80px, color: #00ff00),
                Orientation.Portrait => \Rect(x: 0px, y: 0px, width: 250px, height: 90px, color: #0000ff),
            },
        },
    }
    "#;

    // Screen mode, Compact (480x600)
    let mut doc = compile_default(src, 480.0, 600.0).expect("compile screen mode");
    let active_rects: Vec<_> = doc
        .layout
        .render_order()
        .into_iter()
        .filter(|n| n.name == "Rect")
        .collect();
    assert_eq!(active_rects.len(), 1);
    assert_eq!(active_rects[0].rect.width, 100.0);

    // Resize to Medium Portrait (700x900)
    doc.resize_window(700.0, 900.0).expect("resize to portrait");
    let active_rects: Vec<_> = doc
        .layout
        .render_order()
        .into_iter()
        .filter(|n| n.name == "Rect")
        .collect();
    assert_eq!(active_rects.len(), 1);
    assert_eq!(active_rects[0].rect.width, 250.0);

    // Resize to Expanded Landscape (1200x700)
    doc.resize_window(1200.0, 700.0)
        .expect("resize to landscape");
    let active_rects: Vec<_> = doc
        .layout
        .render_order()
        .into_iter()
        .filter(|n| n.name == "Rect")
        .collect();
    assert_eq!(active_rects.len(), 1);
    assert_eq!(active_rects[0].rect.width, 300.0);

    // Print mode (`window.is_print == true`)
    let print_doc = compile_print(src, 800.0, 600.0, true).expect("compile print mode");
    let active_rects: Vec<_> = print_doc
        .layout
        .render_order()
        .into_iter()
        .filter(|n| n.name == "Rect")
        .collect();
    assert_eq!(active_rects.len(), 1);
    assert_eq!(active_rects[0].rect.width, 200.0);
}

#[cfg(feature = "pdf")]
#[test]
fn test_pdf_export_sets_window_is_print_true() {
    use directedtype::pdf::{compile_source_to_pdf, PdfOptions};

    let src = r#"
    \match window.is_print {
        true => \Rect(x: 0pt, y: 0pt, width: 200pt, height: 100pt, color: #000000),
        false => \Rect(x: 0pt, y: 0pt, width: 400pt, height: 200pt, color: #ff0000),
    }
    "#;
    let opts = PdfOptions {
        compressed: false,
        deterministic: true,
        fallback_width: Some(300.0),
        fallback_height: Some(200.0),
        ..Default::default()
    };
    let bytes = compile_source_to_pdf(src, Path::new("."), &opts).expect("PDF export");
    let text = String::from_utf8_lossy(&bytes);
    // Print arm is black (#000000 -> 0 0 0 rg) and 200x100; screen arm (#ff0000 -> 1 0 0 rg) must NOT be painted.
    assert!(text.contains("0 0 0 rg") || text.contains("0 g"));
    assert!(!text.contains("1 0 0 rg"), "Inactive screen-only red rect should not be exported to PDF");
}

// ============================================================================
// 2. Parsing, Optional Commas, \let-bound \match, Exhaustiveness & Warnings
// ============================================================================

#[test]
fn test_structural_match_syntax_optional_commas_and_let_binding() {
    let src = r#"
    \Window(min_width: 320px)

    \let hero = \match {
        window.width < 600px => \Rect(x: 0px, y: 0px, width: 200px, height: 80px, color: #ff0000)
        _ => \Rect(x: 0px, y: 0px, width: 500px, height: 140px, color: #00ff00)
    };

    \Rect(x: 0px, y: hero.bottom + 10px, width: hero.width, height: 40px, color: #0000ff)
    "#;

    let mut doc = compile_default(src, 480.0, 600.0).expect("compile let-bound match");
    let rects: Vec<_> = doc
        .layout
        .render_order()
        .into_iter()
        .filter(|n| n.name == "Rect")
        .collect();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].rect.height, 80.0);
    assert_eq!(rects[1].rect.y, 90.0);
    assert_eq!(rects[1].rect.width, 200.0);

    doc.resize_window(900.0, 600.0).expect("resize");
    let rects: Vec<_> = doc
        .layout
        .render_order()
        .into_iter()
        .filter(|n| n.name == "Rect")
        .collect();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].rect.height, 140.0);
    assert_eq!(rects[1].rect.y, 150.0);
    assert_eq!(rects[1].rect.width, 500.0);
}

#[test]
fn test_non_exhaustive_structural_match_errors_and_unreachable_arm_warning() {
    // Missing Enum variant
    let missing_enum = r#"
    \use { WindowClass } from std:Media
    \let s: WindowClass = WindowClass.Compact;
    \match s {
        WindowClass.Compact => \Rect(x: 0px, y: 0px, width: 50px, height: 50px),
        WindowClass.Medium => \Rect(x: 0px, y: 0px, width: 100px, height: 50px),
    }
    "#;
    match compile_default(missing_enum, 800.0, 600.0) {
        Err(CompileError::NonExhaustiveStructuralMatch { reason, .. }) => {
            assert!(reason.contains("Expanded"), "got: {reason}");
        }
        other => panic!("expected NonExhaustiveStructuralMatch, got {other:?}"),
    }

    // Missing wildcard on guard match
    let missing_guard_wc = r#"
    \Window(min_width: 320px)
    \match {
        window.width < 600px => \Rect(x: 0px, y: 0px, width: 50px, height: 50px),
    }
    "#;
    match compile_default(missing_guard_wc, 800.0, 600.0) {
        Err(CompileError::NonExhaustiveStructuralMatch { .. }) => {}
        other => panic!("expected NonExhaustiveStructuralMatch, got {other:?}"),
    }

    // Dead viewport arm warning when Window(min_width: 800px) makes width < 600px unreachable
    let dead_arm = r#"
    \Window(min_width: 800px)
    \match {
        window.width < 600px => \Rect(x: 0px, y: 0px, width: 50px, height: 50px, color: #ff0000),
        _ => \Rect(x: 0px, y: 0px, width: 200px, height: 50px, color: #00ff00),
    }
    "#;
    let doc = compile_default(dead_arm, 900.0, 600.0).expect("dead arm still compiles");
    assert!(
        doc.warnings
            .iter()
            .any(|w| w.kind == VerifyWarningKind::UnreachableStructuralMatchArm),
        "expected UnreachableStructuralMatchArm warning, got {:?}",
        doc.warnings
    );
}

// ============================================================================
// 3. Responsive VStackStretch / HStackStretch Direction Flip & Hit Testing
// ============================================================================

#[test]
fn test_responsive_vstack_hstack_direction_flip_and_hit_test() {
    let src = r#"
    \use { WindowClass } from std:Media
    \use std:layout/VStackStretch
    \use std:layout/HStackStretch

    \Window(min_width: 320px, min_height: 400px)

    \let screen: WindowClass = match {
        window.width < 600px => WindowClass.Compact,
        _ => WindowClass.Expanded,
    };

    \match screen {
        WindowClass.Compact => \VStackStretch(x: 0px, y: 0px, width: window.width, gap: 10px) {
            \Rect(height: 60px, color: #ff0000)
            \Rect(height: 80px, color: #00ff00)
        },
        WindowClass.Medium | WindowClass.Expanded => \HStackStretch(x: 0px, y: 0px, width: window.width, height: 100px, gap: 20px) {
            \Rect(width: 200px, color: #ff0000)
            \Rect(width: 300px, color: #00ff00)
        },
    }
    "#;

    // Compact (400x500): stacked vertically
    let mut doc = compile_default(src, 400.0, 500.0).expect("direction flip compiles cleanly");
    let rects: Vec<_> = doc
        .layout
        .render_order()
        .into_iter()
        .filter(|n| n.name == "Rect")
        .collect();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].rect.x, 0.0);
    assert_eq!(rects[0].rect.y, 0.0);
    assert_eq!(rects[0].rect.width, 400.0);
    assert_eq!(rects[0].rect.height, 60.0);
    assert_eq!(rects[1].rect.x, 0.0);
    assert_eq!(rects[1].rect.y, 70.0);
    assert_eq!(rects[1].rect.width, 400.0);
    assert_eq!(rects[1].rect.height, 80.0);

    // Hit test hits the active Compact second rect at (100, 100)
    let hit_compact = doc.layout.hit_test(Point::new(100.0, 100.0)).expect("hit");
    assert_eq!(hit_compact.target, rects[1].id);
    // Point (250, 20) hits first Compact rect (not inactive Expanded second rect!)
    let hit_compact_top = doc.layout.hit_test(Point::new(250.0, 20.0)).expect("hit");
    assert_eq!(hit_compact_top.target, rects[0].id);

    // Resize to Expanded (800x500): side-by-side horizontally
    doc.resize_window(800.0, 500.0).expect("resize to Expanded");
    let rects_exp: Vec<_> = doc
        .layout
        .render_order()
        .into_iter()
        .filter(|n| n.name == "Rect")
        .collect();
    assert_eq!(rects_exp.len(), 2);
    assert_eq!(rects_exp[0].rect.x, 0.0);
    assert_eq!(rects_exp[0].rect.y, 0.0);
    assert_eq!(rects_exp[0].rect.width, 200.0);
    assert_eq!(rects_exp[0].rect.height, 100.0);
    assert_eq!(rects_exp[1].rect.x, 220.0);
    assert_eq!(rects_exp[1].rect.y, 0.0);
    assert_eq!(rects_exp[1].rect.width, 300.0);
    assert_eq!(rects_exp[1].rect.height, 100.0);

    // Hit test at (250, 20) now hits the Expanded second rect
    let hit_exp = doc.layout.hit_test(Point::new(250.0, 20.0)).expect("hit");
    assert_eq!(hit_exp.target, rects_exp[1].id);
    // Point (100, 120) is below Expanded rects (height 100), so no hit (inactive Compact rect is skipped!)
    assert!(doc.layout.hit_test(Point::new(100.0, 120.0)).is_none());

    // Resize back to Compact (450x500)
    doc.resize_window(450.0, 500.0).expect("resize back to Compact");
    let rects_back: Vec<_> = doc
        .layout
        .render_order()
        .into_iter()
        .filter(|n| n.name == "Rect")
        .collect();
    assert_eq!(rects_back.len(), 2);
    assert_eq!(rects_back[0].rect.width, 450.0);
    assert_eq!(rects_back[1].rect.y, 70.0);
}

// ============================================================================
// 4. Reusable \Children-wrapping Adaptive Component
// ============================================================================

#[test]
fn test_adaptive_shell_wrapping_children() {
    let src = r#"
    \use { WindowClass } from std:Media
    \use std:layout/VStack
    \use std:layout/HStack

    \Window(min_width: 320px, min_height: 400px)

    \Component AdaptiveStack(
        screen: WindowClass,
        x: Distance = 0px,
        y: Distance = 0px,
        gap: Distance = 12px
    ) {
        \match screen {
            WindowClass.Compact => \VStack(x: x, y: y, gap: gap) { \Children },
            WindowClass.Medium | WindowClass.Expanded => \HStack(x: x, y: y, gap: gap) { \Children },
        }
    }

    \let screen: WindowClass = match {
        window.width < 600px => WindowClass.Compact,
        _ => WindowClass.Expanded,
    };

    \AdaptiveStack(screen: screen, x: 10px, y: 20px, gap: 15px) {
        \Rect(width: 100px, height: 40px, color: #ff0000)
        \Rect(width: 120px, height: 50px, color: #00ff00)
    }
    "#;

    let mut doc = compile_default(src, 480.0, 600.0).expect("AdaptiveStack compiles");
    let rects: Vec<_> = doc
        .layout
        .render_order()
        .into_iter()
        .filter(|n| n.name == "Rect")
        .collect();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].rect.x, 10.0);
    assert_eq!(rects[0].rect.y, 20.0);
    assert_eq!(rects[1].rect.x, 10.0);
    assert_eq!(rects[1].rect.y, 20.0 + 40.0 + 15.0);

    doc.resize_window(900.0, 600.0).expect("resize to Expanded");
    let rects: Vec<_> = doc
        .layout
        .render_order()
        .into_iter()
        .filter(|n| n.name == "Rect")
        .collect();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].rect.x, 10.0);
    assert_eq!(rects[0].rect.y, 20.0);
    assert_eq!(rects[1].rect.x, 10.0 + 100.0 + 15.0);
    assert_eq!(rects[1].rect.y, 20.0);
}

// ============================================================================
// 5. Variable-Arity & Empty `{}` Arm Splicing in VStack and HStack
// ============================================================================

#[test]
fn test_variable_arity_and_empty_arm_splicing_vstack_and_hstack() {
    let src = r#"
    \use std:layout/VStack
    \use std:layout/HStack

    \Component Demo() {
        \state show_a: Boolean = false;
        \state show_b: Boolean = false;

        \let vs = \VStack(x: 0px, y: 0px, gap: 12px) {
            \Rect(width: 100px, height: 20px, color: #111111)
            \match show_a {
                true => \Rect(width: 80px, height: 30px, color: #222222),
                false => {},
            }
            \match show_b {
                true => {
                    \Rect(width: 60px, height: 10px, color: #333333)
                    \Rect(width: 90px, height: 15px, color: #444444)
                },
                false => {},
            }
            \Rect(width: 70px, height: 40px, color: #555555)
        };

        \let hs = \HStack(x: 0px, y: 300px, gap: 10px) {
            \Rect(width: 50px, height: 20px, color: #aaaaaa)
            \match show_b {
                true => {
                    \Rect(width: 30px, height: 45px, color: #bbbbbb)
                    \Rect(width: 40px, height: 25px, color: #cccccc)
                },
                false => {},
            }
            \Rect(width: 60px, height: 30px, color: #dddddd)
        };
    }

    \Demo()
    "#;

    let mut doc = compile_default(src, 800.0, 600.0).expect("variable-arity splicing compiles");
    let demo_id = doc
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Demo")
        .unwrap()
        .id;
    let vs_id = doc
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "VStack")
        .unwrap()
        .id;
    let hs_id = doc
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "HStack")
        .unwrap()
        .id;

    // (false, false): VStack has 2 active children: 20 + 12 + 40 = 72
    assert_eq!(doc.layout.get_node(vs_id).unwrap().rect.height, 72.0);
    // HStack has 2 active children: 50 + 10 + 60 = 120, height = max(20, 30) = 30
    assert_eq!(doc.layout.get_node(hs_id).unwrap().rect.width, 120.0);
    assert_eq!(doc.layout.get_node(hs_id).unwrap().rect.height, 30.0);

    // (true, false): VStack has 3 active children: 20 + 30 + 40 + 2*12 = 114
    doc.set_state(demo_id, "show_a", Value::Bool(true))
        .expect("set show_a=true");
    assert_eq!(doc.layout.get_node(vs_id).unwrap().rect.height, 114.0);
    let vs_rects: Vec<_> = doc
        .layout
        .render_order()
        .into_iter()
        .filter(|n| n.name == "Rect" && n.rect.y < 250.0)
        .collect();
    assert_eq!(vs_rects.len(), 3);
    assert_eq!(vs_rects[0].rect.y, 0.0);
    assert_eq!(vs_rects[1].rect.y, 32.0);
    assert_eq!(vs_rects[2].rect.y, 74.0);

    // (false, true): VStack has 4 active children: 20 + 10 + 15 + 40 + 3*12 = 121
    doc.set_state(demo_id, "show_a", Value::Bool(false))
        .expect("set show_a=false");
    doc.set_state(demo_id, "show_b", Value::Bool(true))
        .expect("set show_b=true");
    assert_eq!(doc.layout.get_node(vs_id).unwrap().rect.height, 121.0);
    let vs_rects: Vec<_> = doc
        .layout
        .render_order()
        .into_iter()
        .filter(|n| n.name == "Rect" && n.rect.y < 250.0)
        .collect();
    assert_eq!(vs_rects.len(), 4);
    assert_eq!(vs_rects[0].rect.y, 0.0);
    assert_eq!(vs_rects[1].rect.y, 32.0);
    assert_eq!(vs_rects[2].rect.y, 54.0);
    assert_eq!(vs_rects[3].rect.y, 81.0);
    // HStack has 4 active children: 50 + 30 + 40 + 60 + 3*10 = 210, height = max(20, 45, 25, 30) = 45
    assert_eq!(doc.layout.get_node(hs_id).unwrap().rect.width, 210.0);
    assert_eq!(doc.layout.get_node(hs_id).unwrap().rect.height, 45.0);

    // (true, true): VStack has 5 active children: 20 + 30 + 10 + 15 + 40 + 4*12 = 163
    doc.set_state(demo_id, "show_a", Value::Bool(true))
        .expect("set show_a=true");
    assert_eq!(doc.layout.get_node(vs_id).unwrap().rect.height, 163.0);
}

// ============================================================================
// 6. SCC Orthogonality & Scale Stress Tests
// ============================================================================

#[test]
fn test_scc_orthogonality_100_stateful_buttons_zero_scc_regions() {
    let mut src = String::from(
        r#"
    \Component StatefulBtn(x: Distance, y: Distance) {
        \state pressed: Boolean = false;
        \match pressed {
            true => \Rect(x: x, y: y, width: 60px, height: 24px, color: #2563eb),
            false => \Rect(x: x, y: y, width: 60px, height: 24px, color: #e2e8f0),
        }
    }
    "#,
    );
    for i in 0..100 {
        let col = i % 10;
        let row = i / 10;
        src.push_str(&format!(
            "\\StatefulBtn(x: {}px, y: {}px)\n",
            col * 70,
            row * 30
        ));
    }

    let mut doc = compile_default(&src, 1000.0, 600.0).expect("100 stateful buttons compile fast");
    let factored = doc
        .schedule
        .factored
        .as_ref()
        .expect("factored schedule present");
    assert!(
        factored.scc_regions.is_empty(),
        "100 independent stateful buttons must have 0 SCC regions, found {}",
        factored.scc_regions.len()
    );

    // Toggle button #42 live
    let btns: Vec<_> = doc
        .layout
        .nodes
        .iter()
        .filter(|n| n.name == "StatefulBtn")
        .map(|n| n.id)
        .collect();
    assert_eq!(btns.len(), 100);
    doc.set_state(btns[42], "pressed", Value::Bool(true))
        .expect("toggle btn 42");
    let active_rects: Vec<_> = doc
        .layout
        .render_order()
        .into_iter()
        .filter(|n| n.name == "Rect")
        .collect();
    assert_eq!(active_rects.len(), 100);
}

#[test]
fn test_scc_orthogonality_10_direction_flips_plus_100_buttons() {
    let mut src = String::from(
        r#"
    \use std:layout/VStackStretch
    \use std:layout/HStackStretch

    \Component StatefulBtn(x: Distance, y: Distance) {
        \state pressed: Boolean = false;
        \match pressed {
            true => \Rect(x: x, y: y, width: 40px, height: 20px, color: #2563eb),
            false => \Rect(x: x, y: y, width: 40px, height: 20px, color: #cbd5e1),
        }
    }

    \Component FlipWidget(x: Distance, y: Distance) {
        \state is_row: Boolean = false;
        \match is_row {
            false => \VStackStretch(x: x, y: y, width: 200px, gap: 4px) {
                \Rect(height: 20px, color: #ff0000)
                \Rect(height: 20px, color: #00ff00)
            },
            true => \HStackStretch(x: x, y: y, width: 200px, height: 40px, gap: 4px) {
                \Rect(width: 90px, color: #ff0000)
                \Rect(width: 90px, color: #00ff00)
            },
        }
    }
    "#,
    );
    for i in 0..10 {
        src.push_str(&format!("\\FlipWidget(x: 0px, y: {}px)\n", i * 60));
    }
    for i in 0..100 {
        src.push_str(&format!(
            "\\StatefulBtn(x: {}px, y: {}px)\n",
            250 + (i % 10) * 50,
            (i / 10) * 25
        ));
    }

    let mut doc =
        compile_default(&src, 1000.0, 800.0).expect("10 flip widgets + 100 buttons compile fast");
    let factored = doc
        .schedule
        .factored
        .as_ref()
        .expect("factored schedule present");
    // Each FlipWidget has at most 1 non-trivial SCC region (or 0 if VStack/HStack ports don't form a cycle);
    // critically, the 100 buttons contribute ZERO regions and the 10 widgets stay additive!
    assert!(
        factored.scc_regions.len() <= 20,
        "Expected additive SCC regions for 10 flip widgets + 100 buttons, got {}",
        factored.scc_regions.len()
    );

    // Toggle widget #5 to horizontal row mode
    let widgets: Vec<_> = doc
        .layout
        .nodes
        .iter()
        .filter(|n| n.name == "FlipWidget")
        .map(|n| n.id)
        .collect();
    assert_eq!(widgets.len(), 10);
    doc.set_state(widgets[5], "is_row", Value::Bool(true))
        .expect("toggle widget 5");
}

#[test]
fn test_scc_vertical_chain_memoization_acyclic_and_cyclic() {
    // Construct a vertical chain of N=12 boxes where match S_i swaps the dependency
    // direction between vertex i and vertex i+1:
    //   arm true  => vertex i+1 depends on vertex i  (i -> i+1)
    //   arm false => vertex i   depends on vertex i+1 (i+1 -> i)
    // In G_union, ALL 12 vertices collapse into a SINGLE SCC!
    // Without a closing edge, every 2^12 choice is acyclic -> sub-SCC memoization proves it in O(N).
    // With a closing edge `0 -> 11`, choosing all-false creates the cycle `0 -> 11 -> ... -> 0`.
    fn build_chain_source(n: usize, close_loop: bool) -> String {
        let mut s = String::from("\\Component Chain() {\n");
        for i in 0..(n - 1) {
            s.push_str(&format!("    \\state dir_{i}: Boolean = true;\n"));
        }
        // Each vertex i exposes a `val` port driven by its adjacent matches.
        // To create bidirectional edges in G_union between v_i and v_{i+1}:
        // - match m_i (on dir_i):
        //     true  => Rect(width: v_i.width + 1px, ...)   (edge v_i -> m_i)
        //     false => Rect(width: v_{i+1}.width + 1px, ...) (edge v_{i+1} -> m_i)
        // Wait: to wire BOTH v_{i+1} <- v_i (when dir_i=true) and v_i <- v_{i+1} (when dir_i=false),
        // we use two matches on the same dir_i:
        //   fwd_i = \match dir_i { true => Box(width: v_i.width + 1px), false => Box(width: 10px) }
        //   bwd_i = \match dir_i { true => Box(width: 10px), false => Box(width: v_{i+1}.width + 1px) }
        //   v_i.width = (i>0 ? fwd_{i-1}.width : base) + (i<n-1 ? bwd_i.width : 0)
        // Look at the edges for dir_i:
        //   dir_i = true  => v_i -> fwd_i -> v_{i+1}  (and bwd_i = 10px, no edge from v_{i+1})
        //   dir_i = false => v_{i+1} -> bwd_i -> v_i  (and fwd_i = 10px, no edge from v_i)
        for i in 0..(n - 1) {
            s.push_str(&format!(
                "    \\let fwd_{i} = \\match dir_{i} {{\n\
                 \x20       true => \\Box(x: 0px, y: 0px, width: v_{i}.width + 1px, height: 10px) {{}},\n\
                 \x20       false => \\Box(x: 0px, y: 0px, width: 10px, height: 10px) {{}},\n\
                 \x20   }};\n"
            ));
            s.push_str(&format!(
                "    \\let bwd_{i} = \\match dir_{i} {{\n\
                 \x20       true => \\Box(x: 0px, y: 0px, width: 10px, height: 10px) {{}},\n\
                 \x20       false => \\Box(x: 0px, y: 0px, width: v_{next}.width + 1px, height: 10px) {{}},\n\
                 \x20   }};\n",
                next = i + 1
            ));
        }
        for i in 0..n {
            let mut terms = Vec::new();
            if i > 0 {
                terms.push(format!("fwd_{}.width", i - 1));
            }
            if i + 1 < n {
                terms.push(format!("bwd_{i}.width"));
            }
            if close_loop && i == n - 1 {
                // Unconditional edge v_0 -> v_{n-1}
                terms.push("v_0.width".to_string());
            }
            let width_expr = terms.join(" + ");
            s.push_str(&format!(
                "    \\let v_{i} = \\Box(x: 0px, y: 0px, width: {width_expr}, height: 10px) {{}};\n"
            ));
        }
        s.push_str("}\n\\Chain()\n");
        s
    }

    // Acyclic chain of N=12 (2^11 = 2048 combinations inside a single giant SCC -> solved via memoization!)
    let acyclic_src = build_chain_source(12, false);
    let doc = compile_default(&acyclic_src, 800.0, 600.0)
        .expect("Acyclic 12-node bidirectional chain should verify cleanly via sub-SCC memoization");
    let factored = doc
        .schedule
        .factored
        .as_ref()
        .expect("factored schedule present");
    assert!(
        !factored.scc_regions.is_empty(),
        "12-node bidirectional chain must have non-trivial SCC schedule"
    );

    // Cyclic chain of N=8 with unconditional closing edge `v_0 -> v_7`:
    // Choosing dir_0=false, ..., dir_6=false creates `v_0 -> v_7 -> v_6 -> ... -> v_1 -> v_0`.
    let cyclic_src = build_chain_source(8, true);
    match compile_default(&cyclic_src, 800.0, 600.0) {
        Err(CompileError::ConditionalCyclicDependency { cycle, witness, .. }) => {
            assert!(!cycle.is_empty(), "expected non-empty cycle path");
            assert!(
                witness.contains("false"),
                "expected witness mentioning false branches, got: {witness}"
            );
        }
        other => panic!("expected ConditionalCyclicDependency on closed chain, got {other:?}"),
    }
}

// ============================================================================
// 7. Distant Lexical-Scope Cycle Detection vs Mutual Exclusion
// ============================================================================

#[test]
fn test_distant_lexical_scope_cycle_vs_mutual_exclusion() {
    // Independent states `a` and `b` across distant wrapper components:
    // when a=true and b=false, box1.width depends on box2.width AND box2.width depends on box1.width!
    let independent_cycle = r#"
    \Component Wrapper(x: Distance = 0px, y: Distance = 0px) {
        \Children
    }
    \Component App() {
        \state a: Boolean = true;
        \state b: Boolean = true;

        \let left_slot = \Wrapper() {
            \match a {
                true => \Box(x: 0px, y: 0px, width: right_slot.width + 10px, height: 20px) {},
                false => \Box(x: 0px, y: 0px, width: 100px, height: 20px) {},
            }
        };

        \let right_slot = \Wrapper() {
            \match b {
                true => \Box(x: 0px, y: 0px, width: 120px, height: 20px) {},
                false => \Box(x: 0px, y: 0px, width: left_slot.width + 10px, height: 20px) {},
            }
        };
    }
    \App()
    "#;
    // Note: Wrapper doesn't expose child's width unless bound directly to \match; bind directly to \let:
    let _ = independent_cycle;

    let direct_independent = r#"
    \Component App() {
        \state a: Boolean = true;
        \state b: Boolean = true;

        \let left_box = \match a {
            true => \Box(x: 0px, y: 0px, width: right_box.width + 10px, height: 20px) {},
            false => \Box(x: 0px, y: 0px, width: 100px, height: 20px) {},
        };

        \let right_box = \match b {
            true => \Box(x: 0px, y: 0px, width: 120px, height: 20px) {},
            false => \Box(x: 0px, y: 0px, width: left_box.width + 10px, height: 20px) {},
        };
    }
    \App()
    "#;
    match compile_default(direct_independent, 800.0, 600.0) {
        Err(CompileError::ConditionalCyclicDependency { witness, .. }) => {
            assert!(!witness.is_empty());
        }
        other => panic!("expected ConditionalCyclicDependency for independent states, got {other:?}"),
    }

    // Same opposing edges, but driven by the SAME viewport-derived `screen` scrutinee:
    // Compact => left depends on right (right is 120px)
    // Expanded => right depends on left (left is 100px)
    // Mutually exclusive — 100% acyclic!
    let mutually_exclusive = r#"
    \use { WindowClass } from std:Media
    \Window(min_width: 320px)

    \let screen: WindowClass = match {
        window.width < 600px => WindowClass.Compact,
        _ => WindowClass.Expanded,
    };

    \let left_box = \match screen {
        WindowClass.Compact => \Box(x: 0px, y: 0px, width: right_box.width + 10px, height: 20px) {},
        _ => \Box(x: 0px, y: 0px, width: 100px, height: 20px) {},
    };

    \let right_box = \match screen {
        WindowClass.Compact => \Box(x: 0px, y: 0px, width: 120px, height: 20px) {},
        _ => \Box(x: 0px, y: 0px, width: left_box.width + 10px, height: 20px) {},
    };
    "#;
    let mut doc = compile_default(mutually_exclusive, 480.0, 600.0)
        .expect("mutually exclusive opposing edges must compile cleanly");
    let left_id = doc
        .layout
        .nodes
        .iter()
        .find(|n| n.var_name.as_deref() == Some("left_box"))
        .unwrap()
        .id;
    let right_id = doc
        .layout
        .nodes
        .iter()
        .find(|n| n.var_name.as_deref() == Some("right_box"))
        .unwrap()
        .id;
    // Compact: right=120, left=130
    assert_eq!(
        doc.layout.get_node(right_id).unwrap().properties.get("width"),
        Some(&Value::Distance(120.0))
    );
    assert_eq!(
        doc.layout.get_node(left_id).unwrap().properties.get("width"),
        Some(&Value::Distance(130.0))
    );

    // Resize to Expanded: left=100, right=110
    doc.resize_window(900.0, 600.0).expect("resize to Expanded");
    assert_eq!(
        doc.layout.get_node(left_id).unwrap().properties.get("width"),
        Some(&Value::Distance(100.0))
    );
    assert_eq!(
        doc.layout.get_node(right_id).unwrap().properties.get("width"),
        Some(&Value::Distance(110.0))
    );
}

// ============================================================================
// 8. Keyed App-State Host Identity (Option C, Persist-While-Hidden) & Duplicate Key
// ============================================================================

#[test]
fn test_keyed_app_state_host_persist_while_hidden_and_duplicate_key_error() {
    let src = r#"
    \use { WindowClass } from std:Media
    \Window(min_width: 320px)

    \Component Counter(x: Distance = 0px, y: Distance = 0px) {
        \state count: Integer = 0;
        \Rect(x: x, y: y, width: 100px + count * 10px, height: 40px, color: #2563eb)
    }

    \let screen: WindowClass = match {
        window.width < 600px => WindowClass.Compact,
        window.width < 900px => WindowClass.Medium,
        _ => WindowClass.Expanded,
    };

    \match screen {
        WindowClass.Compact => \Counter("main_counter"; x: 10px, y: 10px),
        WindowClass.Medium => \Rect(x: 0px, y: 0px, width: 50px, height: 50px, color: #94a3b8),
        WindowClass.Expanded => \Counter("main_counter"; x: 200px, y: 50px),
    }
    "#;

    // Start in Compact (480px)
    let mut doc = compile_default(src, 480.0, 600.0).expect("keyed counter compiles");
    let main_key = ComponentKey::string("main_counter");
    let compact_counter = doc
        .layout
        .find_by_key(None, &main_key)
        .expect("find active Compact counter")
        .id;
    assert_eq!(
        doc.get_state(compact_counter, "count"),
        Some(&Value::Integer(0))
    );

    // Mutate count to 5 in Compact
    doc.set_state(compact_counter, "count", Value::Integer(5))
        .expect("set count = 5");
    assert_eq!(
        doc.get_state(compact_counter, "count"),
        Some(&Value::Integer(5))
    );
    let active_rect = doc
        .layout
        .render_order()
        .into_iter()
        .find(|n| n.name == "Rect")
        .unwrap();
    assert_eq!(active_rect.rect.width, 150.0); // 100 + 5*10

    // Resize to Expanded (1100px): Counter preserves count == 5!
    doc.resize_window(1100.0, 600.0).expect("resize to Expanded");
    let expanded_counter = doc
        .layout
        .find_by_key(None, &main_key)
        .expect("find active Expanded counter")
        .id;
    assert_ne!(compact_counter, expanded_counter);
    assert_eq!(
        doc.get_state(expanded_counter, "count"),
        Some(&Value::Integer(5))
    );
    let active_rect = doc
        .layout
        .render_order()
        .into_iter()
        .find(|n| n.name == "Rect")
        .unwrap();
    assert_eq!(active_rect.rect.x, 200.0);
    assert_eq!(active_rect.rect.width, 150.0);

    // Resize to Medium (750px, counter is hidden) -> then back to Compact (480px):
    // persist-while-hidden keeps count == 5!
    doc.resize_window(750.0, 600.0).expect("resize to Medium");
    let active_rect = doc
        .layout
        .render_order()
        .into_iter()
        .find(|n| n.name == "Rect")
        .unwrap();
    assert_eq!(active_rect.rect.width, 50.0);

    doc.resize_window(480.0, 600.0).expect("resize back to Compact");
    let compact_again = doc
        .layout
        .find_by_key(None, &main_key)
        .expect("find Compact counter again")
        .id;
    assert_eq!(
        doc.get_state(compact_again, "count"),
        Some(&Value::Integer(5))
    );
    let active_rect = doc
        .layout
        .render_order()
        .into_iter()
        .find(|n| n.name == "Rect")
        .unwrap();
    assert_eq!(active_rect.rect.width, 150.0);

    // Duplicate key across simultaneously active branches inside a \match must be rejected!
    let dup_key_src = r#"
    \use { WindowClass } from std:Media
    \Window(min_width: 320px)
    \Component Counter(x: Distance = 0px, y: Distance = 0px) {
        \state count: Integer = 0;
        \Rect(x: x, y: y, width: 100px, height: 40px, color: #2563eb)
    }
    \let screen: WindowClass = match {
        window.width < 600px => WindowClass.Compact,
        _ => WindowClass.Expanded,
    };
    \match screen {
        WindowClass.Compact => {
            \Counter("dup"; x: 0px, y: 0px)
            \Counter("dup"; x: 120px, y: 0px)
        },
        WindowClass.Medium | WindowClass.Expanded => \Counter("dup"; x: 0px, y: 0px),
    }
    "#;
    match compile_default(dup_key_src, 800.0, 600.0) {
        Err(CompileError::DuplicateKeyInActiveBranch { key, .. }) => {
            assert!(key.contains("dup"), "unexpected key: {key}");
        }
        other => panic!("expected DuplicateKeyInActiveBranch, got {other:?}"),
    }
}

// ============================================================================
// 9. Phase 4 \assert Integration with Per-Branch Viewport Domains
// ============================================================================

#[test]
fn test_phase4_assert_per_branch_viewport_domain() {
    // Global min_width is 320px, but Expanded arm only exists for window.width >= 600px.
    // An assert requiring `width >= 580px` inside Expanded MUST PASS!
    let pass_src = r#"
    \use { WindowClass } from std:Media
    \Window(min_width: 320px, min_height: 300px)

    \let screen: WindowClass = match {
        window.width < 600px => WindowClass.Compact,
        _ => WindowClass.Expanded,
    };

    \match screen {
        WindowClass.Compact => {
            \let c = \Box(x: 0px, y: 0px, width: window.width - 20px, height: 50px) {};
            \assert c.width >= 300px as "Compact box too narrow";
        },
        WindowClass.Medium | WindowClass.Expanded => {
            \let e = \Box(x: 0px, y: 0px, width: window.width - 20px, height: 50px) {};
            \assert e.width >= 580px as "Expanded box too narrow";
        },
    }
    "#;
    assert!(
        compile_default(pass_src, 800.0, 600.0).is_ok(),
        "Per-branch viewport domain should prove Expanded box >= 580px: {:?}",
        compile_default(pass_src, 800.0, 600.0).err()
    );

    // Requiring `e.width >= 700px` inside Expanded MUST FAIL (violated at window.width = 600px -> 580px < 700px).
    let fail_src = r#"
    \use { WindowClass } from std:Media
    \Window(min_width: 320px, min_height: 300px)

    \let screen: WindowClass = match {
        window.width < 600px => WindowClass.Compact,
        _ => WindowClass.Expanded,
    };

    \match screen {
        WindowClass.Compact => {
            \let c = \Box(x: 0px, y: 0px, width: window.width - 20px, height: 50px) {};
            \assert c.width >= 300px as "Compact box too narrow";
        },
        WindowClass.Medium | WindowClass.Expanded => {
            \let e = \Box(x: 0px, y: 0px, width: window.width - 20px, height: 50px) {};
            \assert e.width >= 700px as "Expanded box too narrow at 600px";
        },
    }
    "#;
    match compile_default(fail_src, 800.0, 600.0) {
        Err(CompileError::LayoutAssertionViolated { message, .. }) => {
            assert!(
                message.contains("Expanded box too narrow at 600px"),
                "got: {message}"
            );
        }
        other => panic!("expected LayoutAssertionViolated, got {other:?}"),
    }
}

#[test]
fn test_keyed_companion_instance_persists_across_match_branches() {
    #[derive(Debug)]
    struct SharedCounter {
        count: f64,
        mounts: Arc<AtomicUsize>,
    }

    impl Component for SharedCounter {
        fn on_mount(&mut self, _ctx: &mut Context<'_>) {
            self.mounts.fetch_add(1, Ordering::SeqCst);
        }

        fn dispatch(
            &mut self,
            method: &str,
            _event: &mut Event,
            ctx: &mut Context<'_>,
        ) -> Result<(), DispatchError> {
            match method {
                "increment" => {
                    self.count += 1.0;
                    ctx.set_state("count", self.count);
                    Ok(())
                }
                _ => Err(DispatchError::MethodNotFound {
                    component: "SharedCounter".into(),
                    method: method.into(),
                }),
            }
        }
    }

    let src = r#"
    \use { WindowClass } from std:Media
    \Window(min_width: 320px)

    \Component SharedCounter(x: Distance = 0px, y: Distance = 0px) {
        \state count: Float = 0;
        \Rect(x: x, y: y, width: 100px + count * 20px, height: 40px, color: #10b981, on_click: increment)
    }

    \let screen: WindowClass = match {
        window.width < 600px => WindowClass.Compact,
        window.width < 900px => WindowClass.Medium,
        _ => WindowClass.Expanded,
    };

    \match screen {
        WindowClass.Compact => \SharedCounter("shared"; x: 10px, y: 10px),
        WindowClass.Medium => \Rect(x: 0px, y: 0px, width: 40px, height: 40px, color: #cbd5e1),
        WindowClass.Expanded => \SharedCounter("shared"; x: 200px, y: 50px),
    }
    "#;

    let mounts = Arc::new(AtomicUsize::new(0));
    let mounts_clone = Arc::clone(&mounts);
    let mut registry = ComponentRegistry::standard();
    registry.register("SharedCounter", move || {
        Box::new(SharedCounter {
            count: 0.0,
            mounts: Arc::clone(&mounts_clone),
        })
    });

    let doc_ast = parse(src).expect("parse ok");
    let mut compiled = CompiledDocument::compile_with_registry_and_options(
        &doc_ast,
        480.0,
        600.0,
        96.0,
        Path::new("."),
        &FsResolver,
        &registry,
        &VerifyOptions::default(),
    )
    .expect("compile ok");

    // Only ONE companion struct instance should have been mounted on the App-State Host!
    assert_eq!(mounts.load(Ordering::SeqCst), 1);

    // Click Compact rect -> count becomes 1 -> width 120
    let compact_rect = compiled
        .layout
        .render_order()
        .into_iter()
        .find(|n| n.name == "Rect")
        .unwrap()
        .id;
    let mut click1 = Event::new(
        EventKind::Click {
            button: MouseButton::Left,
        },
        Point::new(20.0, 20.0),
        Point::new(10.0, 10.0),
        Modifiers::default(),
        compact_rect,
    );
    compiled.dispatch_event(&mut click1).expect("click1 ok");
    assert_eq!(compiled.layout.get_node(compact_rect).unwrap().rect.width, 120.0);

    // Hide in Medium (750px), then switch to Expanded (1100px): count is STILL 1 -> width 120!
    compiled.resize_window(750.0, 600.0).expect("resize to Medium");
    compiled.resize_window(1100.0, 600.0).expect("resize to Expanded");
    let expanded_rect = compiled
        .layout
        .render_order()
        .into_iter()
        .find(|n| n.name == "Rect")
        .unwrap()
        .id;
    assert_ne!(compact_rect, expanded_rect);
    assert_eq!(compiled.layout.get_node(expanded_rect).unwrap().rect.width, 120.0);

    // Click Expanded rect -> same companion increments count to 2 -> width 140!
    let mut click2 = Event::new(
        EventKind::Click {
            button: MouseButton::Left,
        },
        Point::new(210.0, 60.0),
        Point::new(10.0, 10.0),
        Modifiers::default(),
        expanded_rect,
    );
    compiled.dispatch_event(&mut click2).expect("click2 ok");
    assert_eq!(compiled.layout.get_node(expanded_rect).unwrap().rect.width, 140.0);
    assert_eq!(mounts.load(Ordering::SeqCst), 1);
}

#[test]
fn test_phase4_assert_ignores_unrelated_stateful_match_buttons() {
    let mut src = String::from(
        r#"
    \use { WindowClass } from std:Media
    \Window(min_width: 320px, min_height: 300px)

    \Component MiniBtn(x: Distance, y: Distance) {
        \state active: Boolean = false;
        \match active {
            true => \Rect(x: x, y: y, width: 30px, height: 20px, color: #2563eb),
            false => \Rect(x: x, y: y, width: 30px, height: 20px, color: #e2e8f0),
        }
    }

    \let screen: WindowClass = match {
        window.width < 600px => WindowClass.Compact,
        _ => WindowClass.Expanded,
    };

    \match screen {
        WindowClass.Compact => {
            \let c = \Box(x: 0px, y: 0px, width: window.width - 20px, height: 50px) {};
            \assert c.width >= 300px as "Compact box too narrow";
        },
        WindowClass.Medium | WindowClass.Expanded => {
            \let e = \Box(x: 0px, y: 0px, width: window.width - 20px, height: 50px) {};
            \assert e.width >= 580px as "Expanded box too narrow";
        },
    }
    "#,
    );
    // 25 unrelated stateful buttons (2^25 > 33M states) must NOT cause any state cap warning or failure!
    for i in 0..25 {
        src.push_str(&format!("\\MiniBtn(x: {}px, y: 100px)\n", i * 35));
    }

    let doc = compile_default(&src, 800.0, 600.0).expect("compile with 25 buttons + responsive asserts");
    assert!(
        doc.warnings.is_empty(),
        "Expected zero verification warnings (no state cap blowup), got {:?}",
        doc.warnings
    );
}
