use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use directedtype::compiler::{
    build_variable_graph_with_window, evaluate_graph_with_state, expand_document_with_resolver,
    invalidate_and_reevaluate, resolve_layout, sort_graph, sort_graph_scc,
    verify_layout_assertions, CompiledDocument, FsResolver, VarId, VerifyOptions,
};
use directedtype::compiler::value::Value;
use directedtype::component::ComponentRegistry;
use directedtype::parse as parse_document;

#[derive(Default)]
struct PhaseTimings {
    parse: Duration,
    expand: Duration,
    graph: Duration,
    topo_kahn: Duration,
    topo_scc: Duration,
    eval_flat: Duration,
    eval_factored: Duration,
    verify: Duration,
    layout: Duration,
    incr_flat: Duration,
    incr_factored: Duration,
    nodes: usize,
    vars: usize,
    match_sites: usize,
    scc_regions: usize,
}

fn bench_file_kahn_vs_scc(
    label: &str,
    path: &Path,
    width: f64,
    height: f64,
    warmup: usize,
    iters: usize,
) {
    let src = fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let base_dir = path.parent().unwrap_or(Path::new("."));
    let resolver = FsResolver;
    let verify_opts = VerifyOptions::default();

    // Warmup
    for _ in 0..warmup {
        let doc = parse_document(&src).unwrap();
        let expanded = expand_document_with_resolver(&doc, base_dir, &resolver).unwrap();
        let graph = build_variable_graph_with_window(&expanded, width, height).unwrap();
        let sched = sort_graph(&graph).unwrap();
        let values = evaluate_graph_with_state(&graph, &sched, &HashMap::new()).unwrap();
        let _ = resolve_layout(&expanded, values);
    }

    let mut t = PhaseTimings::default();
    let mut last_graph = None;
    let mut last_sched_kahn = None;
    let mut last_sched_scc = None;
    let mut last_values = None;

    for _ in 0..iters {
        let p0 = Instant::now();
        let doc = parse_document(&src).unwrap();
        let p1 = Instant::now();
        let expanded = expand_document_with_resolver(&doc, base_dir, &resolver).unwrap();
        let p2 = Instant::now();
        let graph = build_variable_graph_with_window(&expanded, width, height).unwrap();
        let p3 = Instant::now();
        let sched_kahn = sort_graph(&graph).unwrap();
        let p4 = Instant::now();
        let sched_scc = sort_graph_scc(&graph).unwrap();
        let p5 = Instant::now();
        let values_flat = evaluate_graph_with_state(&graph, &sched_kahn, &HashMap::new()).unwrap();
        let p6 = Instant::now();
        let values_fact = evaluate_graph_with_state(&graph, &sched_scc, &HashMap::new()).unwrap();
        let p7 = Instant::now();
        let _ = verify_layout_assertions(
            &expanded,
            &graph,
            &sched_kahn,
            &values_flat,
            width,
            height,
            &verify_opts,
        )
        .unwrap();
        let p8 = Instant::now();
        let layout = resolve_layout(&expanded, values_fact.clone());
        let p9 = Instant::now();

        t.parse += p1 - p0;
        t.expand += p2 - p1;
        t.graph += p3 - p2;
        t.topo_kahn += p4 - p3;
        t.topo_scc += p5 - p4;
        t.eval_flat += p6 - p5;
        t.eval_factored += p7 - p6;
        t.verify += p8 - p7;
        t.layout += p9 - p8;
        t.nodes = layout.nodes.len();
        t.vars = graph.var_nodes.len();
        t.match_sites = graph.match_sites.len();
        t.scc_regions = sched_scc
            .factored
            .as_ref()
            .map_or(0, |f| f.scc_regions.len());

        last_graph = Some(graph);
        last_sched_kahn = Some(sched_kahn);
        last_sched_scc = Some(sched_scc);
        last_values = Some(values_flat);
    }

    // Incremental re-evaluation benchmark: perturb window.width back and forth
    let graph = last_graph.unwrap();
    let sched_kahn = last_sched_kahn.unwrap();
    let sched_scc = last_sched_scc.unwrap();
    let mut vals_flat = last_values.clone().unwrap();
    let mut vals_fact = last_values.unwrap();
    let dirty = [VarId::new(directedtype::compiler::NodeId::WINDOW, "width")];
    let incr_iters = 50usize;
    for i in 0..incr_iters {
        let w = if i % 2 == 0 { width + 20.0 } else { width };
        let mut overrides = HashMap::new();
        overrides.insert(dirty[0], Value::Distance(w));

        let i0 = Instant::now();
        let _ = invalidate_and_reevaluate(&graph, &sched_kahn, &mut vals_flat, &dirty, &overrides)
            .unwrap();
        let i1 = Instant::now();
        let _ = invalidate_and_reevaluate(&graph, &sched_scc, &mut vals_fact, &dirty, &overrides)
            .unwrap();
        let i2 = Instant::now();

        t.incr_flat += i1 - i0;
        t.incr_factored += i2 - i1;
    }

    let ms = |d: Duration, n: usize| d.as_secs_f64() * 1000.0 / n as f64;
    let kahn_ms = ms(t.topo_kahn, iters);
    let scc_ms = ms(t.topo_scc, iters);
    let eval_f_ms = ms(t.eval_flat, iters);
    let eval_s_ms = ms(t.eval_factored, iters);
    let incr_f_ms = ms(t.incr_flat, incr_iters);
    let incr_s_ms = ms(t.incr_factored, incr_iters);

    println!("\n=== {label} ({iters} iters, warm) ===");
    println!(
        "Nodes: {}, DAG Vars: {}, Match Sites: {}, SCC Regions: {}",
        t.nodes, t.vars, t.match_sites, t.scc_regions
    );
    println!("  Parse:                 {:>8.3} ms/iter", ms(t.parse, iters));
    println!("  Expand AST:            {:>8.3} ms/iter", ms(t.expand, iters));
    println!("  Build Graph:           {:>8.3} ms/iter", ms(t.graph, iters));
    println!(
        "  Topo Sort (Kahn):      {:>8.3} ms/iter",
        kahn_ms
    );
    println!(
        "  Topo Sort (Forced SCC):{:>8.3} ms/iter  ({:.2}x vs Kahn)",
        scc_ms,
        if kahn_ms > 0.0 { scc_ms / kahn_ms } else { 0.0 }
    );
    println!(
        "  Eval DAG (Flat):       {:>8.3} ms/iter",
        eval_f_ms
    );
    println!(
        "  Eval DAG (Factored):   {:>8.3} ms/iter  ({:.2}x vs Flat)",
        eval_s_ms,
        if eval_f_ms > 0.0 { eval_s_ms / eval_f_ms } else { 0.0 }
    );
    println!("  Verify Asserts:        {:>8.3} ms/iter", ms(t.verify, iters));
    println!("  Resolve Layout:        {:>8.3} ms/iter", ms(t.layout, iters));
    println!(
        "  Incr Resize (Flat):    {:>8.3} ms/iter",
        incr_f_ms
    );
    println!(
        "  Incr Resize (Factored):{:>8.3} ms/iter  ({:.2}x vs Flat)",
        incr_s_ms,
        if incr_f_ms > 0.0 { incr_s_ms / incr_f_ms } else { 0.0 }
    );
}

