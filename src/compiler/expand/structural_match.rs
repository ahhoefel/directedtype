//! Expansion of structural `\match` into the unified guarded `ExpandedDocument`.

use crate::ast::*;
use crate::compiler::error::CompileError;
use crate::compiler::expand::context::{ElementContext, EnvEntry, LexicalBinding, ScopeContext};
use crate::compiler::expand::rewrite::rewrite_expr;
use crate::compiler::expand::typecheck::{coerce_typed_binding_expr, validate_node_type_annotation};
use crate::compiler::expanded::{ExpandedDocument, ExpandedNode, NodeId};
use crate::compiler::graph::VarId;
use crate::compiler::match_graph::{
    eval_const_distance_px, extract_variant_viewport_domains, extract_viewport_domain_from_guard,
    ArmChoice, DiscreteVal, GuardId, MatchArmId, MatchArmMeta, MatchSiteId, MatchSiteMeta,
    ScrutineeKey, ViewportDomain,
};
use crate::compiler::verify::{VerifyWarning, VerifyWarningKind};
use crate::span::Span;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Result of analyzing a structural `\match` header (scrutinee/guards, exhaustiveness, domains).
pub(super) struct AnalyzedMatch {
    pub site_id: MatchSiteId,
    pub slot_node_id: NodeId,
    pub parent_guard: GuardId,
    /// Reachable arms: `(ast_arm_index, arm_id, arm_guard_id)`.
    pub reachable_arms: Vec<(usize, MatchArmId, GuardId)>,
    /// True if same-scrutinee specialization reduced this match to a single unconditional arm
    /// under `parent_guard` (no `SlotMux` or `MatchSiteMeta` needed).
    pub specialized_single_arm: Option<usize>,
}

/// Computes the base viewport domain `[min_w, inf) x [min_h, inf)` constrained by any
/// enclosing viewport guards in `active_guard`.
pub(crate) fn active_viewport_domain(doc: &ExpandedDocument, active_guard: GuardId) -> ViewportDomain {
    let min_w = doc
        .window_ports
        .get("min_width")
        .and_then(|e| eval_const_distance_px(e, doc.default_dpi))
        .unwrap_or(0.0)
        .max(0.0);
    let min_h = doc
        .window_ports
        .get("min_height")
        .and_then(|e| eval_const_distance_px(e, doc.default_dpi))
        .unwrap_or(0.0)
        .max(0.0);

    let mut dom = ViewportDomain::full(min_w, min_h);
    if !active_guard.is_unconditional() {
        for choice in &doc.guards[active_guard.0 as usize].choices {
            if let Some(site) = doc.match_sites.get(choice.site.0 as usize) {
                if let Some(arm) = site.arms.iter().find(|a| a.arm_id == choice.arm) {
                    if let Some(ref arm_dom) = arm.viewport_domain {
                        dom = dom.intersect(arm_dom);
                    }
                }
            }
        }
    }
    dom
}

/// Returns the discrete values still possible for `key` given `active_guard`, if constrained.
fn active_state_constraints(
    doc: &ExpandedDocument,
    active_guard: GuardId,
    key: &ScrutineeKey,
) -> Option<Vec<DiscreteVal>> {
    if active_guard.is_unconditional() {
        return None;
    }
    let mut allowed: Option<Vec<DiscreteVal>> = None;
    for choice in &doc.guards[active_guard.0 as usize].choices {
        if let Some(site) = doc.match_sites.get(choice.site.0 as usize) {
            if &site.scrutinee_key == key {
                if let Some(arm) = site.arms.iter().find(|a| a.arm_id == choice.arm) {
                    if !arm.matched_values.is_empty() {
                        allowed = Some(match allowed {
                            None => arm.matched_values.clone(),
                            Some(mut prev) => {
                                prev.retain(|v| arm.matched_values.contains(v));
                                prev
                            }
                        });
                    }
                }
            }
        }
    }
    allowed
}

/// Traces a rewritten scrutinee expression back to its defining expression if it refers to
/// a window/node variable (for extracting viewport domains from `\env screen = match { ... }`).
fn resolve_defining_expr<'a>(expr: &'a Expr, doc: &'a ExpandedDocument) -> &'a Expr {
    match expr {
        Expr::Paren(inner, _) => resolve_defining_expr(inner, doc),
        Expr::MemberAccess(m) => {
            if let Expr::Ident(id) = m.target.as_ref() {
                if let Some(nid) = id.node_id() {
                    if nid.is_window() {
                        if let Some(def) = doc.window_ports.get(m.member.as_str()) {
                            return def;
                        }
                    } else if let Some(node) = doc.get_node(nid) {
                        if let Some(def) = node.ports.get(m.member.as_str()) {
                            return def;
                        }
                    }
                }
            }
            expr
        }
        _ => expr,
    }
}

/// If `expr` is a direct reference to a DAG variable (`window.s` or `node.s`),
/// returns its canonical `VarId` (following `state_host` for shared keyed state) so that
/// multiple structural `\match`es scrutinizing the same variable share one `ScrutineeKey`.
fn extract_root_state_var(expr: &Expr, doc: &ExpandedDocument) -> Option<VarId> {
    match expr {
        Expr::Paren(inner, _) => extract_root_state_var(inner, doc),
        Expr::MemberAccess(m) => {
            if let Expr::Ident(id) = m.target.as_ref() {
                if let Some(nid) = id.node_id() {
                    let port = m.member.as_str();
                    if nid.is_window() {
                        return Some(VarId::new(NodeId::WINDOW, port));
                    }
                    if let Some(node) = doc.get_node(nid) {
                        let canonical_node = if node.state_vars.contains_key(port) {
                            node.state_host.unwrap_or(nid)
                        } else {
                            nid
                        };
                        return Some(VarId::new(canonical_node, port));
                    }
                }
            }
            None
        }
        _ => None,
    }
}

/// Infers whether a scrutinee is `Boolean` or a specific `\Enum` from its expression and patterns.
enum ScrutineeKind<'a> {
    Boolean,
    Enum(&'a EnumDef),
}

