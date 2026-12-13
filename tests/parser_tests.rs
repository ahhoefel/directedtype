use directedtype::ast::*;
use directedtype::error::ParseError;
use directedtype::parse;
use pretty_assertions::assert_eq;

#[test]
fn test_spec_shaded_box_component() {
    let input = r#"
    \Component ShadedBox(bg_color: Color, width: Distance = max(children.width) + 32) {
      \Rect(
        x: x,
        y: y,
        width: width,
        height: height,
        color: bg_color
      )
      
      \Children(
        x: x + 16,
        y: y + 16
      )
    }
    "#;

    let doc = parse(input).expect("Failed to parse ShadedBox component");
    assert_eq!(doc.items.len(), 1);

    match &doc.items[0] {
        Item::Component(comp) => {
            assert_eq!(comp.name.as_str(), "ShadedBox");
            assert_eq!(comp.params.len(), 2);

            // Param 1: bg_color: Color
            assert_eq!(comp.params[0].name.as_str(), "bg_color");
            assert_eq!(
                comp.params[0].type_annotation.as_ref().map(|t| t.name.as_str()),
                Some("Color")
            );
            assert!(comp.params[0].default_edge.is_none());

            // Param 2: width: Distance = max(children.width) + 32
            assert_eq!(comp.params[1].name.as_str(), "width");
            assert_eq!(
                comp.params[1].type_annotation.as_ref().map(|t| t.name.as_str()),
                Some("Distance")
            );
            match &comp.params[1].default_edge {
                Some(Expr::Binary(bin)) => {
                    assert_eq!(bin.op, BinaryOp::Add);
                    match bin.left.as_ref() {
                        Expr::Call(call) => {
                            assert_eq!(call.callee.as_str(), "max");
                            assert_eq!(call.args.len(), 1);
                            match &call.args[0] {
                                Expr::MemberAccess(m) => {
                                    match m.target.as_ref() {
                                        Expr::Ident(id) => assert_eq!(id.as_str(), "children"),
                                        _ => panic!("Expected target ident"),
                                    }
                                    assert_eq!(m.member.as_str(), "width");
                                }
                                _ => panic!("Expected member access"),
                            }
                        }
                        _ => panic!("Expected call expr"),
                    }
                    match bin.right.as_ref() {
                        Expr::Literal(Literal::Integer(n, _)) => assert_eq!(*n, 32),
                        _ => panic!("Expected literal integer 32"),
                    }
                }
                _ => panic!("Expected binary expression for width default"),
            }

            // Body: \Rect and \Children
            assert_eq!(comp.body.len(), 2);
            match &comp.body[0] {
                ComponentBodyItem::Node(rect) => {
                    assert_eq!(rect.name.as_str(), "Rect");
                    assert_eq!(rect.ports.len(), 5);
                    assert_eq!(rect.ports[0].name.as_str(), "x");
                    assert_eq!(rect.ports[1].name.as_str(), "y");
                    assert_eq!(rect.ports[2].name.as_str(), "width");
                    assert_eq!(rect.ports[3].name.as_str(), "height");
                    assert_eq!(rect.ports[4].name.as_str(), "color");
                }
                _ => panic!("Expected Rect node"),
            }

            match &comp.body[1] {
                ComponentBodyItem::Children(children) => {
                    assert_eq!(children.ports.len(), 2);
                    assert_eq!(children.ports[0].name.as_str(), "x");
                    assert_eq!(children.ports[1].name.as_str(), "y");
                }
                _ => panic!("Expected Children directive"),
            }
        }
        _ => panic!("Expected component item"),
    }
}

#[test]
fn test_spec_flow_component() {
    let input = r#"
    \Component Flow(gap: Distance = 16px) {
      \Children(
        x: parent.left,
        y: prev ? prev.bottom + gap : parent.top
      )
    }
    "#;

    let doc = parse(input).expect("Failed to parse Flow component");
    assert_eq!(doc.items.len(), 1);

    match &doc.items[0] {
        Item::Component(comp) => {
            assert_eq!(comp.name.as_str(), "Flow");
            assert_eq!(comp.params.len(), 1);

            let param = &comp.params[0];
            assert_eq!(param.name.as_str(), "gap");
            assert_eq!(
                param.type_annotation.as_ref().map(|t| t.name.as_str()),
                Some("Distance")
            );
            match &param.default_edge {
                Some(Expr::Literal(Literal::Distance(n, DistanceUnit::Px, _))) => assert_eq!(*n, 16.0),
                _ => panic!("Expected literal 16px default edge"),
            }

            assert_eq!(comp.body.len(), 1);
            match &comp.body[0] {
                ComponentBodyItem::Children(children) => {
                    assert_eq!(children.ports.len(), 2);

                    // x: parent.left
                    assert_eq!(children.ports[0].name.as_str(), "x");
                    match &children.ports[0].expr {
                        Expr::MemberAccess(m) => {
                            match m.target.as_ref() {
                                Expr::Ident(id) => assert_eq!(id.as_str(), "parent"),
                                _ => panic!("Expected parent ident"),
                            }
                            assert_eq!(m.member.as_str(), "left");
                        }
                        _ => panic!("Expected member access parent.left"),
                    }

                    // y: prev ? prev.bottom + gap : parent.top
                    assert_eq!(children.ports[1].name.as_str(), "y");
                    match &children.ports[1].expr {
                        Expr::Ternary(tern) => {
                            match tern.condition.as_ref() {
                                Expr::Ident(id) => assert_eq!(id.as_str(), "prev"),
                                _ => panic!("Expected prev in condition"),
                            }
                            match tern.then_expr.as_ref() {
                                Expr::Binary(bin) => {
                                    assert_eq!(bin.op, BinaryOp::Add);
                                    match bin.left.as_ref() {
                                        Expr::MemberAccess(m) => {
                                            assert_eq!(m.member.as_str(), "bottom");
                                        }
                                        _ => panic!("Expected prev.bottom"),
                                    }
                                }
                                _ => panic!("Expected binary then expr"),
                            }
                            match tern.else_expr.as_ref() {
                                Expr::MemberAccess(m) => {
                                    assert_eq!(m.member.as_str(), "top");
                                }
                                _ => panic!("Expected parent.top"),
                            }
                        }
                        _ => panic!("Expected ternary expression"),
                    }
                }
                _ => panic!("Expected Children directive"),
            }
        }
        _ => panic!("Expected component"),
    }
}

#[test]
fn test_spec_applying_flow_with_raw_text() {
    let input = r#"
    \Flow(gap: 24) {
      \Header(size: 32) { Welcome to DAG-UI }
      \Paragraph { This layout is mathematically provable. }
    }
    "#;

    let doc = parse(input).expect("Failed to parse applying flow");
    assert_eq!(doc.items.len(), 1);

    match &doc.items[0] {
        Item::Node(flow) => {
            assert_eq!(flow.name.as_str(), "Flow");
            assert_eq!(flow.ports.len(), 1);
            assert_eq!(flow.ports[0].name.as_str(), "gap");

            let content = flow.content.as_ref().expect("Expected Flow to have content");
            assert_eq!(content.items.len(), 3);

            // Child 1: \Header(size: 32) { Welcome to DAG-UI }
            match &content.items[0] {
                ContentItem::Node(header) => {
                    assert_eq!(header.name.as_str(), "Header");
                    assert_eq!(header.ports.len(), 1);
                    assert_eq!(header.ports[0].name.as_str(), "size");
                    let header_content = header.content.as_ref().expect("Header content");
                    assert_eq!(header_content.items.len(), 1);
                    match &header_content.items[0] {
                        ContentItem::Text(text) => {
                            assert_eq!(text.text, "Welcome to DAG-UI");
                        }
                        _ => panic!("Expected raw text in Header"),
                    }
                }
                _ => panic!("Expected Header node"),
            }

            // Inter-element single newline normalized to space
            match &content.items[1] {
                ContentItem::Text(space) => {
                    assert_eq!(space.text, " ");
                }
                _ => panic!("Expected inter-element space chunk"),
            }

            // Child 2: \Paragraph { This layout is mathematically provable. }
            match &content.items[2] {
                ContentItem::Node(para) => {
                    assert_eq!(para.name.as_str(), "Paragraph");
                    assert_eq!(para.ports.len(), 0);
                    let para_content = para.content.as_ref().expect("Paragraph content");
                    assert_eq!(para_content.items.len(), 1);
                    match &para_content.items[0] {
                        ContentItem::Text(text) => {
                            assert_eq!(text.text, "This layout is mathematically provable.");
                        }
                        _ => panic!("Expected raw text in Paragraph"),
                    }
                }
                _ => panic!("Expected Paragraph node"),
            }
        }
        _ => panic!("Expected Node item"),
    }
}

