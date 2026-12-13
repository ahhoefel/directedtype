use directedtype::compiler::compiled::CompiledDocument;
use directedtype::compiler::expanded::NodeId;
use directedtype::compiler::module::FsResolver;
use directedtype::compiler::value::Value;
use directedtype::compiler::verify::VerifyOptions;
use directedtype::parser::parse_document;
use std::path::Path;

fn compile_dt(src: &str) -> CompiledDocument {
    let doc = parse_document(src).expect("parse failed");
    CompiledDocument::compile_with_resolver(&doc, 800.0, 600.0, Path::new("."), &FsResolver)
        .expect("compile failed")
}

fn compile_dt_err(src: &str) -> String {
    let doc = parse_document(src).expect("parse failed");
    let err =
        CompiledDocument::compile_with_resolver(&doc, 800.0, 600.0, Path::new("."), &FsResolver)
            .expect_err("expected compile error");
    format!("{err}")
}

fn find_rect_by_width(compiled: &CompiledDocument, approx_w: f64) -> NodeId {
    compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect" && (n.rect.width - approx_w).abs() < 0.5)
        .expect("rect not found")
        .id
}

fn node_x(compiled: &CompiledDocument, id: NodeId) -> f64 {
    compiled.layout.get_node(id).unwrap().rect.x
}

fn node_y(compiled: &CompiledDocument, id: NodeId) -> f64 {
    compiled.layout.get_node(id).unwrap().rect.y
}

