use crate::ast::{
    AliasBinding, AssertDirective, ComponentDef, EnumDef, EnvBinding, Expr, Ident, LetBinding,
    LetValue, Literal, ModulePath, ModuleRoot, ParamDef, StateBinding, TypeRef, UseDeclaration,
    UseItem, Visibility,
};
use crate::error::ParseError;
use crate::parser::cursor::{ParserCursor, SlotMode};
use crate::parser::expr::{parse_expr, parse_ident};
use crate::parser::node::{parse_content_item, parse_element_node};
use crate::span::Span;
use crate::token::Token;

/// Parses a parameter definition in a component signature:
/// e.g. `bg_color: Color`, `gap: Distance = 16px`, `env font: Font`, or `width: Distance = max(children.width) + 32px`
pub fn parse_param_def(cursor: &mut ParserCursor<'_>) -> Result<ParamDef, ParseError> {
    let (is_env, env_span) = if let Some((Token::Env, _)) = cursor.peek_token()? {
        let span = cursor.consume_token(&Token::Env)?;
        (true, Some(span))
    } else {
        (false, None)
    };

    let name = parse_ident(cursor)?;

    cursor.consume_token(&Token::Colon)?;
    let (tok, type_span) = cursor.expect_token("type name")?;
    let type_annotation = if let Token::Ident(type_name) = tok {
        Some(TypeRef {
            name: Ident::new(type_name, type_span),
            span: type_span,
        })
    } else {
        return Err(ParseError::UnexpectedToken {
            expected: "type name identifier".to_string(),
            found: tok.to_string(),
            span: type_span,
        });
    };

    let default_edge = if let Some((Token::Eq, _)) = cursor.peek_token()? {
        cursor.consume_token(&Token::Eq)?;
        Some(parse_expr(cursor)?)
    } else {
        None
    };

    let end_span = default_edge
        .as_ref()
        .map(|e| e.span())
        .or_else(|| type_annotation.as_ref().map(|t| t.span))
        .unwrap_or(name.span);

    let start_span = env_span.unwrap_or(name.span);
    let span = start_span.merge(end_span);

    Ok(ParamDef {
        is_env,
        name,
        type_annotation,
        default_edge,
        span,
    })
}

/// Parses a list of parameter definitions: `(param1, param2, ...)`
pub fn parse_param_list(cursor: &mut ParserCursor<'_>) -> Result<(Vec<ParamDef>, Span), ParseError> {
    let open_span = cursor.consume_token(&Token::LParen)?;
    let mut params = Vec::new();

    while let Some((tok, _)) = cursor.peek_token()? {
        if tok == &Token::RParen {
            break;
        }
        params.push(parse_param_def(cursor)?);
        if let Some((Token::Comma, _)) = cursor.peek_token()? {
            cursor.consume_token(&Token::Comma)?;
        } else {
            break;
        }
    }

    let close_span = cursor.consume_token(&Token::RParen)?;
    let span = open_span.merge(close_span);
    Ok((params, span))
}

