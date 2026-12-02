use std::path::Path;

use directedtype::compiler::error::CompileError;
use directedtype::compiler::expanded::NodeId;
use directedtype::compiler::{
    AssertLevel, CompiledDocument, FsResolver, VerifyOptions, VerifyWarningKind,
};
use directedtype::component::ComponentRegistry;
use directedtype::dom::Dom;
use directedtype::parse;

fn compile_with_opts(
    src: &str,
    w: f64,
    h: f64,
    opts: &VerifyOptions,
) -> Result<CompiledDocument, CompileError> {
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
        opts,
    )
}

fn compile_default(src: &str, w: f64, h: f64) -> Result<CompiledDocument, CompileError> {
    compile_with_opts(src, w, h, &VerifyOptions::default())
}

// ============================================================================
// Step 4A: Deferred DAG \assert infrastructure, typechecking & AssertLevel::Off
// ============================================================================

#[test]
fn test_4a_assert_scopes_pass_and_fail() {
    // 1. Top-level \assert passing and failing
    let top_pass = r#"
    \Window(min_width: 400px, min_height: 300px)
    \let card = \Box(x: 0px, y: 0px, width: window.width - 40px, height: 100px) {}
    \assert card.width >= 320px as "Top-level card must be at least 320px";
    "#;
    assert!(compile_default(top_pass, 800.0, 600.0).is_ok());

    let top_fail = r#"
    \Window(min_width: 300px, min_height: 300px)
    \let card = \Box(x: 0px, y: 0px, width: window.width - 40px, height: 100px) {}
    \assert card.width >= 320px as "Top-level card must be at least 320px";
    "#;
    match compile_default(top_fail, 800.0, 600.0) {
        Err(CompileError::LayoutAssertionViolated { message, .. }) => {
            assert!(message.contains("Top-level card must be at least 320px"));
        }
        other => panic!("expected LayoutAssertionViolated, got {:?}", other),
    }

    // 2. \Component body \assert passing and failing
    let comp_pass = r#"
    \Window(min_width: 400px)
    \Component Panel(w: Distance) {
        \let b = \Box(x: 0px, y: 0px, width: w, height: 40px) {}
        \assert b.width >= 200px as "Panel too narrow";
    }
    \Panel(w: window.width - 100px)
    "#;
    assert!(compile_default(comp_pass, 800.0, 600.0).is_ok());

    let comp_fail = r#"
    \Window(min_width: 250px)
    \Component Panel(w: Distance) {
        \let b = \Box(x: 0px, y: 0px, width: w, height: 40px) {}
        \assert b.width >= 200px as "Panel too narrow";
    }
    \Panel(w: window.width - 100px)
    "#;
    match compile_default(comp_fail, 800.0, 600.0) {
        Err(CompileError::LayoutAssertionViolated { message, .. }) => {
            assert!(message.contains("Panel too narrow"));
        }
        other => panic!("expected LayoutAssertionViolated, got {:?}", other),
    }

    // 3. Built-in { \assert ... } content slot passing and failing
    let builtin_pass = r#"
    \Window(min_width: 400px)
    \Box(x: 0px, y: 0px, width: window.width - 50px, height: 80px) {
        \assert parent.width >= 300px as "Built-in slot width failed";
        \Rect(x: parent.left, y: parent.top, width: parent.width, height: 20px, color: #000000)
    }
    "#;
    assert!(compile_default(builtin_pass, 800.0, 600.0).is_ok());

    let builtin_fail = r#"
    \Window(min_width: 300px)
    \Box(x: 0px, y: 0px, width: window.width - 50px, height: 80px) {
        \assert parent.width >= 300px as "Built-in slot width failed";
        \Rect(x: parent.left, y: parent.top, width: parent.width, height: 20px, color: #000000)
    }
    "#;
    match compile_default(builtin_fail, 800.0, 600.0) {
        Err(CompileError::LayoutAssertionViolated { message, .. }) => {
            assert!(message.contains("Built-in slot width failed"));
        }
        other => panic!("expected LayoutAssertionViolated, got {:?}", other),
    }

    // 4. Custom component consumer { \assert ... } slot passing and failing
    let custom_slot_pass = r#"
    \Window(min_width: 400px)
    \Component Frame(w: Distance) {
        \alias width = w;
        \Box(x: 0px, y: 0px, width: w, height: 100px) {
            \Children(x: parent.left, y: parent.top, width: parent.width)
        }
    }
    \Frame(w: window.width - 40px) {
        \assert parent.width >= 320px as "Consumer slot width failed";
        \Rect(x: parent.left, y: parent.top, width: parent.width, height: 20px, color: #112233)
    }
    "#;
    assert!(compile_default(custom_slot_pass, 800.0, 600.0).is_ok());

    let custom_slot_fail = r#"
    \Window(min_width: 320px)
    \Component Frame(w: Distance) {
        \alias width = w;
        \Box(x: 0px, y: 0px, width: w, height: 100px) {
            \Children(x: parent.left, y: parent.top, width: parent.width)
        }
    }
    \Frame(w: window.width - 40px) {
        \assert parent.width >= 320px as "Consumer slot width failed";
        \Rect(x: parent.left, y: parent.top, width: parent.width, height: 20px, color: #112233)
    }
    "#;
    match compile_default(custom_slot_fail, 800.0, 600.0) {
        Err(CompileError::LayoutAssertionViolated { message, .. }) => {
            assert!(message.contains("Consumer slot width failed"));
        }
        other => panic!("expected LayoutAssertionViolated, got {:?}", other),
    }
}

#[test]
fn test_4a_assert_non_boolean_rejected_and_off_level_keeps_structural() {
    let non_bool = r#"
    \assert 42px as "Not a boolean";
    "#;
    match compile_default(non_bool, 800.0, 600.0) {
        Err(CompileError::TypeMismatch { expected, .. }) => {
            assert_eq!(expected, "Boolean");
        }
        other => panic!("expected TypeMismatch(Boolean), got {:?}", other),
    }

    let layout_bad_structural_ok = r#"
    \Window(min_width: 200px)
    \assert window.width >= 500px as "Layout assert skipped when Off";
    "#;
    let off_opts = VerifyOptions {
        level: AssertLevel::Off,
        ..Default::default()
    };
    let compiled = compile_with_opts(layout_bad_structural_ok, 800.0, 600.0, &off_opts)
        .expect("AssertLevel::Off skips deferred layout asserts");
    assert!(compiled.warnings().is_empty());

    let structural_bad = r#"
    \use {Paper} from "components/material/Paper.dt"
    \Paper(x: 0px, y: 0px, width: 200px, height: 100px) {
        \Rect(x: parent.left, y: parent.top, width: 10px, height: 10px, color: #000000)
        \Rect(x: parent.left, y: parent.top, width: 10px, height: 10px, color: #ffffff)
    }
    "#;
    match compile_with_opts(structural_bad, 800.0, 600.0, &off_opts) {
        Err(CompileError::AssertionFailed { .. }) => {}
        other => panic!(
            "expected structural AssertionFailed even with AssertLevel::Off, got {:?}",
            other
        ),
    }
}

// ============================================================================
// Step 4B: Symmetric 1D piecewise-affine GeomRange solver & traces
// ============================================================================

#[test]
fn test_4b_correlated_cancellation_and_witness_trace() {
    let correlated = r#"
    \assert window.width * 0.5 >= window.width * 0.25 as "Correlated affine cancellation";
    "#;
    let ok = compile_default(correlated, 800.0, 600.0).expect("correlated cancellation passes");
    assert!(ok.warnings().is_empty());

    let paper_padin_pass = r#"
    \use {Paper} from "components/material/Paper.dt"
    \use "components/layout/PadIn.dt"
    \Window(min_width: 480px)
    \Paper(x: 0px, y: 0px, width: window.width, padding_x: 112px) {
        \PadIn(padding_x: 40px) {
            \let b = \Box(height: 40px) {}
            \assert b.width >= 160px as "Column fits";
        }
    }
    "#;
    assert!(compile_default(paper_padin_pass, 800.0, 600.0).is_ok());

    let paper_padin_fail = r#"
    \use {Paper} from "components/material/Paper.dt"
    \use "components/layout/PadIn.dt"
    \Window(min_width: 480px)
    \Paper(x: 0px, y: 0px, width: window.width, padding_x: 112px) {
        \PadIn(padding_x: 40px) {
            \let b = \Box(height: 40px) {}
            \assert b.width >= 180px as "Column too narrow";
        }
    }
    "#;
    match compile_default(paper_padin_fail, 800.0, 600.0) {
        Err(CompileError::LayoutAssertionViolated {
            message, details, ..
        }) => {
            assert!(message.contains("Column too narrow"));
            assert!(
                details.contains("480.0px"),
                "expected counterexample width 480.0px in details:\n{}",
                details
            );
            assert!(
                details.contains("176px"),
                "expected failing lhs 176px in details:\n{}",
                details
            );
        }
        other => panic!("expected LayoutAssertionViolated, got {:?}", other),
    }
}

#[test]
fn test_4b_piecewise_min_max_match_enum_and_clamp() {
    let piecewise = r#"
    \Enum Screen {
        Mobile,
        Tablet,
        Desktop
    }
    \Window(min_width: 320px)
    \let screen = match {
        window.width < 600px => Screen.Mobile,
        window.width < 1024px => Screen.Tablet,
        _ => Screen.Desktop
    };
    \let col_from_screen = match screen {
        Screen.Mobile => max(160px, window.width - 40px),
        Screen.Tablet | Screen.Desktop => min(480px, window.width * 0.5)
    };
    \let guard_margin = match {
        window.width < 600px => 20px,
        _ => 40px
    };
    \state split_x: Distance = 220px;
    \let pane = \Box(
        x: 0px,
        y: 0px,
        width: clamp(split_x, 160px, 400px),
        height: col_from_screen - guard_margin
    ) {}
    \assert col_from_screen >= 280px as "Derived width across breakpoints >= 280px";
    \assert pane.width >= 150px as "Clamped state satisfies lower bound universally";
    "#;
    let compiled = compile_default(piecewise, 800.0, 600.0)
        .expect("piecewise breakpoints + clamped state prove cleanly");
    assert!(compiled.warnings().is_empty());

    // Break the piecewise lower bound at Desktop/Mobile boundary check
    let piecewise_bad = r#"
    \Enum Screen {
        Mobile,
        Desktop
    }
    \Window(min_width: 320px)
    \let screen = match {
        window.width < 600px => Screen.Mobile,
        _ => Screen.Desktop
    };
    \let col = match screen {
        Screen.Mobile => max(160px, window.width - 40px),
        Screen.Desktop => min(480px, window.width * 0.4)
    };
    \let col_box = \Box(x: 0px, y: 0px, width: col, height: 20px) {}
    // Desktop covers [600, inf), where 600 * 0.4 = 240 < 260
    \assert col_box.width >= 260px as "Desktop min column too small at 600px";
    "#;
    match compile_default(piecewise_bad, 1200.0, 800.0) {
        Err(CompileError::LayoutAssertionViolated {
            message, details, ..
        }) => {
            assert!(message.contains("Desktop min column too small at 600px"));
            assert!(
                details.contains("240px"),
                "expected desktop counterexample 240px in details:\n{}",
                details
            );
        }
        other => panic!("expected LayoutAssertionViolated, got {:?}", other),
    }
}

// ============================================================================
// Step 4C: Cone-scoped finite \state enumeration & combination cap
// ============================================================================

#[test]
fn test_4c_cone_scoped_finite_states_ignore_unrelated_float_state() {
    let ok_src = r#"
    \Enum Density {
        Compact,
        Regular
    }
    \Window(min_width: 420px)
    \state expanded: Boolean = true;
    \state density: Density = Density.Regular;
    // Continuous Float state outside the assertion cone must not block verification
    \state unrelated_slider: Float = 0.5;
    \Rect(x: 0px, y: 0px, width: unrelated_slider * 100px, height: 10px, color: #999999)

    \let sidebar = expanded ? 120px : 40px;
    \let pad = match density {
        Density.Compact => 16px,
        Density.Regular => 32px
    };
    \let content = \Box(x: 0px, y: 20px, width: window.width - sidebar - pad, height: 40px) {}
    // Worst case: 420 - 120 - 32 = 268px >= 250px
    \assert content.width >= 250px as "Content width across all finite states";
    "#;
    let compiled = compile_default(ok_src, 800.0, 600.0)
        .expect("cone-scoped finite state enumeration succeeds without warnings");
    assert!(compiled.warnings().is_empty());

    let fail_src = r#"
    \Enum Density {
        Compact,
        Spacious
    }
    \Window(min_width: 420px)
    \state expanded: Boolean = false;
    \state density: Density = Density.Compact;
    \state unrelated_slider: Float = 0.5;
    \Rect(x: 0px, y: 0px, width: unrelated_slider * 100px, height: 10px, color: #999999)

    \let sidebar = expanded ? 140px : 40px;
    \let pad = match density {
        Density.Compact => 16px,
        Density.Spacious => 48px
    };
    \let content = \Box(x: 0px, y: 20px, width: window.width - sidebar - pad, height: 40px) {}
    // (false, Compact)=364, (false, Spacious)=332, (true, Compact)=264 >= 250; ONLY (true, Spacious)=232 < 250 fails
    \assert content.width >= 250px as "Content too narrow when expanded+spacious";
    "#;
    match compile_default(fail_src, 800.0, 600.0) {
        Err(CompileError::LayoutAssertionViolated {
            message, details, ..
        }) => {
            assert!(message.contains("Content too narrow when expanded+spacious"));
            assert!(
                details.contains("expanded = true") && details.contains("Spacious"),
                "expected failing state assignment in details:\n{}",
                details
            );
        }
        other => panic!("expected LayoutAssertionViolated, got {:?}", other),
    }
}

#[test]
fn test_4c_state_combination_cap_warning_and_strict_error() {
    let src = r#"
    \Window(min_width: 400px)
    \state a: Boolean = false;
    \state b: Boolean = false;
    \state c: Boolean = false;
    \let total = (a ? 10px : 20px) + (b ? 10px : 20px) + (c ? 10px : 20px);
    \assert window.width - total >= 300px as "Needs capped state search";
    "#;

    let capped_warn = VerifyOptions {
        max_state_combinations: 4, // 2*2*2 = 8 > 4
        strict_asserts: false,
        ..Default::default()
    };
    let compiled = compile_with_opts(src, 800.0, 600.0, &capped_warn)
        .expect("exceeding max_state_combinations warns when non-strict");
    assert!(
        compiled
            .warnings()
            .iter()
            .any(|w| w.kind == VerifyWarningKind::UnverifiableStateBound),
        "expected UnverifiableStateBound warning, got {:?}",
        compiled.warnings()
    );

    let capped_strict = VerifyOptions {
        max_state_combinations: 4,
        strict_asserts: true,
        ..Default::default()
    };
    match compile_with_opts(src, 800.0, 600.0, &capped_strict) {
        Err(CompileError::UnverifiableStateBound { .. }) => {}
        other => panic!("expected UnverifiableStateBound error, got {:?}", other),
    }
}

// ============================================================================
// Step 4D: ParagraphStyle.min_width & implicit non-negativity
// ============================================================================

#[test]
fn test_4d_paragraph_style_min_width_and_implicit_nonneg() {
    // 1. Constrained Text with ParagraphStyle(min_width: 180px) vs available 160px fails, 150px passes
    let text_min_fail = r#"
    \use {Paper} from "components/material/Paper.dt"
    \use "components/layout/PadIn.dt"
    \env font = \Font(family: "Arial", size: 14pt, line_height: 18pt);
    \Window(min_width: 400px)
    \Paper(x: 0px, y: 0px, width: window.width, padding_x: 100px) {
        \PadIn(padding_x: 20px) {
            \Text(paragraph_style: \ParagraphStyle(min_width: 180px)) {
                Narrow card body that still demands at least 180px.
            }
        }
    }
    "#;
    match compile_default(text_min_fail, 800.0, 600.0) {
        Err(CompileError::LayoutAssertionViolated { message, .. }) => {
            assert!(
                message.contains("min_width"),
                "expected min_width message, got {}",
                message
            );
        }
        other => panic!("expected LayoutAssertionViolated, got {:?}", other),
    }

    let text_min_pass = r#"
    \use {Paper} from "components/material/Paper.dt"
    \use "components/layout/PadIn.dt"
    \env font = \Font(family: "Arial", size: 14pt, line_height: 18pt);
    \Window(min_width: 400px)
    \Paper(x: 0px, y: 0px, width: window.width, padding_x: 100px) {
        \PadIn(padding_x: 20px) {
            \Text(paragraph_style: \ParagraphStyle(min_width: 150px)) {
                Narrow card body comfortably wider than 150px.
            }
        }
    }
    "#;
    assert!(compile_default(text_min_pass, 800.0, 600.0).is_ok());

    // 2. ParagraphStyle.min_width & derived ParagraphStyle inheritance
    let para_derived_fail = r#"
    \env font = \Font(family: "Arial", size: 12pt, line_height: 16pt);
    \let base = \ParagraphStyle(min_width: 12em);
    \let derived = \ParagraphStyle(paragraph_style: base, line_break: LineBreak.Optimal);
    \Window(min_width: 140px)
    \Text(x: 0px, y: 0px, width: window.width, paragraph_style: derived) {
        Inherited min_width of 12em (= 144pt = 192px) exceeds 140px.
    }
    "#;
    match compile_default(para_derived_fail, 800.0, 600.0) {
        Err(CompileError::LayoutAssertionViolated { message, .. }) => {
            assert!(message.contains("min_width"));
        }
        other => panic!(
            "expected derived ParagraphStyle min_width failure, got {:?}",
            other
        ),
    }

    // 3. Per-Text paragraph_style overrides ambient \env paragraph_style.min_width,
    //    and direct \Text(min_width: ...) is rejected (min_width lives exclusively on ParagraphStyle)
    let override_pass = r#"
    \env font = \Font(family: "Arial", size: 12pt, line_height: 16pt);
    \let wide_style = \ParagraphStyle(min_width: 500px);
    \env paragraph_style = wide_style;
    \Window(min_width: 200px)
    \Text(
        x: 0px,
        y: 0px,
        width: window.width,
        paragraph_style: \ParagraphStyle(paragraph_style: wide_style, min_width: 80px)
    ) {
        Derived ParagraphStyle overrides ambient min_width.
    }
    "#;
    assert!(compile_default(override_pass, 800.0, 600.0).is_ok());

    let direct_text_min_width = r#"
    \env font = \Font(family: "Arial", size: 12pt, line_height: 16pt);
    \Text(x: 0px, y: 0px, width: 200px, min_width: 80px) {
        Direct min_width on Text is rejected.
    }
    "#;
    assert!(
        compile_default(direct_text_min_width, 800.0, 600.0).is_err(),
        "Text should not accept min_width directly"
    );

    let neg_para_min_width = r#"
    \env font = \Font(family: "Arial", size: 12pt, line_height: 16pt);
    \env paragraph_style = \ParagraphStyle(min_width: -10px);
    \Text(x: 0px, y: 0px, width: 200px) {
        Negative ParagraphStyle min_width is rejected.
    }
    "#;
    assert!(matches!(
        compile_default(neg_para_min_width, 800.0, 600.0),
        Err(CompileError::LayoutAssertionViolated { .. })
    ));

    // 4. Unconstrained Text (no width constraint) emits neither error nor non-geometric warning
    let unconstrained_text = r#"
    \env font = \Font(family: "Arial", size: 12pt, line_height: 16pt);
    \env paragraph_style = \ParagraphStyle(min_width: 500px);
    \Text(x: 0px, y: 0px) {
        Short
    }
    "#;
    let compiled = compile_default(unconstrained_text, 800.0, 600.0)
        .expect("unconstrained Text compiles cleanly");
    assert!(compiled.warnings().is_empty());

    // 5. Implicit non-negativity on Rect and over-padded PadIn
    let neg_rect = r#"
    \Rect(x: 0px, y: 0px, width: -10px, height: 20px, color: #000000)
    "#;
    assert!(matches!(
        compile_default(neg_rect, 800.0, 600.0),
        Err(CompileError::LayoutAssertionViolated { .. })
    ));

    let over_padded = r#"
    \use "components/layout/PadIn.dt"
    \Window(min_width: 400px)
    \Box(x: 0px, y: 0px, width: window.width, height: 100px) {
        \PadIn(padding_x: 250px) {
            \Rect(height: 20px, color: #000000)
        }
    }
    "#;
    assert!(matches!(
        compile_default(over_padded, 800.0, 600.0),
        Err(CompileError::LayoutAssertionViolated { .. })
    ));
}

// ============================================================================
// Step 4E: 2D (W, H) solver, Critical / Sample tiers, and live Dom warnings
// ============================================================================

#[test]
fn test_4e_2d_coupled_window_assertions() {
    let pass_min_wh = r#"
    \Window(min_width: 400px, min_height: 300px)
    \assert min(window.width, window.height) >= 300px as "Both axes >= 300px";
    "#;
    assert!(compile_default(pass_min_wh, 800.0, 600.0).is_ok());

    let fail_w_gt_h = r#"
    \Window(min_width: 400px, min_height: 300px)
    \assert window.width > window.height as "Landscape only";
    "#;
    match compile_default(fail_w_gt_h, 800.0, 600.0) {
        Err(CompileError::LayoutAssertionViolated { message, .. }) => {
            assert!(message.contains("Landscape only"));
        }
        other => panic!("expected 2D counterexample failure, got {:?}", other),
    }
}

#[test]
fn test_4e_non_geometric_text_height_tiers_geometric_critical_sample() {
    let long_text_src = r#"
    \env font = \Font(family: "Arial", size: 14pt, line_height: 20pt);
    \Window(min_width: 80px, min_height: 200px)
    \let t = \Text(x: 0px, y: 0px, width: window.width) {
        DirectedType compiles declarative geometric layout assertions alongside critical point checks on wrapped text blocks.
    }
    \assert t.width > t.height as "Text block must remain wider than tall";
    "#;

    // Level 1 (Geometric): cannot prove Text.height algebraically -> non-fatal warning
    let geom_ok = compile_with_opts(
        long_text_src,
        800.0,
        600.0,
        &VerifyOptions {
            level: AssertLevel::Geometric,
            strict_asserts: false,
            ..Default::default()
        },
    )
    .expect("Geometric level warns on non-geometric assert without strict_asserts");
    assert!(geom_ok
        .warnings()
        .iter()
        .any(|w| w.kind == VerifyWarningKind::UnverifiableNonGeometricAssert));

    // Level 1 (Geometric + strict_asserts): errors on UnverifiableNonGeometricAssert
    match compile_with_opts(
        long_text_src,
        800.0,
        600.0,
        &VerifyOptions {
            level: AssertLevel::Geometric,
            strict_asserts: true,
            ..Default::default()
        },
    ) {
        Err(CompileError::UnverifiableNonGeometricAssert { .. }) => {}
        other => panic!("expected UnverifiableNonGeometricAssert, got {:?}", other),
    }

    // Level 2 (Critical): evaluates concrete critical point W=80 and catches t.height > t.width
    match compile_with_opts(
        long_text_src,
        800.0,
        600.0,
        &VerifyOptions {
            level: AssertLevel::Critical,
            strict_asserts: false,
            ..Default::default()
        },
    ) {
        Err(CompileError::LayoutAssertionViolated { message, .. }) => {
            assert!(message.contains("Text block must remain wider than tall"));
        }
        other => panic!("expected Critical point failure at W=80, got {:?}", other),
    }

    // Wide min_width (800px) with short wrapped text: passes critical point check, still warns unprovable across interior unless strict
    let wide_short_src = r#"
    \env font = \Font(family: "Arial", size: 14pt, line_height: 20pt);
    \Window(min_width: 800px, min_height: 200px)
    \let t = \Text(x: 0px, y: 0px, width: window.width) {
        Single short line.
    }
    \assert t.width > t.height as "Wide short line stays wider than tall";
    "#;
    let crit_wide_warn = compile_with_opts(
        wide_short_src,
        800.0,
        600.0,
        &VerifyOptions {
            level: AssertLevel::Critical,
            strict_asserts: false,
            ..Default::default()
        },
    )
    .expect("Critical level passes critical points and emits warning");
    assert!(crit_wide_warn
        .warnings()
        .iter()
        .any(|w| w.kind == VerifyWarningKind::UnverifiableNonGeometricAssert));

    match compile_with_opts(
        wide_short_src,
        800.0,
        600.0,
        &VerifyOptions {
            level: AssertLevel::Critical,
            strict_asserts: true,
            ..Default::default()
        },
    ) {
        Err(CompileError::UnverifiableNonGeometricAssert { .. }) => {}
        other => panic!(
            "expected UnverifiableNonGeometricAssert under Critical+strict, got {:?}",
            other
        ),
    }

    // Level 3 (Sample): exercises sample_count & extra_viewports
    let sample_wide_ok = compile_with_opts(
        wide_short_src,
        800.0,
        600.0,
        &VerifyOptions {
            level: AssertLevel::Sample,
            sample_count: 3,
            extra_viewports: vec![(960.0, 640.0)],
            strict_asserts: false,
            ..Default::default()
        },
    )
    .expect("Sample level passes across samples & extra_viewports");
    assert!(sample_wide_ok
        .warnings()
        .iter()
        .any(|w| w.kind == VerifyWarningKind::UnverifiableNonGeometricAssert));

    // Sample level catches a non-linear width pinch via extra_viewports even when Critical at min_width=400px passes
    let pinch_src = r#"
    \env font = \Font(family: "Arial", size: 14pt, line_height: 20pt);
    \Window(min_width: 400px, min_height: 200px)
    \let pinch_t = (window.width - 600px) / 100px;
    \let pinch_w = pinch_t * pinch_t * 50px + 60px;
    \let t = \Text(x: 0px, y: 0px, width: pinch_w) {
        DirectedType compiles declarative geometric layout assertions alongside critical point checks on wrapped text blocks.
    }
    \assert t.width > t.height as "Sampled extra viewport catches wrapping";
    "#;
    // Critical only tests W=400 (pinch_w = 260px), where text easily fits -> warning only
    assert!(compile_with_opts(
        pinch_src,
        800.0,
        600.0,
        &VerifyOptions {
            level: AssertLevel::Critical,
            strict_asserts: false,
            ..Default::default()
        },
    )
    .is_ok());

    match compile_with_opts(
        pinch_src,
        800.0,
        600.0,
        &VerifyOptions {
            level: AssertLevel::Sample,
            sample_count: 2,
            extra_viewports: vec![(600.0, 400.0)],
            strict_asserts: false,
            ..Default::default()
        },
    ) {
        Err(CompileError::LayoutAssertionViolated { message, .. }) => {
            assert!(message.contains("Sampled extra viewport catches wrapping"));
        }
        other => panic!(
            "expected Sample extra_viewports failure at 600x400 (pinch_w=60px), got {:?}",
            other
        ),
    }
}

#[test]
fn test_4e_live_dom_records_non_fatal_warnings_and_rejects_structural_asserts() {
    let src = r#"
    \use {Paper} from "components/material/Paper.dt"
    \Window(min_width: 400px, min_height: 300px)
    \Paper(x: 0px, y: 0px, width: window.width - 100px, height: 120px) {
        \Rect(x: parent.left, y: parent.top, width: parent.width, height: 20px, color: #224466)
    }
    \assert window.width - 100px >= 200px as "Live DOM minimum margin check";
    "#;

    let mut dom = Dom::from_source_with_window(src, 800.0, 600.0).expect("dom parse");
    dom.set_assert_level(AssertLevel::Geometric);
    dom.commit().expect("initial commit succeeds");
    assert!(dom.layout_warnings().is_empty());

    // Mutate Window node min_width via set_port so `window.width - 100 >= 200` is violated
    // Wait: assert is on `window.width`; shrink window min_width to 250px via Paper/Node mutation
    let papers = dom.query_by_tag(None, &["Paper"]).unwrap();
    assert_eq!(papers.len(), 1);
    // Give Rect a negative width so implicit non-negativity trips on live DOM mutation
    let rects = dom.query_by_tag(None, &["Rect"]).unwrap();
    assert_eq!(rects.len(), 1);
    let neg_expr = parse(r#"\Rect(width: -15px)"#)
        .unwrap()
        .items
        .into_iter()
        .find_map(|it| match it {
            directedtype::ast::Item::Node(n) => n
                .ports
                .into_iter()
                .find(|p| p.name.as_str() == "width")
                .map(|p| p.expr),
            _ => None,
        })
        .unwrap();
    dom.set_port(rects[0], "width", neg_expr).unwrap();

    // Non-fatal in live DOM: commit succeeds and surfaces LayoutAssertionViolated warning
    dom.commit().expect("live DOM commit remains non-fatal for layout asserts");
    assert!(
        dom.layout_warnings()
            .iter()
            .any(|w| w.kind == VerifyWarningKind::LayoutAssertionViolated),
        "expected non-fatal LayoutAssertionViolated warning, got {:?}",
        dom.layout_warnings()
    );

    // Turning AssertLevel::Off clears layout warnings on commit
    dom.set_assert_level(AssertLevel::Off);
    dom.commit().expect("commit ok with AssertLevel::Off");
    assert!(dom.layout_warnings().is_empty());

    // Violating structural `\assert children.len == 1` via append_child STILL errors on commit
    let extra = dom
        .parse_fragment(r#"\Rect(x: 0px, y: 0px, width: 10px, height: 10px, color: #000000)"#)
        .unwrap();
    dom.append_child(papers[0], extra).unwrap();
    let err = dom.commit().expect_err("structural Paper children.len == 1 must still fail");
    let msg = err.to_string();
    assert!(
        msg.contains("Should have only one child") || msg.contains("children.len"),
        "unexpected structural error: {}",
        msg
    );
    let _ = NodeId::WINDOW; // silence if unused in future tweaks
}
