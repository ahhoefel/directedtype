use crate::compiler::error::CompileError;
use crate::compiler::graph::{VarId, VarIndex, VariableGraph};
use crate::compiler::match_graph::{
    BranchArmKey, DiscreteVal, FactoredSchedule, GuardId, MatchArmId, SccRegionId,
    SccRegionSchedule, ScheduleStep, ScrutineeKey, ViewportDomain, ViewportRegionKey,
};
use crate::span::Span;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};

const PER_SCC_SPLIT_BUDGET: usize = 1024;

/// A deterministic, topologically sorted execution schedule for all variables in the graph.
#[derive(Debug, Clone, PartialEq)]
pub struct TopologicalSchedule {
    pub order: Vec<VarId>,
    pub order_indices: Vec<VarIndex>,
    /// Present when the document contains structural `\match` sites: condensation-DAG
    /// factored schedule with shared recursive `SccRegionSchedule` decision DAGs.
    pub factored: Option<FactoredSchedule>,
}

impl TopologicalSchedule {
    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, VarId> {
        self.order.iter()
    }
}

/// Runs the Tarjan SCC + condensation DAG path unconditionally, even when `graph.match_sites`
/// is empty. Useful for performance benchmarking against the Kahn fast path.
pub fn sort_graph_scc(graph: &VariableGraph) -> Result<TopologicalSchedule, CompileError> {
    sort_graph_with_structural_matches(graph)
}

/// Performs Kahn's algorithm on the variable graph to produce a topological evaluation schedule
/// or return a detailed cycle diagnostic error.
pub fn sort_graph(graph: &VariableGraph) -> Result<TopologicalSchedule, CompileError> {
    if !graph.match_sites.is_empty() && graph.upstream_idx.len() == graph.var_nodes.len() {
        return sort_graph_with_structural_matches(graph);
    }
    let num_vars = graph.var_nodes.len();
    if graph.upstream_idx.len() == num_vars {
        let mut in_degrees: Vec<u32> = graph
            .upstream_idx
            .iter()
            .map(|deps| deps.len() as u32)
            .collect();

        let mut ready: BinaryHeap<Reverse<VarIndex>> = in_degrees
            .iter()
            .enumerate()
            .filter(|(_, &deg)| deg == 0)
            .map(|(idx, _)| Reverse(VarIndex(idx as u32)))
            .collect();

        let mut order_indices = Vec::with_capacity(num_vars);

        while let Some(Reverse(curr_idx)) = ready.pop() {
            for &down_idx in &graph.downstream_idx[curr_idx.0 as usize] {
                let deg = &mut in_degrees[down_idx.0 as usize];
                *deg = deg.saturating_sub(1);
                if *deg == 0 {
                    ready.push(Reverse(down_idx));
                }
            }
            order_indices.push(curr_idx);
        }

        if order_indices.len() == num_vars {
            let order = order_indices
                .iter()
                .map(|&idx| graph.var_nodes[idx.0 as usize].id.clone())
                .collect();
            return Ok(TopologicalSchedule {
                order,
                order_indices,
                factored: None,
            });
        }
    }

    let mut in_degrees: HashMap<VarId, usize> = HashMap::with_capacity(num_vars);
    let mut downstream_map: HashMap<VarId, Vec<VarId>> = HashMap::with_capacity(num_vars);

    // 1. Calculate in-degrees and build temporary downstream adjacency list
    for (idx, vnode) in graph.var_nodes.iter().enumerate() {
        let deps = &graph.raw_upstream[idx];
        in_degrees.insert(vnode.id.clone(), deps.len());
        downstream_map.entry(vnode.id.clone()).or_default();
        for dep in deps {
            downstream_map
                .entry(dep.clone())
                .or_default()
                .push(vnode.id.clone());
        }
    }

    // 2. Queue all variables with in-degree 0 in a min-heap ordered by canonical string
    let mut ready: BinaryHeap<Reverse<(String, VarId)>> = in_degrees
        .iter()
        .filter(|(_, &deg)| deg == 0)
        .map(|(v, _)| Reverse((v.to_string(), v.clone())))
        .collect();

    let mut order = Vec::with_capacity(num_vars);

    // 3. Process ready queue
    while let Some(Reverse((_, current))) = ready.pop() {
        if let Some(downstream_list) = downstream_map.get(&current) {
            for downstream in downstream_list {
                if let Some(deg) = in_degrees.get_mut(downstream) {
                    *deg = deg.saturating_sub(1);
                    if *deg == 0 {
                        ready.push(Reverse((downstream.to_string(), downstream.clone())));
                    }
                }
            }
        }
        order.push(current);
    }

    // 4. Check for cycles
    if order.len() < num_vars {
        // Collect all nodes that were involved in cycles
        let remaining_nodes: HashSet<VarId> = in_degrees
            .iter()
            .filter(|(_, &deg)| deg > 0)
            .map(|(v, _)| v.clone())
            .collect();

        let cycle = find_cycle(&downstream_map, &remaining_nodes);
        let span = cycle
            .first()
            .and_then(|v| graph.get_variable(v))
            .map_or(Span::default(), |node| node.span);

        let mut node_info = graph.node_info.clone();
        for var_id in &cycle {
            if !node_info.contains_key(&var_id.node) {
                if let Some(var_node) = graph.get_variable(var_id) {
                    if var_node.span.line > 0 {
                        node_info.insert(
                            var_id.node,
                            crate::compiler::graph::GraphNodeInfo {
                                name: String::new(),
                                span: var_node.span,
                            },
                        );
                    }
                }
            }
        }

        return Err(CompileError::CyclicDependency {
            cycle,
            node_info,
            span,
        });
    }

    let order_indices = order
        .iter()
        .filter_map(|v| graph.lookup_var_index(v.node, &v.port))
        .collect();

    Ok(TopologicalSchedule {
        order,
        order_indices,
        factored: None,
    })
}