/// Parses a component definition: `\Component Name(params) { body }`, `\Span Name(params) { body }`, `\InlineBox Name(params) { body }`, or `\BuiltIn Name(params) { body }` (only inside `components/lang/`).
pub fn parse_component_def(cursor: &mut ParserCursor<'_>) -> Result<ComponentDef, ParseError> {
    let slash_span = cursor.consume_token(&Token::Backslash)?;
    let (kind, comp_span) = match cursor.peek_token()?.cloned() {
        Some((Token::Component, _)) => (
            crate::ast::ComponentKind::Component,
            cursor.consume_token(&Token::Component)?,
        ),
        Some((Token::Span, _)) => (
            crate::ast::ComponentKind::Span,
            cursor.consume_token(&Token::Span)?,
        ),
        Some((Token::InlineBox, _)) => (
            crate::ast::ComponentKind::InlineBox,
            cursor.consume_token(&Token::InlineBox)?,
        ),
        Some((Token::BuiltIn, _)) => {
            let span = cursor.consume_token(&Token::BuiltIn)?;
            let allowed = cursor
                .file_name()
                .is_some_and(|f| crate::span::is_components_lang_path(std::path::Path::new(&f)));
            if !allowed {
                return Err(ParseError::Custom {
                    message: "\\BuiltIn declarations are only allowed inside components/lang/"
                        .to_string(),
                    span: slash_span.merge(span),
                });
            }
            (crate::ast::ComponentKind::BuiltIn, span)
        }
        Some((other, span)) => {
            return Err(ParseError::UnexpectedToken {
                expected: "Component, Span, InlineBox, or BuiltIn".to_string(),
                found: other.to_string(),
                span,
            });
        }
        None => {
            return Err(ParseError::UnexpectedEof {
                expected: "Component, Span, InlineBox, or BuiltIn".to_string(),
                span: slash_span,
            });
        }
    };
    let name = parse_ident(cursor)?;

    let (params, _) = if let Some((Token::LParen, _)) = cursor.peek_token()? {
        parse_param_list(cursor)?
    } else {
        (Vec::new(), slash_span)
    };

    let is_builtin = kind == crate::ast::ComponentKind::BuiltIn;
    let slot_mode = if kind == crate::ast::ComponentKind::Span {
        SlotMode::SpanDef
    } else {
        SlotMode::ComponentDef
    };
    let slot = cursor.parse_content_slot_mode(slot_mode, |c| {
        parse_content_item(c, true, is_builtin)
    })?;

    let span = slash_span.merge(comp_span).merge(slot.span);

    Ok(ComponentDef {
        visibility: Visibility::Internal,
        kind,
        name,
        params,
        body: slot.items,
        span,
        schema_cache: Default::default(),
    })
}

/// Parses a local let binding: `\let name = expr;`, `\let name: Type = expr;`, `\let name = \Node(...);`, or uninitialized `\let name;`
pub fn parse_let_binding(cursor: &mut ParserCursor<'_>) -> Result<LetBinding, ParseError> {
    let bs_span = cursor.consume_token(&Token::Backslash)?;
    let let_span = cursor.consume_token(&Token::Let)?;
    let start_span = bs_span.merge(let_span);
    let name = parse_ident(cursor)?;

    let mut type_annotation = None;
    if let Some((Token::Colon, _)) = cursor.peek_token()? {
        cursor.consume_token(&Token::Colon)?;
        let (tok, span) = cursor.expect_token("type name")?;
        if let Token::Ident(type_name) = tok {
            type_annotation = Some(TypeRef {
                name: Ident::new(type_name, span),
                span,
            });
        } else {
            return Err(ParseError::UnexpectedToken {
                expected: "type name identifier".to_string(),
                found: tok.to_string(),
                span,
            });
        }
    }

    let (value, end_span) = if let Some((Token::Eq, _)) = cursor.peek_token()? {
        cursor.consume_token(&Token::Eq)?;
        let is_structural_match = matches!(
            cursor.peek_nth(1)?,
            Some((Token::Ident(ref n), _)) if n == "match"
        );
        let is_value_node = matches!(
            cursor.peek_nth(1)?,
            Some((Token::Ident(ref n), _))
                if matches!(n.as_str(), "Timer" | "IndefiniteTimer" | "Transition" | "Expr")
        );
        let val = if matches!(cursor.peek_token()?, Some((Token::Backslash, _))) && is_structural_match {
            let m = crate::parser::node::parse_structural_match(cursor, false, false)?;
            LetValue::Match(m)
        } else if matches!(cursor.peek_token()?, Some((Token::Backslash, _))) && !is_value_node {
            let node = parse_element_node(cursor)?;
            LetValue::Node(node)
        } else {
            let expr = parse_expr(cursor)?;
            LetValue::Expr(expr)
        };
        let semi_span = if cursor.peek_is_punct(b';') {
            cursor.consume_token(&Token::Semicolon)?
        } else {
            val.span()
        };
        (Some(val), semi_span)
    } else {
        // Uninitialized `\let name;`
        let semi_span = cursor.consume_token(&Token::Semicolon)?;
        (None, semi_span)
    };

    let span = start_span.merge(end_span);
    Ok(LetBinding {
        visibility: Visibility::Internal,
        name,
        type_annotation,
        value,
        span,
    })
}

