use directedtype::ast::{ComponentKey, Expr};
use directedtype::compiler::error::CompileError;
use directedtype::compiler::module::{normalize_path, VirtualResolver};
use directedtype::compiler::{
    evaluate_document_with_base_dir, evaluate_document_with_resolver,
    expand_document_with_resolver,
};
use directedtype::parse;
use std::path::{Path, PathBuf};

fn virtual_pkg() -> VirtualResolver {
    let mut r = VirtualResolver::new();
    r.insert("dt.toml", "");
    r
}

#[test]
fn test_path_normalization() {
    assert_eq!(normalize_path(Path::new("a/b/../c")), PathBuf::from("a/c"));
    assert_eq!(normalize_path(Path::new("./a/./b")), PathBuf::from("a/b"));
    assert_eq!(
        normalize_path(Path::new("../primitives/Button.dt")),
        PathBuf::from("../primitives/Button.dt")
    );
    assert_eq!(
        normalize_path(Path::new("/root/dir/../other")),
        PathBuf::from("/root/other")
    );
    assert_eq!(normalize_path(Path::new(".")), PathBuf::from("."));
}

#[test]
fn test_basic_module_import_and_layout() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "components/Button.dt",
        r#"
        \Component Button(width: Distance = 120px, height: Distance = 40px) {
            \Rect(x: 0, y: 0, width: width, height: height, color: #1E293B)
        }
        "#,
    );

    let main_src = r#"
    \use /components/Button;

    \Button()
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let layout = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect("Failed to evaluate layout with module resolution");

    assert_eq!(layout.roots.len(), 1);
    let rect_node = layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .expect("Should have Rect node");
    assert_eq!(rect_node.rect.width, 120.0);
    assert_eq!(rect_node.rect.height, 40.0);
}

#[test]
fn test_aliased_module_import() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "widgets/Button.dt",
        r#"
        \Component Button(width: Distance = 100px, height: Distance = 30px) {
            \Rect(x: 0, y: 0, width: width, height: height, color: #2563EB)
        }
        "#,
    );

    let main_src = r#"
    \use /widgets/Button as PrimaryButton;

    \PrimaryButton(width: 250px, height: 60px)
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let layout = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect("Failed to evaluate aliased import");

    assert_eq!(layout.roots.len(), 1);
    let root_node = &layout.nodes[layout.roots[0].0];
    assert_eq!(root_node.name, "PrimaryButton");
    let rect_node = layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .expect("Should have Rect node");
    assert_eq!(rect_node.rect.width, 250.0);
    assert_eq!(rect_node.rect.height, 60.0);
}

#[test]
fn test_transitive_imports() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "ui/Icon.dt",
        r#"
        \Component Icon(size: Distance = 16px) {
            \Rect(x: 0, y: 0, width: size, height: size, color: #E2E8F0)
        }
        "#,
    );
    resolver.insert(
        "ui/Button.dt",
        r#"
        \use /ui/Icon;

        \Component Button() {
            \Icon(size: 24px)
        }
        "#,
    );

    let main_src = r#"
    \use /ui/Button;

    \Button()
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let layout = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect("Failed to evaluate transitive imports");

    assert_eq!(layout.roots.len(), 1);
    let rect_node = layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .expect("Should have Rect node");
    assert_eq!(rect_node.rect.width, 24.0);
    assert_eq!(rect_node.rect.height, 24.0);
}

#[test]
fn test_transitive_imports_with_alias() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "ui/Icon.dt",
        r#"
        \Component Icon(size: Distance = 16px) {
            \Rect(x: 0, y: 0, width: size, height: size, color: #E2E8F0)
        }
        "#,
    );
    resolver.insert(
        "ui/Button.dt",
        r#"
        \use /ui/Icon;

        \Component Button() {
            \Icon(size: 32px)
        }
        "#,
    );

    let main_src = r#"
    \use /ui/Button as CoolButton;

    \CoolButton()
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let layout = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect("Failed to evaluate transitive imports with alias");

    assert_eq!(layout.roots.len(), 1);
    let root_node = &layout.nodes[layout.roots[0].0];
    assert_eq!(root_node.name, "CoolButton");
    let rect_node = layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .expect("Should have Rect node");
    assert_eq!(rect_node.rect.width, 32.0);
    assert_eq!(rect_node.rect.height, 32.0);
}

