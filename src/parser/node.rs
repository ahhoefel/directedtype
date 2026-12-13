use crate::ast::{
    ChildrenDirective, ComponentKey, ContentItem, ElementNode, PortBinding, StructuralMatchArm,
    StructuralMatchNode,
};
use crate::error::ParseError;
use crate::parser::component::{
    parse_alias_binding, parse_assert_directive, parse_env_binding, parse_let_binding, parse_state_binding,
};
use crate::parser::cursor::{ParserCursor, SlotMode};
use crate::parser::expr::{parse_expr, parse_ident, parse_match_pattern};
use crate::span::Span;
use crate::token::Token;

/// Parses a single port binding: `name: expr` or shorthand property name `name` (meaning `name: name`)
pub fn parse_port_binding(cursor: &mut ParserCursor<'_>) -> Result<PortBinding, ParseError> {
    let name = parse_ident(cursor)?;
    if let Some((Token::Colon, _)) = cursor.peek_token()? {
        cursor.consume_token(&Token::Colon)?;
        let expr = parse_expr(cursor)?;
        let span = name.span.merge(expr.span());
        Ok(PortBinding { name, expr, span })
    } else {
        let span = name.span;
        let expr = crate::ast::Expr::Ident(name.clone());
        Ok(PortBinding { name, expr, span })
    }
}

fn has_top_level_semicolon(cursor: &mut ParserCursor<'_>) -> Result<bool, ParseError> {
    let mut depth = 1;
    let mut i = 0;
    loop {
        match cursor.peek_nth(i)? {
            Some((Token::LParen, _)) => depth += 1,
            Some((Token::RParen, _)) => {
                depth -= 1;
                if depth == 0 {
                    return Ok(false);
                }
            }
            Some((Token::Semicolon, _)) if depth == 1 => return Ok(true),
            Some(_) => {}
            None => return Ok(false),
        }
        i += 1;
    }
}

/// Parses an element's arguments enclosed in parentheses: `( [ key ; ] [ ports ] )`
pub fn parse_element_args(
    cursor: &mut ParserCursor<'_>,
) -> Result<(Option<ComponentKey>, Vec<PortBinding>, Span), ParseError> {
    let open_span = cursor.consume_token(&Token::LParen)?;

    let has_semicolon = has_top_level_semicolon(cursor)?;

    let key = if has_semicolon {
        let mut parts = Vec::new();
        let mut key_span = open_span;

        while let Some((tok, _)) = cursor.peek_token()? {
            if tok == &Token::Semicolon || tok == &Token::RParen {
                break;
            }
            let expr = parse_expr(cursor)?;
            key_span = key_span.merge(expr.span());
            parts.push(expr);

            if let Some((Token::Comma, _)) = cursor.peek_token()? {
                cursor.consume_token(&Token::Comma)?;
            } else {
                break;
            }
        }

        let semi_span = cursor.consume_token(&Token::Semicolon)?;
        key_span = key_span.merge(semi_span);

        if parts.is_empty() {
            None
        } else {
            Some(ComponentKey::new(parts, key_span))
        }
    } else {
        None
    };

    let mut ports = Vec::new();
    while let Some((tok, _)) = cursor.peek_token()? {
        if tok == &Token::RParen {
            break;
        }

        // Positional shorthand for name argument: e.g. \Anchor("intro") or \AnchorScope("main")
        if let Some((Token::String(_), _)) = cursor.peek_token()? {
            let next_tok = cursor.peek_nth(1)?;
            if !matches!(next_tok, Some((Token::Colon, _))) {
                let expr = parse_expr(cursor)?;
                let span = expr.span();
                ports.push(PortBinding {
                    name: crate::ast::Ident::new("name", span),
                    expr,
                    span,
                });
                if let Some((Token::Comma, _)) = cursor.peek_token()? {
                    cursor.consume_token(&Token::Comma)?;
                } else {
                    break;
                }
                continue;
            }
        }

        ports.push(parse_port_binding(cursor)?);
        if let Some((Token::Comma, _)) = cursor.peek_token()? {
            cursor.consume_token(&Token::Comma)?;
        } else {
            break;
        }
    }

    let close_span = cursor.consume_token(&Token::RParen)?;
    let span = open_span.merge(close_span);
    Ok((key, ports, span))
}

/// Parses a list of port bindings enclosed in parentheses: `(port1: expr1, port2: expr2)`
pub fn parse_port_list(cursor: &mut ParserCursor<'_>) -> Result<(Vec<PortBinding>, Span), ParseError> {
    let (_, ports, span) = parse_element_args(cursor)?;
    Ok((ports, span))
}