/// Finds a directed cycle among the set of remaining nodes using DFS.
fn find_cycle(
    downstream_map: &HashMap<VarId, Vec<VarId>>,
    remaining_nodes: &HashSet<VarId>,
) -> Vec<VarId> {
    let mut sorted_candidates: Vec<VarId> = remaining_nodes.iter().cloned().collect();
    sorted_candidates.sort_by_key(|v| v.to_string());

    let mut visited: HashSet<VarId> = HashSet::new();
    let mut on_path: HashSet<VarId> = HashSet::new();
    let mut path: Vec<VarId> = Vec::new();

    for start in sorted_candidates {
        if !visited.contains(&start) {
            if let Some(cycle) = dfs_cycle(
                &start,
                downstream_map,
                remaining_nodes,
                &mut visited,
                &mut on_path,
                &mut path,
            ) {
                return cycle;
            }
        }
    }

    // Fallback if no specific cycle could be isolated
    remaining_nodes.iter().cloned().collect()
}

fn dfs_cycle(
    current: &VarId,
    downstream_map: &HashMap<VarId, Vec<VarId>>,
    remaining_nodes: &HashSet<VarId>,
    visited: &mut HashSet<VarId>,
    on_path: &mut HashSet<VarId>,
    path: &mut Vec<VarId>,
) -> Option<Vec<VarId>> {
    visited.insert(current.clone());
    on_path.insert(current.clone());
    path.push(current.clone());

    if let Some(downstream_list) = downstream_map.get(current) {
        let mut sorted_downstream: Vec<VarId> = downstream_list
            .iter()
            .filter(|v| remaining_nodes.contains(v))
            .cloned()
            .collect();
        sorted_downstream.sort_by_key(|v| v.to_string());

        for neighbor in sorted_downstream {
            if on_path.contains(&neighbor) {
                // Found back edge, extract cycle
                let cycle_start = path.iter().position(|x| x == &neighbor).unwrap_or(0);
                let mut cycle = path[cycle_start..].to_vec();
                cycle.push(neighbor);
                return Some(cycle);
            }

            if !visited.contains(&neighbor) {
                if let Some(cycle) =
                    dfs_cycle(&neighbor, downstream_map, remaining_nodes, visited, on_path, path)
                {
                    return Some(cycle);
                }
            }
        }
    }

    path.pop();
    on_path.remove(current);
    None
}

// ============================================================================
// Structural `\match` SCC-Decomposed Cycle Analysis & Factored Scheduling
// ============================================================================

/// Active constraint context during recursive SCC-splitting (`check_and_schedule_scc`).
#[derive(Debug, Clone)]
struct ConstraintCtx {
    /// Active intersected viewport/print domain (initially `[min_w, inf) x [min_h, inf)`).
    viewport: ViewportDomain,
    /// Assigned discrete values for `ScrutineeKey::StateVar` / `ScrutineeKey::MatchSite`.
    discrete: BTreeMap<ScrutineeKey, DiscreteVal>,
}

impl ConstraintCtx {
    fn root(graph: &VariableGraph) -> Self {
        let min_w = graph
            .lookup_var_index(crate::compiler::expanded::NodeId::WINDOW, "min_width")
            .and_then(|idx| {
                crate::compiler::match_graph::eval_const_distance_px(
                    &graph.var_nodes[idx.0 as usize].equation,
                    96.0,
                )
            })
            .unwrap_or(0.0)
            .max(0.0);
        let min_h = graph
            .lookup_var_index(crate::compiler::expanded::NodeId::WINDOW, "min_height")
            .and_then(|idx| {
                crate::compiler::match_graph::eval_const_distance_px(
                    &graph.var_nodes[idx.0 as usize].equation,
                    96.0,
                )
            })
            .unwrap_or(0.0)
            .max(0.0);
        Self {
            viewport: ViewportDomain::full(min_w, min_h),
            discrete: BTreeMap::new(),
        }
    }

