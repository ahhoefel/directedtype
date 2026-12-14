use directedtype::ast::ComponentKey;
use directedtype::compiler::compiled::CompiledDocument;
use directedtype::compiler::value::Value;
use directedtype::component::{Component, ComponentRegistry, Context, DispatchError};
use directedtype::interaction::{Event, EventKind, Modifiers, MouseButton, Point};
use directedtype::parse;
use std::path::Path;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[test]
fn test_material_button_variants_colors_and_sizes() {
    let input = r#"
    \use { MaterialColor } from material:Palette
    \use { ButtonVariant, ButtonSize, Button } from material:Button

    // Default variant is Text, Medium (36px), Primary (#1976d2)
    \Button("default_text"; label: "Text", x: 10px, y: 10px)

    // Contained Primary (#1976d2 bg, #ffffff text)
    \Button("contained_primary"; label: "Contained", variant: ButtonVariant.Contained, x: 10px, y: 60px)

    // Outlined Secondary (#9c27b0 text, 1px border)
    \Button("outlined_sec"; label: "Outlined", variant: ButtonVariant.Outlined, color: MaterialColor.Secondary, x: 10px, y: 110px)

    // Sizes: Small (30px) and Large (42px)
    \Button("small_btn"; label: "Small", size: ButtonSize.Small, variant: ButtonVariant.Contained, color: MaterialColor.Success, x: 10px, y: 160px)
    \Button("large_btn"; label: "Large", size: ButtonSize.Large, variant: ButtonVariant.Contained, color: MaterialColor.Error, x: 10px, y: 210px)

    // Disabled Contained
    \Button("disabled_btn"; label: "Disabled", variant: ButtonVariant.Contained, disabled: true, x: 10px, y: 270px)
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

    // 1. Default Text Button
    let text_comp = compiled
        .find_by_key(None, &ComponentKey::string("default_text"))
        .unwrap();
    let text_rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(text_comp.id) && n.name == "Rect")
        .unwrap();
    assert_eq!(text_rect.rect.height, 36.0);
    assert_eq!(
        text_rect.properties.get("color"),
        Some(&Value::Color("#00000000".to_string()))
    );

    // 2. Contained Primary Button
    let contained_comp = compiled
        .find_by_key(None, &ComponentKey::string("contained_primary"))
        .unwrap();
    let contained_rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(contained_comp.id) && n.name == "Rect")
        .unwrap();
    assert_eq!(contained_rect.rect.height, 36.0);
    assert_eq!(
        contained_rect.properties.get("color"),
        Some(&Value::Color("#1976d2".to_string()))
    );
    assert_eq!(
        contained_rect.properties.get("radius"),
        Some(&Value::Distance(4.0))
    );

    // 3. Outlined Secondary Button
    let outlined_comp = compiled
        .find_by_key(None, &ComponentKey::string("outlined_sec"))
        .unwrap();
    let outlined_rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(outlined_comp.id) && n.name == "Rect")
        .unwrap();
    assert_eq!(
        outlined_rect.properties.get("border_width"),
        Some(&Value::Distance(1.0))
    );
    assert_eq!(
        outlined_rect.properties.get("border_color"),
        Some(&Value::Color("#9c27b080".to_string()))
    );

    // 4. Small & Large Sizes
    let small_comp = compiled
        .find_by_key(None, &ComponentKey::string("small_btn"))
        .unwrap();
    let small_rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(small_comp.id) && n.name == "Rect")
        .unwrap();
    assert_eq!(small_rect.rect.height, 30.0);
    assert_eq!(
        small_rect.properties.get("color"),
        Some(&Value::Color("#2e7d32".to_string()))
    );

    let large_comp = compiled
        .find_by_key(None, &ComponentKey::string("large_btn"))
        .unwrap();
    let large_rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(large_comp.id) && n.name == "Rect")
        .unwrap();
    assert_eq!(large_rect.rect.height, 42.0);
    assert_eq!(
        large_rect.properties.get("color"),
        Some(&Value::Color("#d32f2f".to_string()))
    );

    // 5. Disabled Contained Button
    let disabled_comp = compiled
        .find_by_key(None, &ComponentKey::string("disabled_btn"))
        .unwrap();
    let disabled_rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(disabled_comp.id) && n.name == "Rect")
        .unwrap();
    assert_eq!(
        disabled_rect.properties.get("color"),
        Some(&Value::Color("#0000001f".to_string()))
    );
}