fn resolve_scrutinee_kind<'a>(
    rewritten_scrutinee: &Expr,
    arms: &[StructuralMatchArm],
    enums: &'a HashMap<String, EnumDef>,
    doc: &ExpandedDocument,
    span: Span,
) -> Result<ScrutineeKind<'a>, CompileError> {
    // 1. Check declared type on window/node state or port.
    if let Expr::MemberAccess(m) = rewritten_scrutinee {
        if let Expr::Ident(id) = m.target.as_ref() {
            if let Some(nid) = id.node_id() {
                let port = m.member.as_str();
                let declared_ty = if nid.is_window() {
                    doc.window_state_vars
                        .get(port)
                        .and_then(|o| o.as_deref())
                        .or_else(|| doc.window_port_types.get(port).map(|s| s.as_str()))
                } else {
                    doc.get_node(nid).and_then(|n| {
                        n.state_vars
                            .get(port)
                            .and_then(|o| o.as_deref())
                            .or_else(|| n.port_types.get(port).map(|s| s.as_str()))
                    })
                };
                if let Some(ty) = declared_ty {
                    if ty == "Boolean" {
                        return Ok(ScrutineeKind::Boolean);
                    }
                    if let Some(def) = enums.get(ty) {
                        return Ok(ScrutineeKind::Enum(def));
                    }
                }
            }
        }
    }

    // 2. Check literal / defining expression.
    let def_expr = resolve_defining_expr(rewritten_scrutinee, doc);
    if let Some(kind) = infer_kind_from_expr(def_expr, enums) {
        return Ok(kind);
    }

    // 3. Infer from arm patterns (`true`/`false` vs enum variants).
    for arm in arms {
        if let MatchPattern::Variants(vars) = &arm.pattern {
            for v in vars {
                if v.enum_name.is_none() && matches!(v.variant.as_str(), "true" | "false") {
                    return Ok(ScrutineeKind::Boolean);
                }
                if let Some(en) = &v.enum_name {
                    if let Some(def) = enums.get(en.as_str()) {
                        return Ok(ScrutineeKind::Enum(def));
                    }
                } else {
                    let matching: Vec<&EnumDef> = enums
                        .values()
                        .filter(|d| d.has_variant(v.variant.as_str()))
                        .collect();
                    if matching.len() == 1 {
                        return Ok(ScrutineeKind::Enum(matching[0]));
                    }
                }
            }
        }
    }

    Err(CompileError::Custom {
        message: "Structural \\match scrutinee must have a finite Enum or Boolean type".to_string(),
        span,
    })
}

fn infer_kind_from_expr<'a>(
    expr: &Expr,
    enums: &'a HashMap<String, EnumDef>,
) -> Option<ScrutineeKind<'a>> {
    match expr {
        Expr::Paren(inner, _) => infer_kind_from_expr(inner, enums),
        Expr::Literal(Literal::Bool(_, _)) => Some(ScrutineeKind::Boolean),
        Expr::Literal(Literal::Enum(en, _, _)) => enums.get(en.as_str()).map(ScrutineeKind::Enum),
        Expr::Binary(b)
            if matches!(
                b.op,
                BinaryOp::Eq
                    | BinaryOp::Ne
                    | BinaryOp::Lt
                    | BinaryOp::Le
                    | BinaryOp::Gt
                    | BinaryOp::Ge
                    | BinaryOp::And
                    | BinaryOp::Or
            ) =>
        {
            Some(ScrutineeKind::Boolean)
        }
        Expr::Unary(u) if u.op == UnaryOp::Not => Some(ScrutineeKind::Boolean),
        Expr::Ternary(t) => {
            infer_kind_from_expr(&t.then_expr, enums).or_else(|| infer_kind_from_expr(&t.else_expr, enums))
        }
        _ => None,
    }
}

/// Pre-rewritten scrutinee or arm guard expressions for a structural `\match`,
/// computed while holding an immutable `ScopeContext` before mutating `ExpandedDocument`.
pub(super) enum RewrittenMatchHeader {
    Scrutinee(Expr),
    Guards {
        conds: Vec<Option<Expr>>,
        wildcard_seen: bool,
    },
}

pub(super) fn rewrite_match_header(
    m: &StructuralMatchNode,
    scope_ctx: &ScopeContext<'_>,
) -> Result<RewrittenMatchHeader, CompileError> {
    if let Some(raw_scrutinee) = &m.scrutinee {
        let rewritten_scrutinee = rewrite_expr(raw_scrutinee, scope_ctx)?;
        Ok(RewrittenMatchHeader::Scrutinee(rewritten_scrutinee))
    } else {
        let mut wildcard_seen = false;
        let mut rewritten_conds: Vec<Option<Expr>> = Vec::with_capacity(m.arms.len());
        for arm in &m.arms {
            if wildcard_seen {
                return Err(CompileError::Custom {
                    message: "Unreachable structural \\match arm after wildcard '_'".to_string(),
                    span: arm.span,
                });
            }
            match &arm.pattern {
                MatchPattern::Wildcard(_) => {
                    wildcard_seen = true;
                    rewritten_conds.push(None);
                }
                MatchPattern::Condition(raw_cond) => {
                    let rc = rewrite_expr(raw_cond, scope_ctx)?;
                    rewritten_conds.push(Some(rc));
                }
                MatchPattern::Variants(_) => {
                    return Err(CompileError::Custom {
                        message: "Variant pattern cannot be used in guard-style \\match { ... }"
                            .to_string(),
                        span: arm.pattern.span(),
                    });
                }
            }
        }
        Ok(RewrittenMatchHeader::Guards {
            conds: rewritten_conds,
            wildcard_seen,
        })
    }
}