#[test]
fn test_diamond_dependency_resolution() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "core/BaseBox.dt",
        r#"
        \Component BaseBox(dim: Distance = 50px) {
            \Rect(x: 0, y: 0, width: dim, height: dim, color: #000)
        }
        "#,
    );
    resolver.insert(
        "core/LeftComp.dt",
        r#"
        \use /core/BaseBox;
        \Component LeftComp() {
            \BaseBox(dim: 60px)
        }
        "#,
    );
    resolver.insert(
        "core/RightComp.dt",
        r#"
        \use /core/BaseBox;
        \Component RightComp() {
            \BaseBox(dim: 70px)
        }
        "#,
    );

    let main_src = r#"
    \use /core/LeftComp;
    \use /core/RightComp;

    \LeftComp()
    \RightComp()
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let layout = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect("Diamond dependency imports should resolve cleanly");

    assert_eq!(layout.roots.len(), 2);
    let rect_nodes: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rect_nodes.len(), 2);
    assert_eq!(rect_nodes[0].rect.width, 60.0);
    assert_eq!(rect_nodes[1].rect.width, 70.0);
}

#[test]
fn test_cyclic_import_detection() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "A.dt",
        r#"
        \use /B;
        \Component A() { \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000) }
        "#,
    );
    resolver.insert(
        "B.dt",
        r#"
        \use /A;
        \Component B() { \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000) }
        "#,
    );

    let main_src = r#"
    \use /A;
    \A()
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let err = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect_err("Cyclic imports should be rejected with CompileError::CyclicImport");

    match err {
        CompileError::CyclicImport { path, .. } => {
            assert!(path == "/A" || path == "/B");
        }
        other => panic!("Expected CyclicImport, got {:?}", other),
    }
}

#[test]
fn test_self_cyclic_import_detection() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "SelfCycle.dt",
        r#"
        \use /SelfCycle;
        \Component SelfCycle() { \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000) }
        "#,
    );

    let main_src = r#"
    \use /SelfCycle;
    \SelfCycle()
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let err = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect_err("Self cyclic import should be rejected");

    match err {
        CompileError::CyclicImport { .. } => {}
        other => panic!("Expected CyclicImport, got {:?}", other),
    }
}

#[test]
fn test_missing_file_import_error() {
    let resolver = virtual_pkg();
    let main_src = r#"
    \use /NonExistent;
    \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let err = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect_err("Missing file should produce ImportError");

    match err {
        CompileError::ImportError { path, .. } => {
            assert_eq!(path, "/NonExistent");
        }
        other => panic!("Expected ImportError, got {:?}", other),
    }
}

#[test]
fn test_syntax_error_in_imported_file() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "Broken.dt",
        r#"
        \Component Unclosed {
        "#,
    );

    let main_src = r#"
    \use /Broken;
    \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let err = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect_err("Syntax error in imported file should produce ImportError");

    match &err {
        CompileError::ImportError { path, message, .. } => {
            assert_eq!(path, "/Broken");
            assert!(message.contains("Parse error"));
            assert!(
                message.contains("(Broken.dt:2:29)"),
                "Expected imported file location in error message, got: {message}"
            );
            let full = err.to_string();
            assert!(
                full.contains("Import failed for '/Broken' (2:5):"),
                "Expected caller import location in full error, got: {full}"
            );
        }
        other => panic!("Expected ImportError, got {:?}", other),
    }
}