    /// Returns `true` if `guard_id` can still be satisfied under `self`.
    fn is_guard_compatible(&self, graph: &VariableGraph, guard_id: GuardId) -> bool {
        if guard_id.is_unconditional() {
            return true;
        }
        let guard = &graph.guards[guard_id.0 as usize];
        let mut local_vp = self.viewport.clone();
        let mut local_discrete: HashMap<ScrutineeKey, Vec<DiscreteVal>> = HashMap::new();

        for choice in &guard.choices {
            let Some(site) = graph.match_sites.get(choice.site.0 as usize) else {
                continue;
            };
            let Some(arm) = site.arms.iter().find(|a| a.arm_id == choice.arm) else {
                return false;
            };

            if let Some(ref arm_vp) = arm.viewport_domain {
                local_vp = local_vp.intersect(arm_vp);
                if local_vp.is_empty() {
                    return false;
                }
            }

            match &site.scrutinee_key {
                ScrutineeKey::StateVar(_) => {
                    if let Some(assigned) = self.discrete.get(&site.scrutinee_key) {
                        if !arm.matched_values.contains(assigned) {
                            return false;
                        }
                    } else if !arm.matched_values.is_empty() {
                        let entry = local_discrete
                            .entry(site.scrutinee_key.clone())
                            .or_insert_with(|| arm.matched_values.clone());
                        entry.retain(|v| arm.matched_values.contains(v));
                        if entry.is_empty() {
                            return false;
                        }
                    }
                }
                ScrutineeKey::MatchSite(_) => {
                    if let Some(assigned) = self.discrete.get(&site.scrutinee_key) {
                        if *assigned != DiscreteVal::Arm(choice.arm.0) {
                            return false;
                        }
                    }
                }
                ScrutineeKey::ViewportDomain => {}
            }
        }
        true
    }

    /// Returns `true` if `guard_id` is unconditionally FORCED active by `self`.
    fn is_guard_forced(&self, graph: &VariableGraph, guard_id: GuardId) -> bool {
        if guard_id.is_unconditional() {
            return true;
        }
        let guard = &graph.guards[guard_id.0 as usize];
        for choice in &guard.choices {
            let Some(site) = graph.match_sites.get(choice.site.0 as usize) else {
                return false;
            };
            let Some(arm) = site.arms.iter().find(|a| a.arm_id == choice.arm) else {
                return false;
            };
            match &site.scrutinee_key {
                ScrutineeKey::ViewportDomain => {
                    let Some(ref arm_vp) = arm.viewport_domain else {
                        return false;
                    };
                    if !self.viewport.is_subset_of(arm_vp) {
                        return false;
                    }
                }
                ScrutineeKey::StateVar(_) => {
                    let Some(assigned) = self.discrete.get(&site.scrutinee_key) else {
                        return false;
                    };
                    if !arm.matched_values.contains(assigned) {
                        return false;
                    }
                }
                ScrutineeKey::MatchSite(_) => {
                    let Some(assigned) = self.discrete.get(&site.scrutinee_key) else {
                        return false;
                    };
                    if *assigned != DiscreteVal::Arm(choice.arm.0) {
                        return false;
                    }
                }
            }
        }
        true
    }

    fn format_witness(&self) -> String {
        let mut parts = Vec::new();
        for (k, v) in &self.discrete {
            parts.push(format!("{k} = {v}"));
        }
        parts.push(format!("viewport: {}", self.viewport));
        parts.join(", ")
    }
}

/// Canonical memoization key for `(sub_scc_nodes, ctx_projected_to_sub_scc_scrutinees)`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SccMemoKey {
    nodes: Vec<u32>,
    projected_discrete: Vec<(ScrutineeKey, DiscreteVal)>,
    projected_vp: Option<Vec<ViewportRegionKey>>,
}

/// Result of computing Tarjan SCCs and condensation DAG on a node subset.
struct SubgraphCondensation {
    /// SCC components (`components[cid]` = sorted list of `VarIndex` in component `cid`).
    components: Vec<Vec<VarIndex>>,
    /// Whether `components[cid]` is non-trivial (`len > 1` or has a self-loop).
    is_nontrivial: Vec<bool>,
    /// Topological order of component IDs (`0..components.len()`).
    topo_comp_order: Vec<usize>,
}