/// Parses an environmental variable binding: `\env name = expr;`, `\env name: Type = expr;`, or uninitialized `\env name;`
pub fn parse_env_binding(cursor: &mut ParserCursor<'_>) -> Result<EnvBinding, ParseError> {
    let bs_span = cursor.consume_token(&Token::Backslash)?;
    let env_span = cursor.consume_token(&Token::Env)?;
    let start_span = bs_span.merge(env_span);
    let name = parse_ident(cursor)?;

    let mut type_annotation = None;
    if let Some((Token::Colon, _)) = cursor.peek_token()? {
        cursor.consume_token(&Token::Colon)?;
        let (tok, span) = cursor.expect_token("type name")?;
        if let Token::Ident(type_name) = tok {
            type_annotation = Some(TypeRef {
                name: Ident::new(type_name, span),
                span,
            });
        } else {
            return Err(ParseError::UnexpectedToken {
                expected: "type name identifier".to_string(),
                found: tok.to_string(),
                span,
            });
        }
    }

    let (value, end_span) = if let Some((Token::Eq, _)) = cursor.peek_token()? {
        cursor.consume_token(&Token::Eq)?;
        let expr = parse_expr(cursor)?;
        let semi_span = if cursor.peek_is_punct(b';') {
            cursor.consume_token(&Token::Semicolon)?
        } else {
            expr.span()
        };
        (Some(expr), semi_span)
    } else {
        // Uninitialized `\env name;`
        let semi_span = cursor.consume_token(&Token::Semicolon)?;
        (None, semi_span)
    };

    let span = start_span.merge(end_span);
    Ok(EnvBinding {
        visibility: Visibility::Internal,
        name,
        type_annotation,
        value,
        span,
    })
}

/// Parses a public immutable alias binding: `\alias name = expr;`, `\alias name: Type = expr;`,
/// or (when `allow_bodyless` is true, i.e., inside `\BuiltIn`) bodyless `\alias name: Type;`.
pub fn parse_alias_binding(
    cursor: &mut ParserCursor<'_>,
    allow_bodyless: bool,
) -> Result<AliasBinding, ParseError> {
    let bs_span = cursor.consume_token(&Token::Backslash)?;
    let alias_span = cursor.consume_token(&Token::Alias)?;
    let start_span = bs_span.merge(alias_span);
    let name = parse_ident(cursor)?;

    let mut type_annotation = None;
    if let Some((Token::Colon, _)) = cursor.peek_token()? {
        cursor.consume_token(&Token::Colon)?;
        let (tok, span) = cursor.expect_token("type name")?;
        if let Token::Ident(type_name) = tok {
            type_annotation = Some(TypeRef {
                name: Ident::new(type_name, span),
                span,
            });
        } else {
            return Err(ParseError::UnexpectedToken {
                expected: "type name identifier".to_string(),
                found: tok.to_string(),
                span,
            });
        }
    }

    if allow_bodyless && !matches!(cursor.peek_token()?, Some((Token::Eq, _))) {
        if type_annotation.is_none() {
            let err_span = cursor
                .peek_token()?
                .map(|(_, s)| *s)
                .unwrap_or(name.span);
            return Err(ParseError::Custom {
                message: "Bodyless \\alias declaration inside \\BuiltIn requires an explicit ': Type' annotation".to_string(),
                span: err_span,
            });
        }
        let end_span = if cursor.peek_is_punct(b';') {
            cursor.consume_token(&Token::Semicolon)?
        } else {
            type_annotation.as_ref().map(|t| t.span).unwrap_or(name.span)
        };
        let span = start_span.merge(end_span);
        return Ok(AliasBinding {
            name,
            type_annotation,
            value: None,
            span,
        });
    }

    cursor.consume_token(&Token::Eq)?;

    let value = parse_expr(cursor)?;
    let semi_span = if cursor.peek_is_punct(b';') {
        cursor.consume_token(&Token::Semicolon)?
    } else {
        value.span()
    };

    let span = start_span.merge(semi_span);
    Ok(AliasBinding {
        name,
        type_annotation,
        value: Some(value),
        span,
    })
}