#[test]
fn test_imported_component_with_state_and_structured_key() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "Counter.dt",
        r#"
        \Component Counter(multiplier: Distance = 10px) {
            \state count: Integer = 42;
            \Rect(x: 0, y: 0, width: count * multiplier, height: 30px, color: #0F0)
        }
        "#,
    );

    let main_src = r#"
    \use /Counter;

    \Counter(1, "main"; multiplier: 5px)
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let expanded = expand_document_with_resolver(&doc, Path::new("."), &resolver)
        .expect("Failed to expand document");

    let expected_key = ComponentKey::tuple(&[Expr::integer(1), Expr::string("main")]);
    let counter_node = expanded
        .find_by_key(None, &expected_key)
        .expect("Should find Counter with key [1, 'main']");
    assert_eq!(counter_node.name, "Counter");

    let layout = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect("Failed to evaluate layout");

    assert_eq!(layout.roots.len(), 1);
    let rect_node = layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .expect("Should have Rect node");
    assert_eq!(rect_node.rect.width, 210.0);
    assert_eq!(rect_node.rect.height, 30.0);
}

#[test]
fn test_fs_resolver_disk_import() {
    let temp_dir = std::env::temp_dir().join(format!("dt_test_{}", std::process::id()));
    let nested_dir = temp_dir.join("pages").join("products");
    std::fs::create_dir_all(&nested_dir).expect("Failed to create temp dirs");

    let manifest_file = temp_dir.join("dt.toml");
    std::fs::write(&manifest_file, "[package]\nname = \"disk-test\"\n")
        .expect("Failed to write dt.toml");

    let comp_file = temp_dir.join("DiskWidget.dt");
    std::fs::write(
        &comp_file,
        r#"
        \Component DiskWidget(w: Distance = 180px) {
            \Rect(x: 0, y: 0, width: w, height: 45px, color: #3B82F6)
        }
        "#,
    )
    .expect("Failed to write component file");

    // Resolve from nested subdirectory — upward dt.toml walk should anchor `/` at `temp_dir`
    let main_src = r#"
    \use /DiskWidget;

    \DiskWidget(w: 320px)
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let layout_res = evaluate_document_with_base_dir(&doc, &nested_dir);

    let _ = std::fs::remove_dir_all(&temp_dir);

    let layout = layout_res.expect("Failed to evaluate disk import from nested page dir");
    assert_eq!(layout.roots.len(), 1);
    let rect_node = layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .expect("Should have Rect node");
    assert_eq!(rect_node.rect.width, 320.0);
    assert_eq!(rect_node.rect.height, 45.0);
}

#[test]
fn test_module_import_overloads() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "components/Card.dt",
        r#"
        \Component Card(width: Distance) {
            \Rect(x: 0, y: 0, width: width, height: 40px, color: #1E293B)
        }
        \Component Card(height: Distance) {
            \Rect(x: 0, y: 0, width: 80px, height: height, color: #334155)
        }
        "#,
    );

    let main_src = r#"
    \use /components/Card;

    \Card(width: 150px)
    \Card(height: 90px)
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let layout = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect("Failed to evaluate layout with overloaded module imports");

    assert_eq!(layout.roots.len(), 2);
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].rect.width, 150.0);
    assert_eq!(rects[0].rect.height, 40.0);
    assert_eq!(rects[1].rect.width, 80.0);
    assert_eq!(rects[1].rect.height, 90.0);
}

#[test]
fn test_aliased_module_import_overloads() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "components/Card.dt",
        r#"
        \Component Card(width: Distance) {
            \Rect(x: 0, y: 0, width: width, height: 40px, color: #1E293B)
        }
        \Component Card(height: Distance) {
            \Rect(x: 0, y: 0, width: 80px, height: height, color: #334155)
        }
        "#,
    );

    let main_src = r#"
    \use /components/Card as PrimaryCard;

    \PrimaryCard(width: 220px)
    \PrimaryCard(height: 110px)
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let layout = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect("Failed to evaluate layout with aliased overloaded module");

    assert_eq!(layout.roots.len(), 2);
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].rect.width, 220.0);
    assert_eq!(rects[0].rect.height, 40.0);
    assert_eq!(rects[1].rect.width, 80.0);
    assert_eq!(rects[1].rect.height, 110.0);
}