#[test]
fn test_tex_escapes_and_whitespace_normalization() {
    let input = r#"
    \Text {
        Here is a backslash: \\
        and braces: \{ and \}
        with    multiple     spaces    and
        newlines.
    }
    "#;

    let doc = parse(input).expect("Failed to parse text with escapes");
    assert_eq!(doc.items.len(), 1);

    match &doc.items[0] {
        Item::Node(node) => {
            let slot = node.content.as_ref().unwrap();
            assert_eq!(slot.items.len(), 1);
            match &slot.items[0] {
                ContentItem::Text(chunk) => {
                    assert_eq!(
                        chunk.text,
                        "Here is a backslash: \\ and braces: { and } with multiple spaces and newlines."
                    );
                }
                _ => panic!("Expected text chunk"),
            }
        }
        _ => panic!("Expected node"),
    }
}

#[test]
fn test_inline_node_anchors_in_text() {
    let input = r#"
    \Paragraph {
      This is a complex sentence that will wrap across multiple lines.
      Right here \MarginNote(y: self.anchor.y) { This note tracks the word! } is where the note belongs.
    }
    "#;

    let doc = parse(input).expect("Failed to parse inline node in paragraph");
    assert_eq!(doc.items.len(), 1);

    match &doc.items[0] {
        Item::Node(para) => {
            let slot = para.content.as_ref().unwrap();
            assert_eq!(slot.items.len(), 3);

            // 1. Preceding text
            match &slot.items[0] {
                ContentItem::Text(chunk) => {
                    assert_eq!(
                        chunk.text,
                        "This is a complex sentence that will wrap across multiple lines. Right here "
                    );
                }
                _ => panic!("Expected preceding text"),
            }

            // 2. Inline MarginNote node
            match &slot.items[1] {
                ContentItem::Node(note) => {
                    assert_eq!(note.name.as_str(), "MarginNote");
                    assert_eq!(note.ports.len(), 1);
                    assert_eq!(note.ports[0].name.as_str(), "y");
                    // Expr is self.anchor.y
                    match &note.ports[0].expr {
                        Expr::MemberAccess(m1) => {
                            assert_eq!(m1.member.as_str(), "y");
                            match m1.target.as_ref() {
                                Expr::MemberAccess(m2) => {
                                    assert_eq!(m2.member.as_str(), "anchor");
                                    match m2.target.as_ref() {
                                        Expr::Ident(id) => assert_eq!(id.as_str(), "self"),
                                        _ => panic!("Expected self"),
                                    }
                                }
                                _ => panic!("Expected self.anchor"),
                            }
                        }
                        _ => panic!("Expected chained member access"),
                    }

                    // Content of note
                    let note_slot = note.content.as_ref().unwrap();
                    assert_eq!(note_slot.items.len(), 1);
                    match &note_slot.items[0] {
                        ContentItem::Text(t) => {
                            assert_eq!(t.text, "This note tracks the word!");
                        }
                        _ => panic!("Expected text inside note"),
                    }
                }
                _ => panic!("Expected inline node"),
            }

            // 3. Trailing text
            match &slot.items[2] {
                ContentItem::Text(chunk) => {
                    assert_eq!(chunk.text, " is where the note belongs.");
                }
                _ => panic!("Expected trailing text"),
            }
        }
        _ => panic!("Expected node"),
    }
}

#[test]
fn test_complex_algebraic_expressions() {
    let input = r#"
    \Rect(
      x: (parent.width / 2) - (self.width / 2),
      y: top + 10 * 2,
      z: parent.z - 1,
      visible: width > 100 && height > 50,
      color: #ffaa00
    )
    "#;

    let doc = parse(input).expect("Failed to parse algebraic expressions");
    match &doc.items[0] {
        Item::Node(rect) => {
            assert_eq!(rect.ports.len(), 5);

            // x: (parent.width / 2) - (self.width / 2)
            match &rect.ports[0].expr {
                Expr::Binary(bin) => {
                    assert_eq!(bin.op, BinaryOp::Sub);
                    match bin.left.as_ref() {
                        Expr::Paren(inner, _) => match inner.as_ref() {
                            Expr::Binary(b) => assert_eq!(b.op, BinaryOp::Div),
                            _ => panic!("Expected Div in left paren"),
                        },
                        _ => panic!("Expected Paren"),
                    }
                }
                _ => panic!("Expected Binary"),
            }

            // y: top + 10 * 2 (multiplication has higher precedence than addition)
            match &rect.ports[1].expr {
                Expr::Binary(bin) => {
                    assert_eq!(bin.op, BinaryOp::Add);
                    match bin.right.as_ref() {
                        Expr::Binary(mul) => assert_eq!(mul.op, BinaryOp::Mul),
                        _ => panic!("Expected Mul on right of Add"),
                    }
                }
                _ => panic!("Expected Binary Add"),
            }

            // z: parent.z - 1
            match &rect.ports[2].expr {
                Expr::Binary(bin) => {
                    assert_eq!(bin.op, BinaryOp::Sub);
                }
                _ => panic!("Expected Binary Sub"),
            }

            // visible: width > 100 && height > 50
            match &rect.ports[3].expr {
                Expr::Binary(bin) => {
                    assert_eq!(bin.op, BinaryOp::And);
                    match bin.left.as_ref() {
                        Expr::Binary(b) => assert_eq!(b.op, BinaryOp::Gt),
                        _ => panic!("Expected Gt"),
                    }
                }
                _ => panic!("Expected Binary And"),
            }

            // color: #ffaa00
            match &rect.ports[4].expr {
                Expr::Literal(Literal::Color(c, _)) => assert_eq!(c, "#ffaa00"),
                _ => panic!("Expected Color literal"),
            }
        }
        _ => panic!("Expected node"),
    }
}

#[test]
fn test_unclosed_content_brace_error() {
    let input = r#"\Paragraph { Unclosed text..."#;
    let err = parse(input).expect_err("Expected error for unclosed brace");
    match err {
        ParseError::UnclosedDelimiter { delimiter, .. } => {
            assert_eq!(delimiter, '}');
        }
        _ => panic!("Expected UnclosedDelimiter error, got {:?}", err),
    }
}

#[test]
fn test_unescaped_brace_in_text_error() {
    let input = r#"\Paragraph { hello { world } }"#;
    let err = parse(input).expect_err("Expected error for unescaped brace in text");
    match err {
        ParseError::Custom { message, .. } => {
            assert!(message.contains("Unescaped '{' in content text"));
        }
        _ => panic!("Expected Custom unescaped brace error, got {:?}", err),
    }
}

#[test]
fn test_full_document_with_components_and_nodes() {
    let input = r#"
    // Component definition
    \Component Flow(gap: Float = 16) {
      \Children(
        x: parent.left,
        y: prev ? prev.bottom + gap : parent.top
      )
    }

    /* Node invocation applying the flow */
    \Flow(gap: 24) {
      \Header(size: 32) { Welcome to DAG-UI }
      \Paragraph { This layout is mathematically provable. }
    }
    "#;

    let doc = parse(input).expect("Failed to parse combined document");
    assert_eq!(doc.items.len(), 2);

    match &doc.items[0] {
        Item::Component(c) => assert_eq!(c.name.as_str(), "Flow"),
        _ => panic!("Expected Component"),
    }

    match &doc.items[1] {
        Item::Node(n) => {
            assert_eq!(n.name.as_str(), "Flow");
            let slot = n.content.as_ref().unwrap();
            let node_count = slot
                .items
                .iter()
                .filter(|it| matches!(it, ContentItem::Node(_)))
                .count();
            assert_eq!(node_count, 2);
        }
        _ => panic!("Expected Node"),
    }
}