/// Parses a reactive state variable binding:
/// `\state name: Type = expr;` or uninitialized `\state name: Type;`
pub fn parse_state_binding(cursor: &mut ParserCursor<'_>) -> Result<StateBinding, ParseError> {
    let bs_span = cursor.consume_token(&Token::Backslash)?;
    let state_span = cursor.consume_token(&Token::State)?;
    let start_span = bs_span.merge(state_span);
    let name = parse_ident(cursor)?;

    cursor.consume_token(&Token::Colon)?;
    let (tok, type_span) = cursor.expect_token("type name")?;
    let type_annotation = if let Token::Ident(type_name) = tok {
        Some(TypeRef {
            name: Ident::new(type_name, type_span),
            span: type_span,
        })
    } else {
        return Err(ParseError::UnexpectedToken {
            expected: "type name identifier".to_string(),
            found: tok.to_string(),
            span: type_span,
        });
    };

    let default = if let Some((Token::Eq, _)) = cursor.peek_token()? {
        cursor.consume_token(&Token::Eq)?;
        Some(parse_expr(cursor)?)
    } else if let Some((Token::Colon, colon_span)) = cursor.peek_token()?.cloned() {
        return Err(ParseError::UnexpectedToken {
            expected: "'=' or ';'".to_string(),
            found: "':'".to_string(),
            span: colon_span,
        });
    } else {
        None
    };

    let semi_span = if let Some((Token::Semicolon, _)) = cursor.peek_token()? {
        cursor.consume_token(&Token::Semicolon)?
    } else if let Some(expr) = &default {
        expr.span()
    } else if let Some(ty) = &type_annotation {
        ty.span
    } else {
        name.span
    };

    let span = start_span.merge(semi_span);
    Ok(StateBinding {
        visibility: Visibility::Internal,
        name,
        type_annotation,
        default,
        span,
    })
}

/// Parses an assertion directive:
/// `\assert condition as "message";` or `\assert condition;`
pub fn parse_assert_directive(cursor: &mut ParserCursor<'_>) -> Result<AssertDirective, ParseError> {
    let bs_span = cursor.consume_token(&Token::Backslash)?;
    let assert_span = cursor.consume_token(&Token::Assert)?;
    let start_span = bs_span.merge(assert_span);

    let condition = parse_expr(cursor)?;

    let mut message = None;
    let mut end_span = condition.span();

    if let Some((Token::As, _)) = cursor.peek_token()? {
        cursor.consume_token(&Token::As)?;
        if let Some((Token::String(msg), span)) = cursor.peek_token()?.cloned() {
            cursor.next_token()?;
            message = Some(msg);
            end_span = span;
        } else {
            let msg_expr = parse_expr(cursor)?;
            end_span = msg_expr.span();
            if let Expr::Literal(Literal::String(s, _)) = msg_expr {
                message = Some(s);
            }
        }
    }

    if let Some((Token::Semicolon, span)) = cursor.peek_token()?.cloned() {
        end_span = span;
        cursor.consume_token(&Token::Semicolon)?;
    }

    let span = start_span.merge(end_span);
    Ok(AssertDirective {
        condition,
        message,
        span,
    })
}

/// Parses a module use/import declaration:
/// - Path import: `\use "path" [as Alias];`
fn token_as_path_word(tok: &Token) -> Option<&str> {
    match tok {
        Token::Ident(s) => Some(s.as_str()),
        Token::Component => Some("Component"),
        Token::Span => Some("Span"),
        Token::InlineBox => Some("InlineBox"),
        Token::BuiltIn => Some("BuiltIn"),
        Token::Enum => Some("Enum"),
        Token::Children => Some("Children"),
        Token::Let => Some("let"),
        Token::Env => Some("env"),
        Token::Alias => Some("alias"),
        Token::State => Some("state"),
        Token::Use => Some("use"),
        Token::Assert => Some("assert"),
        Token::As => Some("as"),
        Token::True => Some("true"),
        Token::False => Some("false"),
        _ => None,
    }
}