#[test]
fn test_diamond_dependency_with_overloads() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "core/BaseBox.dt",
        r#"
        \Component BaseBox(width: Distance) {
            \Rect(x: 0, y: 0, width: width, height: 50px, color: #000)
        }
        \Component BaseBox(height: Distance) {
            \Rect(x: 0, y: 0, width: 50px, height: height, color: #111)
        }
        "#,
    );
    resolver.insert(
        "core/LeftComp.dt",
        r#"
        \use /core/BaseBox;
        \Component LeftComp() {
            \BaseBox(width: 75px)
        }
        "#,
    );
    resolver.insert(
        "core/RightComp.dt",
        r#"
        \use /core/BaseBox;
        \Component RightComp() {
            \BaseBox(height: 85px)
        }
        "#,
    );

    let main_src = r#"
    \use /core/LeftComp;
    \use /core/RightComp;

    \LeftComp()
    \RightComp()
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let layout = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect("Diamond dependency with overloads should resolve idempotently");

    assert_eq!(layout.roots.len(), 2);
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].rect.width, 75.0);
    assert_eq!(rects[0].rect.height, 50.0);
    assert_eq!(rects[1].rect.width, 50.0);
    assert_eq!(rects[1].rect.height, 85.0);
}

#[test]
fn test_named_import_components_and_layout() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "ui/Widgets.dt",
        r#"
        \Component PrimaryButton(width: Distance = 100px) {
            \Rect(x: 0, y: 0, width: width, height: 40px, color: #2563EB)
        }
        \Component SecondaryButton(width: Distance = 80px) {
            \Rect(x: 0, y: 0, width: width, height: 35px, color: #64748B)
        }
        \Component SecretWidget() {
            \Rect(x: 0, y: 0, width: 999px, height: 999px, color: #FF0000)
        }
        "#,
    );

    let main_src = r#"
    \use { PrimaryButton, SecondaryButton as SecBtn } from /ui/Widgets;

    \PrimaryButton(width: 150px)
    \SecBtn(width: 90px)
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let layout = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect("Failed to evaluate named import layout");

    assert_eq!(layout.roots.len(), 2);
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].rect.width, 150.0);
    assert_eq!(rects[1].rect.width, 90.0);
}

#[test]
fn test_named_import_unimported_component_rejected() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "ui/Widgets.dt",
        r#"
        \Component PublicWidget() {
            \Rect(x: 0, y: 0, width: 100px, height: 50px, color: #000)
        }
        \Component SecretWidget() {
            \Rect(x: 0, y: 0, width: 999px, height: 999px, color: #FF0000)
        }
        "#,
    );

    let main_src = r#"
    \use { PublicWidget } from /ui/Widgets;

    \SecretWidget()
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let err = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect_err("Unimported component should not be in scope");

    match err {
        CompileError::UndefinedComponent { name, .. } => {
            assert_eq!(name, "SecretWidget");
        }
        other => panic!("Expected UndefinedComponent error on SecretWidget, got {:?}", other),
    }
}

#[test]
fn test_named_import_unknown_symbol_error() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "ui/Widgets.dt",
        r#"
        \Component PublicWidget() {
            \Rect(x: 0, y: 0, width: 100px, height: 50px, color: #000)
        }
        "#,
    );

    let main_src = r#"
    \use { NonExistent } from /ui/Widgets;

    \PublicWidget()
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let err = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect_err("Importing non-existent symbol should fail");

    match err {
        CompileError::ImportError { message, .. } => {
            assert!(message.contains("Cannot import 'NonExistent'"));
            assert!(message.contains("symbol not found"));
        }
        other => panic!("Expected ImportError, got {:?}", other),
    }
}