/// Analyzes a structural `\match` node: validates exhaustiveness, computes viewport/state domains,
/// prunes unreachable arms (emitting warnings for dead viewport arms), and registers `MatchSiteMeta`
/// + the synthetic `slot_node` owning `__active_arm`.
pub(super) fn analyze_match_site(
    m: &StructuralMatchNode,
    header: RewrittenMatchHeader,
    enums: &HashMap<String, EnumDef>,
    doc: &mut ExpandedDocument,
    parent_id: Option<NodeId>,
) -> Result<AnalyzedMatch, CompileError> {
    let parent_guard = doc.active_expand_guard;
    let base_vp = active_viewport_domain(doc, GuardId::UNCONDITIONAL);
    let scoped_vp = active_viewport_domain(doc, parent_guard);
    let is_nested_under_guard = !parent_guard.is_unconditional();

    match header {
        RewrittenMatchHeader::Scrutinee(rewritten_scrutinee) => {
        // Form A: Scrutinee `\match x { ... }`
        let raw_scrutinee_span = m.scrutinee.as_ref().map(|s| s.span()).unwrap_or(m.span);
        let kind = resolve_scrutinee_kind(
            &rewritten_scrutinee,
            &m.arms,
            enums,
            doc,
            raw_scrutinee_span,
        )?;

        let all_values: Vec<DiscreteVal> = match kind {
            ScrutineeKind::Boolean => vec![DiscreteVal::Bool(true), DiscreteVal::Bool(false)],
            ScrutineeKind::Enum(def) => def
                .variants
                .iter()
                .map(|v| DiscreteVal::Enum(def.name.as_str().to_string(), v.as_str().to_string()))
                .collect(),
        };

        // Validate arms & exhaustiveness
        let mut seen: HashSet<DiscreteVal> = HashSet::new();
        let mut wildcard_seen = false;
        let mut arm_values: Vec<(Vec<DiscreteVal>, bool)> = Vec::with_capacity(m.arms.len());

        for arm in &m.arms {
            if wildcard_seen {
                return Err(CompileError::Custom {
                    message: "Unreachable structural \\match arm after wildcard '_'".to_string(),
                    span: arm.span,
                });
            }
            match &arm.pattern {
                MatchPattern::Wildcard(_) => {
                    wildcard_seen = true;
                    let remaining: Vec<DiscreteVal> = all_values
                        .iter()
                        .filter(|v| !seen.contains(*v))
                        .cloned()
                        .collect();
                    arm_values.push((remaining, true));
                }
                MatchPattern::Variants(vars) => {
                    let mut matched = Vec::new();
                    for v in vars {
                        let dval = match kind {
                            ScrutineeKind::Boolean => {
                                if v.enum_name.is_some() {
                                    return Err(CompileError::TypeMismatch {
                                        expected: "Boolean".to_string(),
                                        actual: v.enum_name.as_ref().unwrap().as_str().to_string(),
                                        span: v.span,
                                    });
                                }
                                match v.variant.as_str() {
                                    "true" => DiscreteVal::Bool(true),
                                    "false" => DiscreteVal::Bool(false),
                                    other => {
                                        return Err(CompileError::TypeMismatch {
                                            expected: "Boolean ('true' or 'false')".to_string(),
                                            actual: other.to_string(),
                                            span: v.span,
                                        });
                                    }
                                }
                            }
                            ScrutineeKind::Enum(def) => {
                                let en = def.name.as_str();
                                if let Some(explicit_en) = &v.enum_name {
                                    if explicit_en.as_str() != en {
                                        return Err(CompileError::TypeMismatch {
                                            expected: en.to_string(),
                                            actual: explicit_en.as_str().to_string(),
                                            span: v.span,
                                        });
                                    }
                                }
                                if !def.has_variant(v.variant.as_str()) {
                                    return Err(CompileError::UnknownEnumVariant {
                                        enum_name: en.to_string(),
                                        variant: v.variant.as_str().to_string(),
                                        span: v.variant.span,
                                    });
                                }
                                DiscreteVal::Enum(en.to_string(), v.variant.as_str().to_string())
                            }
                        };
                        if !seen.insert(dval.clone()) {
                            return Err(CompileError::Custom {
                                message: format!("Duplicate pattern '{}' in structural \\match", dval),
                                span: v.span,
                            });
                        }
                        matched.push(dval);
                    }
                    arm_values.push((matched, false));
                }
                MatchPattern::Condition(_) => {
                    return Err(CompileError::Custom {
                        message: "Guard condition arm cannot be used in scrutinee \\match"
                            .to_string(),
                        span: arm.pattern.span(),
                    });
                }
            }
        }

        if !wildcard_seen {
            let missing: Vec<String> = all_values
                .iter()
                .filter(|v| !seen.contains(*v))
                .map(|v| v.to_string())
                .collect();
            if !missing.is_empty() {
                return Err(CompileError::NonExhaustiveStructuralMatch {
                    reason: format!("missing pattern(s): {}", missing.join(", ")),
                    span: m.span,
                });
            }
        }

        // Determine ScrutineeKey & extract per-variant viewport domains if viewport-derived
        let def_expr = resolve_defining_expr(&rewritten_scrutinee, doc).clone();
        let variant_vp_map =
            extract_variant_viewport_domains(&def_expr, &base_vp, doc.default_dpi);

        let site_id = MatchSiteId(doc.match_sites.len() as u32);
        let (scrutinee_key, finite_domain) = if variant_vp_map.is_some() {
            (ScrutineeKey::ViewportDomain, Vec::new())
        } else if let Some(state_var) = extract_root_state_var(&rewritten_scrutinee, doc) {
            (ScrutineeKey::StateVar(state_var), all_values.clone())
        } else {
            (
                ScrutineeKey::MatchSite(site_id),
                (0..m.arms.len()).map(|i| DiscreteVal::Arm(i as u16)).collect(),
            )
        };

        let parent_state_allowed = active_state_constraints(doc, parent_guard, &scrutinee_key);

        // Filter reachable arms & emit warnings for dead viewport arms
        let mut reachable: Vec<(usize, Vec<DiscreteVal>, Option<ViewportDomain>, bool)> = Vec::new();
        for (ast_idx, (vals, is_wc)) in arm_values.into_iter().enumerate() {
            if let Some(ref vp_map) = variant_vp_map {
                let mut base_arm_dom = ViewportDomain::empty();
                for v in &vals {
                    if let Some((_, d)) = vp_map.iter().find(|(kv, _)| kv == v) {
                        base_arm_dom = base_arm_dom.union(d);
                    }
                }
                let scoped_arm_dom = base_arm_dom.intersect(&scoped_vp);
                if scoped_arm_dom.is_empty() {
                    if base_arm_dom.is_empty() && !is_nested_under_guard {
                        doc.expand_warnings.push(VerifyWarning {
                            kind: VerifyWarningKind::UnreachableStructuralMatchArm,
                            message: "Unreachable structural \\match arm given \\Window bounds and earlier guards".to_string(),
                            span: m.arms[ast_idx].span,
                        });
                    }
                    continue;
                }
                reachable.push((ast_idx, vals, Some(scoped_arm_dom), is_wc));
            } else {
                let filtered_vals = if let Some(ref allowed) = parent_state_allowed {
                    vals.into_iter()
                        .filter(|v| allowed.contains(v))
                        .collect::<Vec<_>>()
                } else {
                    vals
                };
                if filtered_vals.is_empty() {
                    continue;
                }
                reachable.push((ast_idx, filtered_vals, None, is_wc));
            }
        }

        // Same-scrutinee specialization: if only 1 arm is reachable under `parent_guard`, skip muxing!
        if reachable.len() == 1 {
            return Ok(AnalyzedMatch {
                site_id,
                slot_node_id: NodeId(usize::MAX),
                parent_guard,
                reachable_arms: vec![(reachable[0].0, MatchArmId(0), parent_guard)],
                specialized_single_arm: Some(reachable[0].0),
            });
        }

        // Allocate synthetic slot node owning `__active_arm`
        let slot_node_id = NodeId(doc.nodes.len());
        let mut slot_node = ExpandedNode::new(slot_node_id, "__MatchSlot", m.span);
        slot_node.parent = parent_id;
        slot_node.guard = parent_guard;
        slot_node.is_match_slot = true;

        // Build `__active_arm` ternary expression mapping scrutinee -> Integer(arm_idx)
        let active_arm_expr = build_scrutinee_active_arm_expr(
            &rewritten_scrutinee,
            &reachable,
            m.span,
        );
        slot_node
            .ports
            .insert("__active_arm".to_string(), active_arm_expr);
        let mut slot_port_types = HashMap::new();
        slot_port_types.insert("__active_arm".to_string(), "Integer".to_string());
        slot_node.port_types = Arc::new(slot_port_types);
        doc.nodes.push(slot_node);

        // Register arms & intern guards
        let mut arm_metas = Vec::with_capacity(reachable.len());
        let mut reachable_arms = Vec::with_capacity(reachable.len());
        for (i, (ast_idx, vals, vp_dom, is_wc)) in reachable.into_iter().enumerate() {
            let arm_id = MatchArmId(i as u16);
            let arm_guard = doc
                .extend_guard(
                    parent_guard,
                    ArmChoice {
                        site: site_id,
                        arm: arm_id,
                    },
                )
                .unwrap_or(parent_guard);
            arm_metas.push(MatchArmMeta {
                arm_id,
                matched_values: vals,
                viewport_domain: vp_dom,
                is_wildcard: is_wc,
                guard_id: arm_guard,
                span: m.arms[ast_idx].span,
            });
            reachable_arms.push((ast_idx, arm_id, arm_guard));
        }

        doc.match_sites.push(MatchSiteMeta {
            id: site_id,
            slot_node: slot_node_id,
            parent_guard,
            scrutinee_key,
            finite_domain,
            arms: arm_metas,
            span: m.span,
        });

        Ok(AnalyzedMatch {
            site_id,
            slot_node_id,
            parent_guard,
            reachable_arms,
            specialized_single_arm: None,
        })
        }
        RewrittenMatchHeader::Guards {
            conds: rewritten_conds,
            wildcard_seen,
        } => {
        // Form B: Direct guard `\match { cond1 => ..., _ => ... }`

        // Extract exact first-match viewport domains
        let mut all_vp_analyzable = true;
        let mut raw_arm_doms: Vec<Option<ViewportDomain>> = Vec::with_capacity(m.arms.len());
        for cond_opt in &rewritten_conds {
            if let Some(cond) = cond_opt {
                if let Some(d) = extract_viewport_domain_from_guard(cond, doc.default_dpi) {
                    raw_arm_doms.push(Some(d));
                } else {
                    all_vp_analyzable = false;
                    raw_arm_doms.push(None);
                }
            } else {
                raw_arm_doms.push(Some(ViewportDomain::full(0.0, 0.0)));
            }
        }

        // Check exhaustiveness: must have `_` OR cover entire base viewport domain
        if !wildcard_seen {
            let covers_all = if all_vp_analyzable {
                let mut covered = ViewportDomain::empty();
                for d in raw_arm_doms.iter().flatten() {
                    covered = covered.union(d);
                }
                base_vp.is_subset_of(&covered)
            } else {
                false
            };
            if !covers_all {
                return Err(CompileError::NonExhaustiveStructuralMatch {
                    reason: "guard \\match must end with a wildcard '_ => ...' arm".to_string(),
                    span: m.span,
                });
            }
        }

        let site_id = MatchSiteId(doc.match_sites.len() as u32);
        let mut remaining_base = base_vp.clone();
        let mut remaining_scoped = scoped_vp.clone();
        let mut reachable: Vec<(usize, Option<Expr>, Option<ViewportDomain>, bool)> = Vec::new();

        for (ast_idx, cond_opt) in rewritten_conds.into_iter().enumerate() {
            let is_wc = cond_opt.is_none();
            if all_vp_analyzable {
                let raw_d = raw_arm_doms[ast_idx].as_ref().unwrap();
                let eff_base = remaining_base.intersect(raw_d);
                let eff_scoped = remaining_scoped.intersect(raw_d);
                remaining_base = remaining_base.difference(raw_d);
                remaining_scoped = remaining_scoped.difference(raw_d);

                if eff_scoped.is_empty() {
                    if eff_base.is_empty() && !is_nested_under_guard {
                        doc.expand_warnings.push(VerifyWarning {
                            kind: VerifyWarningKind::UnreachableStructuralMatchArm,
                            message: "Unreachable structural \\match arm given \\Window bounds and earlier guards".to_string(),
                            span: m.arms[ast_idx].span,
                        });
                    }
                    continue;
                }
                reachable.push((ast_idx, cond_opt, Some(eff_scoped), is_wc));
            } else {
                reachable.push((ast_idx, cond_opt, None, is_wc));
            }
        }

        if reachable.is_empty() {
            return Err(CompileError::NonExhaustiveStructuralMatch {
                reason: "no reachable arms in structural \\match".to_string(),
                span: m.span,
            });
        }

        if reachable.len() == 1 {
            return Ok(AnalyzedMatch {
                site_id,
                slot_node_id: NodeId(usize::MAX),
                parent_guard,
                reachable_arms: vec![(reachable[0].0, MatchArmId(0), parent_guard)],
                specialized_single_arm: Some(reachable[0].0),
            });
        }

        let slot_node_id = NodeId(doc.nodes.len());
        let mut slot_node = ExpandedNode::new(slot_node_id, "__MatchSlot", m.span);
        slot_node.parent = parent_id;
        slot_node.guard = parent_guard;
        slot_node.is_match_slot = true;

        let active_arm_expr = build_guard_active_arm_expr(&reachable, m.span);
        slot_node
            .ports
            .insert("__active_arm".to_string(), active_arm_expr);
        let mut slot_port_types = HashMap::new();
        slot_port_types.insert("__active_arm".to_string(), "Integer".to_string());
        slot_node.port_types = Arc::new(slot_port_types);
        doc.nodes.push(slot_node);

        let (scrutinee_key, finite_domain) = if all_vp_analyzable {
            (ScrutineeKey::ViewportDomain, Vec::new())
        } else {
            (
                ScrutineeKey::MatchSite(site_id),
                (0..reachable.len())
                    .map(|i| DiscreteVal::Arm(i as u16))
                    .collect(),
            )
        };

        let mut arm_metas = Vec::with_capacity(reachable.len());
        let mut reachable_arms = Vec::with_capacity(reachable.len());
        for (i, (ast_idx, _cond, vp_dom, is_wc)) in reachable.into_iter().enumerate() {
            let arm_id = MatchArmId(i as u16);
            let arm_guard = doc
                .extend_guard(
                    parent_guard,
                    ArmChoice {
                        site: site_id,
                        arm: arm_id,
                    },
                )
                .unwrap_or(parent_guard);
            let matched_vals = if all_vp_analyzable {
                Vec::new()
            } else {
                vec![DiscreteVal::Arm(i as u16)]
            };
            arm_metas.push(MatchArmMeta {
                arm_id,
                matched_values: matched_vals,
                viewport_domain: vp_dom,
                is_wildcard: is_wc,
                guard_id: arm_guard,
                span: m.arms[ast_idx].span,
            });
            reachable_arms.push((ast_idx, arm_id, arm_guard));
        }

        doc.match_sites.push(MatchSiteMeta {
            id: site_id,
            slot_node: slot_node_id,
            parent_guard,
            scrutinee_key,
            finite_domain,
            arms: arm_metas,
            span: m.span,
        });

        Ok(AnalyzedMatch {
            site_id,
            slot_node_id,
            parent_guard,
            reachable_arms,
            specialized_single_arm: None,
        })
        }
    }
}