/// Parses the `\Children [ ( ... ) ]` directive with port bindings.
pub fn parse_children_directive(cursor: &mut ParserCursor<'_>) -> Result<ChildrenDirective, ParseError> {
    let slash_span = cursor.consume_token(&Token::Backslash)?;
    let children_span = cursor.consume_token(&Token::Children)?;

    if cursor.peek_is_punct(b'(') {
        cursor.consume_token(&Token::LParen)?;

        let mut ports = Vec::new();
        while let Some((tok, _)) = cursor.peek_token()? {
            if tok == &Token::RParen {
                break;
            }
            ports.push(parse_port_binding(cursor)?);
            if let Some((Token::Comma, _)) = cursor.peek_token()? {
                cursor.consume_token(&Token::Comma)?;
            }
        }

        let rparen_span = cursor.consume_token(&Token::RParen)?;
        let span = slash_span.merge(rparen_span);
        Ok(ChildrenDirective { ports, span })
    } else {
        let span = slash_span.merge(children_span);
        Ok(ChildrenDirective {
            ports: Vec::new(),
            span,
        })
    }
}

/// Parses a structural `\match [ scrutinee ] { pattern => body [,] ... }` directive.
pub fn parse_structural_match(
    cursor: &mut ParserCursor<'_>,
    is_component_def: bool,
    is_builtin_def: bool,
) -> Result<StructuralMatchNode, ParseError> {
    let slash_span = cursor.consume_token(&Token::Backslash)?;
    let kw_ident = parse_ident(cursor)?;
    if kw_ident.as_str() != "match" {
        return Err(ParseError::UnexpectedToken {
            expected: "'match' after '\\'".to_string(),
            found: kw_ident.as_str().to_string(),
            span: kw_ident.span,
        });
    }

    let scrutinee = if matches!(cursor.peek_token()?, Some((Token::LBrace, _))) {
        None
    } else {
        Some(parse_expr(cursor)?)
    };

    let open_brace_span = match cursor.peek_token()?.cloned() {
        Some((Token::LBrace, _)) => cursor.consume_token(&Token::LBrace)?,
        Some((other, span)) => {
            return Err(ParseError::UnexpectedToken {
                expected: "'{' to start \\match arms".to_string(),
                found: other.to_string(),
                span,
            });
        }
        None => {
            return Err(ParseError::UnexpectedEof {
                expected: "'{' to start \\match arms".to_string(),
                span: slash_span.merge(kw_ident.span),
            });
        }
    };

    let mut arms = Vec::new();
    while let Some((tok, _)) = cursor.peek_token()?.cloned() {
        if tok == Token::RBrace {
            break;
        }

        let pattern = parse_match_pattern(cursor, scrutinee.is_some())?;
        let pat_span = pattern.span();
        match cursor.peek_token()?.cloned() {
            Some((Token::FatArrow, _)) => {
                cursor.consume_token(&Token::FatArrow)?;
            }
            Some((other, span)) => {
                return Err(ParseError::UnexpectedToken {
                    expected: "'=>' after \\match pattern".to_string(),
                    found: other.to_string(),
                    span,
                });
            }
            None => {
                return Err(ParseError::UnexpectedEof {
                    expected: "'=>' after \\match pattern".to_string(),
                    span: pat_span,
                });
            }
        }

        let (body, body_span) = if matches!(cursor.peek_token()?, Some((Token::LBrace, _))) {
            let slot_mode = if is_component_def {
                SlotMode::ComponentDef
            } else {
                SlotMode::ContentSlot
            };
            let slot = cursor.parse_content_slot_mode(slot_mode, |c| {
                parse_content_item(c, is_component_def, is_builtin_def)
            })?;
            let s = slot.span;
            (slot.items, s)
        } else if matches!(cursor.peek_token()?, Some((Token::Backslash, _)))
            && matches!(cursor.peek_nth(1)?, Some((Token::Ident(ref s), _)) if s == "match")
        {
            let nested = parse_structural_match(cursor, is_component_def, is_builtin_def)?;
            let s = nested.span;
            (vec![ContentItem::Match(nested)], s)
        } else if matches!(cursor.peek_token()?, Some((Token::Backslash, _)))
            && matches!(cursor.peek_nth(1)?, Some((Token::Children, _)))
        {
            let directive = parse_children_directive(cursor)?;
            let s = directive.span;
            (vec![ContentItem::Children(directive)], s)
        } else {
            let elem = parse_element_node(cursor)?;
            let s = elem.span;
            (vec![ContentItem::Node(elem)], s)
        };

        arms.push(StructuralMatchArm {
            pattern,
            body,
            span: pat_span.merge(body_span),
        });

        // Optional comma separator between structural `\match` arms.
        if matches!(cursor.peek_token()?, Some((Token::Comma, _))) {
            cursor.consume_token(&Token::Comma)?;
        }
    }

    let close_brace_span = match cursor.peek_token()?.cloned() {
        Some((Token::RBrace, _)) => cursor.consume_token(&Token::RBrace)?,
        Some((other, span)) => {
            return Err(ParseError::UnexpectedToken {
                expected: "'}' to close \\match".to_string(),
                found: other.to_string(),
                span,
            });
        }
        None => {
            return Err(ParseError::UnclosedDelimiter {
                delimiter: '}',
                open_span: open_brace_span,
            });
        }
    };

    if arms.is_empty() {
        return Err(ParseError::Custom {
            message: "\\match must have at least one arm".to_string(),
            span: slash_span.merge(close_brace_span),
        });
    }

    Ok(StructuralMatchNode {
        scrutinee,
        arms,
        span: slash_span.merge(close_brace_span),
    })
}