#[test]
fn test_named_import_helper_scoping_and_independence() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "ui/Card.dt",
        r#"
        \Component Helper(w: Distance) {
            \Rect(x: 0, y: 0, width: w, height: 20px, color: #111)
        }

        \Component Card(width: Distance) {
            \Helper(w: width)
            \Rect(x: 0, y: 20px, width: width, height: 100px, color: #222)
        }
        "#,
    );

    let main_src = r#"
    \use /ui/Card;

    \Component Helper(extra_h: Distance) {
        \Rect(x: 0, y: 150px, width: 80px, height: extra_h, color: #333)
    }

    \Card(width: 200px)
    \Helper(extra_h: 45px)
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let layout = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect("Caller should be able to define own Helper without colliding with module internal helper");

    assert_eq!(layout.roots.len(), 2);
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 3);
    assert_eq!(rects[0].rect.width, 200.0);
    assert_eq!(rects[0].rect.height, 20.0);
    assert_eq!(rects[1].rect.width, 200.0);
    assert_eq!(rects[1].rect.height, 100.0);
    assert_eq!(rects[2].rect.width, 80.0);
    assert_eq!(rects[2].rect.height, 45.0);
}

#[test]
fn test_named_import_let_and_enum() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "theme/DesignTokens.dt",
        r#"
        \let primary_color = #2563EB;
        \let card_height = 80px;
        \let secret_padding = 999px;

        \Enum ThemeVariant { Dark, Light }
        \Enum SecretEnum { A, B }
        "#,
    );

    let main_src = r#"
    \use { primary_color as brand_color, card_height, ThemeVariant } from /theme/DesignTokens;

    \Component TokenBox(variant: ThemeVariant) {
        \Rect(x: 0, y: 0, width: 120px, height: card_height, color: brand_color)
    }

    \TokenBox(variant: ThemeVariant.Dark)
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let layout = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect("Named imports of let and enum should evaluate cleanly");

    assert_eq!(layout.roots.len(), 1);
    let rect = layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .expect("Should have Rect");
    assert_eq!(rect.rect.width, 120.0);
    assert_eq!(rect.rect.height, 80.0);
    assert_eq!(
        rect.properties
            .get("color")
            .and_then(|v| v.as_str())
            .map(|s| s.to_lowercase()),
        Some("#2563eb".to_string())
    );
}

#[test]
fn test_transitive_enum_not_automatically_imported() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "components/Align.dt",
        r#"
        \Enum Align { Left, Center, Right }
        "#,
    );
    resolver.insert(
        "components/Card.dt",
        r#"
        \use /components/Align;

        \Component Card(align: Align = Align.Center) {
            \Rect(x: 0, y: 0, width: 100px, height: 50px, color: #000)
        }
        "#,
    );

    let main_src = r#"
    \use /components/Card;

    \Card(align: Align.Center)
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let err = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect_err("Unimported enum Align should fail compilation");

    match err {
        CompileError::UnresolvedIdentifier { name, .. } => {
            assert_eq!(name, "Align");
        }
        other => panic!("Expected UnresolvedIdentifier, got {:?}", other),
    }

    let valid_main_src = r#"
    \use /components/Card;
    \use /components/Align;

    \Card(align: Align.Center)
    "#;

    let valid_doc = parse(valid_main_src).expect("Failed to parse valid main");
    let layout =
        evaluate_document_with_resolver(&valid_doc, 800.0, 600.0, Path::new("."), &resolver)
            .expect("Explicitly importing Align should succeed");

    assert_eq!(layout.roots.len(), 1);
}