/// Parses a single unquoted path segment (`[A-Za-z_][A-Za-z0-9_-]*`), allowing contiguous `-`
/// joins such as `my-theme` or `card-v2`.
fn parse_path_segment(cursor: &mut ParserCursor<'_>) -> Result<(String, Span), ParseError> {
    let Some((first_tok, first_span)) = cursor.next_token()? else {
        return Err(ParseError::UnexpectedEof {
            expected: "module path segment".to_string(),
            span: cursor.empty_span(cursor.pos()),
        });
    };

    if matches!(first_tok, Token::Dot) {
        return Err(ParseError::Custom {
            message: "Relative path segments ('.', '..') are not allowed in import paths; use package-rooted paths starting with '/' or '<pkg>:'".to_string(),
            span: first_span,
        });
    }

    if matches!(first_tok, Token::Slash) {
        return Err(ParseError::Custom {
            message: "Empty segment ('//') is not allowed in import paths".to_string(),
            span: first_span,
        });
    }

    let Some(word) = token_as_path_word(&first_tok) else {
        return Err(ParseError::UnexpectedToken {
            expected: "module path segment".to_string(),
            found: first_tok.to_string(),
            span: first_span,
        });
    };

    let mut segment = word.to_string();
    let mut span = first_span;

    // Allow contiguous hyphenated parts (e.g. `acme-ui`, `dark-mode-2`) with zero whitespace
    while let Some((Token::Minus, minus_span)) = cursor.peek_token()?.cloned() {
        if minus_span.start != span.end {
            break;
        }
        cursor.next_token()?;
        segment.push('-');
        span = span.merge(minus_span);

        if let Some((next_tok, next_span)) = cursor.peek_token()?.cloned() {
            if next_span.start == span.end {
                if let Some(w) = token_as_path_word(&next_tok) {
                    cursor.next_token()?;
                    segment.push_str(w);
                    span = span.merge(next_span);
                    continue;
                } else if let Token::Integer(n) = next_tok {
                    cursor.next_token()?;
                    segment.push_str(&n.to_string());
                    span = span.merge(next_span);
                    continue;
                } else if let Token::Dimension((n, u)) = next_tok {
                    cursor.next_token()?;
                    if n.fract() == 0.0 {
                        segment.push_str(&format!("{}{}", n as i64, u));
                    } else {
                        segment.push_str(&format!("{}{}", n, u));
                    }
                    span = span.merge(next_span);
                    continue;
                }
            }
        }
        break;
    }

    Ok((segment, span))
}