/// Computes Tarjan's SCCs + condensation DAG topological order on `subset` using directed edges
/// `u -> v` (where `u` is upstream of `v`, i.e., `u` appears in `graph.upstream_idx[v]` and
/// `edge_filter(edge_guard)` is true). Runs iteratively in O(|V_sub| + |E_sub|).
fn compute_condensation(
    graph: &VariableGraph,
    subset: &[VarIndex],
    mut edge_filter: impl FnMut(GuardId) -> bool,
) -> SubgraphCondensation {
    let n = subset.len();
    let mut local_id: HashMap<VarIndex, usize> = HashMap::with_capacity(n);
    for (i, &v) in subset.iter().enumerate() {
        local_id.insert(v, i);
    }

    // Build filtered forward adjacency list `u -> v` (upstream -> downstream) inside `subset`.
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut has_self_loop = vec![false; n];

    for (v_local, &v_idx) in subset.iter().enumerate() {
        let up_vars = &graph.upstream_idx[v_idx.0 as usize];
        let up_guards = graph.upstream_edge_guards.get(v_idx.0 as usize);
        for (pos, &u_idx) in up_vars.iter().enumerate() {
            let g = up_guards
                .and_then(|gs| gs.get(pos).copied())
                .unwrap_or(GuardId::UNCONDITIONAL);
            if !edge_filter(g) {
                continue;
            }
            if let Some(&u_local) = local_id.get(&u_idx) {
                if u_local == v_local {
                    has_self_loop[u_local] = true;
                } else {
                    adj[u_local].push(v_local);
                }
            }
        }
    }

    // Iterative Tarjan's SCC algorithm
    let mut index_counter: u32 = 0;
    let mut indices = vec![u32::MAX; n];
    let mut lowlink = vec![0u32; n];
    let mut on_stack = vec![false; n];
    let mut tarjan_stack: Vec<usize> = Vec::with_capacity(n);
    let mut comp_of = vec![usize::MAX; n];
    let mut components: Vec<Vec<VarIndex>> = Vec::new();
    let mut is_nontrivial: Vec<bool> = Vec::new();

    // Explicit call stack: `(node, next_neighbor_idx)`
    let mut call_stack: Vec<(usize, usize)> = Vec::new();

    for start in 0..n {
        if indices[start] != u32::MAX {
            continue;
        }
        indices[start] = index_counter;
        lowlink[start] = index_counter;
        index_counter += 1;
        tarjan_stack.push(start);
        on_stack[start] = true;
        call_stack.push((start, 0));

        while let Some((v, next_i)) = call_stack.last_mut() {
            let v = *v;
            if *next_i < adj[v].len() {
                let w = adj[v][*next_i];
                *next_i += 1;
                if indices[w] == u32::MAX {
                    indices[w] = index_counter;
                    lowlink[w] = index_counter;
                    index_counter += 1;
                    tarjan_stack.push(w);
                    on_stack[w] = true;
                    call_stack.push((w, 0));
                } else if on_stack[w] {
                    lowlink[v] = lowlink[v].min(indices[w]);
                }
            } else {
                call_stack.pop();
                if let Some(&(parent, _)) = call_stack.last() {
                    lowlink[parent] = lowlink[parent].min(lowlink[v]);
                }
                if lowlink[v] == indices[v] {
                    let cid = components.len();
                    let mut comp = Vec::new();
                    let mut self_loop = false;
                    loop {
                        let w = tarjan_stack.pop().unwrap();
                        on_stack[w] = false;
                        comp_of[w] = cid;
                        if has_self_loop[w] {
                            self_loop = true;
                        }
                        comp.push(subset[w]);
                        if w == v {
                            break;
                        }
                    }
                    comp.sort_unstable();
                    let nontrivial = comp.len() > 1 || self_loop;
                    components.push(comp);
                    is_nontrivial.push(nontrivial);
                }
            }
        }
    }

    // Tarjan's SCC algorithm emits components in exact reverse topological order of the
    // condensation DAG (every downstream SCC finishes before any upstream SCC).
    let topo_comp_order: Vec<usize> = (0..components.len()).rev().collect();

    SubgraphCondensation {
        components,
        is_nontrivial,
        topo_comp_order,
    }
}

/// Extracts a concrete cycle of `VarId`s from a non-trivial SCC using edges matching `edge_filter`.
fn extract_cycle_in_subset(
    graph: &VariableGraph,
    subset: &[VarIndex],
    mut edge_filter: impl FnMut(GuardId) -> bool,
) -> Vec<VarId> {
    let subset_set: HashSet<VarIndex> = subset.iter().copied().collect();
    let mut downstream_map: HashMap<VarId, Vec<VarId>> = HashMap::with_capacity(subset.len());
    let mut remaining_nodes: HashSet<VarId> = HashSet::with_capacity(subset.len());

    for &v_idx in subset {
        let v_id = graph.var_nodes[v_idx.0 as usize].id;
        remaining_nodes.insert(v_id);
        downstream_map.entry(v_id).or_default();
        let up_vars = &graph.upstream_idx[v_idx.0 as usize];
        let up_guards = graph.upstream_edge_guards.get(v_idx.0 as usize);
        for (pos, &u_idx) in up_vars.iter().enumerate() {
            if !subset_set.contains(&u_idx) {
                continue;
            }
            let g = up_guards
                .and_then(|gs| gs.get(pos).copied())
                .unwrap_or(GuardId::UNCONDITIONAL);
            if !edge_filter(g) {
                continue;
            }
            let u_id = graph.var_nodes[u_idx.0 as usize].id;
            downstream_map.entry(u_id).or_default().push(v_id);
        }
    }
    find_cycle(&downstream_map, &remaining_nodes)
}