#[test]
fn test_cannot_import_transitive_symbol_from_intermediary() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "components/Align.dt",
        r#"
        \Enum Align { Left, Center, Right }
        "#,
    );
    resolver.insert(
        "components/Card.dt",
        r#"
        \use /components/Align;

        \Component Card() {
            \Rect(x: 0, y: 0, width: 100px, height: 50px, color: #000)
        }
        "#,
    );

    let main_src = r#"
    \use { Align } from /components/Card;

    \Rect(x: 0, y: 0, width: 50px, height: 50px, color: #000)
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let err = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect_err("Importing symbol from intermediary module should fail");

    match err {
        CompileError::ImportError { message, .. } => {
            assert!(message.contains("Cannot import 'Align'"));
            assert!(message.contains("symbol not found in '/components/Card'"));
        }
        other => panic!("Expected ImportError, got {:?}", other),
    }
}

#[test]
fn test_transitive_component_not_exposed_to_caller() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "ui/Part.dt",
        r#"
        \Component Part(width: Distance = 40px, height: Distance = 20px) {
            \Rect(x: 0, y: 0, width: width, height: height, color: #E2E8F0)
        }
        "#,
    );
    resolver.insert(
        "ui/Pill.dt",
        r#"
        \use /ui/Part;

        \Component Pill() {
            \Part(width: 50px, height: 25px)
            \Children
        }
        "#,
    );

    let invalid_main_src = r#"
    \use /ui/Pill;

    \Pill {
        \Part(width: 60px, height: 30px)
    }
    "#;

    let doc = parse(invalid_main_src).expect("Failed to parse main");
    let err = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect_err("Transitively imported component Part should not be in caller scope");

    match err {
        CompileError::UndefinedComponent { name, .. } => {
            assert_eq!(name, "Part");
        }
        other => panic!("Expected UndefinedComponent for Part, got {:?}", other),
    }

    let valid_main_src = r#"
    \use /ui/Pill;
    \use /ui/Part;

    \Pill {
        \Part(width: 60px, height: 30px)
    }
    "#;

    let valid_doc = parse(valid_main_src).expect("Failed to parse valid main");
    let layout =
        evaluate_document_with_resolver(&valid_doc, 800.0, 600.0, Path::new("."), &resolver)
            .expect("Explicitly importing Part should succeed");

    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].rect.width, 50.0);
    assert_eq!(rects[1].rect.width, 60.0);
}

#[test]
fn test_builtin_linebreak_enum_available_inside_imported_modules() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "styles/Prose.dt",
        r#"
        \Component Prose(x: Distance = 0px, y: Distance = 0px, width: Distance = 200px, env font: Font) {
            \Text(
                x: x,
                y: y,
                width: width,
                font: font,
                paragraph_style: \ParagraphStyle(line_break: LineBreak.Optimal)
            ) {
                \Children
            }
        }
        "#,
    );

    let main_src = r#"
    \use /styles/Prose;
    \env font = \Font(family: "Arial", size: 12pt);

    \Prose(x: 0px, y: 0px, width: 220px) {
        Optimal line breaking inside an imported module without importing LineBreak.
    }
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let layout = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect("Built-in LineBreak enum should be available in imported modules");
    let text_node = layout
        .nodes
        .iter()
        .find(|n| n.name == "Text")
        .expect("Text node found");
    assert_eq!(
        text_node.properties.get("line_break").and_then(|v| v.as_str()),
        Some("Optimal")
    );
}

#[test]
fn test_aliased_component_import_does_not_clobber_colocated_enum() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "widgets/Badge.dt",
        r#"
        \Enum BadgeKind { Info, Warning }

        \Component Badge(kind: BadgeKind = BadgeKind.Info) {
            \Rect(
                x: 0px,
                y: 0px,
                width: kind == BadgeKind.Info ? 80px : 120px,
                height: 24px,
                color: #3b82f6
            )
        }
        "#,
    );

    let main_src = r#"
    \use /widgets/Badge as StatusBadge;

    \StatusBadge()
    "#;

    let doc = parse(main_src).expect("Failed to parse main");
    let layout = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect("Aliasing a component file with a colocated enum should succeed");
    let rect = layout
        .nodes
        .iter()
        .find(|n| n.name == "Rect")
        .expect("Rect node found");
    assert_eq!(rect.rect.width, 80.0);
}