fn bench_source_workload<F>(
    label: &str,
    src: &str,
    width: f64,
    height: f64,
    warmup: usize,
    iters: usize,
    mut toggle_fn: F,
    toggle_iters: usize,
) where
    F: FnMut(&mut CompiledDocument, usize),
{
    let registry = ComponentRegistry::standard();
    let resolver = FsResolver;
    let base_dir = Path::new(".");
    let verify_opts = VerifyOptions::default();

    for _ in 0..warmup {
        let doc = parse_document(src).unwrap();
        let _ = CompiledDocument::compile_with_registry_and_options(
            &doc,
            width,
            height,
            96.0,
            base_dir,
            &resolver,
            &registry,
            &verify_opts,
        )
        .unwrap();
    }

    let mut parse_t = Duration::ZERO;
    let mut expand_t = Duration::ZERO;
    let mut graph_t = Duration::ZERO;
    let mut topo_t = Duration::ZERO;
    let mut eval_t = Duration::ZERO;
    let mut verify_t = Duration::ZERO;
    let mut layout_t = Duration::ZERO;
    let mut nodes = 0;
    let mut vars = 0;
    let mut match_sites = 0;
    let mut scc_regions = 0;

    for _ in 0..iters {
        let p0 = Instant::now();
        let doc = parse_document(src).unwrap();
        let p1 = Instant::now();
        let expanded = expand_document_with_resolver(&doc, base_dir, &resolver).unwrap();
        let p2 = Instant::now();
        let graph = build_variable_graph_with_window(&expanded, width, height).unwrap();
        let p3 = Instant::now();
        let sched = sort_graph(&graph).unwrap();
        let p4 = Instant::now();
        let values = evaluate_graph_with_state(&graph, &sched, &HashMap::new()).unwrap();
        let p5 = Instant::now();
        let _ = verify_layout_assertions(
            &expanded,
            &graph,
            &sched,
            &values,
            width,
            height,
            &verify_opts,
        )
        .unwrap();
        let p6 = Instant::now();
        let layout = resolve_layout(&expanded, values);
        let p7 = Instant::now();

        parse_t += p1 - p0;
        expand_t += p2 - p1;
        graph_t += p3 - p2;
        topo_t += p4 - p3;
        eval_t += p5 - p4;
        verify_t += p6 - p5;
        layout_t += p7 - p6;
        nodes = layout.nodes.len();
        vars = graph.var_nodes.len();
        match_sites = graph.match_sites.len();
        scc_regions = sched.factored.as_ref().map_or(0, |f| f.scc_regions.len());
    }

    // Measure runtime incremental toggle (`set_state` or `resize_window`)
    let doc = parse_document(src).unwrap();
    let mut compiled = CompiledDocument::compile_with_registry_and_options(
        &doc,
        width,
        height,
        96.0,
        base_dir,
        &resolver,
        &registry,
        &verify_opts,
    )
    .unwrap();
    for i in 0..5 {
        toggle_fn(&mut compiled, i);
    }
    let t0 = Instant::now();
    for i in 0..toggle_iters {
        toggle_fn(&mut compiled, i);
    }
    let toggle_total = t0.elapsed();

    let ms = |d: Duration, n: usize| d.as_secs_f64() * 1000.0 / n as f64;
    let total = parse_t + expand_t + graph_t + topo_t + eval_t + verify_t + layout_t;

    println!("\n=== {label} ({iters} compile iters, {toggle_iters} toggle iters) ===");
    println!(
        "Nodes: {nodes}, DAG Vars: {vars}, Match Sites: {match_sites}, SCC Regions: {scc_regions}"
    );
    println!("  Parse:          {:>8.3} ms/iter", ms(parse_t, iters));
    println!("  Expand AST:     {:>8.3} ms/iter", ms(expand_t, iters));
    println!("  Build Graph:    {:>8.3} ms/iter", ms(graph_t, iters));
    println!("  Topo Sort (SCC):{:>8.3} ms/iter", ms(topo_t, iters));
    println!("  Eval DAG:       {:>8.3} ms/iter", ms(eval_t, iters));
    println!("  Verify Asserts: {:>8.3} ms/iter", ms(verify_t, iters));
    println!("  Resolve Layout: {:>8.3} ms/iter", ms(layout_t, iters));
    println!("  Total Compile:  {:>8.3} ms/iter", ms(total, iters));
    println!(
        "  Runtime Toggle: {:>8.3} ms/iter ({:.1} us/iter)",
        ms(toggle_total, toggle_iters),
        toggle_total.as_secs_f64() * 1_000_000.0 / toggle_iters as f64
    );
}