#[test]
fn test_transition_curve_mount_animate_and_settle() {
    let src = r#"
\use { linear } from std:Easing

\Component Card {
    \state active: Boolean = false
    \let bar_x = \Transition(
        target: active ? 200px : 0px,
        duration: 200ms,
        easing: linear
    )
    \Rect(x: bar_x, y: 0px, width: 50px, height: 50px, color: #ffffff)
}

\Card
"#;
    let mut compiled = compile_dt(src);
    let card_id = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Card")
        .unwrap()
        .id;
    let rect_id = find_rect_by_width(&compiled, 50.0);

    // Mounts at target without flashing or animating
    assert!(!compiled.has_active_timers());
    assert!((node_x(&compiled, rect_id) - 0.0).abs() < 1e-6);

    // Flip target to 200px
    compiled
        .set_state(card_id, "active", Value::Bool(true))
        .unwrap();
    assert!(compiled.has_active_timers());
    assert!((node_x(&compiled, rect_id) - 0.0).abs() < 1e-6);

    // Halfway through 200ms linear transition => 100px
    compiled.advance_timers(100_000).unwrap();
    assert!(compiled.has_active_timers());
    let mid_x = node_x(&compiled, rect_id);
    assert!(
        (mid_x - 100.0).abs() < 1e-3,
        "expected ~100px at 100ms, got {mid_x}"
    );

    // Complete 200ms => settles exactly at 200px and stops ticking
    compiled.advance_timers(100_000).unwrap();
    assert!(!compiled.has_active_timers());
    let end_x = node_x(&compiled, rect_id);
    assert!(
        (end_x - 200.0).abs() < 1e-6,
        "expected 200px at 200ms, got {end_x}"
    );
}

#[test]
fn test_transition_proportional_vs_fixed_midflight_reversal() {
    let src = r#"
\use { linear } from std:Easing

\Component Demo {
    \state open: Boolean = false
    \let x_prop = \Transition(
        target: open ? 200px : 0px,
        duration: 400ms,
        easing: linear,
        interrupt: InterruptMode.Proportional
    )
    \let x_fixed = \Transition(
        target: open ? 200px : 0px,
        duration: 400ms,
        easing: linear,
        interrupt: InterruptMode.Fixed
    )
    \Rect(x: x_prop, y: 0px, width: 41px, height: 20px, color: #ffffff)
    \Rect(x: x_fixed, y: 30px, width: 42px, height: 20px, color: #ffffff)
}

\Demo
"#;
    let mut compiled = compile_dt(src);
    let demo_id = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Demo")
        .unwrap()
        .id;
    let r_prop = find_rect_by_width(&compiled, 41.0);
    let r_fixed = find_rect_by_width(&compiled, 42.0);

    // Open and advance 100ms (25% of 400ms -> both at 50px)
    compiled
        .set_state(demo_id, "open", Value::Bool(true))
        .unwrap();
    compiled.advance_timers(100_000).unwrap();
    assert!((node_x(&compiled, r_prop) - 50.0).abs() < 1e-3);
    assert!((node_x(&compiled, r_fixed) - 50.0).abs() < 1e-3);

    // Reverse mid-flight back to 0px! Neither should jump!
    compiled
        .set_state(demo_id, "open", Value::Bool(false))
        .unwrap();
    assert!((node_x(&compiled, r_prop) - 50.0).abs() < 1e-3);
    assert!((node_x(&compiled, r_fixed) - 50.0).abs() < 1e-3);

    // Advance 100ms:
    // - Proportional scaled return duration to 0.25 * 400ms = 100ms -> already settled at 0px!
    // - Fixed keeps full 400ms duration from 50px -> 0px -> at 100ms it is 25% of the way back = 37.5px!
    compiled.advance_timers(100_000).unwrap();
    let prop_x = node_x(&compiled, r_prop);
    let fixed_x = node_x(&compiled, r_fixed);
    assert!(
        prop_x.abs() < 1e-6,
        "Proportional reversal should settle in 100ms, got {prop_x}"
    );
    assert!(
        (fixed_x - 37.5).abs() < 1e-3,
        "Fixed reversal should be at 37.5px after 100ms of 400ms, got {fixed_x}"
    );

    // Advance remaining 300ms -> Fixed also settles cleanly
    compiled.advance_timers(300_000).unwrap();
    assert!(!compiled.has_active_timers());
    assert!(node_x(&compiled, r_fixed).abs() < 1e-6);
}

#[test]
fn test_transition_easing_presets_and_component_expr_param() {
    let src = r#"
\use { ease_in, ease_out, back_out } from std:Easing

\Component EasedBox(easing: Expr = ease_out) {
    \state active: Boolean = false
    \let pos = \Transition(target: active ? 100px : 0px, duration: 200ms, easing: easing)
    \Rect(x: pos, y: 0px, width: 30px, height: 30px, color: #ffffff)
}

\EasedBox(easing: ease_in)
\EasedBox(easing: ease_out)
\EasedBox(easing: back_out)
\EasedBox(easing: \Expr(t: Float) { t * t * t })
"#;
    let mut compiled = compile_dt(src);
    let boxes: Vec<_> = compiled
        .layout
        .nodes
        .iter()
        .filter(|n| n.name == "EasedBox")
        .map(|n| n.id)
        .collect();
    let rects: Vec<_> = compiled
        .layout
        .nodes
        .iter()
        .filter(|n| n.name == "Rect")
        .map(|n| n.id)
        .collect();
    assert_eq!(boxes.len(), 4);
    assert_eq!(rects.len(), 4);

    for &bid in &boxes {
        compiled
            .set_state(bid, "active", Value::Bool(true))
            .unwrap();
    }

    // At t = 0.5 (100ms):
    // ease_in < 50px, ease_out > 50px, cubic t^3 = 12.5px
    compiled.advance_timers(100_000).unwrap();
    let x_in = node_x(&compiled, rects[0]);
    let x_out = node_x(&compiled, rects[1]);
    let x_cubic = node_x(&compiled, rects[3]);
    assert!(x_in < 45.0, "ease_in at t=0.5 should be < 45, got {x_in}");
    assert!(x_out > 55.0, "ease_out at t=0.5 should be > 55, got {x_out}");
    assert!(
        (x_cubic - 12.5).abs() < 1e-2,
        "t^3 at t=0.5 should be 12.5, got {x_cubic}"
    );

    // At t = 0.7 (140ms): back_out overshoots > 100px!
    compiled.advance_timers(40_000).unwrap();
    let x_back = node_x(&compiled, rects[2]);
    assert!(
        x_back > 100.0,
        "back_out at t=0.7 should overshoot > 100px, got {x_back}"
    );

    // Settle all
    compiled.advance_timers(60_000).unwrap();
    assert!(!compiled.has_active_timers());
    for &rid in &rects {
        assert!((node_x(&compiled, rid) - 100.0).abs() < 1e-6);
    }
}

#[test]
fn test_transition_spring_bounce_and_velocity_preservation() {
    let src = r#"
\Component SpringDemo {
    \state active: Boolean = false
    \let x_smooth = \Transition(target: active ? 200px : 0px, duration: 400ms, bounce: 0.0)
    \let x_bouncy = \Transition(target: active ? 200px : 0px, duration: 400ms, bounce: 0.45)
    \let x_heavy  = \Transition(target: active ? 200px : 0px, duration: 400ms, bounce: -0.5)
    \Rect(x: x_smooth, y: 0px, width: 31px, height: 20px, color: #ffffff)
    \Rect(x: x_bouncy, y: 30px, width: 32px, height: 20px, color: #ffffff)
    \Rect(x: x_heavy,  y: 60px, width: 33px, height: 20px, color: #ffffff)
}

\SpringDemo
"#;
    let mut compiled = compile_dt(src);
    let demo_id = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "SpringDemo")
        .unwrap()
        .id;
    let r_smooth = find_rect_by_width(&compiled, 31.0);
    let r_bouncy = find_rect_by_width(&compiled, 32.0);
    let r_heavy = find_rect_by_width(&compiled, 33.0);

    compiled
        .set_state(demo_id, "active", Value::Bool(true))
        .unwrap();

    let mut max_smooth = 0.0_f64;
    let mut max_bouncy = 0.0_f64;
    let mut max_heavy = 0.0_f64;

    // Sample over 2.5 seconds in 16ms frames
    for _ in 0..160 {
        compiled.advance_timers(16_000).unwrap();
        max_smooth = max_smooth.max(node_x(&compiled, r_smooth));
        max_bouncy = max_bouncy.max(node_x(&compiled, r_bouncy));
        max_heavy = max_heavy.max(node_x(&compiled, r_heavy));
    }

    assert!(
        max_smooth <= 200.05,
        "Critically damped spring should not overshoot, max={max_smooth}"
    );
    assert!(
        max_bouncy > 215.0,
        "Bouncy spring (bounce: 0.45) should overshoot > 215px, max={max_bouncy}"
    );
    assert!(
        max_heavy <= 200.05,
        "Overdamped spring should not overshoot, max={max_heavy}"
    );
    assert!(
        !compiled.has_active_timers(),
        "All springs should have settled after 2.5s"
    );

    // Now test velocity preservation on mid-flight reversal:
    // Flip active -> false, run 80ms so smooth spring is moving fast in negative direction,
    // then flip back to true mid-flight: velocity should carry it slightly further negative
    // before reversing smoothly back to 200px!
    compiled
        .set_state(demo_id, "active", Value::Bool(false))
        .unwrap();
    for _ in 0..5 {
        compiled.advance_timers(16_000).unwrap();
    }
    let x_at_reversal = node_x(&compiled, r_smooth);
    assert!(
        x_at_reversal > 20.0 && x_at_reversal < 190.0,
        "expected mid-flight position, got {x_at_reversal}"
    );

    compiled
        .set_state(demo_id, "active", Value::Bool(true))
        .unwrap();
    compiled.advance_timers(16_000).unwrap();
    let x_one_frame_after = node_x(&compiled, r_smooth);
    assert!(
        x_one_frame_after < x_at_reversal,
        "Spring must preserve negative momentum across target reversal: at_rev={x_at_reversal}, +16ms={x_one_frame_after}"
    );

    // Eventually settles cleanly at 200px
    for _ in 0..160 {
        if !compiled.has_active_timers() {
            break;
        }
        compiled.advance_timers(16_000).unwrap();
    }
    assert!(!compiled.has_active_timers());
    assert!((node_x(&compiled, r_smooth) - 200.0).abs() < 1e-4);
}

#[test]
fn test_transition_color_oklab_and_float_opacity() {
    let src = r#"
\use { linear } from std:Easing

\Component Swatch {
    \state active: Boolean = false
    \let bg = \Transition(target: active ? #22c55e : #ef4444, duration: 200ms, easing: linear)
    \let op = \Transition(target: active ? 1.0 : 0.2, duration: 200ms, easing: linear)
    \Rect(x: 0px, y: 0px, width: 60px, height: 60px, color: bg, opacity: op)
}

\Swatch
"#;
    let mut compiled = compile_dt(src);
    let sw_id = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Swatch")
        .unwrap()
        .id;
    let rect_id = find_rect_by_width(&compiled, 60.0);

    let fill_of = |c: &CompiledDocument| {
        c.layout
            .get_value(rect_id, "color")
            .and_then(|v| v.as_str())
            .unwrap()
            .to_string()
    };
    let op_of = |c: &CompiledDocument| {
        c.layout
            .get_value(rect_id, "opacity")
            .and_then(|v| v.as_f64())
            .unwrap()
    };

    assert_eq!(fill_of(&compiled), "#ef4444");
    assert!((op_of(&compiled) - 0.2).abs() < 1e-6);

    compiled
        .set_state(sw_id, "active", Value::Bool(true))
        .unwrap();
    compiled.advance_timers(100_000).unwrap();

    let mid_fill = fill_of(&compiled);
    let mid_op = op_of(&compiled);
    assert_ne!(mid_fill, "#ef4444");
    assert_ne!(mid_fill, "#22c55e");
    assert!(
        (mid_op - 0.6).abs() < 1e-3,
        "expected opacity 0.6, got {mid_op}"
    );

    compiled.advance_timers(100_000).unwrap();
    assert!(!compiled.has_active_timers());
    assert_eq!(fill_of(&compiled), "#22c55e");
    assert!((op_of(&compiled) - 1.0).abs() < 1e-6);
}

#[test]
fn test_transition_scroll_trigger_and_print_mode() {
    let src = r#"
\use { linear } from std:Easing

\let past_header = window.scroll_y > 100px
\let bar_y = \Transition(target: past_header ? 0px : -50px, duration: 200ms, easing: linear)

\Rect(x: 0px, y: bar_y, width: 80px, height: 50px, color: #ffffff)
"#;
    // Print mode evaluates directly to target without activating transitions
    let doc = parse_document(src).unwrap();
    let print_doc = CompiledDocument::compile_with_options_and_print(
        &doc,
        800.0,
        600.0,
        96.0,
        true,
        Path::new("."),
        &FsResolver,
        &VerifyOptions::default(),
    )
    .unwrap();
    assert!(!print_doc.has_active_timers());

    // Interactive mode: scroll past 100px -> triggers smooth slide-in
    let mut compiled = compile_dt(src);
    let rect_id = find_rect_by_width(&compiled, 80.0);
    assert!((node_y(&compiled, rect_id) - (-50.0)).abs() < 1e-6);

    compiled.set_window_scroll(0.0, 250.0).unwrap();
    assert!(compiled.has_active_timers());
    compiled.advance_timers(100_000).unwrap();
    assert!((node_y(&compiled, rect_id) - (-25.0)).abs() < 1e-2);

    // Scroll back above threshold mid-flight -> smooth proportional reversal without jumping to 0!
    compiled.set_window_scroll(0.0, 40.0).unwrap();
    assert!((node_y(&compiled, rect_id) - (-25.0)).abs() < 1e-2);
    compiled.advance_timers(100_000).unwrap();
    assert!(!compiled.has_active_timers());
    assert!((node_y(&compiled, rect_id) - (-50.0)).abs() < 1e-6);
}

#[test]
fn test_transition_compile_time_overload_and_type_checks() {
    // Mixing bounce with easing is rejected
    let err1 = compile_dt_err(
        r#"
\use { linear, ease_out } from std:Easing
\let x = \Transition(target: 10px, duration: 200ms, bounce: 0.3, easing: ease_out)
\Rect(x: x, y: 0px, width: 10px, height: 10px, color: #ffffff)
"#,
    );
    assert!(
        err1.contains("bounce") && err1.contains("easing"),
        "unexpected error: {err1}"
    );

    // Mixing bounce with interrupt is rejected
    let err2 = compile_dt_err(
        r#"
\let x = \Transition(target: 10px, duration: 200ms, bounce: 0.3, interrupt: InterruptMode.Fixed)
\Rect(x: x, y: 0px, width: 10px, height: 10px, color: #ffffff)
"#,
    );
    assert!(
        err2.contains("bounce") && err2.contains("interrupt"),
        "unexpected error: {err2}"
    );

    // Unsupported target type (String) is rejected
    let err3 = compile_dt_err(
        r#"
\use { linear, ease_out } from std:Easing
\let s = \Transition(target: "hello", duration: 200ms, easing: linear)
\Text(x: 0px, y: 0px, font: \Font(size: 14px)) { s }
"#,
    );
    assert!(
        err3.contains("Distance, Float, or Color"),
        "unexpected error: {err3}"
    );

    // Missing duration is rejected
    let err4 = compile_dt_err(
        r#"
\use { linear, ease_out } from std:Easing
\let x = \Transition(target: 10px, easing: linear)
\Rect(x: x, y: 0px, width: 10px, height: 10px, color: #ffffff)
"#,
    );
    assert!(err4.contains("duration"), "unexpected error: {err4}");

    // Invalid easing parameter type (Distance instead of Float) is rejected
    let err5 = compile_dt_err(
        r#"
\let bad_ease = \Expr(t: Distance) { 1.0 }
\let x = \Transition(target: 10px, duration: 200ms, easing: bad_ease)
\Rect(x: x, y: 0px, width: 10px, height: 10px, color: #ffffff)
"#,
    );
    assert!(err5.contains("Float"), "unexpected error: {err5}");

    // Omitting both easing and bounce is rejected
    let err6 = compile_dt_err(
        r#"
\let x = \Transition(target: 10px, duration: 200ms)
\Rect(x: x, y: 0px, width: 10px, height: 10px, color: #ffffff)
"#,
    );
    assert!(
        err6.contains("easing") && err6.contains("bounce"),
        "unexpected error: {err6}"
    );

    // Passing easing: unset is rejected
    let err7 = compile_dt_err(
        r#"
\let x = \Transition(target: 10px, duration: 200ms, easing: unset)
\Rect(x: x, y: 0px, width: 10px, height: 10px, color: #ffffff)
"#,
    );
    assert!(err7.contains("Expr"), "unexpected error: {err7}");
}

#[test]
fn test_transition_gallery_example_toggles_and_settles() {
    let source = std::fs::read_to_string("examples/transition_gallery.dt")
        .expect("read transition_gallery.dt");
    let doc = parse_document(&source).expect("parse transition_gallery.dt");
    let registry = directedtype::component::ComponentRegistry::standard();
    let mut compiled = CompiledDocument::compile_with_registry(
        &doc,
        1140.0,
        1160.0,
        Path::new("examples"),
        &FsResolver,
        &registry,
    )
    .expect("compile transition_gallery.dt");

    assert!(!compiled.has_active_timers());

    // Find the first Switch (master_switch) and toggle it on
    let master_sw_id = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.name == "Switch")
        .expect("master switch not found")
        .id;
    compiled
        .set_state(master_sw_id, "is_checked", Value::Bool(true))
        .unwrap();
    assert!(compiled.has_active_timers());

    // Step through 3.5 seconds at ~60fps (enough for Extra Bounce at 650ms to settle)
    for _ in 0..220 {
        if !compiled.has_active_timers() {
            break;
        }
        compiled.advance_timers(16_000).unwrap();
    }
    assert!(
        !compiled.has_active_timers(),
        "All gallery transitions should settle cleanly"
    );

    // Every CurveHamburgerCard and SpringHamburgerCard should be settled at progress == 1.0
    for node in &compiled.layout.nodes {
        if matches!(
            node.name.as_str(),
            "CurveHamburgerCard" | "SpringHamburgerCard"
        ) {
            let p = compiled
                .layout
                .get_value(node.id, "progress")
                .and_then(|v| v.as_f64())
                .expect("progress value");
            assert!(
                (p - 1.0).abs() < 1e-4,
                "{} did not settle to 1.0, got {p}",
                node.name
            );
        }
    }
}