// =============================================================================
// New Module System, Visibility, Manifest, Embedded std:, & \Window(private) Tests
// =============================================================================

#[test]
fn test_standalone_std_import_requires_no_manifest() {
    // Completely empty VirtualResolver (no dt.toml, no disk components/ access!)
    let resolver = VirtualResolver::new();
    let main_src = r#"
    \use std:layout/VStack
    \use std:Align

    \VStack(x: 0, y: 0, gap: 10px, align: Align.Center) {
        \Rect(width: 60px, height: 20px, color: #2563eb)
        \Rect(width: 100px, height: 30px, color: #7c3aed)
    }
    "#;

    let doc = parse(main_src).expect("parse standalone std doc");
    let layout = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect("standalone doc importing only std: should succeed without dt.toml");
    let vstack = layout.nodes.iter().find(|n| n.name == "VStack").unwrap();
    assert_eq!(vstack.rect.width, 100.0);
    assert_eq!(vstack.rect.height, 60.0);
}

#[test]
fn test_standalone_package_root_import_requires_manifest() {
    let mut resolver = VirtualResolver::new();
    resolver.insert("Local.dt", r#"\Component Local() { \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000) }"#);

    let doc = parse(r#"\use /Local; \Local()"#).unwrap();
    let err = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect_err("package-rooted /Local import without dt.toml should fail");
    assert!(err.to_string().contains("dt.toml"), "unexpected error: {err}");
}

#[test]
fn test_form1_stem_only_does_not_leak_other_symbols() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "Pad.dt",
        r#"
        \let default_pad = 12px;
        \Component Pad(w: Distance = 50px) {
            \Rect(x: 0, y: 0, width: w, height: default_pad, color: #000)
        }
        "#,
    );

    // Form 1 imports ONLY `Pad`, NOT `default_pad`
    let bad_src = r#"
    \use /Pad
    \Pad(w: default_pad)
    "#;
    let err = evaluate_document_with_resolver(&parse(bad_src).unwrap(), 800.0, 600.0, Path::new("."), &resolver)
        .expect_err("Form 1 must not leak default_pad into caller scope");
    assert!(
        err.to_string().contains("default_pad"),
        "expected unresolved error mentioning default_pad, got: {err:?}"
    );

    // Yet Pad itself still works hermetically using its own `default_pad`!
    let ok_src = r#"
    \use /Pad
    \Pad()
    "#;
    let layout = evaluate_document_with_resolver(&parse(ok_src).unwrap(), 800.0, 600.0, Path::new("."), &resolver)
        .expect("Pad should still access its own non-exported default_pad");
    let rect = layout.nodes.iter().find(|n| n.name == "Rect").unwrap();
    assert_eq!(rect.rect.height, 12.0);
}

#[test]
fn test_form1_missing_stem_symbol_errors() {
    let mut resolver = virtual_pkg();
    resolver.insert("theme/default.dt", r#"\let accent = #2563eb;"#);

    let doc = parse(r#"\use /theme/default"#).unwrap();
    let err = evaluate_document_with_resolver(&doc, 800.0, 600.0, Path::new("."), &resolver)
        .expect_err("Form 1 on file without matching stem symbol should fail");
    assert!(err.to_string().contains("no symbol matching file stem 'default'"));
}

#[test]
fn test_visibility_three_tiers_within_and_across_packages() {
    let mut resolver = VirtualResolver::new();
    resolver.insert(
        "dt.toml",
        r#"
[package]
name = "app"

[dependencies]
ui = { path = "pkgs/ui" }
"#,
    );
    resolver.insert(
        "pkgs/ui/dt.toml",
        r#"
[package]
name = "ui"
"#,
    );
    resolver.insert(
        "pkgs/ui/Tokens.dt",
        r#"
        \export \let public_w = 140px;
        \let internal_w = 90px;
        \private \let private_w = 30px;
        "#,
    );
    resolver.insert(
        "pkgs/ui/Box.dt",
        r#"
        // Same-package import of package-internal symbol succeeds!
        \use { internal_w } from /Tokens
        \private \let local_h = 28px;
        \export \Component Box() {
            \Rect(x: 0, y: 0, width: internal_w, height: local_h, color: #2563eb)
        }
        "#,
    );

    // 1. Cross-package import of \export component + \export let succeeds
    let ok_src = r#"
    \use ui:Box
    \use { public_w } from ui:Tokens
    \Box()
    \Rect(x: 0, y: 40px, width: public_w, height: 10px, color: #000)
    "#;
    let layout = evaluate_document_with_resolver(&parse(ok_src).unwrap(), 800.0, 600.0, Path::new("."), &resolver)
        .expect("Cross-package import of \\export symbols should succeed");
    let rects: Vec<_> = layout.nodes.iter().filter(|n| n.name == "Rect").collect();
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].rect.width, 90.0);
    assert_eq!(rects[0].rect.height, 28.0);
    assert_eq!(rects[1].rect.width, 140.0);

    // 2. Cross-package import of package-internal symbol fails
    let bad_internal = r#"\use { internal_w } from ui:Tokens"#;
    let err = evaluate_document_with_resolver(&parse(bad_internal).unwrap(), 800.0, 600.0, Path::new("."), &resolver)
        .expect_err("Cross-package import of package-internal symbol must fail");
    assert!(err.to_string().contains("package-internal"), "got: {err}");

    // 3. Cross-package import of \private symbol fails
    let bad_private = r#"\use { private_w } from ui:Tokens"#;
    let err = evaluate_document_with_resolver(&parse(bad_private).unwrap(), 800.0, 600.0, Path::new("."), &resolver)
        .expect_err("Cross-package import of \\private symbol must fail");
    assert!(err.to_string().contains("\\private"), "got: {err}");

    // 4. Same-package import of \private symbol also fails
    resolver.insert("LocalSecret.dt", r#"\private \let hidden = 10px;"#);
    let bad_same_pkg_private = r#"\use { hidden } from /LocalSecret"#;
    let err = evaluate_document_with_resolver(&parse(bad_same_pkg_private).unwrap(), 800.0, 600.0, Path::new("."), &resolver)
        .expect_err("Same-package import of \\private symbol must fail");
    assert!(err.to_string().contains("\\private"), "got: {err}");
}

#[test]
fn test_inconsistent_overload_visibility_rejected() {
    let mut resolver = virtual_pkg();
    resolver.insert(
        "Mixed.dt",
        r#"
        \export \Component Mixed(width: Distance) {
            \Rect(x: 0, y: 0, width: width, height: 20px, color: #000)
        }
        \Component Mixed(height: Distance) {
            \Rect(x: 0, y: 0, width: 20px, height: height, color: #000)
        }
        "#,
    );

    let err = evaluate_document_with_resolver(&parse(r#"\use /Mixed"#).unwrap(), 800.0, 600.0, Path::new("."), &resolver)
        .expect_err("Mixed visibility across overloads in the same file must fail");
    assert!(err.to_string().contains("Inconsistent visibility"), "got: {err}");
}

#[test]
fn test_window_private_port() {
    let resolver = VirtualResolver::new();
    let priv_doc = parse(r#"\Window(title: "Dev Gallery", private: true) \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)"#).unwrap();
    let expanded_priv = expand_document_with_resolver(&priv_doc, Path::new("."), &resolver).unwrap();
    assert!(expanded_priv.has_window_decl);
    assert!(expanded_priv.is_private_window());

    let pub_doc = parse(r#"\Window(title: "Home") \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)"#).unwrap();
    let expanded_pub = expand_document_with_resolver(&pub_doc, Path::new("."), &resolver).unwrap();
    assert!(expanded_pub.has_window_decl);
    assert!(!expanded_pub.is_private_window());
}