fn build_scrutinee_active_arm_expr(
    scrutinee: &Expr,
    reachable: &[(usize, Vec<DiscreteVal>, Option<ViewportDomain>, bool)],
    span: Span,
) -> Expr {
    let last_idx = (reachable.len() - 1) as i64;
    let mut acc = Expr::Literal(Literal::Integer(last_idx, span));
    for (i, (_, vals, _, _)) in reachable[..reachable.len() - 1].iter().enumerate().rev() {
        let mut cond: Option<Expr> = None;
        for v in vals {
            let lit = match v {
                DiscreteVal::Bool(b) => Literal::Bool(*b, span),
                DiscreteVal::Enum(en, var) => Literal::Enum(en.clone(), var.clone(), span),
                DiscreteVal::Arm(a) => Literal::Integer(*a as i64, span),
            };
            let eq = Expr::Binary(BinaryExpr {
                op: BinaryOp::Eq,
                left: Arc::new(scrutinee.clone()),
                right: Arc::new(Expr::Literal(lit)),
                span,
            });
            cond = Some(match cond {
                None => eq,
                Some(prev) => Expr::Binary(BinaryExpr {
                    op: BinaryOp::Or,
                    left: Arc::new(prev),
                    right: Arc::new(eq),
                    span,
                }),
            });
        }
        if let Some(c) = cond {
            acc = Expr::Ternary(TernaryExpr {
                condition: Arc::new(c),
                then_expr: Arc::new(Expr::Literal(Literal::Integer(i as i64, span))),
                else_expr: Arc::new(acc),
                span,
            });
        }
    }
    acc
}