/// Parses an unquoted package-rooted module path:
/// - Current package: `/path/to/File` (or `/path/to/bundle.wasm`)
/// - External package: `pkg:path/to/File` (e.g. `std:layout/VStack`, `material:Button`)
pub fn parse_module_path(cursor: &mut ParserCursor<'_>) -> Result<ModulePath, ParseError> {
    let Some((peek_tok, peek_span)) = cursor.peek_token()?.cloned() else {
        return Err(ParseError::UnexpectedEof {
            expected: "package-rooted module path ('/...' or '<pkg>:...')".to_string(),
            span: cursor.empty_span(cursor.pos()),
        });
    };

    match peek_tok {
        Token::String(raw) => {
            return Err(ParseError::Custom {
                message: format!(
                    "Quoted import paths are no longer supported (found \"{}\"); use unquoted package-rooted paths such as 'std:layout/VStack' or '/theme/default'",
                    raw
                ),
                span: peek_span,
            });
        }
        Token::Dot => {
            return Err(ParseError::Custom {
                message: "Relative import paths ('./', '../') are not supported; use package-rooted paths starting with '/' or '<pkg>:'".to_string(),
                span: peek_span,
            });
        }
        _ => {}
    }

    let (root, start_span) = if matches!(peek_tok, Token::Slash) {
        let slash_span = cursor.consume_token(&Token::Slash)?;
        (ModuleRoot::CurrentPackage, slash_span)
    } else {
        let (pkg_name, pkg_span) = parse_path_segment(cursor)?;
        if !crate::package::is_valid_package_name(&pkg_name) {
            return Err(ParseError::Custom {
                message: format!(
                    "Invalid package name '{}' in import path: package names must match [a-z][a-z0-9_-]* (or prefix with '/' for current package)",
                    pkg_name
                ),
                span: pkg_span,
            });
        }
        match cursor.peek_token()?.cloned() {
            Some((Token::Colon, colon_span)) => {
                cursor.consume_token(&Token::Colon)?;
                if let Some((Token::Slash, slash_span)) = cursor.peek_token()?.cloned() {
                    return Err(ParseError::Custom {
                        message: format!(
                            "Do not place '/' after ':'; write '{}:...' instead of '{}:/...'",
                            pkg_name, pkg_name
                        ),
                        span: colon_span.merge(slash_span),
                    });
                }
                (ModuleRoot::Package(pkg_name), pkg_span)
            }
            Some((Token::Slash, slash_span)) => {
                return Err(ParseError::Custom {
                    message: format!(
                        "Missing package prefix or leading '/': write '/{}/...' for the current package or '{}:...' for an external package",
                        pkg_name, pkg_name
                    ),
                    span: pkg_span.merge(slash_span),
                });
            }
            Some((other, other_span)) => {
                return Err(ParseError::UnexpectedToken {
                    expected: "':' after package name (or leading '/' for current package)".to_string(),
                    found: other.to_string(),
                    span: other_span,
                });
            }
            None => {
                return Err(ParseError::UnexpectedEof {
                    expected: "':' after package name (or leading '/' for current package)".to_string(),
                    span: pkg_span,
                });
            }
        }
    };

    let mut segments = Vec::new();
    let (first_seg, mut end_span) = parse_path_segment(cursor)?;
    segments.push(first_seg);

    while let Some((Token::Slash, slash_span)) = cursor.peek_token()?.cloned() {
        cursor.consume_token(&Token::Slash)?;
        if cursor.peek_token()?.is_none()
            || matches!(
                cursor.peek_token()?,
                Some((Token::Semicolon | Token::As | Token::Backslash | Token::RBrace, _))
            )
        {
            return Err(ParseError::Custom {
                message: "Import path cannot end with '/'".to_string(),
                span: slash_span,
            });
        }
        let (seg, seg_span) = parse_path_segment(cursor)?;
        segments.push(seg);
        end_span = seg_span;
    }

    // Check for file extensions: reject `.dt`, allow `.wasm` for document-level WASM bundles
    let mut is_wasm = false;
    if let Some((Token::Dot, dot_span)) = cursor.peek_token()?.cloned() {
        if dot_span.start == end_span.end {
            cursor.consume_token(&Token::Dot)?;
            if let Some((ext_tok, ext_span)) = cursor.next_token()? {
                let ext = token_as_path_word(&ext_tok).unwrap_or("");
                if ext == "wasm" {
                    is_wasm = true;
                    end_span = ext_span;
                } else if ext == "dt" {
                    return Err(ParseError::Custom {
                        message: "Import paths must omit the '.dt' file extension".to_string(),
                        span: dot_span.merge(ext_span),
                    });
                } else {
                    return Err(ParseError::Custom {
                        message: format!(
                            "Unexpected file extension '.{}' in import path (DirectedType module imports omit '.dt')",
                            ext
                        ),
                        span: dot_span.merge(ext_span),
                    });
                }
            } else {
                return Err(ParseError::Custom {
                    message: "Unexpected trailing '.' in import path".to_string(),
                    span: dot_span,
                });
            }
        }
    }

    Ok(ModulePath {
        root,
        segments,
        is_wasm,
        span: start_span.merge(end_span),
    })
}