/// Parses an element node: `\Name [ ( [ key ; ] [ ports ] ) ] [ { content } ]`
pub fn parse_element_node(cursor: &mut ParserCursor<'_>) -> Result<ElementNode, ParseError> {
    let slash_span = cursor.consume_token(&Token::Backslash)?;
    let name = parse_ident(cursor)?;

    let (key, ports, port_span) = if cursor.peek_is_punct(b'(') {
        let (k, p, s) = parse_element_args(cursor)?;
        (k, p, Some(s))
    } else {
        (None, Vec::new(), None)
    };

    let (content, content_span) = if cursor.peek_is_punct(b'{') {
        let slot = cursor.parse_content_slot_mode(SlotMode::ContentSlot, |c| {
            parse_content_item(c, false, false)
        })?;
        let s = slot.span;
        (Some(slot), Some(s))
    } else {
        (None, None)
    };

    let total_span = slash_span
        .merge(name.span)
        .merge(port_span.unwrap_or(slash_span))
        .merge(content_span.unwrap_or(slash_span));

    Ok(ElementNode {
        name,
        key,
        ports,
        content,
        span: total_span,
        handle: None,
    })
}

/// Parses an inline item when `\` is encountered inside a content slot or component definition.
pub fn parse_content_item(
    cursor: &mut ParserCursor<'_>,
    is_component_def: bool,
    is_builtin_def: bool,
) -> Result<ContentItem, ParseError> {
    let is_backslash = cursor.peek_token()?.is_some_and(|(t, _)| t == &Token::Backslash);
    if is_backslash {
        let next_tok = cursor.peek_nth(1)?.cloned();
        match next_tok {
            Some((Token::Children, _)) => {
                let directive = parse_children_directive(cursor)?;
                return Ok(ContentItem::Children(directive));
            }
            Some((Token::Let, _)) => {
                let let_binding = parse_let_binding(cursor)?;
                return Ok(ContentItem::Let(let_binding));
            }
            Some((Token::Alias, _)) => {
                let alias_binding = parse_alias_binding(cursor, is_builtin_def)?;
                return Ok(ContentItem::Alias(alias_binding));
            }
            Some((Token::Assert, _)) => {
                let assert_dir = parse_assert_directive(cursor)?;
                return Ok(ContentItem::Assert(assert_dir));
            }
            Some((Token::State, span)) => {
                if is_component_def {
                    let state_binding = parse_state_binding(cursor)?;
                    return Ok(ContentItem::State(state_binding));
                } else {
                    return Err(ParseError::UnexpectedToken {
                        expected: "element or directive (\\state is only allowed at the top level of a component definition)".to_string(),
                        found: "\\state".to_string(),
                        span,
                    });
                }
            }
            Some((Token::Env, span)) => {
                if is_component_def {
                    let env_binding = parse_env_binding(cursor)?;
                    return Ok(ContentItem::Env(env_binding));
                } else {
                    return Err(ParseError::UnexpectedToken {
                        expected: "element or directive (\\env is only allowed at the top level of a component definition)".to_string(),
                        found: "\\env".to_string(),
                        span,
                    });
                }
            }
            Some((Token::Ident(ref s), _)) if s == "match" => {
                let m = parse_structural_match(cursor, is_component_def, is_builtin_def)?;
                return Ok(ContentItem::Match(m));
            }
            Some((Token::Ident(ref s), span)) if s == "export" || s == "private" => {
                return Err(ParseError::Custom {
                    message: format!(
                        "Visibility modifier '\\{}' is only allowed on top-level named declarations",
                        s
                    ),
                    span,
                });
            }
            Some((Token::Ident(_), _)) => {
                let node = parse_element_node(cursor)?;
                return Ok(ContentItem::Node(node));
            }
            Some((other, other_span)) => {
                return Err(ParseError::UnexpectedToken {
                    expected: "let, env, alias, state, assert, Children, or element name after '\\'".to_string(),
                    found: other.to_string(),
                    span: other_span,
                });
            }
            None => {
                return Err(ParseError::UnexpectedEof {
                    expected: "command or element name after '\\'".to_string(),
                    span: cursor.empty_span(cursor.pos()),
                });
            }
        }
    }

    let node = parse_element_node(cursor)?;
    Ok(ContentItem::Node(node))
}