#[test]
fn test_material_button_children_overloads() {
    let input = r#"
    \use { ButtonVariant, Button } from material:Button

    \Button("child_intrinsic"; variant: ButtonVariant.Contained, x: 10px, y: 10px) {
        Upload File
    }

    \Button("child_fixed"; width: 200px, variant: ButtonVariant.Outlined, x: 10px, y: 60px) {
        Fixed Width Child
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

    let intrinsic_comp = compiled
        .find_by_key(None, &ComponentKey::string("child_intrinsic"))
        .unwrap();
    let intrinsic_rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(intrinsic_comp.id) && n.name == "Rect")
        .unwrap();
    assert!(intrinsic_rect.rect.width >= 64.0);
    assert_eq!(intrinsic_rect.rect.height, 36.0);

    let fixed_comp = compiled
        .find_by_key(None, &ComponentKey::string("child_fixed"))
        .unwrap();
    let fixed_rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(fixed_comp.id) && n.name == "Rect")
        .unwrap();
    assert_eq!(fixed_rect.rect.width, 200.0);
    assert_eq!(fixed_rect.rect.height, 36.0);
}

#[test]
fn test_material_button_hover_focus_and_click_callback() {
    #[derive(Clone)]
    struct HostApp {
        clicks: Arc<AtomicUsize>,
    }

    impl Component for HostApp {
        fn dispatch(
            &mut self,
            method: &str,
            _event: &mut Event,
            _ctx: &mut Context<'_>,
        ) -> Result<(), DispatchError> {
            if method == "handle_save" {
                self.clicks.fetch_add(1, Ordering::SeqCst);
            }
            Ok(())
        }
    }

    let input = r#"
    \use { MaterialColor } from material:Palette
    \use { ButtonVariant, Button } from material:Button

    \Component HostApp {
        \Button(
            "save_btn";
            variant: ButtonVariant.Contained,
            color: MaterialColor.Primary,
            x: 20px,
            y: 20px,
            on_click: handle_save
        ) {
            Save Changes
        }
        \Button(
            "disabled_btn";
            variant: ButtonVariant.Contained,
            color: MaterialColor.Primary,
            disabled: true,
            x: 20px,
            y: 80px,
            on_click: handle_save
        ) {
            Disabled Save
        }
    }

    \HostApp("app";)
    "#;

    let clicks = Arc::new(AtomicUsize::new(0));
    let clicks_clone = Arc::clone(&clicks);

    let doc = parse(input).expect("parse ok");
    let mut registry = ComponentRegistry::standard();
    registry.register("HostApp", move || {
        Box::new(HostApp {
            clicks: Arc::clone(&clicks_clone),
        })
    });

    let mut compiled = CompiledDocument::compile_with_registry(
        &doc,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok");

    let save_comp = compiled
        .find_by_key(None, &ComponentKey::string("save_btn"))
        .unwrap();
    let save_id = save_comp.id;
    let save_rect_id = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(save_id) && n.name == "Rect")
        .unwrap()
        .id;

    // Initial background is Primary main (#1976d2)
    let rect_before = compiled.layout.get_node(save_rect_id).unwrap();
    assert_eq!(
        rect_before.properties.get("color"),
        Some(&Value::Color("#1976d2".to_string()))
    );

    // Hover -> changes Contained background to Primary dark (#1565c0)
    let mut enter_ev = Event::new(
        EventKind::PointerEnter,
        Point::new(30.0, 30.0),
        Point::new(10.0, 10.0),
        Modifiers::default(),
        save_rect_id,
    );
    compiled.dispatch_event(&mut enter_ev).expect("enter ok");

    let rect_hovered = compiled.layout.get_node(save_rect_id).unwrap();
    assert_eq!(
        rect_hovered.properties.get("color"),
        Some(&Value::Color("#1565c0".to_string()))
    );

    // Leave -> restores Primary main (#1976d2)
    let mut leave_ev = Event::new(
        EventKind::PointerLeave,
        Point::new(30.0, 30.0),
        Point::new(10.0, 10.0),
        Modifiers::default(),
        save_rect_id,
    );
    compiled.dispatch_event(&mut leave_ev).expect("leave ok");

    let rect_after_leave = compiled.layout.get_node(save_rect_id).unwrap();
    assert_eq!(
        rect_after_leave.properties.get("color"),
        Some(&Value::Color("#1976d2".to_string()))
    );

    // Click enabled button -> invokes HostApp::handle_save callback
    let mut click_ev = Event::new(
        EventKind::Click {
            button: MouseButton::Left,
        },
        Point::new(30.0, 30.0),
        Point::new(10.0, 10.0),
        Modifiers::default(),
        save_rect_id,
    );
    compiled.dispatch_event(&mut click_ev).expect("click ok");
    assert_eq!(clicks.load(Ordering::SeqCst), 1);

    // Click disabled button -> callback is suppressed
    let disabled_comp = compiled
        .find_by_key(None, &ComponentKey::string("disabled_btn"))
        .unwrap();
    let disabled_rect_id = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(disabled_comp.id) && n.name == "Rect")
        .unwrap()
        .id;

    let mut click_disabled = Event::new(
        EventKind::Click {
            button: MouseButton::Left,
        },
        Point::new(30.0, 90.0),
        Point::new(10.0, 10.0),
        Modifiers::default(),
        disabled_rect_id,
    );
    compiled
        .dispatch_event(&mut click_disabled)
        .expect("click disabled ok");
    assert_eq!(clicks.load(Ordering::SeqCst), 1);
}