/// High-bit tag in `entries_rev` distinguishing a non-trivial SCC index from a singleton `VarIndex`.
const PASS1_MULTI_TAG: u32 = 1u32 << 31;

/// Single-pass iterative Tarjan's SCC directly over `&graph.downstream_idx` (`0..num_vars`).
///
/// Zero graph rebuilds, zero `HashMap`s, zero per-singleton heap allocations, and zero secondary
/// condensation Kahn sort: Tarjan's DFS inherently emits SCCs in exact reverse topological order
/// of the condensation DAG regardless of how many non-trivial SCCs exist.
fn tarjan_pass1_direct(graph: &VariableGraph) -> (Vec<u32>, Vec<Vec<VarIndex>>) {
    let n = graph.var_nodes.len();
    let downstream = &graph.downstream_idx;

    let mut index_counter: u32 = 0;
    let mut indices = vec![u32::MAX; n];
    let mut lowlink = vec![0u32; n];
    let mut on_stack = vec![0u8; n];
    let mut tarjan_stack: Vec<u32> = Vec::with_capacity(n.min(1024));
    // Explicit DFS call stack: `(node, next_neighbor_idx, had_self_loop)`.
    let mut call_stack: Vec<(u32, u32, bool)> = Vec::with_capacity(256);

    let mut entries_rev: Vec<u32> = Vec::with_capacity(n);
    let mut nontrivial_sccs: Vec<Vec<VarIndex>> = Vec::new();

    for start in 0..n {
        if indices[start] != u32::MAX {
            continue;
        }
        let s = start as u32;
        indices[start] = index_counter;
        lowlink[start] = index_counter;
        index_counter += 1;
        tarjan_stack.push(s);
        on_stack[start] = 1;
        call_stack.push((s, 0, false));

        while let Some(top) = call_stack.last_mut() {
            let v = top.0 as usize;
            let next_i = top.1 as usize;
            let neighbors = &downstream[v];
            if next_i < neighbors.len() {
                let w = neighbors[next_i].0 as usize;
                top.1 = (next_i + 1) as u32;
                if w == v {
                    top.2 = true;
                } else if indices[w] == u32::MAX {
                    indices[w] = index_counter;
                    lowlink[w] = index_counter;
                    index_counter += 1;
                    tarjan_stack.push(w as u32);
                    on_stack[w] = 1;
                    call_stack.push((w as u32, 0, false));
                } else if on_stack[w] != 0 {
                    let wi = indices[w];
                    if wi < lowlink[v] {
                        lowlink[v] = wi;
                    }
                }
            } else {
                let (v_u32, _, had_self_loop) = call_stack.pop().unwrap();
                let v = v_u32 as usize;
                let lv = lowlink[v];
                if let Some(parent) = call_stack.last() {
                    let p = parent.0 as usize;
                    if lv < lowlink[p] {
                        lowlink[p] = lv;
                    }
                }
                if lv == indices[v] {
                    // Check for trivial 1-node SCC without allocating any Vec.
                    let top_of_tarjan = *tarjan_stack.last().unwrap();
                    if top_of_tarjan == v_u32 && !had_self_loop {
                        tarjan_stack.pop();
                        on_stack[v] = 0;
                        entries_rev.push(v_u32);
                    } else {
                        let mut comp = Vec::new();
                        loop {
                            let w = tarjan_stack.pop().unwrap();
                            on_stack[w as usize] = 0;
                            comp.push(VarIndex(w));
                            if w == v_u32 {
                                break;
                            }
                        }
                        comp.sort_unstable();
                        let multi_idx = nontrivial_sccs.len() as u32;
                        nontrivial_sccs.push(comp);
                        entries_rev.push(PASS1_MULTI_TAG | multi_idx);
                    }
                }
            }
        }
    }

    (entries_rev, nontrivial_sccs)
}