#[test]
fn test_string_literals_in_ports() {
    let input = r#"\Text(font: "Inter", size: 18, color: #333333) { Hello World }"#;
    let doc = parse(input).expect("Failed to parse Text primitive with string port");
    match &doc.items[0] {
        Item::Node(text_node) => {
            assert_eq!(text_node.name.as_str(), "Text");
            assert_eq!(text_node.ports.len(), 3);
            match &text_node.ports[0].expr {
                Expr::Literal(Literal::String(s, _)) => assert_eq!(s, "Inter"),
                _ => panic!("Expected string literal for font"),
            }
            match &text_node.ports[1].expr {
                Expr::Literal(Literal::Integer(n, _)) => assert_eq!(*n, 18),
                _ => panic!("Expected integer literal for size"),
            }
            match &text_node.ports[2].expr {
                Expr::Literal(Literal::Color(c, _)) => assert_eq!(c, "#333333"),
                _ => panic!("Expected color literal"),
            }
            let slot = text_node.content.as_ref().unwrap();
            match &slot.items[0] {
                ContentItem::Text(t) => assert_eq!(t.text, "Hello World"),
                _ => panic!("Expected text content"),
            }
        }
        _ => panic!("Expected node"),
    }
}

#[test]
fn test_formatted_parse_error_location() {
    let input = r#"
    \Component Test {
      invalid_syntax
    }
    "#;
    let err = parse(input).expect_err("Expected parse error for invalid syntax");
    let formatted = err.display_with_source(input).to_string();
    assert!(formatted.contains("Parse error at line 3, column"));
}

#[test]
fn test_parse_let_bindings() {
    let input = r#"
    \let global_gap = 24;

    \Component Card(padding: Float = 16) {
      \let inset: Float = padding * 2;
      \let mask = \Rect(width: 100, height: 50)
      \Rect(x: mask.right + inset)
    }
    "#;

    let doc = parse(input).expect("Failed to parse document with let bindings");
    assert_eq!(doc.items.len(), 2);

    // Item 0: Top-level let
    match &doc.items[0] {
        Item::Let(l) => {
            assert_eq!(l.name.as_str(), "global_gap");
            match &l.value {
                Some(LetValue::Expr(Expr::Literal(Literal::Integer(n, _)))) => assert_eq!(*n, 24),
                _ => panic!("Expected number literal for global_gap"),
            }
        }
        _ => panic!("Expected Item::Let"),
    }

    // Item 1: Component Card
    match &doc.items[1] {
        Item::Component(c) => {
            assert_eq!(c.name.as_str(), "Card");
            assert_eq!(c.body.len(), 3);
            match &c.body[0] {
                ComponentBodyItem::Let(l) => {
                    assert_eq!(l.name.as_str(), "inset");
                    assert_eq!(l.type_annotation.as_ref().unwrap().name.as_str(), "Float");
                }
                _ => panic!("Expected ComponentBodyItem::Let"),
            }
            match &c.body[1] {
                ComponentBodyItem::Let(l) => {
                    assert_eq!(l.name.as_str(), "mask");
                    match &l.value {
                        Some(LetValue::Node(n)) => assert_eq!(n.name.as_str(), "Rect"),
                        _ => panic!("Expected LetValue::Node for mask"),
                    }
                }
                _ => panic!("Expected ComponentBodyItem::Let for mask"),
            }
            match &c.body[2] {
                ComponentBodyItem::Node(n) => assert_eq!(n.name.as_str(), "Rect"),
                _ => panic!("Expected ComponentBodyItem::Node"),
            }
        }
        _ => panic!("Expected Item::Component"),
    }
}

#[test]
fn test_component_definition_rejects_plain_text() {
    let input = r#"
    \Component Card {
      some invalid plain text
      \Rect(width: 100)
    }
    "#;
    let err = parse(input).expect_err("Component definition should reject plain text");
    let err_str = err.to_string();
    assert!(
        err_str.contains("Expected") || err_str.contains("expected"),
        "Expected unexpected token error, got: {}",
        err_str
    );
}

#[test]
fn test_component_literal_treats_let_as_plain_text() {
    let input = r#"
    \Paragraph {
      let x = 10;
    }
    "#;
    let doc = parse(input).expect("Failed to parse component literal with text containing let");
    assert_eq!(doc.items.len(), 1);

    match &doc.items[0] {
        Item::Node(node) => {
            assert_eq!(node.name.as_str(), "Paragraph");
            let content = node.content.as_ref().expect("Expected content");
            assert_eq!(content.items.len(), 1);
            match &content.items[0] {
                ContentItem::Text(text) => {
                    assert_eq!(text.text, "let x = 10;");
                }
                _ => panic!("Expected ContentItem::Text"),
            }
        }
        _ => panic!("Expected Item::Node"),
    }
}

#[test]
fn test_component_literal_supports_mixed_text_and_nodes() {
    let input = r#"
    \Container {
      Leading text
      \Button(width: 80) { Click }
      Trailing text
    }
    "#;
    let doc = parse(input).expect("Failed to parse mixed content");
    assert_eq!(doc.items.len(), 1);

    match &doc.items[0] {
        Item::Node(container) => {
            assert_eq!(container.name.as_str(), "Container");
            let content = container.content.as_ref().expect("Expected content");
            assert_eq!(content.items.len(), 3);
            match &content.items[0] {
                ContentItem::Text(t) => assert_eq!(t.text.trim(), "Leading text"),
                _ => panic!("Expected Text"),
            }
            match &content.items[1] {
                ContentItem::Node(b) => assert_eq!(b.name.as_str(), "Button"),
                _ => panic!("Expected Button node"),
            }
            match &content.items[2] {
                ContentItem::Text(t) => assert_eq!(t.text.trim(), "Trailing text"),
                _ => panic!("Expected Text"),
            }
        }
        _ => panic!("Expected Container node"),
    }
}

#[test]
fn test_parse_env_declarations_and_uninitialized_tombstones() {
    let input = r#"
    \env theme = "dark";
    \let uninit_let;
    \env uninit_env;

    \Component Card(env padding: Float = 16, border: Float = 1) {
        \let private_state;
        \env local_env = #ffffff;
        \env hole_env;

        \Rect()
        \Children
    }
    "#;

    let doc = parse(input).expect("Failed to parse env declarations and tombstones");
    assert_eq!(doc.items.len(), 4);

    match &doc.items[0] {
        Item::Env(e) => {
            assert_eq!(e.name.as_str(), "theme");
            assert!(e.value.is_some());
        }
        _ => panic!("Expected Item::Env"),
    }

    match &doc.items[1] {
        Item::Let(l) => {
            assert_eq!(l.name.as_str(), "uninit_let");
            assert!(l.value.is_none());
        }
        _ => panic!("Expected Item::Let"),
    }

    match &doc.items[2] {
        Item::Env(e) => {
            assert_eq!(e.name.as_str(), "uninit_env");
            assert!(e.value.is_none());
        }
        _ => panic!("Expected Item::Env"),
    }

    match &doc.items[3] {
        Item::Component(c) => {
            assert_eq!(c.name.as_str(), "Card");
            assert!(c.params[0].is_env);
            assert_eq!(c.params[0].name.as_str(), "padding");
            assert!(!c.params[1].is_env);
            assert_eq!(c.params[1].name.as_str(), "border");

            match &c.body[0] {
                ComponentBodyItem::Let(l) => {
                    assert_eq!(l.name.as_str(), "private_state");
                    assert!(l.value.is_none());
                }
                _ => panic!("Expected uninit let"),
            }
            match &c.body[1] {
                ComponentBodyItem::Env(e) => {
                    assert_eq!(e.name.as_str(), "local_env");
                    assert!(e.value.is_some());
                }
                _ => panic!("Expected local env"),
            }
            match &c.body[2] {
                ComponentBodyItem::Env(e) => {
                    assert_eq!(e.name.as_str(), "hole_env");
                    assert!(e.value.is_none());
                }
                _ => panic!("Expected hole env"),
            }
            match &c.body[4] {
                ComponentBodyItem::Children(ch) => {
                    assert!(ch.ports.is_empty());
                }
                _ => panic!("Expected bare Children directive"),
            }
        }
        _ => panic!("Expected Item::Component"),
    }
}

