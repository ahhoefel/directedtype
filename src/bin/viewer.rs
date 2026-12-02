use std::env;
use std::fs;
use std::path::PathBuf;

use directedtype::parser::parse_document_with_file;
use directedtype::render::{
    run_viewer_with_compiled_file, HeadlessRenderer, SceneOptions, ViewerConfig,
};
use vello::peniko::Color;

fn print_usage() {
    println!("DirectedType Layout Engine & Vello Viewer");
    println!("Usage:");
    println!("  viewer [FILE] [OPTIONS]");
    println!();
    println!("Options:");
    println!("  -o, --output <PATH>   Render headless directly to PNG file");
    println!("  -w, --width <INT>     Viewport width in pixels (default: 800)");
    println!("  -h, --height <INT>    Viewport height in pixels (default: 600)");
    println!("  -d, --dump-dom              Print evaluated DOM tree to stdout and exit");
    println!("      --assert-level <LEVEL>  Layout assert level: off, geometric, critical, sample (default: geometric)");
    println!("      --strict-asserts        Treat unverifiable layout assert warnings as errors");
    println!("      --assert-samples <N>    Viewport sample count for --assert-level sample (default: 9)");
    println!("      --assert-viewports <LIST> Extra WxH viewports to check, comma-separated");
    println!("      --help                  Display this help message");
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();

    let mut file_path: Option<PathBuf> = None;
    let mut output_path: Option<PathBuf> = None;
    let mut width: u32 = 800;
    let mut height: u32 = 600;
    let mut dump_dom = false;
    let mut verify_options = directedtype::compiler::VerifyOptions::default();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" => {
                print_usage();
                return Ok(());
            }
            "-d" | "--dump-dom" => {
                dump_dom = true;
            }
            "-o" | "--output" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("Error: Missing value for --output");
                    std::process::exit(1);
                }
                output_path = Some(PathBuf::from(&args[i]));
            }
            "-w" | "--width" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("Error: Missing value for --width");
                    std::process::exit(1);
                }
                width = args[i].parse().unwrap_or(800);
            }
            "-h" | "--height" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("Error: Missing value for --height");
                    std::process::exit(1);
                }
                height = args[i].parse().unwrap_or(600);
            }
            arg if directedtype::compiler::verify::apply_verify_cli_flag(
                arg,
                &args,
                &mut i,
                &mut verify_options,
            )
            .unwrap_or_else(|e| {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }) => {}
            arg if !arg.starts_with('-') && file_path.is_none() => {
                file_path = Some(PathBuf::from(arg));
            }
            unknown => {
                eprintln!("Warning: Unrecognized argument '{}'", unknown);
            }
        }
        i += 1;
    }

    let file_path = file_path.unwrap_or_else(|| PathBuf::from("examples/demo.dt"));
    directedtype::compiler::text::prewarm_font_context();
    println!("Loading DirectedType document: {}", file_path.display());

    let source = fs::read_to_string(&file_path)
        .map_err(|e| format!("Failed to read file '{}': {e}", file_path.display()))?;

    println!("Parsing document...");
    let doc = parse_document_with_file(&source, &file_path)
        .map_err(|e| format!("Parse error in '{}': {e}", file_path.display()))?;

    let base_dir = file_path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let resolver = directedtype::compiler::FsResolver;
    let mut registry = directedtype::component::ComponentRegistry::standard();
    registry.auto_discover_wasm(&file_path, &resolver);
    registry.auto_discover_wasm_for_document(&doc, &file_path, &resolver);

    use std::io::Write;
    print!("Evaluating DAG layout ({}x{})...", width, height);
    let _ = std::io::stdout().flush();
    let eval_start = std::time::Instant::now();
    let compiled = directedtype::compiler::CompiledDocument::compile_with_registry_and_options(
        &doc,
        width as f64,
        height as f64,
        96.0,
        base_dir,
        &resolver,
        &registry,
        &verify_options,
    )
    .map_err(|e| format!("Layout evaluation error in '{}': {e}", file_path.display()))?;
    println!(" {:.2}s", eval_start.elapsed().as_secs_f64());
    for warning in compiled.warnings() {
        eprintln!("Warning: {warning}");
    }
    let layout = compiled.layout();

    println!(
        "Successfully resolved {} layout nodes across topological schedule.",
        layout.nodes.len()
    );

    if dump_dom {
        println!();
        layout.print_dom();
        return Ok(());
    }

    let scene_options = SceneOptions {
        background: Some(Color::from_rgba8(248, 250, 252, 255)),
        ..Default::default()
    };

    if let Some(out_path) = output_path {
        println!(
            "Rendering headless to {} ({}x{})...",
            out_path.display(),
            width,
            height
        );
        let mut renderer = HeadlessRenderer::new()?;
        renderer.render_layout_to_file(&layout, width, height, &scene_options, &out_path)?;
        println!("Headless render complete: {}", out_path.display());
    } else {
        println!("Launching interactive native window viewer ({}x{})...", width, height);
        println!("  Controls: Press 'd' to dump DOM tree to stdout, 'q' or Esc to exit.");
        let config = ViewerConfig {
            title: format!("DirectedType - {}", file_path.file_name().unwrap_or_default().to_string_lossy()),
            width,
            height,
            scene_options,
            show_nav_bar: true,
            ..Default::default()
        };
        run_viewer_with_compiled_file(file_path, doc, compiled, registry, config)?;
    }

    Ok(())
}