/// Parses a module import declaration:
/// - Form 1 (primary symbol matching file stem): `\use std:layout/VStack [as Row];`
/// - Form 2 (explicit named symbols): `\use { item1, item2 as alias2 } from /theme/default;`
pub fn parse_use_declaration(cursor: &mut ParserCursor<'_>) -> Result<UseDeclaration, ParseError> {
    let bs_span = cursor.consume_token(&Token::Backslash)?;
    cursor.consume_token(&Token::Use)?;

    // Check if this is Form 2: `\use { ... } from <ModulePath>`
    if let Some((Token::LBrace, _)) = cursor.peek_token()? {
        cursor.consume_token(&Token::LBrace)?;
        let mut items = Vec::new();

        while let Some((tok, _)) = cursor.peek_token()? {
            if tok == &Token::RBrace {
                break;
            }

            let name = parse_ident(cursor)?;
            let alias = if let Some((Token::As, _)) = cursor.peek_token()? {
                cursor.consume_token(&Token::As)?;
                Some(parse_ident(cursor)?)
            } else {
                None
            };

            let item_span = match &alias {
                Some(a) => name.span.merge(a.span),
                None => name.span,
            };

            items.push(UseItem {
                name,
                alias,
                span: item_span,
            });

            if let Some((Token::Comma, _)) = cursor.peek_token()? {
                cursor.consume_token(&Token::Comma)?;
            } else {
                break;
            }
        }

        let rbrace_span = cursor.consume_token(&Token::RBrace)?;
        if items.is_empty() {
            return Err(ParseError::UnexpectedToken {
                expected: "at least one imported symbol inside '{ ... }'".to_string(),
                found: "}".to_string(),
                span: rbrace_span,
            });
        }

        // Expect contextual keyword `from`
        match cursor.next_token()? {
            Some((Token::Ident(s), _)) if s == "from" => {}
            Some((tok, span)) => {
                return Err(ParseError::UnexpectedToken {
                    expected: "'from' keyword after import list".to_string(),
                    found: tok.to_string(),
                    span,
                });
            }
            None => {
                return Err(ParseError::UnexpectedEof {
                    expected: "'from' keyword after import list".to_string(),
                    span: cursor.empty_span(cursor.pos()),
                });
            }
        }

        let module_path = parse_module_path(cursor)?;
        if module_path.is_wasm {
            return Err(ParseError::Custom {
                message: "Cannot use named symbol imports '{ ... } from' with a '.wasm' bundle"
                    .to_string(),
                span: module_path.span,
            });
        }

        let semi_span = if let Some((Token::Semicolon, _)) = cursor.peek_token()? {
            cursor.consume_token(&Token::Semicolon)?
        } else {
            module_path.span
        };

        let span = bs_span.merge(semi_span);
        Ok(UseDeclaration {
            module_path,
            alias: None,
            items,
            span,
        })
    } else {
        // Form 1: `\use <ModulePath> [as Alias][;]`
        let module_path = parse_module_path(cursor)?;

        let alias = if let Some((Token::As, _)) = cursor.peek_token()? {
            cursor.consume_token(&Token::As)?;
            match cursor.next_token()? {
                Some((Token::Ident(name), span)) => Some(Ident::new(name, span)),
                Some((tok, span)) => {
                    return Err(ParseError::UnexpectedToken {
                        expected: "identifier alias after 'as'".to_string(),
                        found: tok.to_string(),
                        span,
                    });
                }
                None => {
                    return Err(ParseError::UnexpectedEof {
                        expected: "identifier alias after 'as'".to_string(),
                        span: cursor.empty_span(cursor.pos()),
                    });
                }
            }
        } else {
            None
        };

        let semi_span = if let Some((Token::Semicolon, _)) = cursor.peek_token()? {
            cursor.consume_token(&Token::Semicolon)?
        } else if let Some(a) = &alias {
            a.span
        } else {
            module_path.span
        };

        let span = bs_span.merge(semi_span);
        Ok(UseDeclaration {
            module_path,
            alias,
            items: Vec::new(),
            span,
        })
    }
}

/// Parses an enum definition: `\Enum Name { Variant1, Variant2, ... }`
pub fn parse_enum_def(cursor: &mut ParserCursor<'_>) -> Result<EnumDef, ParseError> {
    let slash_span = cursor.consume_token(&Token::Backslash)?;
    cursor.consume_token(&Token::Enum)?;
    let name = parse_ident(cursor)?;
    cursor.consume_token(&Token::LBrace)?;

    let mut variants = Vec::new();
    while let Some((tok, _)) = cursor.peek_token()? {
        if tok == &Token::RBrace {
            break;
        }
        let variant = parse_ident(cursor)?;
        variants.push(variant);

        if let Some((Token::Comma, _)) = cursor.peek_token()? {
            cursor.consume_token(&Token::Comma)?;
        } else {
            break;
        }
    }

    let rbrace_span = cursor.consume_token(&Token::RBrace)?;

    // Optional trailing semicolon: e.g. `\Enum Align { ... };`
    let end_span = if let Some((Token::Semicolon, semi_span)) = cursor.peek_token()? {
        let span = *semi_span;
        cursor.consume_token(&Token::Semicolon)?;
        span
    } else {
        rbrace_span
    };

    let span = slash_span.merge(end_span);
    Ok(EnumDef {
        visibility: Visibility::Internal,
        name,
        variants,
        span,
    })
}