#[test]
fn test_parse_env_member_access() {
    let input = r#"
    \Foo(color: env.color) {
        \Children(
            bg: env.card_bg
        )
    }

    \let is_dark = env.theme == "dark" ? true : false;
    "#;

    let doc = parse(input).expect("Failed to parse env member access");
    assert_eq!(doc.items.len(), 2);

    match &doc.items[0] {
        Item::Node(elem) => {
            assert_eq!(elem.name.as_str(), "Foo");
            assert_eq!(elem.ports.len(), 1);
            assert_eq!(elem.ports[0].name.as_str(), "color");
            match &elem.ports[0].expr {
                Expr::MemberAccess(m) => {
                    match m.target.as_ref() {
                        Expr::Ident(id) => assert_eq!(id.as_str(), "env"),
                        _ => panic!("Expected target to be ident 'env'"),
                    }
                    assert_eq!(m.member.as_str(), "color");
                }
                _ => panic!("Expected Expr::MemberAccess"),
            }
        }
        _ => panic!("Expected Item::Node"),
    }

    match &doc.items[1] {
        Item::Let(l) => {
            assert_eq!(l.name.as_str(), "is_dark");
            match &l.value {
                Some(LetValue::Expr(Expr::Ternary(tern))) => {
                    match tern.condition.as_ref() {
                        Expr::Binary(bin) => {
                            match bin.left.as_ref() {
                                Expr::MemberAccess(m) => {
                                    match m.target.as_ref() {
                                        Expr::Ident(id) => assert_eq!(id.as_str(), "env"),
                                        _ => panic!("Expected target 'env'"),
                                    }
                                    assert_eq!(m.member.as_str(), "theme");
                                }
                                _ => panic!("Expected member access"),
                            }
                        }
                        _ => panic!("Expected binary condition"),
                    }
                }
                _ => panic!("Expected ternary expr"),
            }
        }
        _ => panic!("Expected Item::Let"),
    }
}

#[test]
fn test_parse_alias_bindings() {
    let input = r#"
    \Component Card(width: Distance = 100px, height: Distance = 50px) {
        \alias right = x + width;
        \alias bottom = y + height;
        \alias center_x: Distance = (x + right) / 2;
        \Rect(x: x, y: y, width: width, height: height)
    }
    "#;

    let doc = parse(input).expect("Failed to parse alias bindings");
    assert_eq!(doc.items.len(), 1);

    match &doc.items[0] {
        Item::Component(c) => {
            assert_eq!(c.name.as_str(), "Card");
            assert_eq!(c.body.len(), 4);

            match &c.body[0] {
                ComponentBodyItem::Alias(a) => {
                    assert_eq!(a.name.as_str(), "right");
                    assert!(a.type_annotation.is_none());
                    match &a.value {
                        Some(Expr::Binary(b)) => {
                            assert_eq!(b.op, BinaryOp::Add);
                            match (b.left.as_ref(), b.right.as_ref()) {
                                (Expr::Ident(l), Expr::Ident(r)) => {
                                    assert_eq!(l.as_str(), "x");
                                    assert_eq!(r.as_str(), "width");
                                }
                                _ => panic!("Expected x + width"),
                            }
                        }
                        _ => panic!("Expected binary expr"),
                    }
                }
                _ => panic!("Expected ComponentBodyItem::Alias for right"),
            }

            match &c.body[1] {
                ComponentBodyItem::Alias(a) => {
                    assert_eq!(a.name.as_str(), "bottom");
                    assert!(a.type_annotation.is_none());
                    match &a.value {
                        Some(Expr::Binary(b)) => {
                            assert_eq!(b.op, BinaryOp::Add);
                            match (b.left.as_ref(), b.right.as_ref()) {
                                (Expr::Ident(l), Expr::Ident(r)) => {
                                    assert_eq!(l.as_str(), "y");
                                    assert_eq!(r.as_str(), "height");
                                }
                                _ => panic!("Expected y + height"),
                            }
                        }
                        _ => panic!("Expected binary expr"),
                    }
                }
                _ => panic!("Expected ComponentBodyItem::Alias for bottom"),
            }

            match &c.body[2] {
                ComponentBodyItem::Alias(a) => {
                    assert_eq!(a.name.as_str(), "center_x");
                    assert_eq!(a.type_annotation.as_ref().unwrap().name.as_str(), "Distance");
                    match &a.value {
                        Some(Expr::Binary(b)) => {
                            assert_eq!(b.op, BinaryOp::Div);
                        }
                        _ => panic!("Expected binary div expr"),
                    }
                }
                _ => panic!("Expected ComponentBodyItem::Alias for center_x"),
            }

            match &c.body[3] {
                ComponentBodyItem::Node(n) => assert_eq!(n.name.as_str(), "Rect"),
                _ => panic!("Expected ComponentBodyItem::Node"),
            }
        }
        _ => panic!("Expected Item::Component"),
    }
}