#[test]
fn test_material_gallery_cards_contain_contents_when_narrow() {
    let source = std::fs::read_to_string("examples/material_gallery.dt")
        .expect("read examples/material_gallery.dt");
    let doc = parse(&source).expect("parse material_gallery.dt");
    let registry = ComponentRegistry::standard();

    // Compile at a very narrow window width (400px)
    let compiled = CompiledDocument::compile_with_registry(
        &doc,
        400.0,
        600.0,
        Path::new("examples"),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile material_gallery.dt at 400px width");

    let card_keys = [
        "card_basic_variants",
        "card_contained_colors",
        "card_outlined_text_colors",
        "card_sizes",
        "card_widths",
        "card_paper_elevations",
        "card_paper_variants",
        "card_dividers",
    ];

    for key in card_keys {
        let card_node = compiled
            .find_by_key(None, &ComponentKey::string(key))
            .unwrap_or_else(|| panic!("Paper '{}' found", key));
        let card_layout = compiled.layout.get_node(card_node.id).unwrap();
        let card_right = card_layout.rect.x + card_layout.rect.width;

        // Every direct child of the Paper must fit inside its horizontal padding (20px)
        for child_id in &card_node.children {
            let child_layout = compiled.layout.get_node(*child_id).unwrap();
            if child_layout.name == "Rect" || child_layout.name == "Shadow" {
                continue;
            }
            let child_right = child_layout.rect.x + child_layout.rect.width;
            assert!(
                card_right >= child_right + 19.5,
                "Paper '{}' right edge ({}) must contain child '{}' right edge ({}) + 20px padding",
                key,
                card_right,
                child_layout.name,
                child_right
            );
        }
    }

    // Content width must exceed the 400px window width so horizontal scrollbar is shown
    let content_w = compiled
        .layout
        .nodes
        .iter()
        .filter(|n| n.clip.is_none())
        .fold(0.0f64, |acc, n| acc.max(n.rect.x + n.rect.width));
    assert!(
        content_w > 400.0,
        "Content width ({}) should exceed narrow window width (400.0) to trigger horizontal scrollbar",
        content_w
    );
}

#[test]
fn test_material_paper_variants_and_shadows() {
    let input = r#"
    \use std:layout/VStack
    \use { PaperVariant, Paper } from material:Paper

    // 1. Width pulled up from single child
    \Paper("pulled_up"; x: 0, y: 0, elevation: 4, padding_x: 16px, padding_y: 12px) {
        \VStack(gap: 8px) {
            \Rect(width: 120px, height: 30px, color: #1976d2)
            \Rect(width: 180px, height: 40px, color: #9c27b0)
        }
    }

    // 2. Width pushed down to single child
    \Paper("pushed_down"; x: 0, y: 120px, width: 300px, variant: PaperVariant.Outlined, square: true, padding_x: 20px, padding_y: 10px) {
        \VStack(gap: 10px) {
            \Rect(width: parent.width, height: 50px, color: #2e7d32)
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
    .expect("compile Paper ok");

    // Verify pulled-up Paper dimensions: width = 180 + 2*16 = 212, height = (30 + 40 + 8) + 2*12 = 102
    let pulled_up = compiled
        .find_by_key(None, &ComponentKey::string("pulled_up"))
        .unwrap();
    let pulled_up_layout = compiled.layout.get_node(pulled_up.id).unwrap();
    assert_eq!(pulled_up_layout.rect.width, 212.0);
    assert_eq!(pulled_up_layout.rect.height, 102.0);

    let pulled_up_rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(pulled_up.id) && n.name == "Rect")
        .unwrap();
    assert_eq!(
        pulled_up_rect.properties.get("radius").and_then(|v| v.as_f64()),
        Some(4.0)
    );
    assert_eq!(
        pulled_up_rect.properties.get("border_width").and_then(|v| v.as_f64()),
        Some(0.0)
    );
    assert!(
        pulled_up_rect
            .properties
            .get("shadow_blur")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0)
            > 0.0
    );

    // Verify pushed-down Outlined + Square Paper: width = 300, inner VStack width = 300 - 2*20 = 260
    let pushed_down = compiled
        .find_by_key(None, &ComponentKey::string("pushed_down"))
        .unwrap();
    let pushed_down_layout = compiled.layout.get_node(pushed_down.id).unwrap();
    assert_eq!(pushed_down_layout.rect.width, 300.0);
    assert_eq!(pushed_down_layout.rect.height, 70.0);

    let pushed_down_rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(pushed_down.id) && n.name == "Rect")
        .unwrap();
    assert_eq!(
        pushed_down_rect.properties.get("radius").and_then(|v| v.as_f64()),
        Some(0.0)
    );
    assert_eq!(
        pushed_down_rect.properties.get("border_width").and_then(|v| v.as_f64()),
        Some(1.0)
    );
    assert_eq!(
        pushed_down_rect.properties.get("shadow_blur").and_then(|v| v.as_f64()),
        Some(0.0)
    );

    // Verify scene builds cleanly with blurred rounded rect shadows
    let mut font_cx = parley::FontContext::new();
    let mut layout_cx = parley::LayoutContext::new();
    let _scene = directedtype::render::build_scene_without_cache(
        &compiled.layout,
        &mut font_cx,
        &mut layout_cx,
        &directedtype::render::SceneOptions::default(),
    );
}

#[test]
fn test_material_divider_in_bottom_up_vstack_and_hstack() {
    let input = r#"
    \use std:layout/VStack
    \use std:layout/HStack
    \use std:Align
    \use material:Paper
    \use material:Button
    \use { DividerVariant, HDivider, VDivider } from material:Divider

    \Paper("outer_paper"; x: 0, y: 0, padding_x: 16px, padding_y: 12px) {
        \VStack("inner_stack"; gap: 8px) {
            \Rect("item_a"; width: 200px, height: 30px, color: #3b82f6)
            \HDivider("div_full"; variant: DividerVariant.FullWidth)
            \Rect("item_b"; width: 140px, height: 30px, color: #10b981)
            \HDivider("div_inset"; variant: DividerVariant.Inset)
            \HDivider("div_middle"; variant: DividerVariant.Middle)
            \HDivider("div_text";) {
                \Text(font: \Font(size: 12px)) { OR }
            }
            \Button("stretched_btn"; width: parent.width) { Full Width Action }
            \HStack("row_stack"; gap: 10px, align: Align.Center) {
                \Rect(width: 50px, height: 36px, color: #ef4444)
                \VDivider("div_vert";)
                \VDivider("div_vert_mid"; variant: DividerVariant.Middle)
                \Rect(width: 60px, height: 24px, color: #f59e0b)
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
    .expect("compile Divider in bottom-up VStack and HStack ok");

    // inner_stack width should be determined by its bottom-up children (max(200, 140, row_stack.width) = 200)
    let inner_stack = compiled
        .find_by_key(None, &ComponentKey::string("inner_stack"))
        .unwrap();
    let inner_stack_layout = compiled.layout.get_node(inner_stack.id).unwrap();
    assert_eq!(inner_stack_layout.rect.width, 200.0);

    // outer_paper width should pull up 200 + 2*16 = 232
    let outer_paper = compiled
        .find_by_key(None, &ComponentKey::string("outer_paper"))
        .unwrap();
    let outer_paper_layout = compiled.layout.get_node(outer_paper.id).unwrap();
    assert_eq!(outer_paper_layout.rect.width, 232.0);

    // FullWidth Divider should span 200px
    let div_full = compiled
        .find_by_key(None, &ComponentKey::string("div_full"))
        .unwrap();
    let div_full_rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(div_full.id) && n.name == "Rect")
        .unwrap();
    assert_eq!(div_full_rect.rect.width, 200.0);
    assert_eq!(div_full_rect.rect.height, 1.0);

    // Inset Divider should be inset 72px from left -> width = 200 - 72 = 128px
    let div_inset = compiled
        .find_by_key(None, &ComponentKey::string("div_inset"))
        .unwrap();
    let div_inset_rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(div_inset.id) && n.name == "Rect")
        .unwrap();
    assert_eq!(div_inset_rect.rect.x, inner_stack_layout.rect.x + 72.0);
    assert_eq!(div_inset_rect.rect.width, 128.0);

    // Middle Divider should be inset 16px on both sides -> width = 200 - 32 = 168px
    let div_middle = compiled
        .find_by_key(None, &ComponentKey::string("div_middle"))
        .unwrap();
    let div_middle_rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(div_middle.id) && n.name == "Rect")
        .unwrap();
    assert_eq!(div_middle_rect.rect.x, inner_stack_layout.rect.x + 16.0);
    assert_eq!(div_middle_rect.rect.width, 168.0);

    // Divider with child text inside VStack should keep its default text_align = Align.Center (equal left & right rules)
    let div_text = compiled
        .find_by_key(None, &ComponentKey::string("div_text"))
        .unwrap();
    let div_text_rects: Vec<_> = compiled
        .layout
        .nodes
        .iter()
        .filter(|n| n.parent == Some(div_text.id) && n.name == "Rect")
        .collect();
    assert_eq!(div_text_rects.len(), 2);
    assert!(
        (div_text_rects[0].rect.width - div_text_rects[1].rect.width).abs() < 1e-4,
        "Centered Divider rules should have equal width, got {} and {}",
        div_text_rects[0].rect.width,
        div_text_rects[1].rect.width
    );

    // Stretched Button should receive parent.width = 200px
    let stretched_btn = compiled
        .find_by_key(None, &ComponentKey::string("stretched_btn"))
        .unwrap();
    assert_eq!(
        compiled.layout.get_node(stretched_btn.id).unwrap().rect.width,
        200.0
    );

    // Vertical Divider inside bottom-up HStack should stretch to HStack height (36px)
    let div_vert = compiled
        .find_by_key(None, &ComponentKey::string("div_vert"))
        .unwrap();
    let div_vert_rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(div_vert.id) && n.name == "Rect")
        .unwrap();
    assert_eq!(div_vert_rect.rect.width, 1.0);
    assert_eq!(div_vert_rect.rect.height, 36.0);

    // Vertical Middle Divider should be inset 8px top & bottom -> height = 36 - 16 = 20px
    let div_vert_mid = compiled
        .find_by_key(None, &ComponentKey::string("div_vert_mid"))
        .unwrap();
    let div_vert_mid_rect = compiled
        .layout
        .nodes
        .iter()
        .find(|n| n.parent == Some(div_vert_mid.id) && n.name == "Rect")
        .unwrap();
    assert_eq!(div_vert_mid_rect.rect.width, 1.0);
    assert_eq!(div_vert_mid_rect.rect.height, 20.0);
}

#[test]
fn test_all_children_depending_on_parent_width_or_multi_level_cycle_rejected() {
    // 1. All children in a bottom-up VStack depend on parent.width -> must fail with CyclicDependency
    let all_top_down = r#"
    \use std:layout/VStack
    \use { HDivider } from material:Divider

    \VStack(x: 0, y: 0) {
        \HDivider
    }
    "#;
    let doc1 = parse(all_top_down).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let err1 = CompiledDocument::compile_with_registry(
        &doc1,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect_err("VStack with only top-down Divider child must fail compilation");
    assert!(
        matches!(err1, directedtype::compiler::CompileError::CyclicDependency { .. }),
        "Expected CyclicDependency error, got: {:?}",
        err1
    );

    // 2. Ambiguous 2-level cycle across nested bottom-up VStacks -> must fail with CyclicDependency
    let multi_level_cycle = r#"
    \use std:layout/VStack

    \VStack("outer"; x: 0, y: 0) {
        \Rect(width: 100px, height: 20px, color: #000000)
        \VStack("inner";) {
            \Rect(width: 80px, height: 20px, color: #000000)
            \Rect(width: parent.parent.width, height: 20px, color: #ff0000)
        }
    }
    "#;
    let doc2 = parse(multi_level_cycle).expect("parse ok");
    let err2 = CompiledDocument::compile_with_registry(
        &doc2,
        800.0,
        600.0,
        Path::new("."),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect_err("Multi-level cycle across two VStacks must fail compilation");
    assert!(
        matches!(err2, directedtype::compiler::CompileError::CyclicDependency { .. }),
        "Expected CyclicDependency error, got: {:?}",
        err2
    );
}

#[test]
fn test_material_paper_four_overloads_and_padding_defaults() {
    let input = r#"
    \use std:layout/Center
    \use std:layout/VCenter
    \use std:layout/PadIn
    \use std:layout/HStackStretch
    \use material:Paper
    \env font = \Font(family: "Arial", size: 12pt);

    \Window(min_width: 300px, min_height: 200px)

    // 1. Both axes top-down via PadIn -> Paper(width, height) -> VCenter -> PadIn(padding_x) -> Text
    \PadIn(x: 0, y: 0, width: window.width, height: window.height, padding: 24px) {
        \Paper("both_top_down"; elevation: 4, radius: 12px) {
            \VCenter {
                \PadIn(padding_x: 20px) {
                    \Text("wrapped_text";) {
                        DirectedType lays out documents in a single pass over a DAG.
                    }
                }
            }
        }
    }

    // 2. Explicit width + height with uniform `padding:` shorthand and Center
    \Paper("uniform_pad"; x: 10px, y: 10px, width: 200px, height: 100px, padding: 15px) {
        \Center {
            \Rect("centered_rect"; width: 50px, height: 30px, color: #3b82f6)
        }
    }

    // 3. Width bottom-up, height top-down inside HStackStretch
    \HStackStretch(x: 0, y: 0, height: 120px) {
        \Paper("height_top_down"; padding: 10px) {
            \Rect("stretched_rect"; width: 80px, color: #10b981)
        }
    }

    // 4. Both axes bottom-up with default 0px padding
    \Paper("zero_pad_default"; x: 0, y: 0) {
        \Rect(width: 64px, height: 48px, color: #f59e0b)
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
    .expect("compile all four Paper overloads ok");

    // 1. both_top_down: PadIn(24px) in 800x600 => 752x552; wrapped_text width = 752 - 40 = 712
    let both_top_down = compiled.find_by_key(None, &ComponentKey::string("both_top_down")).unwrap();
    let both_layout = compiled.layout.get_node(both_top_down.id).unwrap();
    assert_eq!(both_layout.rect.x, 24.0);
    assert_eq!(both_layout.rect.y, 24.0);
    assert_eq!(both_layout.rect.width, 752.0);
    assert_eq!(both_layout.rect.height, 552.0);
    let wrapped_text = compiled.find_by_key(None, &ComponentKey::string("wrapped_text")).unwrap();
    let text_layout = compiled.layout.get_node(wrapped_text.id).unwrap();
    assert_eq!(text_layout.rect.x, 44.0);
    assert_eq!(text_layout.rect.width, 712.0);

    // 2. uniform_pad: inner bounds = (25, 25, 170, 70), centered 50x30 => x=25+60=85, y=25+20=45
    let centered_rect = compiled.find_by_key(None, &ComponentKey::string("centered_rect")).unwrap();
    let centered_layout = compiled.layout.get_node(centered_rect.id).unwrap();
    assert_eq!(centered_layout.rect.x, 85.0);
    assert_eq!(centered_layout.rect.y, 45.0);

    // 3. height_top_down: height=120 pushed down, padding=10 => child height=100, paper width=80+20=100
    let height_td = compiled.find_by_key(None, &ComponentKey::string("height_top_down")).unwrap();
    let height_td_layout = compiled.layout.get_node(height_td.id).unwrap();
    assert_eq!(height_td_layout.rect.width, 100.0);
    assert_eq!(height_td_layout.rect.height, 120.0);
    let stretched_rect = compiled.find_by_key(None, &ComponentKey::string("stretched_rect")).unwrap();
    let stretched_layout = compiled.layout.get_node(stretched_rect.id).unwrap();
    assert_eq!(stretched_layout.rect.height, 100.0);

    // 4. zero_pad_default: default padding is 0px => exact 64x48
    let zero_pad = compiled.find_by_key(None, &ComponentKey::string("zero_pad_default")).unwrap();
    let zero_pad_layout = compiled.layout.get_node(zero_pad.id).unwrap();
    assert_eq!(zero_pad_layout.rect.width, 64.0);
    assert_eq!(zero_pad_layout.rect.height, 48.0);
}



