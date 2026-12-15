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
fn test_zstack_intrinsic_avatar_and_corner_overlay() {
    let compiled = compile_ok(
        r#"
        \use std:layout/ZStack

        \ZStack(x: 20px, y: 30px) {
            \Rect(width: 64px, height: 64px, color: #3b82f6, radius: 32px)
            \Rect(
                x: parent.right - 12px,
                y: parent.bottom - 12px,
                width: 14px,
                height: 14px,
                color: #16a34a,
                radius: 7px
            )
        }
        "#,
    );

    let zstack = compiled.layout.nodes.iter().find(|n| n.name == "ZStack").unwrap();
    assert_eq!(zstack.rect.x, 20.0);
    assert_eq!(zstack.rect.y, 30.0);
    assert_eq!(zstack.rect.width, 64.0);
    assert_eq!(zstack.rect.height, 64.0);

    let rects: Vec<_> = compiled.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);
    // Base avatar rect
    assert_eq!(rects[0].rect.x, 20.0);
    assert_eq!(rects[0].rect.y, 30.0);
    assert_eq!(rects[0].rect.width, 64.0);
    assert_eq!(rects[0].rect.height, 64.0);
    // Corner status dot with intentional 2px overhang
    assert_eq!(rects[1].rect.x, 72.0); // 20 + 64 - 12
    assert_eq!(rects[1].rect.y, 82.0); // 30 + 64 - 12
    assert_eq!(rects[1].rect.width, 14.0);
    assert_eq!(rects[1].rect.height, 14.0);
}