#[test]
#[ignore]
fn bench_non_match_kahn_vs_forced_scc() {
    bench_file_kahn_vs_scc(
        "examples/dag_flow.dt",
        Path::new("examples/dag_flow.dt"),
        900.0,
        700.0,
        5,
        100,
    );
    bench_file_kahn_vs_scc(
        "examples/material_gallery.dt",
        Path::new("examples/material_gallery.dt"),
        1200.0,
        900.0,
        3,
        30,
    );
    bench_file_kahn_vs_scc(
        "examples/alice/alice.dt",
        Path::new("examples/alice/alice.dt"),
        800.0,
        600.0,
        1,
        3,
    );
}

#[test]
#[ignore]
fn bench_structural_match_scc_workloads() {
    // 1. Responsive VStackStretch / HStackStretch direction flip
    let responsive_src = r#"
    \use "components/Media.dt"
    \use "components/layout/VStackStretch.dt"
    \use "components/layout/HStackStretch.dt"

    \Window(min_width: 320px, min_height: 400px)

    \let screen: WindowClass = match {
        window.width < 600px => WindowClass.Compact,
        _ => WindowClass.Expanded,
    };

    \match screen {
        WindowClass.Compact => \VStackStretch(x: 0px, y: 0px, width: window.width, gap: 10px) {
            \Rect(height: 60px, color: #ff0000)
            \Rect(height: 80px, color: #00ff00)
            \Rect(height: 50px, color: #0000ff)
        },
        WindowClass.Medium | WindowClass.Expanded => \HStackStretch(x: 0px, y: 0px, width: window.width, height: 100px, gap: 20px) {
            \Rect(width: 200px, color: #ff0000)
            \Rect(width: 300px, color: #00ff00)
            \Rect(width: 150px, color: #0000ff)
        },
    }
    "#;
    bench_source_workload(
        "Responsive VStackStretch/HStackStretch Flip",
        responsive_src,
        480.0,
        600.0,
        5,
        100,
        |doc, i| {
            let w = if i % 2 == 0 { 900.0 } else { 480.0 };
            doc.resize_window(w, 600.0).unwrap();
        },
        200,
    );

    // 2. 100 independent stateful buttons (2^100 states, 0 SCC regions)
    let make_buttons = |n: usize| -> String {
        let mut s = String::from(
            r#"
        \Component StatefulBtn(x: Distance, y: Distance) {
            \state pressed: Boolean = false;
            \match pressed {
                true => \Rect(x: x, y: y, width: 60px, height: 24px, color: #2563eb),
                false => \Rect(x: x, y: y, width: 60px, height: 24px, color: #e2e8f0),
            }
        }
        "#,
        );
        for i in 0..n {
            s.push_str(&format!(
                "\\StatefulBtn(x: {}px, y: {}px)\n",
                (i % 20) * 65,
                (i / 20) * 28
            ));
        }
        s
    };

    let btn_100 = make_buttons(100);
    bench_source_workload(
        "100 Independent Stateful Buttons (2^100 states)",
        &btn_100,
        1400.0,
        800.0,
        3,
        30,
        |doc, i| {
            let btn_id = doc
                .layout
                .nodes
                .iter()
                .filter(|n| n.name == "StatefulBtn")
                .nth(42)
                .unwrap()
                .id;
            doc.set_state(btn_id, "pressed", Value::Bool(i % 2 == 0))
                .unwrap();
        },
        100,
    );

    let btn_500 = make_buttons(500);
    bench_source_workload(
        "500 Independent Stateful Buttons (2^500 states)",
        &btn_500,
        1400.0,
        1000.0,
        2,
        10,
        |doc, i| {
            let btn_id = doc
                .layout
                .nodes
                .iter()
                .filter(|n| n.name == "StatefulBtn")
                .nth(250)
                .unwrap()
                .id;
            doc.set_state(btn_id, "pressed", Value::Bool(i % 2 == 0))
                .unwrap();
        },
        50,
    );

    // 3. 10 independent VStack/HStack flip widgets + 100 stateful buttons (2^110 states)
    let mut mixed = String::from(
        r#"
    \use "components/layout/VStackStretch.dt"
    \use "components/layout/HStackStretch.dt"

    \Component StatefulBtn(x: Distance, y: Distance) {
        \state pressed: Boolean = false;
        \match pressed {
            true => \Rect(x: x, y: y, width: 40px, height: 20px, color: #2563eb),
            false => \Rect(x: x, y: y, width: 40px, height: 20px, color: #cbd5e1),
        }
    }

    \Component FlipWidget(x: Distance, y: Distance) {
        \state is_row: Boolean = false;
        \match is_row {
            false => \VStackStretch(x: x, y: y, width: 200px, gap: 4px) {
                \Rect(height: 20px, color: #ff0000)
                \Rect(height: 20px, color: #00ff00)
            },
            true => \HStackStretch(x: x, y: y, width: 200px, height: 40px, gap: 4px) {
                \Rect(width: 90px, color: #ff0000)
                \Rect(width: 90px, color: #00ff00)
            },
        }
    }
    "#,
    );
    for i in 0..10 {
        mixed.push_str(&format!("\\FlipWidget(x: 0px, y: {}px)\n", i * 60));
    }
    for i in 0..100 {
        mixed.push_str(&format!(
            "\\StatefulBtn(x: {}px, y: {}px)\n",
            250 + (i % 10) * 50,
            (i / 10) * 25
        ));
    }
    bench_source_workload(
        "10 Flip Widgets + 100 Buttons (2^110 states)",
        &mixed,
        1000.0,
        800.0,
        2,
        20,
        |doc, i| {
            let wid = doc
                .layout
                .nodes
                .iter()
                .filter(|n| n.name == "FlipWidget")
                .nth(5)
                .unwrap()
                .id;
            doc.set_state(wid, "is_row", Value::Bool(i % 2 == 0))
                .unwrap();
        },
        100,
    );

    // 4. Bidirectional vertical chains (single giant SCC, solved via sub-SCC memoization)
    let build_chain = |n: usize| -> String {
        let mut s = String::from("\\Component Chain() {\n");
        for i in 0..(n - 1) {
            s.push_str(&format!("    \\state dir_{i}: Boolean = true;\n"));
        }
        for i in 0..(n - 1) {
            s.push_str(&format!(
                "    \\let fwd_{i} = \\match dir_{i} {{\n\
                 \x20       true => \\Box(x: 0px, y: 0px, width: v_{i}.width + 1px, height: 10px) {{}},\n\
                 \x20       false => \\Box(x: 0px, y: 0px, width: 10px, height: 10px) {{}},\n\
                 \x20   }};\n"
            ));
            s.push_str(&format!(
                "    \\let bwd_{i} = \\match dir_{i} {{\n\
                 \x20       true => \\Box(x: 0px, y: 0px, width: 10px, height: 10px) {{}},\n\
                 \x20       false => \\Box(x: 0px, y: 0px, width: v_{next}.width + 1px, height: 10px) {{}},\n\
                 \x20   }};\n",
                next = i + 1
            ));
        }
        for i in 0..n {
            let mut terms = Vec::new();
            if i > 0 {
                terms.push(format!("fwd_{}.width", i - 1));
            }
            if i + 1 < n {
                terms.push(format!("bwd_{i}.width"));
            }
            s.push_str(&format!(
                "    \\let v_{i} = \\Box(x: 0px, y: 0px, width: {}, height: 10px) {{}};\n",
                terms.join(" + ")
            ));
        }
        s.push_str("}\n\\Chain()\n");
        s
    };

    let chain_12 = build_chain(12);
    bench_source_workload(
        "12-Node Bidirectional Chain (1 Giant SCC, 2^11 states, memoized)",
        &chain_12,
        800.0,
        600.0,
        3,
        30,
        |doc, i| {
            let cid = doc
                .layout
                .nodes
                .iter()
                .find(|n| n.name == "Chain")
                .unwrap()
                .id;
            doc.set_state(cid, "dir_5", Value::Bool(i % 2 == 0))
                .unwrap();
        },
        100,
    );

    let chain_24 = build_chain(24);
    bench_source_workload(
        "24-Node Bidirectional Chain (1 Giant SCC, 2^23 states, memoized)",
        &chain_24,
        800.0,
        600.0,
        2,
        15,
        |doc, i| {
            let cid = doc
                .layout
                .nodes
                .iter()
                .find(|n| n.name == "Chain")
                .unwrap()
                .id;
            doc.set_state(cid, "dir_11", Value::Bool(i % 2 == 0))
                .unwrap();
        },
        100,
    );

    // 4b. Large graph (500 buttons = ~24k vars) WITH 1 giant non-trivial SCC (12-node chain)
    let large_with_scc = format!("{btn_500}\n{chain_12}");
    bench_source_workload(
        "Large Graph (500 Buttons + 12-Node Chain: ~25k vars, 1 Giant Non-Trivial SCC)",
        &large_with_scc,
        1400.0,
        1000.0,
        2,
        10,
        |doc, i| {
            let btn_id = doc
                .layout
                .nodes
                .iter()
                .filter(|n| n.name == "StatefulBtn")
                .nth(250)
                .unwrap()
                .id;
            doc.set_state(btn_id, "pressed", Value::Bool(i % 2 == 0))
                .unwrap();
        },
        50,
    );

    // 5. Variable-arity / empty-arm `{}` relay chain (20 consecutive optional siblings in VStack)
    let mut relay = String::from(
        r#"
    \use "components/layout/VStack.dt"
    \Component RelayDemo() {
    "#,
    );
    for i in 0..20 {
        relay.push_str(&format!("    \\state show_{i}: Boolean = true;\n"));
    }
    relay.push_str("    \\VStack(x: 0px, y: 0px, gap: 8px) {\n");
    for i in 0..20 {
        relay.push_str(&format!(
            "        \\match show_{i} {{\n\
             \x20           true => \\Rect(width: 100px, height: 20px, color: #3b82f6),\n\
             \x20           false => {{}},\n\
             \x20       }}\n"
        ));
    }
    relay.push_str("    }\n}\n\\RelayDemo()\n");
    bench_source_workload(
        "20 Consecutive Optional Empty-Arm {} Siblings in VStack (O(N) Relay)",
        &relay,
        800.0,
        800.0,
        3,
        30,
        |doc, i| {
            let rid = doc
                .layout
                .nodes
                .iter()
                .find(|n| n.name == "RelayDemo")
                .unwrap()
                .id;
            doc.set_state(rid, "show_10", Value::Bool(i % 2 == 0))
                .unwrap();
        },
        100,
    );
}
