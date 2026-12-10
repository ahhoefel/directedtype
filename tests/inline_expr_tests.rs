use std::path::Path;

use directedtype::ast::{ContentItem, Item};
use directedtype::compiler::error::CompileError;
use directedtype::compiler::module::FsResolver;
use directedtype::compiler::paginate::paginate_compiled_document;
use directedtype::compiler::text::resolve_active_rich_text;
use directedtype::compiler::CompiledDocument;
use directedtype::component::ComponentRegistry;
use directedtype::parse;
use directedtype::Value;

fn compile_doc(src: &str) -> Result<CompiledDocument, CompileError> {
    let doc = parse(src).expect("source should parse");
    let registry = ComponentRegistry::standard();
    CompiledDocument::compile_with_registry(
        &doc,
        800.0,
        600.0,
        Path::new("."),
        &FsResolver,
        &registry,
    )
}

fn find_text_by_id(compiled: &CompiledDocument, id: &str) -> String {
    let layout = compiled.layout();
    let node = layout
        .nodes
        .iter()
        .find(|n| n.name == "Text" && n.properties.get("id").and_then(Value::as_str) == Some(id))
        .unwrap_or_else(|| panic!("Text node with id '{}' not found", id));
    resolve_active_rich_text(node, layout)
        .0
        .unwrap_or_default()
}

#[test]
fn test_parse_inline_expr_and_whitespace_preservation() {
    let src = r#"
    \env font = \Font(size: 14px);
    \Text(x: 0, y: 0) { Section \(1 + 1): \(title). }
    \Text(x: 0, y: 20px) { \(only_val) }
    \Text(x: 0, y: 40px) { \(a) \(b) }
    \Text(x: 0, y: 60px) { Literal \\(not_interp) here }
    "#;

    let doc = parse(src).expect("parse ok");
    let elements: Vec<_> = doc
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Node(n) if n.name.as_str() == "Text" => Some(n),
            _ => None,
        })
        .collect();
    assert_eq!(elements.len(), 4);

    // 1. "Section \(1 + 1): \(title)." -> [Text("Section "), InlineExpr, Text(": "), InlineExpr, Text(".")]
    let items0 = &elements[0].content.as_ref().unwrap().items;
    assert_eq!(items0.len(), 5, "got {:?}", items0);
    assert!(matches!(&items0[0], ContentItem::Text(t) if t.text == "Section "));
    assert!(matches!(&items0[1], ContentItem::InlineExpr(_)));
    assert!(matches!(&items0[2], ContentItem::Text(t) if t.text == ": "));
    assert!(matches!(&items0[3], ContentItem::InlineExpr(_)));
    assert!(matches!(&items0[4], ContentItem::Text(t) if t.text == "."));

    // 2. "{ \(only_val) }" -> outer spaces trimmed cleanly -> [InlineExpr]
    let items1 = &elements[1].content.as_ref().unwrap().items;
    assert_eq!(items1.len(), 1, "got {:?}", items1);
    assert!(matches!(&items1[0], ContentItem::InlineExpr(_)));

    // 3. "{ \(a) \(b) }" -> space between interpolations preserved -> [InlineExpr, Text(" "), InlineExpr]
    let items2 = &elements[2].content.as_ref().unwrap().items;
    assert_eq!(items2.len(), 3, "got {:?}", items2);
    assert!(matches!(&items2[0], ContentItem::InlineExpr(_)));
    assert!(matches!(&items2[1], ContentItem::Text(t) if t.text == " "));
    assert!(matches!(&items2[2], ContentItem::InlineExpr(_)));

    // 4. Escaped backslash before '(' stays literal text
    let items3 = &elements[3].content.as_ref().unwrap().items;
    assert_eq!(items3.len(), 1, "got {:?}", items3);
    assert!(matches!(&items3[0], ContentItem::Text(t) if t.text == "Literal \\(not_interp) here"));
}