fn build_guard_active_arm_expr(
    reachable: &[(usize, Option<Expr>, Option<ViewportDomain>, bool)],
    span: Span,
) -> Expr {
    let last_idx = (reachable.len() - 1) as i64;
    let mut acc = Expr::Literal(Literal::Integer(last_idx, span));
    for (i, (_, cond_opt, _, _)) in reachable[..reachable.len() - 1].iter().enumerate().rev() {
        if let Some(cond) = cond_opt {
            acc = Expr::Ternary(TernaryExpr {
                condition: Arc::new(cond.clone()),
                then_expr: Arc::new(Expr::Literal(Literal::Integer(i as i64, span))),
                else_expr: Arc::new(acc),
                span,
            });
        }
    }
    acc
}

/// Stamps all nodes allocated in `start_idx..doc.nodes.len()` whose guard is still `parent_guard`
/// with `arm_guard` (preserving stricter guards set by nested `\match`es).
pub(super) fn stamp_arm_nodes_guard(
    doc: &mut ExpandedDocument,
    start_idx: usize,
    parent_guard: GuardId,
    arm_guard: GuardId,
) {
    for node in &mut doc.nodes[start_idx..] {
        if node.is_state_host {
            continue;
        }
        if node.guard == parent_guard {
            node.guard = arm_guard;
        }
    }
}