/// Entry point for sorting and cycle-checking a `VariableGraph` containing structural `\match`es.
fn sort_graph_with_structural_matches(
    graph: &VariableGraph,
) -> Result<TopologicalSchedule, CompileError> {
    let num_vars = graph.var_nodes.len();

    // Pass 1: Direct single-pass Tarjan's SCC over `graph.downstream_idx` (no graph rebuilds,
    // no condensation Kahn pass; handles 0, 1, or many non-trivial SCCs via one unified path).
    let (entries_rev, nontrivial_sccs) = tarjan_pass1_direct(graph);

    let root_ctx = if nontrivial_sccs.is_empty() {
        None
    } else {
        Some(ConstraintCtx::root(graph))
    };

    let mut scc_regions: Vec<SccRegionSchedule> = Vec::new();
    let mut steps: Vec<ScheduleStep> = Vec::with_capacity(entries_rev.len());
    let mut flat_order_indices: Vec<VarIndex> = Vec::with_capacity(num_vars);

    for entry in entries_rev.into_iter().rev() {
        if entry & PASS1_MULTI_TAG == 0 {
            let v_idx = VarIndex(entry);
            steps.push(ScheduleStep::Single(v_idx));
            flat_order_indices.push(v_idx);
        } else {
            let scc = &nontrivial_sccs[(entry & !PASS1_MULTI_TAG) as usize];
            let mut memo: HashMap<SccMemoKey, SccRegionId> = HashMap::new();
            let mut budget = PER_SCC_SPLIT_BUDGET;
            let region_id = check_and_schedule_scc(
                graph,
                scc,
                root_ctx.as_ref().unwrap(),
                &mut memo,
                &mut scc_regions,
                &mut budget,
            )?;
            steps.push(ScheduleStep::SccRegion(region_id));
            flat_order_indices.extend_from_slice(scc);
        }
    }

    let order = flat_order_indices
        .iter()
        .map(|&idx| graph.var_nodes[idx.0 as usize].id)
        .collect();

    Ok(TopologicalSchedule {
        order,
        order_indices: flat_order_indices,
        factored: Some(FactoredSchedule { steps, scc_regions }),
    })
}

/// Collects all `ScrutineeKey`s appearing on compatible, non-forced edges inside `scc_nodes`,
/// weighted by edge frequency (for choosing a good branching scrutinee).
fn collect_unassigned_scrutinees_in_scc(
    graph: &VariableGraph,
    scc_nodes: &[VarIndex],
    ctx: &ConstraintCtx,
) -> HashMap<ScrutineeKey, usize> {
    let node_set: HashSet<VarIndex> = scc_nodes.iter().copied().collect();
    let mut counts: HashMap<ScrutineeKey, usize> = HashMap::new();

    for &v_idx in scc_nodes {
        let up_vars = &graph.upstream_idx[v_idx.0 as usize];
        let up_guards = graph.upstream_edge_guards.get(v_idx.0 as usize);
        for (pos, &u_idx) in up_vars.iter().enumerate() {
            if !node_set.contains(&u_idx) {
                continue;
            }
            let g_id = up_guards
                .and_then(|gs| gs.get(pos).copied())
                .unwrap_or(GuardId::UNCONDITIONAL);
            if g_id.is_unconditional()
                || !ctx.is_guard_compatible(graph, g_id)
                || ctx.is_guard_forced(graph, g_id)
            {
                continue;
            }
            for choice in &graph.guards[g_id.0 as usize].choices {
                if let Some(site) = graph.match_sites.get(choice.site.0 as usize) {
                    let already_fixed = match &site.scrutinee_key {
                        ScrutineeKey::ViewportDomain => site
                            .arms
                            .iter()
                            .find(|a| a.arm_id == choice.arm)
                            .and_then(|a| a.viewport_domain.as_ref())
                            .is_some_and(|d| ctx.viewport.is_subset_of(d)),
                        key => ctx.discrete.contains_key(key),
                    };
                    if !already_fixed {
                        *counts.entry(site.scrutinee_key.clone()).or_insert(0) += 1;
                    }
                }
            }
        }
    }
    counts
}

/// Builds a memoization key by projecting `ctx` onto ONLY the scrutinees referenced by
/// edges inside `scc_nodes`.
fn build_scc_memo_key(
    graph: &VariableGraph,
    scc_nodes: &[VarIndex],
    ctx: &ConstraintCtx,
) -> SccMemoKey {
    let node_set: HashSet<VarIndex> = scc_nodes.iter().copied().collect();
    let mut relevant_discrete: HashSet<ScrutineeKey> = HashSet::new();
    let mut touches_vp = false;

    for &v_idx in scc_nodes {
        let up_vars = &graph.upstream_idx[v_idx.0 as usize];
        let up_guards = graph.upstream_edge_guards.get(v_idx.0 as usize);
        for (pos, &u_idx) in up_vars.iter().enumerate() {
            if !node_set.contains(&u_idx) {
                continue;
            }
            let g_id = up_guards
                .and_then(|gs| gs.get(pos).copied())
                .unwrap_or(GuardId::UNCONDITIONAL);
            if g_id.is_unconditional() {
                continue;
            }
            for choice in &graph.guards[g_id.0 as usize].choices {
                if let Some(site) = graph.match_sites.get(choice.site.0 as usize) {
                    if site.scrutinee_key == ScrutineeKey::ViewportDomain {
                        touches_vp = true;
                    } else if ctx.discrete.contains_key(&site.scrutinee_key) {
                        relevant_discrete.insert(site.scrutinee_key.clone());
                    }
                }
            }
        }
    }

    let mut nodes: Vec<u32> = scc_nodes.iter().map(|v| v.0).collect();
    nodes.sort_unstable();

    let mut projected_discrete: Vec<(ScrutineeKey, DiscreteVal)> = relevant_discrete
        .into_iter()
        .filter_map(|k| ctx.discrete.get(&k).cloned().map(|v| (k, v)))
        .collect();
    projected_discrete.sort();

    let projected_vp = if touches_vp {
        Some(ctx.viewport.canonical_bits())
    } else {
        None
    };

    SccMemoKey {
        nodes,
        projected_discrete,
        projected_vp,
    }
}