#[test]
fn test_parse_inline_expr_errors() {
    // Empty \()
    assert!(parse(r#"\Text(x: 0, y: 0) { \() }"#).is_err());
    // Unclosed \(expr
    assert!(parse(r#"\Text(x: 0, y: 0) { \(1 + 2 }"#).is_err());
    // Directly inside ComponentDef body
    assert!(parse(r#"\Component Bad { \(1) }"#).is_err());
}

#[test]
fn test_string_literals_do_not_interpolate() {
    let src = r#"
    \env font = \Font(size: 14px);
    \let s = "hello \(world)";
    \Text(id: "t", x: 0, y: 0) { \(s) }
    "#;
    let compiled = compile_doc(src).expect("compile ok");
    // In string literals, `\(` simply unescapes to `(` (no expression interpolation)
    assert_eq!(find_text_by_id(&compiled, "t"), "hello (world)");
}

#[test]
fn test_inline_expr_printable_scalars_allowed() {
    let src = r#"
    \env font = \Font(size: 14px);
    \let s = "Hello";
    \let i = 42;
    \let f1 = 3.14;
    \let f2 = 5.0;
    \let f3 = -0.0;
    \let b1 = true;
    \let b2 = false;
    \let d = 2in;
    \let dur = 1500ms;

    \Text(id: "all", x: 0, y: 0) { \(s) \(i) \(f1) \(f2) \(f3) \(b1) \(b2) }
    \Text(id: "conv", x: 0, y: 20px) { \(d.to_pt().to_fixed(0))pt in \(dur.to_seconds())s }
    \Text(id: "empty", x: 0, y: 40px) { \("") }
    "#;

    let compiled = compile_doc(src).expect("all printable scalars should compile");
    assert_eq!(
        find_text_by_id(&compiled, "all"),
        "Hello 42 3.14 5 0 true false"
    );
    assert_eq!(find_text_by_id(&compiled, "conv"), "144pt in 1.5s");
    assert_eq!(find_text_by_id(&compiled, "empty"), "");
}

#[test]
fn test_inline_expr_rejects_dimensional_and_non_scalar_types() {
    let cases = [
        (
            "Distance",
            r#"\env font = \Font(size: 14px); \let d = 12px; \Text(x: 0, y: 0) { \(d) }"#,
            "Distance",
        ),
        (
            "Area",
            r#"\env font = \Font(size: 14px); \let a = 10px * 20px; \Text(x: 0, y: 0) { \(a) }"#,
            "Area",
        ),
        (
            "Duration",
            r#"\env font = \Font(size: 14px); \let t = 250ms; \Text(x: 0, y: 0) { \(t) }"#,
            "Duration",
        ),
        (
            "Color",
            r#"\env font = \Font(size: 14px); \let c = #ff0000; \Text(x: 0, y: 0) { \(c) }"#,
            "Color",
        ),
        (
            "Enum",
            r#"\Enum Mode { Fast, Slow } \env font = \Font(size: 14px); \let m = Mode.Fast; \Text(x: 0, y: 0) { \(m) }"#,
            "Mode",
        ),
        (
            "Node",
            r#"\env font = \Font(size: 14px); \let r = \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000); \Text(x: 0, y: 0) { \(r) }"#,
            "Rect",
        ),
    ];

    for (label, src, expected_substr) in cases {
        let err = compile_doc(src)
            .expect_err(&format!("{} should be rejected in \\(...)", label));
        let msg = format!("{err}");
        assert!(
            msg.contains(expected_substr),
            "Expected error mentioning '{}' for {}, got: {}",
            expected_substr,
            label,
            msg
        );
    }
}

#[test]
fn test_inline_expr_scoping_self_parent_and_children_forwarding() {
    // Matches the motivating example:
    //   \Header { Section \(parent.section.number): \(parent.section.title) }
    // plus `self`, local `\let`, and multi-layer `\Children` forwarding.
    let src = r#"
    \env font = \Font(size: 14px);

    \Component SectionInfo(number: Integer, title: String) {}

    \Component Header(prefix: String = "Section", x: Distance = 0, y: Distance = 0, env font: Font) {
        \Text(id: "hdr", x: x, y: y) { \Children }
    }

    \Component Wrapper(tag: String, x: Distance = 0, y: Distance = 0, env font: Font) {
        \Header(x: x, y: y) { \Children }
    }

    \Component PageFrame(section: SectionInfo, env font: Font) {
        \Header(x: 0, y: 0) { \(self.prefix) \(parent.section.number): \(parent.section.title) }
        \Wrapper(tag: "W", x: 0, y: 30px) {
            \let sep = " — ";
            \(self.tag)\(sep)\(parent.section.title)
        }
    }

    \PageFrame(section: \SectionInfo(number: 3, title: "Inline Interpolation"))
    "#;

    let compiled = compile_doc(src).expect("scoping example should compile");
    let layout = compiled.layout();
    let hdr_texts: Vec<String> = layout
        .nodes
        .iter()
        .filter(|n| n.name == "Text" && n.properties.get("id").and_then(Value::as_str) == Some("hdr"))
        .map(|n| resolve_active_rich_text(n, layout).0.unwrap_or_default())
        .collect();
    assert_eq!(
        hdr_texts,
        vec![
            "Section 3: Inline Interpolation".to_string(),
            "W — Inline Interpolation".to_string(),
        ]
    );
}

#[test]
fn test_inline_expr_in_block_container_implicit_paragraph() {
    let src = r#"
    \use "components/layout/VStack.dt"
    \env font = \Font(size: 14px);

    \Component Card(title: String, count: Integer, env font: Font) {
        \VStack(x: 0, y: 0) {
            \Children
        }
    }

    \Card(title: "Items", count: 7) {
        First paragraph: \(self.title) = \(self.count).

        \(self.count + 1)
    }
    "#;

    let compiled = compile_doc(src).expect("block container coalescing should compile");
    let layout = compiled.layout();
    let texts: Vec<String> = layout
        .nodes
        .iter()
        .filter(|n| n.name == "Text")
        .map(|n| resolve_active_rich_text(n, layout).0.unwrap_or_default())
        .collect();
    assert_eq!(
        texts,
        vec!["First paragraph: Items = 7.".to_string(), "8".to_string()]
    );
}

#[test]
fn test_inline_expr_inside_nested_spans_and_reactive_updates() {
    let src = r#"
    \use "components/text/Bold.dt"
    \use "components/text/Italic.dt"
    \env font = \Font(family: "Arial", size: 16px);

    \Component CounterBanner(x: Distance = 0, y: Distance = 0, env font: Font) {
        \state count: Integer = 5;
        \Text(id: "banner", x: x, y: y) {
            Count: \Bold { \Italic { \(count) } } items!
        }
    }

    \CounterBanner("c";)
    "#;

    let mut compiled = compile_doc(src).expect("nested spans + state compile ok");
    let initial_width = {
        let layout = compiled.layout();
        let node = layout
            .nodes
            .iter()
            .find(|n| n.properties.get("id").and_then(Value::as_str) == Some("banner"))
            .unwrap();
        let (text_opt, spans, _, _) = resolve_active_rich_text(node, layout);
        assert_eq!(text_opt.as_deref(), Some("Count: 5 items!"));
        // Calling resolve_active_rich_text again must be strictly idempotent
        let (text_opt2, _, _, _) = resolve_active_rich_text(node, layout);
        assert_eq!(text_opt2.as_deref(), Some("Count: 5 items!"));
        let dyn_span = spans.iter().find(|s| s.style.italic && s.style.font_weight == Some(700.0)).expect("nested bold+italic span");
        assert_eq!(&text_opt.unwrap()[dyn_span.range.clone()], "5");
        node.rect.width
    };

    // Mutate state from 5 -> 123456 and verify reactive width, spliced text, and span range all update cleanly
    let counter_id = compiled
        .layout()
        .nodes
        .iter()
        .find(|n| n.name == "CounterBanner")
        .unwrap()
        .id;
    compiled
        .set_state(counter_id, "count", Value::Integer(123456))
        .expect("set_state ok");
    let layout = compiled.layout();
    let node = layout
        .nodes
        .iter()
        .find(|n| n.properties.get("id").and_then(Value::as_str) == Some("banner"))
        .unwrap();
    let (text_opt, spans, _, _) = resolve_active_rich_text(node, layout);
    assert_eq!(text_opt.as_deref(), Some("Count: 123456 items!"));
    let dyn_span = spans
        .iter()
        .find(|s| s.style.italic && s.style.font_weight == Some(700.0))
        .expect("nested bold+italic span after update");
    assert_eq!(&text_opt.unwrap()[dyn_span.range.clone()], "123456");
    assert!(
        node.rect.width > initial_width + 20.0,
        "Width must grow reactively when interpolated text widens ({} vs {})",
        node.rect.width,
        initial_width
    );
}

#[test]
fn test_text_port_and_nested_text_and_internal_ports_rejected() {
    // 1. Passing `text:` port to \Text is rejected
    let err1 = compile_doc(r#"\env font = \Font(size: 14px); \Text(x: 0, y: 0, text: "hi")"#)
        .expect_err("Text must reject text: port");
    assert!(
        format!("{err1}").contains("text"),
        "Expected error mentioning 'text', got: {err1}"
    );

    // 2. Reading `.text` on a \Text node is rejected
    let err2 = compile_doc(
        r#"
        \env font = \Font(size: 14px);
        \let t = \Text(x: 0, y: 0) { hi };
        \Text(x: 0, y: 20px) { \(t.text) }
        "#,
    )
    .expect_err("Reading .text on Text must fail");
    assert!(
        format!("{err2}").contains("text"),
        "Expected error mentioning 'text', got: {err2}"
    );

    // 3. Reading internal `.__text` on a \Text node is rejected
    let err3 = compile_doc(
        r#"
        \env font = \Font(size: 14px);
        \let t = \Text(x: 0, y: 0) { \(1) };
        \Text(x: 0, y: 20px) { \(t.__text) }
        "#,
    )
    .expect_err("Reading .__text on Text must fail");
    assert!(
        format!("{err3}").contains("__text"),
        "Expected error mentioning '__text', got: {err3}"
    );

    // 4. Nested \Text inside \Text is disallowed
    let err4 = compile_doc(
        r#"
        \env font = \Font(size: 14px);
        \Text(x: 0, y: 0) { Hello \Text { world } }
        "#,
    )
    .expect_err("Nested Text inside Text must fail");
    assert!(
        format!("{err4}").contains("Text"),
        "Expected error mentioning 'Text', got: {err4}"
    );

    // 5. Passing `text:` to \Link is rejected (removed duplicate overload)
    let err5 = compile_doc(
        r#"
        \use "components/text/Link.dt"
        \env font = \Font(size: 14px);
        \let a = \Anchor("dest") { \Text(x: 0, y: 0) { Target } };
        \Text(x: 0, y: 20px) { \Link(to: a, text: "Go") }
        "#,
    )
    .expect_err("Link must reject removed text: port");
    assert!(
        format!("{err5}").contains("text") || format!("{err5}").contains("overload"),
        "Expected overload/port error for Link(text:), got: {err5}"
    );
}

#[test]
fn test_inline_expr_forward_page_convergence() {
    let src = r#"
    \env font = \Font(family: "Arial", size: 12pt, line_height: 16pt);
    \Component P(width: Distance = 300pt, height: Distance = 200pt) {
        \FlowBody(x: 20pt, y: 20pt, width: 260pt, height: 160pt)
    }
    \PagedFlow(page: \P()) {
        \Text(id: "ref") { Jump to page \(dest.page). }
        \PageBreak(to: Break.Recto)
        \let dest = \Rect(width: 80pt, height: 20pt, color: #0f172a);
    }
    "#;
    let doc = parse(src).expect("parse ok");
    let registry = ComponentRegistry::standard();
    let compiled = CompiledDocument::compile_with_registry_and_dpi(
        &doc,
        300.0,
        200.0,
        72.0,
        Path::new("."),
        &FsResolver,
        &registry,
    )
    .expect("compile ok");
    let paginated = paginate_compiled_document(&compiled, 300.0, 200.0, 72.0).expect("paginate ok");
    assert_eq!(paginated.page_count, 3);
    let node = paginated
        .layout
        .nodes
        .iter()
        .find(|n| n.properties.get("id").and_then(Value::as_str) == Some("ref"))
        .unwrap();
    assert_eq!(
        resolve_active_rich_text(node, &paginated.layout)
            .0
            .as_deref(),
        Some("Jump to page 3.")
    );
}