#[test]
fn test_parse_structured_component_keys() {
    let source = r#"
    \Cell(row, col; width: 80, height: 32, color: #ffffff)
    \Button("submit_btn"; width: 120, height: 40)
    \Item(r, c;)
    \Empty(; width: 100)
    \Plain(x: 10, y: 20)
    "#;

    let doc = parse(source).expect("Failed to parse elements with structured keys");
    assert_eq!(doc.items.len(), 5);

    // 1. \Cell(row, col; width: 80, height: 32, color: #ffffff)
    match &doc.items[0] {
        Item::Node(node) => {
            assert_eq!(node.name.as_str(), "Cell");
            let key = node.key.as_ref().expect("Expected ComponentKey on Cell");
            assert_eq!(key.parts.len(), 2);
            match &key.parts[0] {
                Expr::Ident(id) => assert_eq!(id.as_str(), "row"),
                _ => panic!("Expected Expr::Ident for row"),
            }
            match &key.parts[1] {
                Expr::Ident(id) => assert_eq!(id.as_str(), "col"),
                _ => panic!("Expected Expr::Ident for col"),
            }
            assert_eq!(node.ports.len(), 3);
            assert_eq!(node.ports[0].name.as_str(), "width");
            assert_eq!(node.ports[1].name.as_str(), "height");
            assert_eq!(node.ports[2].name.as_str(), "color");
        }
        _ => panic!("Expected Item::Node"),
    }

    // 2. \Button("submit_btn"; width: 120, height: 40)
    match &doc.items[1] {
        Item::Node(node) => {
            assert_eq!(node.name.as_str(), "Button");
            let key = node.key.as_ref().expect("Expected ComponentKey on Button");
            assert_eq!(key.parts.len(), 1);
            match &key.parts[0] {
                Expr::Literal(Literal::String(s, _)) => assert_eq!(s, "submit_btn"),
                _ => panic!("Expected Expr::Literal string for submit_btn"),
            }
            assert_eq!(node.ports.len(), 2);
        }
        _ => panic!("Expected Item::Node"),
    }

    // 3. \Item(r, c;)
    match &doc.items[2] {
        Item::Node(node) => {
            assert_eq!(node.name.as_str(), "Item");
            let key = node.key.as_ref().expect("Expected ComponentKey on Item");
            assert_eq!(key.parts.len(), 2);
            assert_eq!(node.ports.len(), 0);
        }
        _ => panic!("Expected Item::Node"),
    }

    // 4. \Empty(; width: 100)
    match &doc.items[3] {
        Item::Node(node) => {
            assert_eq!(node.name.as_str(), "Empty");
            assert!(node.key.is_none());
            assert_eq!(node.ports.len(), 1);
            assert_eq!(node.ports[0].name.as_str(), "width");
        }
        _ => panic!("Expected Item::Node"),
    }

    // 5. \Plain(x: 10, y: 20)
    match &doc.items[4] {
        Item::Node(node) => {
            assert_eq!(node.name.as_str(), "Plain");
            assert!(node.key.is_none());
            assert_eq!(node.ports.len(), 2);
        }
        _ => panic!("Expected Item::Node"),
    }
}

#[test]
fn test_parse_port_shorthand_property_names() {
    let source = r#"
    \Cell(row, column; highlighted)
    \Dialog(modal, title: "Login")
    "#;

    let doc = parse(source).expect("Failed to parse shorthand property names");
    assert_eq!(doc.items.len(), 2);

    match &doc.items[0] {
        Item::Node(node) => {
            assert_eq!(node.name.as_str(), "Cell");
            assert_eq!(node.key.as_ref().unwrap().parts.len(), 2);
            assert_eq!(node.ports.len(), 1);
            assert_eq!(node.ports[0].name.as_str(), "highlighted");
            match &node.ports[0].expr {
                Expr::Ident(id) => assert_eq!(id.as_str(), "highlighted"),
                _ => panic!("Expected Expr::Ident for highlighted shorthand"),
            }
        }
        _ => panic!("Expected Item::Node"),
    }

    match &doc.items[1] {
        Item::Node(node) => {
            assert_eq!(node.name.as_str(), "Dialog");
            assert!(node.key.is_none());
            assert_eq!(node.ports.len(), 2);
            assert_eq!(node.ports[0].name.as_str(), "modal");
            match &node.ports[0].expr {
                Expr::Ident(id) => assert_eq!(id.as_str(), "modal"),
                _ => panic!("Expected Expr::Ident for modal shorthand"),
            }
            assert_eq!(node.ports[1].name.as_str(), "title");
        }
        _ => panic!("Expected Item::Node"),
    }
}

#[test]
fn test_parse_state_bindings_in_component_and_toplevel() {
    let source = r#"
    \state global_count: Integer = 42;

    \Component Counter(initial: Integer = 0) {
        \state count: Integer = initial;
        \state is_open: Boolean;
        \state label: String = "Active";
        \state user_name: String;
        \state bio: String = "Loading " + initial;

        \Rect(width: 100, height: 40)
    }
    "#;

    let doc = parse(source).expect("Failed to parse state declarations");
    assert_eq!(doc.items.len(), 2);

    // 1. Top-level state binding
    match &doc.items[0] {
        Item::State(s) => {
            assert_eq!(s.name.as_str(), "global_count");
            assert_eq!(s.type_annotation.as_ref().unwrap().name.as_str(), "Integer");
            match &s.default {
                Some(Expr::Literal(Literal::Integer(n, _))) => assert_eq!(*n, 42),
                _ => panic!("Expected Expr::Literal integer for global_count"),
            }
        }
        _ => panic!("Expected Item::State"),
    }

    // 2. Component state bindings
    match &doc.items[1] {
        Item::Component(c) => {
            assert_eq!(c.name.as_str(), "Counter");
            assert_eq!(c.body.len(), 6);

            // state count: Integer = initial;
            match &c.body[0] {
                ComponentBodyItem::State(s) => {
                    assert_eq!(s.name.as_str(), "count");
                    assert_eq!(s.type_annotation.as_ref().unwrap().name.as_str(), "Integer");
                    match &s.default {
                        Some(Expr::Ident(id)) => assert_eq!(id.as_str(), "initial"),
                        _ => panic!("Expected Expr::Ident for initial"),
                    }
                }
                _ => panic!("Expected ComponentBodyItem::State for count"),
            }

            // state is_open: Boolean;
            match &c.body[1] {
                ComponentBodyItem::State(s) => {
                    assert_eq!(s.name.as_str(), "is_open");
                    assert_eq!(s.type_annotation.as_ref().unwrap().name.as_str(), "Boolean");
                    assert!(s.default.is_none());
                }
                _ => panic!("Expected ComponentBodyItem::State for is_open"),
            }

            // state label: String = "Active";
            match &c.body[2] {
                ComponentBodyItem::State(s) => {
                    assert_eq!(s.name.as_str(), "label");
                    assert_eq!(s.type_annotation.as_ref().unwrap().name.as_str(), "String");
                    match &s.default {
                        Some(Expr::Literal(Literal::String(str_val, _))) => assert_eq!(str_val, "Active"),
                        _ => panic!("Expected Expr::Literal string for Active"),
                    }
                }
                _ => panic!("Expected ComponentBodyItem::State for label"),
            }

            // state user_name: String;
            match &c.body[3] {
                ComponentBodyItem::State(s) => {
                    assert_eq!(s.name.as_str(), "user_name");
                    assert_eq!(s.type_annotation.as_ref().unwrap().name.as_str(), "String");
                    assert!(s.default.is_none());
                }
                _ => panic!("Expected ComponentBodyItem::State for user_name"),
            }

            // state bio: String = "Loading " + initial;
            match &c.body[4] {
                ComponentBodyItem::State(s) => {
                    assert_eq!(s.name.as_str(), "bio");
                    assert_eq!(s.type_annotation.as_ref().unwrap().name.as_str(), "String");
                    match &s.default {
                        Some(Expr::Binary(b)) => assert_eq!(b.op, BinaryOp::Add),
                        _ => panic!("Expected Expr::Binary for bio default"),
                    }
                }
                _ => panic!("Expected ComponentBodyItem::State for bio"),
            }

            // \Rect(width: 100, height: 40)
            match &c.body[5] {
                ComponentBodyItem::Node(n) => assert_eq!(n.name.as_str(), "Rect"),
                _ => panic!("Expected ComponentBodyItem::Node"),
            }
        }
        _ => panic!("Expected Item::Component"),
    }
}

#[test]
fn test_parse_use_declarations() {
    let input = r#"
    \use /components/Button;
    \use /components/Card as PrimaryCard;
    \use design-system:Table as DataTable;
    \use std:layout/VStack
    "#;

    let doc = parse(input).expect("Failed to parse use declarations");
    assert_eq!(doc.items.len(), 4);

    match &doc.items[0] {
        Item::Use(u) => {
            assert_eq!(u.path_str(), "/components/Button");
            assert_eq!(u.module_path.stem(), "Button");
            assert!(u.alias.is_none());
        }
        _ => panic!("Expected Item::Use"),
    }

    match &doc.items[1] {
        Item::Use(u) => {
            assert_eq!(u.path_str(), "/components/Card");
            assert_eq!(u.alias.as_ref().unwrap().as_str(), "PrimaryCard");
        }
        _ => panic!("Expected Item::Use"),
    }

    match &doc.items[2] {
        Item::Use(u) => {
            assert_eq!(u.path_str(), "design-system:Table");
            assert_eq!(u.alias.as_ref().unwrap().as_str(), "DataTable");
        }
        _ => panic!("Expected Item::Use"),
    }

    match &doc.items[3] {
        Item::Use(u) => {
            assert_eq!(u.path_str(), "std:layout/VStack");
            assert!(u.alias.is_none());
        }
        _ => panic!("Expected Item::Use"),
    }
}

#[test]
fn test_parse_use_mixed_with_components_and_nodes() {
    let input = r#"
    \use /Button as ActionButton;

    \Component App {
        \state active: Boolean = true;
        \ActionButton { "Click" }
    }

    \App
    "#;

    let doc = parse(input).expect("Failed to parse mixed use document");
    assert_eq!(doc.items.len(), 3);

    match &doc.items[0] {
        Item::Use(u) => {
            assert_eq!(u.path_str(), "/Button");
            assert_eq!(u.alias.as_ref().unwrap().as_str(), "ActionButton");
        }
        _ => panic!("Expected Item::Use"),
    }

    match &doc.items[1] {
        Item::Component(c) => {
            assert_eq!(c.name.as_str(), "App");
        }
        _ => panic!("Expected Item::Component"),
    }

    match &doc.items[2] {
        Item::Node(n) => {
            assert_eq!(n.name.as_str(), "App");
        }
        _ => panic!("Expected Item::Node"),
    }
}

#[test]
fn test_parse_use_error_handling() {
    assert!(parse(r#"\use 123;"#).is_err());
    assert!(parse(r#"\use /Button as 456;"#).is_err());

    // Quoted strings, relative paths, .dt extensions, and slash-after-colon are all rejected
    assert!(parse(r#"\use "./Button.dt";"#).is_err());
    assert!(parse(r#"\use ./Button;"#).is_err());
    assert!(parse(r#"\use ../Button;"#).is_err());
    assert!(parse(r#"\use /Button.dt;"#).is_err());
    assert!(parse(r#"\use std:/layout/VStack;"#).is_err());
    assert!(parse(r#"\use std:layout/;"#).is_err());

    let input_missing_semi = r#"\use /Button as Btn"#;
    // Optional semicolon handling accepts this
    assert!(parse(input_missing_semi).is_ok());
}

#[test]
fn test_parse_visibility_modifiers() {
    use directedtype::ast::Visibility;

    let input = r#"
    \export \Component PublicComp(x: Distance = 0) {}
    \Component InternalComp(x: Distance = 0) {}
    \private \Component PrivateComp(x: Distance = 0) {}
    \export \Enum PublicEnum { A, B }
    \private \let secret = 10px;
    \export \env accent = #2563eb;
    \private \state count: Integer = 0;
    "#;
    let doc = parse(input).expect("Failed to parse visibility modifiers");
    assert_eq!(doc.items.len(), 7);
    match &doc.items[0] {
        Item::Component(c) => assert_eq!(c.visibility, Visibility::Export),
        _ => panic!("Expected Component"),
    }
    match &doc.items[1] {
        Item::Component(c) => assert_eq!(c.visibility, Visibility::Internal),
        _ => panic!("Expected Component"),
    }
    match &doc.items[2] {
        Item::Component(c) => assert_eq!(c.visibility, Visibility::Private),
        _ => panic!("Expected Component"),
    }
    match &doc.items[3] {
        Item::Enum(e) => assert_eq!(e.visibility, Visibility::Export),
        _ => panic!("Expected Enum"),
    }
    match &doc.items[4] {
        Item::Let(l) => assert_eq!(l.visibility, Visibility::Private),
        _ => panic!("Expected Let"),
    }
    match &doc.items[5] {
        Item::Env(e) => assert_eq!(e.visibility, Visibility::Export),
        _ => panic!("Expected Env"),
    }
    match &doc.items[6] {
        Item::State(s) => assert_eq!(s.visibility, Visibility::Private),
        _ => panic!("Expected State"),
    }

    // Invalid visibility targets
    assert!(parse(r#"\export \use std:layout/VStack"#).is_err());
    assert!(parse(r#"\private \Rect(x: 0, y: 0, width: 10px, height: 10px, color: #000)"#).is_err());
    assert!(parse(r#"\Component Foo() { \private \let x = 1px; }"#).is_err());
}

#[test]
fn test_inline_elements_whitespace_preserved() {
    let input = r#"\Text { \Link(url: "https://a.com"){A} \Link(url: "https://b.com"){B} }"#;
    let doc = parse(input).expect("Failed to parse adjacent inline links with space");
    match &doc.items[0] {
        Item::Node(text_node) => {
            let slot = text_node.content.as_ref().expect("Expected content slot");
            assert_eq!(slot.items.len(), 3);
            match &slot.items[0] {
                ContentItem::Node(link_a) => {
                    assert_eq!(link_a.name.as_str(), "Link");
                }
                _ => panic!("Expected Node for Link A"),
            }
            match &slot.items[1] {
                ContentItem::Text(space_chunk) => {
                    assert_eq!(space_chunk.text, " ");
                }
                _ => panic!("Expected Text chunk with single space between links"),
            }
            match &slot.items[2] {
                ContentItem::Node(link_b) => {
                    assert_eq!(link_b.name.as_str(), "Link");
                }
                _ => panic!("Expected Node for Link B"),
            }
        }
        _ => panic!("Expected Text node"),
    }
}

#[test]
fn test_inline_elements_multiple_spaces_collapsed() {
    let input = r#"\Text { \Link(url: "https://a.com"){A}      \Link(url: "https://b.com"){B} }"#;
    let doc = parse(input).expect("Failed to parse links with multiple spaces");
    match &doc.items[0] {
        Item::Node(text_node) => {
            let slot = text_node.content.as_ref().expect("Expected content slot");
            assert_eq!(slot.items.len(), 3);
            match &slot.items[1] {
                ContentItem::Text(space_chunk) => {
                    assert_eq!(space_chunk.text, " ");
                }
                _ => panic!("Expected single collapsed space"),
            }
        }
        _ => panic!("Expected Text node"),
    }
}

#[test]
fn test_inline_elements_no_space_when_tight() {
    let input = r#"\Text { \Link(url: "https://a.com"){A}\Link(url: "https://b.com"){B} }"#;
    let doc = parse(input).expect("Failed to parse tightly adjacent links");
    match &doc.items[0] {
        Item::Node(text_node) => {
            let slot = text_node.content.as_ref().expect("Expected content slot");
            assert_eq!(slot.items.len(), 2);
            match &slot.items[0] {
                ContentItem::Node(link_a) => assert_eq!(link_a.name.as_str(), "Link"),
                _ => panic!("Expected Link A"),
            }
            match &slot.items[1] {
                ContentItem::Node(link_b) => assert_eq!(link_b.name.as_str(), "Link"),
                _ => panic!("Expected Link B"),
            }
        }
        _ => panic!("Expected Text node"),
    }
}

#[test]
fn test_inline_elements_interleaved_with_text() {
    let input = r#"\Text { Visit \Link(url: "https://a.com"){A} \Link(url: "https://b.com"){B} today }"#;
    let doc = parse(input).expect("Failed to parse mixed text and inline links");
    match &doc.items[0] {
        Item::Node(text_node) => {
            let slot = text_node.content.as_ref().expect("Expected content slot");
            assert_eq!(slot.items.len(), 5);
            match &slot.items[0] {
                ContentItem::Text(t) => assert_eq!(t.text, "Visit "),
                _ => panic!("Expected leading text"),
            }
            match &slot.items[1] {
                ContentItem::Node(n) => assert_eq!(n.name.as_str(), "Link"),
                _ => panic!("Expected Link A"),
            }
            match &slot.items[2] {
                ContentItem::Text(t) => assert_eq!(t.text, " "),
                _ => panic!("Expected separating space"),
            }
            match &slot.items[3] {
                ContentItem::Node(n) => assert_eq!(n.name.as_str(), "Link"),
                _ => panic!("Expected Link B"),
            }
            match &slot.items[4] {
                ContentItem::Text(t) => assert_eq!(t.text, " today"),
                _ => panic!("Expected trailing text"),
            }
        }
        _ => panic!("Expected Text node"),
    }
}

#[test]
fn test_bare_keywords_rejected_in_component_body() {
    let cases = [
        ("\\Component Foo { let x = 10; }", "let"),
        ("\\Component Foo { alias y = 10; }", "alias"),
        ("\\Component Foo { state z: Integer = 10; }", "state"),
        ("\\Component Foo { env e = 10; }", "env"),
    ];

    for (src, kw) in cases {
        let err = parse(src).expect_err(&format!("Expected bare '{kw}' to be rejected in component body"));
        let err_str = err.to_string();
        assert!(
            err_str.contains("Expected") || err_str.contains("expected"),
            "Error for bare '{kw}' should mention expected token, got: {err_str}"
        );
    }
}

#[test]
fn test_bare_keywords_rejected_at_document_root() {
    let cases = [
        ("let x = 10;", "let"),
        ("state z: Integer = 10;", "state"),
        ("env e = 10;", "env"),
    ];

    for (src, kw) in cases {
        let err = parse(src).expect_err(&format!("Expected bare '{kw}' to be rejected at document root"));
        let err_str = err.to_string();
        assert!(
            err_str.contains("Expected") || err_str.contains("expected"),
            "Error for bare '{kw}' should mention expected token, got: {err_str}"
        );
    }
}

#[test]
fn test_backslash_keywords_accepted() {
    let src = r#"
    \let doc_val = 100;
    \env doc_theme = "light";
    \state doc_state: Integer = 1;

    \Component MyComp(env param_env: String, normal_param: Float) {
        \let local_val = 200;
        \state local_state: Integer = 2;
        \env local_env = "dark";
        \alias local_alias = local_val + 50;

        \Rect(width: local_alias)
    }
    "#;

    let doc = parse(src).expect("Document with backslash keywords should parse successfully");
    assert_eq!(doc.items.len(), 4);
    match &doc.items[3] {
        Item::Component(comp) => {
            assert_eq!(comp.body.len(), 5);
            assert!(matches!(comp.body[0], ComponentBodyItem::Let(_)));
            assert!(matches!(comp.body[1], ComponentBodyItem::State(_)));
            assert!(matches!(comp.body[2], ComponentBodyItem::Env(_)));
            assert!(matches!(comp.body[3], ComponentBodyItem::Alias(_)));
            assert!(matches!(comp.body[4], ComponentBodyItem::Node(_)));
        }
        _ => panic!("Expected component"),
    }
}

#[test]
fn test_parse_named_use_declaration() {
    let input = r#"
    \use { card_dark, button_primary as btn } from /theme/default;
    \use { Header, Footer as PageFooter, } from std:layout/Page;
    "#;

    let doc = parse(input).expect("Failed to parse named use declarations");
    assert_eq!(doc.items.len(), 2);

    match &doc.items[0] {
        Item::Use(u) => {
            assert_eq!(u.path_str(), "/theme/default");
            assert!(u.is_named());
            assert_eq!(u.items.len(), 2);
            assert_eq!(u.items[0].name.as_str(), "card_dark");
            assert!(u.items[0].alias.is_none());
            assert_eq!(u.items[0].bound_name(), "card_dark");
            assert_eq!(u.items[1].name.as_str(), "button_primary");
            assert_eq!(u.items[1].alias.as_ref().unwrap().as_str(), "btn");
            assert_eq!(u.items[1].bound_name(), "btn");
        }
        _ => panic!("Expected Item::Use"),
    }

    match &doc.items[1] {
        Item::Use(u) => {
            assert_eq!(u.path_str(), "std:layout/Page");
            assert!(u.is_named());
            assert_eq!(u.items.len(), 2);
            assert_eq!(u.items[0].name.as_str(), "Header");
            assert!(u.items[0].alias.is_none());
            assert_eq!(u.items[0].bound_name(), "Header");
            assert_eq!(u.items[1].name.as_str(), "Footer");
            assert_eq!(u.items[1].alias.as_ref().unwrap().as_str(), "PageFooter");
            assert_eq!(u.items[1].bound_name(), "PageFooter");
        }
        _ => panic!("Expected Item::Use"),
    }
}

#[test]
fn test_parse_named_use_errors() {
    // Empty braces
    let err1 = parse(r#"\use {} from /path;"#).expect_err("Empty braces should fail");
    assert!(err1.to_string().contains("at least one imported symbol"));

    // Missing 'from'
    let err2 = parse(r#"\use { foo } /path;"#).expect_err("Missing from should fail");
    assert!(err2.to_string().contains("'from' keyword"));

    // Bare unanchored path (missing leading '/' or 'pkg:')
    let err3 = parse(r#"\use { foo } from path;"#).expect_err("Unanchored path should fail");
    assert!(err3.to_string().contains("package name"));
}

#[test]
fn test_strict_type_and_value_syntax_rules() {
    // 1. Untyped component parameters are rejected
    assert!(parse(r#"\Component Foo(x) {}"#).is_err());
    assert!(parse(r#"\Component Foo(x = 10px) {}"#).is_err());
    // 2. Colon for default value on component parameter is rejected
    assert!(parse(r#"\Component Foo(x: Distance: 10px) {}"#).is_err());
    // 3. \env (with backslash) in component parameter list is rejected
    assert!(parse(r#"\Component Foo(\env font: Font) {}"#).is_err());
    // 4. Untyped \state is rejected
    assert!(parse(r#"\state count = 0;"#).is_err());
    assert!(parse(r#"\state count;"#).is_err());
    // 5. Colon for default value on \state is rejected
    assert!(parse(r#"\state count: Integer: 0;"#).is_err());
    // 6. Colon for value on \let, \env, \alias without type is rejected
    assert!(parse(r#"\let x: 10px;"#).is_err());
    assert!(parse(r#"\env x: 10px;"#).is_err());
    assert!(parse(r#"\Component Foo(x: Distance = 0) { \alias right: x + 10px; }"#).is_err());
    // 7. Colon for value on \let, \env, \alias with type is rejected
    assert!(parse(r#"\let x: Distance: 10px;"#).is_err());
    assert!(parse(r#"\env x: Distance: 10px;"#).is_err());
    assert!(parse(r#"\Component Foo(x: Distance = 0) { \alias right: Distance: x + 10px; }"#).is_err());
}

#[test]
fn test_stage1_paragraph_breaks_and_whitespace_normalization() {
    let input = r#"\VStack {

        First paragraph with   multiple   spaces
        and a wrapped line.

        Second paragraph after a blank line.
   	 
        Third paragraph after whitespace-only blank line,


        and fourth after multiple blank lines.

    }"#;

    let doc = parse(input).expect("Failed to parse paragraphs");
    match &doc.items[0] {
        Item::Node(vstack) => {
            let slot = vstack.content.as_ref().expect("Expected content slot");
            assert_eq!(slot.items.len(), 7);
            match &slot.items[0] {
                ContentItem::Text(t) => {
                    assert_eq!(
                        t.text,
                        "First paragraph with multiple spaces and a wrapped line."
                    );
                }
                other => panic!("Expected Text[0], got {other:?}"),
            }
            assert!(matches!(slot.items[1], ContentItem::ParagraphBreak(_)));
            match &slot.items[2] {
                ContentItem::Text(t) => {
                    assert_eq!(t.text, "Second paragraph after a blank line.");
                }
                other => panic!("Expected Text[2], got {other:?}"),
            }
            assert!(matches!(slot.items[3], ContentItem::ParagraphBreak(_)));
            match &slot.items[4] {
                ContentItem::Text(t) => {
                    assert_eq!(
                        t.text,
                        "Third paragraph after whitespace-only blank line,"
                    );
                }
                other => panic!("Expected Text[4], got {other:?}"),
            }
            assert!(matches!(slot.items[5], ContentItem::ParagraphBreak(_)));
            match &slot.items[6] {
                ContentItem::Text(t) => {
                    assert_eq!(t.text, "and fourth after multiple blank lines.");
                }
                other => panic!("Expected Text[6], got {other:?}"),
            }
        }
        _ => panic!("Expected VStack node"),
    }
}

#[test]
fn test_stage1_single_newline_between_adjacent_inline_tags() {
    let input = r#"\Text {
        \Link(url: "https://a.com"){A}
        \Link(url: "https://b.com"){B}

        \Link(url: "https://c.com"){C}
    }"#;

    let doc = parse(input).expect("Failed to parse newline-separated inline tags");
    match &doc.items[0] {
        Item::Node(node) => {
            let slot = node.content.as_ref().expect("Expected content slot");
            assert_eq!(slot.items.len(), 5);
            assert!(matches!(&slot.items[0], ContentItem::Node(n) if n.name.as_str() == "Link"));
            match &slot.items[1] {
                ContentItem::Text(t) => assert_eq!(t.text, " "),
                other => panic!("Expected single space Text between Link A and Link B, got {other:?}"),
            }
            assert!(matches!(&slot.items[2], ContentItem::Node(n) if n.name.as_str() == "Link"));
            assert!(matches!(&slot.items[3], ContentItem::ParagraphBreak(_)));
            assert!(matches!(&slot.items[4], ContentItem::Node(n) if n.name.as_str() == "Link"));
        }
        _ => panic!("Expected Text node"),
    }
}

#[test]
fn test_stage1_comments_in_content_slots() {
    // 1. Line-joining with `//` (no space before `//`) vs space before `//` vs blank line after `//`
    let input = r#"\Text {
        Joined// comment eats newline and next-line indent
        Word
        Spaced // comment preserves space before it
        Next
        \Link(url: "https://a.com"){A}// tight join between tags across lines
        \Link(url: "https://b.com"){B}
        ParaOne// comment followed by blank line still breaks paragraph

        ParaTwo /* inline block comment */ Unified
    }"#;

    let doc = parse(input).expect("Failed to parse comments in content slot");
    match &doc.items[0] {
        Item::Node(node) => {
            let slot = node.content.as_ref().expect("Expected content slot");
            assert_eq!(slot.items.len(), 6);
            match &slot.items[0] {
                ContentItem::Text(t) => {
                    assert_eq!(t.text, "JoinedWord Spaced Next ");
                }
                other => panic!("Expected Text[0], got {other:?}"),
            }
            assert!(matches!(&slot.items[1], ContentItem::Node(n) if n.name.as_str() == "Link"));
            assert!(matches!(&slot.items[2], ContentItem::Node(n) if n.name.as_str() == "Link"));
            match &slot.items[3] {
                ContentItem::Text(t) => {
                    assert_eq!(t.text, " ParaOne");
                }
                other => panic!("Expected Text[3], got {other:?}"),
            }
            assert!(matches!(&slot.items[4], ContentItem::ParagraphBreak(_)));
            match &slot.items[5] {
                ContentItem::Text(t) => {
                    assert_eq!(t.text, "ParaTwo Unified");
                }
                other => panic!("Expected Text[5], got {other:?}"),
            }
        }
        _ => panic!("Expected Text node"),
    }
}

#[test]
fn test_stage1_non_visual_directives_transparent_to_boundary_trimming() {
    let input = r#"\VStack {
        \let x = 10;
        \alias y = x + 5;

        Hello World

        \assert(x > 0);
    }"#;

    let doc = parse(input).expect("Failed to parse content slot with directives");
    match &doc.items[0] {
        Item::Node(node) => {
            let slot = node.content.as_ref().expect("Expected content slot");
            // Should have: Let(x), Alias(y), Text("Hello World"), Assert
            // No leading/trailing ParagraphBreak or leading/trailing space around "Hello World"!
            assert_eq!(slot.items.len(), 4);
            assert!(matches!(slot.items[0], ContentItem::Let(_)));
            assert!(matches!(slot.items[1], ContentItem::Alias(_)));
            match &slot.items[2] {
                ContentItem::Text(t) => assert_eq!(t.text, "Hello World"),
                other => panic!("Expected trimmed 'Hello World', got {other:?}"),
            }
            assert!(matches!(slot.items[3], ContentItem::Assert(_)));
        }
        _ => panic!("Expected VStack node"),
    }
}

#[test]
fn test_stage1_escapes_and_non_breaking_space() {
    let input = r#"\Text {   \ Leading and trailing escaped space, Fig.~1 costs \~5\    }"#;

    let doc = parse(input).expect("Failed to parse escaped spaces and tilde");
    match &doc.items[0] {
        Item::Node(node) => {
            let slot = node.content.as_ref().expect("Expected content slot");
            assert_eq!(slot.items.len(), 1);
            match &slot.items[0] {
                ContentItem::Text(t) => {
                    assert_eq!(
                        t.text,
                        " Leading and trailing escaped space, Fig.\u{00A0}1 costs ~5 "
                    );
                }
                other => panic!("Expected Text[0], got {other:?}"),
            }
        }
        _ => panic!("Expected Text node"),
    }
}

#[test]
fn test_parse_duration_literals() {
    let input = r#"
    \let a: Duration = 5s;
    \let b: Duration = 250ms;
    \let c: Duration = 0.5s;
    \let d: Duration = 0.001ms;
    \let e: Duration = 0.000001s;
    "#;

    let doc = parse(input).expect("Failed to parse duration literals");
    assert_eq!(doc.items.len(), 5);

    match &doc.items[0] {
        Item::Let(l) => match &l.value {
            Some(LetValue::Expr(Expr::Literal(Literal::Duration(val, DurationUnit::S, _)))) => {
                assert_eq!(*val, 5_000_000);
            }
            other => panic!("Expected Duration(5_000_000, S), got {other:?}"),
        },
        other => panic!("Expected Item::Let, got {other:?}"),
    }

    match &doc.items[1] {
        Item::Let(l) => match &l.value {
            Some(LetValue::Expr(Expr::Literal(Literal::Duration(val, DurationUnit::Ms, _)))) => {
                assert_eq!(*val, 250_000);
            }
            other => panic!("Expected Duration(250_000, Ms), got {other:?}"),
        },
        other => panic!("Expected Item::Let, got {other:?}"),
    }

    match &doc.items[2] {
        Item::Let(l) => match &l.value {
            Some(LetValue::Expr(Expr::Literal(Literal::Duration(val, DurationUnit::S, _)))) => {
                assert_eq!(*val, 500_000);
            }
            other => panic!("Expected Duration(500_000, S), got {other:?}"),
        },
        other => panic!("Expected Item::Let, got {other:?}"),
    }

    match &doc.items[3] {
        Item::Let(l) => match &l.value {
            Some(LetValue::Expr(Expr::Literal(Literal::Duration(val, DurationUnit::Ms, _)))) => {
                assert_eq!(*val, 1);
            }
            other => panic!("Expected Duration(1, Ms), got {other:?}"),
        },
        other => panic!("Expected Item::Let, got {other:?}"),
    }

    match &doc.items[4] {
        Item::Let(l) => match &l.value {
            Some(LetValue::Expr(Expr::Literal(Literal::Duration(val, DurationUnit::S, _)))) => {
                assert_eq!(*val, 1);
            }
            other => panic!("Expected Duration(1, S), got {other:?}"),
        },
        other => panic!("Expected Item::Let, got {other:?}"),
    }

    // Precision limit errors: >3 decimals for ms, >6 decimals for s
    let err_ms = parse(r#"\let bad: Duration = 0.0001ms;"#)
        .expect_err("0.0001ms should fail with too many decimal places");
    assert!(
        err_ms
            .to_string()
            .contains("exceeding the maximum of 3 decimal places for 'ms'"),
        "Unexpected error for 0.0001ms: {err_ms}"
    );

    let err_s = parse(r#"\let bad: Duration = 0.0000001s;"#)
        .expect_err("0.0000001s should fail with too many decimal places");
    assert!(
        err_s
            .to_string()
            .contains("exceeding the maximum of 6 decimal places for 's'"),
        "Unexpected error for 0.0000001s: {err_s}"
    );
}

#[test]
fn test_element_without_slot_followed_by_unicode_prose() {
    let source = r#"
    \Flow {
        \Asterism()

        “What a curious feeling!”

        \Divider
        —dash prose

        \Children
        “quoted prose”
    }
    "#;

    let doc = parse(source).expect("Unicode prose after slotless elements should parse without LexError");
    assert_eq!(doc.items.len(), 1);
    let Item::Node(flow) = &doc.items[0] else {
        panic!("Expected Flow node");
    };
    let slot = flow.content.as_ref().expect("Flow content slot");

    assert!(
        matches!(
            slot.items.as_slice(),
            [
                ContentItem::Node(asterism),
                ContentItem::ParagraphBreak(_),
                ContentItem::Text(curious),
                ContentItem::ParagraphBreak(_),
                ContentItem::Node(divider),
                ContentItem::Text(dash),
                ContentItem::ParagraphBreak(_),
                ContentItem::Children(children),
                ContentItem::Text(quoted),
            ]
            if asterism.name.as_str() == "Asterism"
                && curious.text == "“What a curious feeling!”"
                && divider.name.as_str() == "Divider"
                && divider.ports.is_empty()
                && divider.content.is_none()
                && dash.text.trim() == "—dash prose"
                && children.ports.is_empty()
                && quoted.text.trim() == "“quoted prose”"
        ),
        "Unexpected parsed content items: {:#?}",
        slot.items
    );
}