/// Refines `ctx.viewport` into disjoint non-empty sub-domains induced by all viewport-driven
/// match arms appearing on compatible edges inside `scc_nodes`.
fn partition_viewport_domain_for_scc(
    graph: &VariableGraph,
    scc_nodes: &[VarIndex],
    ctx: &ConstraintCtx,
) -> Vec<ViewportDomain> {
    let node_set: HashSet<VarIndex> = scc_nodes.iter().copied().collect();
    let mut arm_doms: Vec<ViewportDomain> = Vec::new();

    for &v_idx in scc_nodes {
        let up_vars = &graph.upstream_idx[v_idx.0 as usize];
        let up_guards = graph.upstream_edge_guards.get(v_idx.0 as usize);
        for (pos, &u_idx) in up_vars.iter().enumerate() {
            if !node_set.contains(&u_idx) {
                continue;
            }
            let g_id = up_guards
                .and_then(|gs| gs.get(pos).copied())
                .unwrap_or(GuardId::UNCONDITIONAL);
            if g_id.is_unconditional() || !ctx.is_guard_compatible(graph, g_id) {
                continue;
            }
            for choice in &graph.guards[g_id.0 as usize].choices {
                if let Some(site) = graph.match_sites.get(choice.site.0 as usize) {
                    if site.scrutinee_key == ScrutineeKey::ViewportDomain {
                        for arm in &site.arms {
                            if let Some(ref d) = arm.viewport_domain {
                                let clipped = ctx.viewport.intersect(d);
                                if !clipped.is_empty() && !arm_doms.contains(&clipped) {
                                    arm_doms.push(clipped);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut parts: Vec<ViewportDomain> = vec![ctx.viewport.clone()];
    for d in &arm_doms {
        let mut next_parts = Vec::with_capacity(parts.len() * 2);
        for p in parts {
            let inside = p.intersect(d);
            let outside = p.difference(d);
            if !inside.is_empty() {
                next_parts.push(inside);
            }
            if !outside.is_empty() {
                next_parts.push(outside);
            }
        }
        parts = next_parts;
        if parts.len() > 64 {
            break;
        }
    }
    parts
}

/// Recursively verifies acyclicity of `scc_nodes` under `ctx` and constructs a shared
/// memoized `SccRegionSchedule` decision DAG.
fn check_and_schedule_scc(
    graph: &VariableGraph,
    scc_nodes: &[VarIndex],
    ctx: &ConstraintCtx,
    memo: &mut HashMap<SccMemoKey, SccRegionId>,
    regions: &mut Vec<SccRegionSchedule>,
    budget: &mut usize,
) -> Result<SccRegionId, CompileError> {
    // 0. Check sub-SCC memoization cache (keyed by `(sub_scc, projected_ctx)`).
    let memo_key = build_scc_memo_key(graph, scc_nodes, ctx);
    if let Some(&cached_id) = memo.get(&memo_key) {
        return Ok(cached_id);
    }

    // 1. Check whether ALREADY-FORCED edges inside `scc_nodes` under `ctx` form a cycle.
    let forced_cond = compute_condensation(graph, scc_nodes, |g| ctx.is_guard_forced(graph, g));
    if let Some(forced_cid) = forced_cond.is_nontrivial.iter().position(|&nt| nt) {
        let cycle = extract_cycle_in_subset(graph, &forced_cond.components[forced_cid], |g| {
            ctx.is_guard_forced(graph, g)
        });
        let span = cycle
            .first()
            .and_then(|v| graph.get_variable(v))
            .map_or(Span::default(), |n| n.span);
        return Err(CompileError::ConditionalCyclicDependency {
            cycle,
            node_info: graph.node_info.clone(),
            witness: ctx.format_witness(),
            span,
        });
    }

    // 2. Recompute condensation DAG using all COMPATIBLE edges under `ctx`.
    let compat_cond =
        compute_condensation(graph, scc_nodes, |g| ctx.is_guard_compatible(graph, g));
    let first_nontrivial = compat_cond.is_nontrivial.iter().position(|&nt| nt);
    if first_nontrivial.is_none() {
        // Shattered! All compatible edges form a DAG -> emit Leaf schedule.
        let topo_vars: Vec<VarIndex> = compat_cond
            .topo_comp_order
            .into_iter()
            .map(|cid| compat_cond.components[cid][0])
            .collect();
        let id = SccRegionId(regions.len() as u32);
        regions.push(SccRegionSchedule::Leaf(topo_vars));
        memo.insert(memo_key, id);
        return Ok(id);
    }

    // 3. Pick an unassigned ScrutineeKey appearing on non-forced compatible edges of the
    //    first surviving non-trivial sub-SCC (heuristic: highest edge frequency, tie-broken deterministically).
    let target_sub_scc = &compat_cond.components[first_nontrivial.unwrap()];
    let scrutinee_counts = collect_unassigned_scrutinees_in_scc(graph, target_sub_scc, ctx);
    let Some(scrutinee) = scrutinee_counts
        .into_iter()
        .max_by(|(k1, c1), (k2, c2)| c1.cmp(c2).then_with(|| k2.cmp(k1)))
        .map(|(k, _)| k)
    else {
        // Every remaining edge in this non-trivial SCC is compatible yet unbranched -> real cycle!
        let cycle = extract_cycle_in_subset(graph, target_sub_scc, |g| {
            ctx.is_guard_compatible(graph, g)
        });
        let span = cycle
            .first()
            .and_then(|v| graph.get_variable(v))
            .map_or(Span::default(), |n| n.span);
        return Err(CompileError::ConditionalCyclicDependency {
            cycle,
            node_info: graph.node_info.clone(),
            witness: ctx.format_witness(),
            span,
        });
    };

    // 4. Enumerate branches for `scrutinee`.
    let (scrutinee_var, branches): (Option<VarIndex>, Vec<(BranchArmKey, ConstraintCtx)>) =
        match &scrutinee {
            ScrutineeKey::ViewportDomain => {
                let parts = partition_viewport_domain_for_scc(graph, scc_nodes, ctx);
                let brs = parts
                    .into_iter()
                    .map(|dom| {
                        let mut next = ctx.clone();
                        next.viewport = dom.clone();
                        (BranchArmKey::Viewport(dom), next)
                    })
                    .collect();
                (None, brs)
            }
            ScrutineeKey::StateVar(var_id) => {
                let var_idx = graph.lookup_var_index_sym(var_id.node, var_id.port);
                let domain = graph
                    .match_sites
                    .iter()
                    .find(|s| s.scrutinee_key == scrutinee)
                    .map(|s| s.finite_domain.clone())
                    .unwrap_or_default();
                let brs = domain
                    .into_iter()
                    .map(|val| {
                        let mut next = ctx.clone();
                        next.discrete.insert(scrutinee.clone(), val.clone());
                        (BranchArmKey::Discrete(val), next)
                    })
                    .collect();
                (var_idx, brs)
            }
            ScrutineeKey::MatchSite(site_id) => {
                let active_var = graph.slot_active_arm_vars.get(site_id.0 as usize).copied();
                let arm_ids: Vec<MatchArmId> = graph
                    .match_sites
                    .get(site_id.0 as usize)
                    .map(|s| s.arms.iter().map(|a| a.arm_id).collect())
                    .unwrap_or_default();
                let brs = arm_ids
                    .into_iter()
                    .map(|arm_id| {
                        let mut next = ctx.clone();
                        next.discrete
                            .insert(scrutinee.clone(), DiscreteVal::Arm(arm_id.0));
                        (BranchArmKey::SiteArm(*site_id, arm_id), next)
                    })
                    .collect();
                (active_var, brs)
            }
        };

    let mut arms_out: Vec<(BranchArmKey, Vec<ScheduleStep>)> = Vec::with_capacity(branches.len());

    for (arm_key, next_ctx) in branches {
        if *budget == 0 {
            let span = scc_nodes
                .first()
                .map(|v| graph.var_nodes[v.0 as usize].span)
                .unwrap_or_default();
            return Err(CompileError::MatchCycleAnalysisBudgetExceeded {
                budget: PER_SCC_SPLIT_BUDGET,
                span,
            });
        }
        *budget -= 1;

        let branch_cond =
            compute_condensation(graph, scc_nodes, |g| next_ctx.is_guard_compatible(graph, g));
        let mut branch_steps = Vec::with_capacity(branch_cond.topo_comp_order.len());
        for cid in branch_cond.topo_comp_order {
            if !branch_cond.is_nontrivial[cid] {
                branch_steps.push(ScheduleStep::Single(branch_cond.components[cid][0]));
            } else {
                let child_id = check_and_schedule_scc(
                    graph,
                    &branch_cond.components[cid],
                    &next_ctx,
                    memo,
                    regions,
                    budget,
                )?;
                branch_steps.push(ScheduleStep::SccRegion(child_id));
            }
        }
        arms_out.push((arm_key, branch_steps));
    }

    let id = SccRegionId(regions.len() as u32);
    regions.push(SccRegionSchedule::Branch {
        scrutinee,
        scrutinee_var,
        arms: arms_out,
    });
    memo.insert(memo_key, id);
    Ok(id)
}