/// Wires `slot_node_id` ports via `Expr::SlotMux` across the expanded root node(s) of each arm.
///
/// - When all arms yield 1 root node (and `is_let_bound` or container child), exposes every public
///   port present in the intersection of all arms.
/// - When arms have variable arity (including `{}` empty arms), also wires `__child_count`,
///   `__has_child`, relay `bottom`/`right`/`top`/`left`, and aggregate `height`/`width` contributions.
pub(super) fn wire_match_slot_ports(
    doc: &mut ExpandedDocument,
    site_id: MatchSiteId,
    slot_node_id: NodeId,
    arm_roots: &[(MatchArmId, Vec<NodeId>)],
    prev_before: Option<NodeId>,
    is_let_bound: bool,
    span: Span,
) -> Result<(), CompileError> {
    if is_let_bound {
        for (_, roots) in arm_roots {
            if roots.len() != 1 {
                return Err(CompileError::IncompatibleMatchPortInterface {
                    message: format!(
                        "\\let-bound structural \\match requires every arm to evaluate to exactly 1 element, found {}",
                        roots.len()
                    ),
                    span,
                });
            }
        }
    }

    let all_single = arm_roots.iter().all(|(_, r)| r.len() == 1);
    let any_empty = arm_roots.iter().any(|(_, r)| r.is_empty());

    if all_single {
        // Compute intersection of public port names across all arm roots.
        let mut common_ports: Vec<String> = Vec::new();
        let mut port_types_map: HashMap<String, String> = HashMap::new();
        port_types_map.insert("__active_arm".to_string(), "Integer".to_string());

        if let Some((_, first_roots)) = arm_roots.first() {
            let first_node = &doc.nodes[first_roots[0].0];
            let mut candidates: Vec<String> = first_node
                .ports
                .keys()
                .filter(|k| !first_node.private_ports.contains(*k))
                .cloned()
                .collect();
            candidates.sort();

            for port_name in candidates {
                let present_in_all = arm_roots.iter().all(|(_, roots)| {
                    let n = &doc.nodes[roots[0].0];
                    n.ports.contains_key(&port_name) && !n.private_ports.contains(&port_name)
                });
                if present_in_all {
                    if let Some(ty) = first_node.port_types.get(&port_name) {
                        port_types_map.insert(port_name.clone(), ty.clone());
                    }
                    common_ports.push(port_name);
                }
            }
        }

        let mut mux_ports: HashMap<String, Expr> = HashMap::new();
        for port_name in common_ports {
            let arms: Vec<(u16, Arc<Expr>)> = arm_roots
                .iter()
                .map(|(arm_id, roots)| {
                    let root_id = roots[0];
                    let access = Expr::MemberAccess(MemberAccessExpr {
                        target: Arc::new(Expr::Ident(Ident::from_node(root_id, span))),
                        member: Ident::new(port_name.as_str(), span),
                        span,
                    });
                    (arm_id.0, Arc::new(access))
                })
                .collect();
            mux_ports.insert(
                port_name,
                Expr::SlotMux(Arc::new(SlotMuxExpr {
                    match_site: site_id.0,
                    arms,
                    span,
                })),
            );
        }

        let slot = doc.get_node_mut(slot_node_id).unwrap();
        for (k, v) in mux_ports {
            slot.ports.insert(k, v);
        }
        slot.port_types = Arc::new(port_types_map);
        return Ok(());
    }

    // Variable-arity match slot (supports empty `{}` and multi-child arms without phantom gaps).
    let mut port_types_map: HashMap<String, String> = HashMap::new();
    port_types_map.insert("__active_arm".to_string(), "Integer".to_string());
    port_types_map.insert("__child_count".to_string(), "Integer".to_string());
    port_types_map.insert("__has_child".to_string(), "Boolean".to_string());

    let prev_is_nullable = prev_before
        .and_then(|pid| doc.get_node(pid))
        .is_some_and(|n| n.is_nullable_match_slot);

    let count_arms: Vec<(u16, Arc<Expr>)> = arm_roots
        .iter()
        .map(|(arm_id, roots)| {
            (
                arm_id.0,
                Arc::new(Expr::Literal(Literal::Integer(roots.len() as i64, span))),
            )
        })
        .collect();

    let has_child_arms: Vec<(u16, Arc<Expr>)> = arm_roots
        .iter()
        .map(|(arm_id, roots)| {
            let expr = if !roots.is_empty() {
                Expr::Literal(Literal::Bool(true, span))
            } else if let Some(pid) = prev_before {
                if prev_is_nullable {
                    Expr::MemberAccess(MemberAccessExpr {
                        target: Arc::new(Expr::Ident(Ident::from_node(pid, span))),
                        member: Ident::new("__has_child", span),
                        span,
                    })
                } else {
                    Expr::Literal(Literal::Bool(true, span))
                }
            } else {
                Expr::Literal(Literal::Bool(false, span))
            };
            (arm_id.0, Arc::new(expr))
        })
        .collect();

    let mut mux_ports: HashMap<String, Expr> = HashMap::new();
    mux_ports.insert(
        "__child_count".to_string(),
        Expr::SlotMux(Arc::new(SlotMuxExpr {
            match_site: site_id.0,
            arms: count_arms,
            span,
        })),
    );
    mux_ports.insert(
        "__has_child".to_string(),
        Expr::SlotMux(Arc::new(SlotMuxExpr {
            match_site: site_id.0,
            arms: has_child_arms,
            span,
        })),
    );

    // Relay trailing-edge spatial ports (`bottom`, `right`, `top`, `left`, `x`, `y`, `baseline`)
    for relay_port in ["bottom", "right", "top", "left", "x", "y", "baseline"] {
        let any_has = arm_roots
            .iter()
            .any(|(_, roots)| roots.last().is_some_and(|r| doc.nodes[r.0].ports.contains_key(relay_port)));
        if !any_has {
            continue;
        }
        let mut arms = Vec::with_capacity(arm_roots.len());
        for (arm_id, roots) in arm_roots {
            let expr = if let Some(&last_id) = roots.last() {
                if doc.nodes[last_id.0].ports.contains_key(relay_port) {
                    Expr::MemberAccess(MemberAccessExpr {
                        target: Arc::new(Expr::Ident(Ident::from_node(last_id, span))),
                        member: Ident::new(relay_port, span),
                        span,
                    })
                } else {
                    Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, span))
                }
            } else if let Some(pid) = prev_before {
                if doc.nodes[pid.0].ports.contains_key(relay_port) {
                    Expr::MemberAccess(MemberAccessExpr {
                        target: Arc::new(Expr::Ident(Ident::from_node(pid, span))),
                        member: Ident::new(relay_port, span),
                        span,
                    })
                } else {
                    Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, span))
                }
            } else {
                Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, span))
            };
            arms.push((arm_id.0, Arc::new(expr)));
        }
        port_types_map.insert(relay_port.to_string(), "Distance".to_string());
        mux_ports.insert(
            relay_port.to_string(),
            Expr::SlotMux(Arc::new(SlotMuxExpr {
                match_site: site_id.0,
                arms,
                span,
            })),
        );
    }

    // Aggregate `height` / `width` plus specialized `__sum_<p>` and `__max_<p>` ports
    // so both vertical (`sum(children.height)`, `max(children.width)`) and horizontal
    // (`sum(children.width)`, `max(children.height)`) stacks handle multi-child arms accurately.
    for (slot_port_name, child_port_name, is_sum) in [
        ("height", "height", true),
        ("width", "width", false),
        ("__sum_height", "height", true),
        ("__max_height", "height", false),
        ("__sum_width", "width", true),
        ("__max_width", "width", false),
    ] {
        let mut arms = Vec::with_capacity(arm_roots.len());
        for (arm_id, roots) in arm_roots {
            let expr = if roots.is_empty() {
                Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, span))
            } else if roots.len() == 1 {
                Expr::MemberAccess(MemberAccessExpr {
                    target: Arc::new(Expr::Ident(Ident::from_node(roots[0], span))),
                    member: Ident::new(child_port_name, span),
                    span,
                })
            } else if is_sum {
                let mut acc = Expr::MemberAccess(MemberAccessExpr {
                    target: Arc::new(Expr::Ident(Ident::from_node(roots[0], span))),
                    member: Ident::new(child_port_name, span),
                    span,
                });
                for &rid in &roots[1..] {
                    let next = Expr::MemberAccess(MemberAccessExpr {
                        target: Arc::new(Expr::Ident(Ident::from_node(rid, span))),
                        member: Ident::new(child_port_name, span),
                        span,
                    });
                    acc = Expr::Binary(BinaryExpr {
                        op: BinaryOp::Add,
                        left: Arc::new(acc),
                        right: Arc::new(next),
                        span,
                    });
                }
                acc
            } else {
                let args: Vec<Expr> = roots
                    .iter()
                    .map(|&rid| {
                        Expr::MemberAccess(MemberAccessExpr {
                            target: Arc::new(Expr::Ident(Ident::from_node(rid, span))),
                            member: Ident::new(child_port_name, span),
                            span,
                        })
                    })
                    .collect();
                Expr::Call(CallExpr {
                    callee: Ident::new("max", span),
                    args,
                    span,
                })
            };
            arms.push((arm_id.0, Arc::new(expr)));
        }
        port_types_map.insert(slot_port_name.to_string(), "Distance".to_string());
        mux_ports.insert(
            slot_port_name.to_string(),
            Expr::SlotMux(Arc::new(SlotMuxExpr {
                match_site: site_id.0,
                arms,
                span,
            })),
        );
    }

    let slot = doc.get_node_mut(slot_node_id).unwrap();
    slot.is_variable_arity_match_slot = true;
    slot.is_nullable_match_slot = any_empty;
    for (k, v) in mux_ports {
        slot.ports.insert(k, v);
    }
    slot.port_types = Arc::new(port_types_map);
    Ok(())
}