#[test]
fn test_zstack_width_down_background_rect_with_pad_content() {
    // Classic text-over-rect card inside VStackStretch:
    // ZStack receives width=280px, passes it to both Rect and Pad,
    // and Rect(height: parent.height) is filtered out of max(children.height) with no cycle.
    let compiled = compile_ok(
        r#"
        \use std:layout/VStackStretch
        \use std:layout/ZStack
        \use std:layout/Pad

        \VStackStretch(x: 10px, y: 15px, width: 280px) {
            \ZStack {
                \Rect(height: parent.height, color: #f8fafc, radius: 8px)
                \Pad(padding: 12px) {
                    \Rect(height: 40px, color: #2563eb)
                }
            }
        }
        "#,
    );

    let zstack = compiled.layout.nodes.iter().find(|n| n.name == "ZStack").unwrap();
    assert_eq!(zstack.rect.x, 10.0);
    assert_eq!(zstack.rect.y, 15.0);
    assert_eq!(zstack.rect.width, 280.0);
    assert_eq!(zstack.rect.height, 64.0); // 40 + 2 * 12

    let rects: Vec<_> = compiled.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);
    // Background rect fills exact ZStack bounds
    assert_eq!(rects[0].rect.x, 10.0);
    assert_eq!(rects[0].rect.y, 15.0);
    assert_eq!(rects[0].rect.width, 280.0);
    assert_eq!(rects[0].rect.height, 64.0);
    // Inner padded rect
    assert_eq!(rects[1].rect.x, 22.0);
    assert_eq!(rects[1].rect.y, 27.0);
    assert_eq!(rects[1].rect.width, 256.0);
    assert_eq!(rects[1].rect.height, 40.0);
}

#[test]
fn test_zstack_height_down_and_fixed_2d_overloads() {
    // Overload 3: height top-down (inside HStackStretch), width bottom-up
    let h_down = compile_ok(
        r#"
        \use std:layout/HStackStretch
        \use std:layout/ZStack

        \HStackStretch(x: 5px, y: 10px, height: 80px) {
            \ZStack {
                \Rect(width: parent.width, color: #e2e8f0)
                \Rect(width: 110px, height: 40px, color: #3b82f6)
            }
        }
        "#,
    );

    let zstack = h_down.layout.nodes.iter().find(|n| n.name == "ZStack").unwrap();
    assert_eq!(zstack.rect.width, 110.0);
    assert_eq!(zstack.rect.height, 80.0);

    let rects: Vec<_> = h_down.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects[0].rect.width, 110.0);
    assert_eq!(rects[0].rect.height, 80.0);
    assert_eq!(rects[1].rect.width, 110.0);
    assert_eq!(rects[1].rect.height, 40.0);

    // Overload 4: both width and height top-down (button with centered label)
    let fixed_2d = compile_ok(
        r#"
        \use std:layout/ZStack
        \use std:layout/Center

        \ZStack(x: 10px, y: 20px, width: 140px, height: 44px) {
            \Rect(color: #2563eb, radius: 6px)
            \Center {
                \Rect(width: 60px, height: 20px, color: #ffffff)
            }
        }
        "#,
    );

    let zstack = fixed_2d.layout.nodes.iter().find(|n| n.name == "ZStack").unwrap();
    assert_eq!(zstack.rect.width, 140.0);
    assert_eq!(zstack.rect.height, 44.0);

    let rects: Vec<_> = fixed_2d.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects[0].rect.width, 140.0);
    assert_eq!(rects[0].rect.height, 44.0);
    assert_eq!(rects[1].rect.x, 50.0); // 10 + (140 - 60) / 2
    assert_eq!(rects[1].rect.y, 32.0); // 20 + (44 - 20) / 2
}

#[test]
fn test_zstack_overflow_assertions() {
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

    // Overload 2 (explicit width): child width override exceeds width
    assert_layout_err(
        "ZStack(x, y, width) width overflow",
        r#"
        \use std:layout/ZStack
        \ZStack(x: 0, y: 0, width: 100px) {
            \Rect(width: 150px, height: 40px, color: #000000)
        }
        "#,
    );

    // Overload 3 (explicit height): child height override exceeds height
    assert_layout_err(
        "ZStack(x, y, height) height overflow",
        r#"
        \use std:layout/ZStack
        \ZStack(x: 0, y: 0, height: 60px) {
            \Rect(width: 40px, height: 90px, color: #000000)
        }
        "#,
    );

    // Overload 4 (explicit width & height): width overflow and height overflow
    assert_layout_err(
        "ZStack(x, y, width, height) width overflow",
        r#"
        \use std:layout/ZStack
        \ZStack(x: 0, y: 0, width: 100px, height: 100px) {
            \Rect(width: 120px, height: 50px, color: #000000)
        }
        "#,
    );

    assert_layout_err(
        "ZStack(x, y, width, height) height overflow",
        r#"
        \use std:layout/ZStack
        \ZStack(x: 0, y: 0, width: 100px, height: 100px) {
            \Rect(width: 50px, height: 120px, color: #000000)
        }
        "#,
    );
}

#[test]
fn test_multilevel_children_forwarding_through_zstack_pad_vstack() {
    // 3-level \Children forwarding (Card -> ZStack -> Pad -> VStackStretch -> \Children)
    // plus nested lexical wrapper (Outer -> Card -> Middle -> \Children) to verify no
    // cross-scope leakage or infinite recursion.
    let compiled = compile_ok(
        r#"
        \use std:layout/ZStack
        \use std:layout/Pad
        \use std:layout/VStackStretch

        \Component Card(x: Distance, y: Distance, width: Distance) {
            \alias height = root.height;
            \let root = \ZStack(x: x, y: y, width: width) {
                \Rect(height: parent.height, color: #ffffff)
                \Pad(padding: 10px) {
                    \VStackStretch(gap: 8px) {
                        \Children
                    }
                }
            }
        }

        \Component Outer(x: Distance, y: Distance, width: Distance) {
            \alias height = c.height;
            \let c = \Card(x: x, y: y, width: width) {
                \VStackStretch(gap: 4px) {
                    \Children
                }
            }
        }

        \Outer(x: 0, y: 0, width: 200px) {
            \Rect(height: 30px, color: #3b82f6)
            \Rect(height: 40px, color: #10b981)
        }
        "#,
    );

    let outer = compiled.layout.nodes.iter().find(|n| n.name == "Outer").unwrap();
    // 30 + 4 + 40 = 74 inner + 20 padding = 94
    assert_eq!(outer.rect.width, 200.0);
    assert_eq!(outer.rect.height, 94.0);

    let rects: Vec<_> = compiled.layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 3);
    // Background rect fills Card (200x94)
    assert_eq!(rects[0].rect.width, 200.0);
    assert_eq!(rects[0].rect.height, 94.0);
    // Consumer children received width 180 (200 - 20) and stacked with gap 4
    assert_eq!(rects[1].rect.x, 10.0);
    assert_eq!(rects[1].rect.y, 10.0);
    assert_eq!(rects[1].rect.width, 180.0);
    assert_eq!(rects[1].rect.height, 30.0);
    assert_eq!(rects[2].rect.x, 10.0);
    assert_eq!(rects[2].rect.y, 44.0);
    assert_eq!(rects[2].rect.width, 180.0);
    assert_eq!(rects[2].rect.height, 40.0);
}

#[test]
fn test_linkedin_profile_cards_populate_children() {
    let src = std::fs::read_to_string("examples/linkedin_profile.dt").unwrap();
    let doc = parse(&src).unwrap();
    let registry = ComponentRegistry::standard();
    let compiled = CompiledDocument::compile_with_registry(
        &doc,
        1360.0,
        860.0,
        Path::new("examples"),
        &directedtype::compiler::FsResolver,
        &registry,
    )
    .expect("compile ok");

    let cards: Vec<_> = compiled
        .layout
        .nodes
        .iter()
        .filter(|n| n.active && n.name == "LinkedInCard")
        .collect();
    assert!(cards.len() >= 5, "expected multiple LinkedInCards");
    for card in &cards {
        assert!(
            card.rect.height > 60.0,
            "LinkedInCard at ({}, {}) collapsed to empty height {}",
            card.rect.x,
            card.rect.y,
            card.rect.height
        );
    }

    let has_text = |needle: &str| {
        compiled
            .layout
            .nodes
            .iter()
            .any(|n| n.name == "Text" && n.text_content.as_deref().is_some_and(|t| t.contains(needle)))
    };
    assert!(has_text("Suggested for you"));
    assert!(has_text("Enhance your profile"));
    assert!(has_text("Analytics"));
    assert!(has_text("Activity"));
}