/// Expands a top-level `Item::Match` (or top-level `\let name = \match ...`).
#[allow(clippy::too_many_arguments)]
pub(super) fn expand_top_level_structural_match(
    m: &StructuralMatchNode,
    let_name: Option<(&Ident, Option<&TypeRef>)>,
    window_scope_ports: &[String],
    enums: &HashMap<String, EnumDef>,
    registry: &HashMap<String, Vec<ComponentDef>>,
    global_scope: &RefCell<HashMap<Symbol, LexicalBinding>>,
    top_level_scope: &RefCell<HashMap<Symbol, LexicalBinding>>,
    global_env_scope: &HashMap<String, EnvEntry>,
    doc: &mut ExpandedDocument,
    node_fonts: &mut HashMap<NodeId, NodeId>,
    last_root_id: &mut Option<NodeId>,
) -> Result<(), CompileError> {
    let header = {
        let scope_borrow = global_scope.borrow();
        let scope_ctx = ScopeContext::for_window(
            &doc.nodes,
            &scope_borrow,
            global_env_scope,
            node_fonts,
            enums,
        );
        rewrite_match_header(m, &scope_ctx)?
    };
    let analyzed = analyze_match_site(m, header, enums, doc, Some(NodeId::WINDOW))?;

    if let Some(single_ast_idx) = analyzed.specialized_single_arm {
        let mut arm_scope = global_scope.borrow().clone();
        let mut arm_env = global_env_scope.clone();
        let roots = expand_top_level_arm_body(
            &m.arms[single_ast_idx].body,
            window_scope_ports,
            enums,
            registry,
            &mut arm_scope,
            top_level_scope,
            &mut arm_env,
            doc,
            node_fonts,
            *last_root_id,
        )?;
        if let Some((lname, type_ann)) = let_name {
            if roots.len() != 1 {
                return Err(CompileError::IncompatibleMatchPortInterface {
                    message: format!(
                        "\\let-bound structural \\match requires every arm to evaluate to 1 element, found {}",
                        roots.len()
                    ),
                    span: m.arms[single_ast_idx].span,
                });
            }
            if let Some(ty) = type_ann {
                let n = &doc.nodes[roots[0].0];
                validate_node_type_annotation(n.name.as_str(), n.span, Some(ty), enums, registry)?;
            }
            doc.get_node_mut(roots[0]).unwrap().var_name = Some(lname.as_str().to_string());
            global_scope
                .borrow_mut()
                .insert(lname.name, LexicalBinding::Node(roots[0]));
        }
        for r in roots {
            doc.roots.push(r);
            *last_root_id = Some(r);
        }
        return Ok(());
    }

    let mut arm_roots: Vec<(MatchArmId, Vec<NodeId>)> = Vec::with_capacity(analyzed.reachable_arms.len());
    let prev_before = *last_root_id;

    for &(ast_idx, arm_id, arm_guard) in &analyzed.reachable_arms {
        let saved_guard = doc.active_expand_guard;
        doc.active_expand_guard = arm_guard;
        let start_node_idx = doc.nodes.len();

        let mut arm_scope = global_scope.borrow().clone();
        let mut arm_env = global_env_scope.clone();
        let res = expand_top_level_arm_body(
            &m.arms[ast_idx].body,
            window_scope_ports,
            enums,
            registry,
            &mut arm_scope,
            top_level_scope,
            &mut arm_env,
            doc,
            node_fonts,
            prev_before,
        );
        doc.active_expand_guard = saved_guard;
        let roots = res?;
        stamp_arm_nodes_guard(doc, start_node_idx, analyzed.parent_guard, arm_guard);

        for &r in &roots {
            doc.roots.push(r);
        }
        arm_roots.push((arm_id, roots));
    }

    wire_match_slot_ports(
        doc,
        analyzed.site_id,
        analyzed.slot_node_id,
        &arm_roots,
        prev_before,
        let_name.is_some(),
        m.span,
    )?;

    if let Some((lname, _type_ann)) = let_name {
        doc.get_node_mut(analyzed.slot_node_id).unwrap().var_name = Some(lname.as_str().to_string());
        global_scope
            .borrow_mut()
            .insert(lname.name, LexicalBinding::Node(analyzed.slot_node_id));
    }
    *last_root_id = Some(analyzed.slot_node_id);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn expand_top_level_arm_body(
    items: &[ContentItem],
    window_scope_ports: &[String],
    enums: &HashMap<String, EnumDef>,
    registry: &HashMap<String, Vec<ComponentDef>>,
    arm_scope: &mut HashMap<Symbol, LexicalBinding>,
    top_level_scope: &RefCell<HashMap<Symbol, LexicalBinding>>,
    arm_env: &mut HashMap<String, EnvEntry>,
    doc: &mut ExpandedDocument,
    node_fonts: &mut HashMap<NodeId, NodeId>,
    mut prev_id: Option<NodeId>,
) -> Result<Vec<NodeId>, CompileError> {
    let mut roots = Vec::new();
    let scope_cell = RefCell::new(arm_scope.clone());

    for item in items {
        match item {
            ContentItem::Node(elem) => {
                let elem_ctx = ElementContext {
                    parent_id: Some(NodeId::WINDOW),
                    parent_name: Some("window"),
                    prev_sibling_id: prev_id,
                    has_next_sibling: false,
                    parent_ports: window_scope_ports,
                    lexical_scope: &scope_cell,
                    top_level_scope,
                    env_scope: arm_env,
                    enclosing_component_id: None,
                    enclosing_num_children: 0,
                    enclosing_instantiated_children: None,
                    shadowed_ports: None,
                    is_let: false,
                    ambient_authored_ports: None,
                    enums,
                    active_scope_id: crate::compiler::scope::ScopeId::ROOT,
                    consumer_children: None,
                    in_paged_flow: false,
                    in_page_template: false,
                    in_unbreakable_flow_container: None,
                    enclosing_comp_ports: None,
                };
                let rid = super::expand_element(elem, &elem_ctx, registry, doc, node_fonts)?;
                roots.push(rid);
                prev_id = Some(rid);
            }
            ContentItem::Let(let_binding) => match &let_binding.value {
                None => {
                    scope_cell
                        .borrow_mut()
                        .insert(let_binding.name.name, LexicalBinding::Uninitialized);
                }
                Some(LetValue::Expr(raw_expr)) => {
                    let rewritten = {
                        let scope_borrow = scope_cell.borrow();
                        let scope_ctx = ScopeContext::for_window(
                            &doc.nodes,
                            &scope_borrow,
                            arm_env,
                            node_fonts,
                            enums,
                        );
                        let pre = super::typecheck::pre_coerce_ast_for_type(
                            raw_expr,
                            let_binding.type_annotation.as_ref(),
                        );
                        rewrite_expr(&pre, &scope_ctx)?
                    };
                    let rewritten =
                        coerce_typed_binding_expr(rewritten, let_binding.type_annotation.as_ref());
                    doc.push_local_binding(
                        rewritten.clone(),
                        let_binding
                            .type_annotation
                            .as_ref()
                            .map(|t| t.name.as_str().to_string()),
                        raw_expr.span(),
                    );
                    scope_cell
                        .borrow_mut()
                        .insert(let_binding.name.name, LexicalBinding::Expr(rewritten));
                }
                Some(LetValue::Node(elem)) => {
                    validate_node_type_annotation(
                        elem.name.as_str(),
                        elem.span,
                        let_binding.type_annotation.as_ref(),
                        enums,
                        registry,
                    )?;
                    let root_id = NodeId(doc.nodes.len());
                    scope_cell
                        .borrow_mut()
                        .insert(let_binding.name.name, LexicalBinding::Node(root_id));
                    let elem_ctx = ElementContext {
                        parent_id: Some(NodeId::WINDOW),
                        parent_name: Some("window"),
                        prev_sibling_id: prev_id,
                        has_next_sibling: false,
                        parent_ports: window_scope_ports,
                        lexical_scope: &scope_cell,
                        top_level_scope,
                        env_scope: arm_env,
                        enclosing_component_id: None,
                        enclosing_num_children: 0,
                        enclosing_instantiated_children: None,
                        shadowed_ports: None,
                        is_let: true,
                        ambient_authored_ports: None,
                        enums,
                        active_scope_id: crate::compiler::scope::ScopeId::ROOT,
                        consumer_children: None,
                        in_paged_flow: false,
                        in_page_template: false,
                        in_unbreakable_flow_container: None,
                        enclosing_comp_ports: None,
                    };
                    let rid = super::expand_element(elem, &elem_ctx, registry, doc, node_fonts)?;
                    doc.get_node_mut(rid).unwrap().var_name = Some(let_binding.name.as_str().to_string());
                    if elem.name.as_str() == "Font" {
                        node_fonts.insert(rid, rid);
                    }
                    roots.push(rid);
                    prev_id = Some(rid);
                }
                Some(LetValue::Match(nested)) => {
                    let mut nested_last = prev_id;
                    expand_top_level_structural_match(
                        nested,
                        Some((&let_binding.name, let_binding.type_annotation.as_ref())),
                        window_scope_ports,
                        enums,
                        registry,
                        &scope_cell,
                        top_level_scope,
                        arm_env,
                        doc,
                        node_fonts,
                        &mut nested_last,
                    )?;
                    if let Some(nr) = nested_last {
                        roots.push(nr);
                        prev_id = Some(nr);
                    }
                }
            },
            ContentItem::Env(env_binding) => {
                if let Some(raw_expr) = &env_binding.value {
                    let rewritten = {
                        let scope_borrow = scope_cell.borrow();
                        let scope_ctx = ScopeContext::for_window(
                            &doc.nodes,
                            &scope_borrow,
                            arm_env,
                            node_fonts,
                            enums,
                        );
                        let pre = super::typecheck::pre_coerce_ast_for_type(
                            raw_expr,
                            env_binding.type_annotation.as_ref(),
                        );
                        rewrite_expr(&pre, &scope_ctx)?
                    };
                    let rewritten =
                        coerce_typed_binding_expr(rewritten, env_binding.type_annotation.as_ref());
                    arm_env.insert(
                        env_binding.name.as_str().to_string(),
                        EnvEntry::Bound(rewritten.clone()),
                    );
                    scope_cell
                        .borrow_mut()
                        .insert(env_binding.name.name, LexicalBinding::Expr(rewritten));
                }
            }
            ContentItem::Assert(assert_dir) => {
                let mut deferred = Vec::new();
                let scope_borrow = scope_cell.borrow();
                let scope_ctx = ScopeContext::for_window(
                    &doc.nodes,
                    &scope_borrow,
                    arm_env,
                    node_fonts,
                    enums,
                );
                let const_env = HashMap::new();
                super::builtins::eval_or_defer_assert_directive(
                    NodeId::WINDOW,
                    assert_dir,
                    &scope_ctx,
                    &const_env,
                    Some(&scope_borrow),
                    doc.defer_non_structural_asserts,
                    &mut deferred,
                )?;
                for la in deferred {
                    doc.push_layout_assert(la);
                }
            }
            ContentItem::Match(nested) => {
                let mut nested_last = prev_id;
                expand_top_level_structural_match(
                    nested,
                    None,
                    window_scope_ports,
                    enums,
                    registry,
                    &scope_cell,
                    top_level_scope,
                    arm_env,
                    doc,
                    node_fonts,
                    &mut nested_last,
                )?;
                if let Some(nr) = nested_last {
                    roots.push(nr);
                    prev_id = Some(nr);
                }
            }
            ContentItem::Text(_)
            | ContentItem::InlineExpr(_)
            | ContentItem::ParagraphBreak(_)
            | ContentItem::Children(_)
            | ContentItem::Alias(_)
            | ContentItem::State(_) => {}
        }
    }
    *arm_scope = scope_cell.into_inner();
    Ok(roots)
}

/// Attaches a keyed component expanded inside a structural `\match` arm to its canonical
/// App-State Host node (Decision 2 — Option C: DAG State Host Indirection, persist-while-hidden).
pub(super) fn attach_keyed_state_host_if_needed(
    doc: &mut ExpandedDocument,
    comp_node_id: NodeId,
    comp_span: Span,
) -> Result<(), CompileError> {
    let active_guard = doc.active_expand_guard;
    if active_guard.is_unconditional() {
        return Ok(());
    }
    let Some(key) = doc.nodes[comp_node_id.0].key.clone() else {
        return Ok(());
    };
    let comp_name = doc.nodes[comp_node_id.0].name.clone();
    let root_match_site = doc.guards[active_guard.0 as usize]
        .choices
        .first()
        .map(|c| c.site);
    let host_key = (root_match_site, comp_name.clone(), key.format_key());

    // Check if an existing branch in this host group can be active simultaneously!
    if let Some((existing_host_id, existing_guards)) = doc.keyed_state_hosts.get(&host_key).cloned()
    {
        for (prev_guard, _) in &existing_guards {
            if doc.guards_compatible(*prev_guard, active_guard) {
                return Err(CompileError::DuplicateKeyInActiveBranch {
                    component: comp_name,
                    key: key.format_key(),
                    span: comp_span,
                });
            }
        }

        // Reuse the existing canonical App-State Host!
        let state_names: Vec<String> = doc.nodes[comp_node_id.0]
            .state_vars
            .keys()
            .cloned()
            .collect();
        for sname in state_names {
            // Rewire branch node's state port to read directly from the host node in the DAG!
            let host_ref = Expr::MemberAccess(MemberAccessExpr {
                target: Arc::new(Expr::Ident(Ident::from_node(existing_host_id, comp_span))),
                member: Ident::new(sname.as_str(), comp_span),
                span: comp_span,
            });
            doc.nodes[comp_node_id.0].ports.insert(sname, host_ref);
        }
        doc.nodes[comp_node_id.0].state_host = Some(existing_host_id);
        doc.keyed_state_hosts
            .get_mut(&host_key)
            .unwrap()
            .1
            .push((active_guard, comp_span));
        return Ok(());
    }

    // Create a new unconditional App-State Host node owning this key's `\state` & companion!
    let host_id = NodeId(doc.nodes.len());
    let mut host = ExpandedNode::new(host_id, comp_name, comp_span);
    host.is_state_host = true;
    host.is_component = true;
    host.guard = GuardId::UNCONDITIONAL;
    host.key = Some(key);
    host.component_path = doc.nodes[comp_node_id.0].component_path.clone();
    host.state_vars = Arc::clone(&doc.nodes[comp_node_id.0].state_vars);

    let mut host_port_types = HashMap::new();
    let state_names: Vec<String> = doc.nodes[comp_node_id.0]
        .state_vars
        .keys()
        .cloned()
        .collect();
    for sname in &state_names {
        if let Some(init_expr) = doc.nodes[comp_node_id.0].ports.get(sname).cloned() {
            host.ports.insert(sname.clone(), init_expr);
        }
        if let Some(ty) = doc.nodes[comp_node_id.0].port_types.get(sname) {
            host_port_types.insert(sname.clone(), ty.clone());
        }
        // Rewire branch node's state port to read directly from the host node in the DAG!
        let host_ref = Expr::MemberAccess(MemberAccessExpr {
            target: Arc::new(Expr::Ident(Ident::from_node(host_id, comp_span))),
            member: Ident::new(sname.as_str(), comp_span),
            span: comp_span,
        });
        doc.nodes[comp_node_id.0]
            .ports
            .insert(sname.clone(), host_ref);
    }
    host.port_types = Arc::new(host_port_types);
    doc.nodes.push(host);
    doc.nodes[comp_node_id.0].state_host = Some(host_id);
    doc.keyed_state_hosts
        .insert(host_key, (host_id, vec![(active_guard, comp_span)]));
    Ok(())
}
