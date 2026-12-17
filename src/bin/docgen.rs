use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::time::Duration;

use directedtype::docgen::{
    compile_doc_file, DocgenCompileOptions, DocgenFormat, HtmlOptions,
};
use notify::{EventKind, RecursiveMode, Watcher};

fn print_usage() {
    println!("DirectedType Documentation & Tutorial Compiler (docgen)");
    println!();
    println!("Compiles .dt.md Markdown templates containing ```dt render code blocks");
    println!("into standard .md and standalone .html files (with a floating sidebar TOC)");
    println!("plus rendered PNG images (in images/<doc>/).");
    println!();
    println!("Usage:");
    println!("  cargo docgen [FILES_OR_DIRS...] [OPTIONS]");
    println!();
    println!("Arguments:");
    println!("  [FILES_OR_DIRS...]       One or more .dt.md files or directories to scan");
    println!("                           (defaults to scanning 'docs/' if omitted)");
    println!();
    println!("Options:");
    println!("  --html                   Emit only standalone .html (skip .md)");
    println!("  --md-only                Emit only .md (skip .html)");
    println!("  --no-sidebar             Omit the floating sidebar TOC in HTML output");
    println!("  -o, --output <PATH>      Explicit output path (single file; .html sets HTML-only)");
    println!("  --html-output <PATH>     Explicit output .html path (when compiling a single file)");
    println!("  -w, --watch              Watch input .dt.md file(s) and recompile on save");
    println!("  -h, --help               Display this help message");
    println!();
    println!("Code Fence Syntax in .dt.md:");
    println!("  ```dt render [width=N] [height=N] [padding=N] [no-crop-marks|crop-marks=true|false]");
    println!("               [bg=#rrggbb|transparent] [side-by-side|hide-code] [name=slug] [alt=\"...\"]");
    println!("  ```dt compiles                  // Verifies the block compiles without rendering an image");
    println!("  ```dt compile-error             // Verifies the block fails to compile and displays the error");
    println!("  # \\use std:layout/VStack   // '# ' lines are compiled but hidden from output");
    println!("  \\Rect(x: 20px, y: 20px, width: 120px, height: 60px, color: #3b82f6)");
    println!("  ```");
    println!();
    println!("Table of Contents:");
    println!("  HTML output automatically includes a sticky floating sidebar TOC for headings.");
    println!("  Place `<!-- toc -->` anywhere in a .dt.md file to also insert an inline TOC.");
}

fn discover_dt_md_files(path: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if path.is_file() {
        out.push(path.to_path_buf());
        return Ok(());
    }
    if !path.exists() {
        return Err(format!("Path does not exist: '{}'", path.display()));
    }
    let entries = fs::read_dir(path)
        .map_err(|e| format!("Failed to read directory '{}': {e}", path.display()))?;
    let mut subpaths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    subpaths.sort();

    for p in subpaths {
        if p.is_dir() {
            discover_dt_md_files(&p, out)?;
        } else if p
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.ends_with(".dt.md"))
            .unwrap_or(false)
        {
            out.push(p);
        }
    }
    Ok(())
}

fn compile_targets(targets: &[PathBuf], options: &DocgenCompileOptions) -> bool {
    let mut all_ok = true;
    for input in targets {
        match compile_doc_file(input, options) {
            Ok(res) => {
                let mut written = Vec::new();
                if let Some(md) = &res.written_md {
                    written.push(md.display().to_string());
                }
                if let Some(html) = &res.written_html {
                    written.push(html.display().to_string());
                }
                println!(
                    "[docgen] Compiled {} -> {} ({} image{})",
                    input.display(),
                    written.join(", "),
                    res.rendered_images.len(),
                    if res.rendered_images.len() == 1 { "" } else { "s" }
                );
            }
            Err(e) => {
                eprintln!("[docgen] Error: {e}");
                all_ok = false;
            }
        }
    }
    all_ok
}

fn is_html_path(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"))
        .unwrap_or(false)
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut inputs: Vec<PathBuf> = Vec::new();
    let mut output_path: Option<PathBuf> = None;
    let mut html_output_path: Option<PathBuf> = None;
    let mut explicit_format: Option<DocgenFormat> = None;
    let mut sidebar_toc = true;
    let mut watch = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_usage();
                return;
            }
            "-w" | "--watch" => {
                watch = true;
            }
            "--html" | "--html-only" => {
                explicit_format = Some(DocgenFormat::Html);
            }
            "--md-only" | "--no-html" => {
                explicit_format = Some(DocgenFormat::Markdown);
            }
            "--no-sidebar" => {
                sidebar_toc = false;
            }
            "-o" | "--output" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("[docgen] Error: Missing value for --output");
                    std::process::exit(1);
                }
                output_path = Some(PathBuf::from(&args[i]));
            }
            "--html-output" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("[docgen] Error: Missing value for --html-output");
                    std::process::exit(1);
                }
                html_output_path = Some(PathBuf::from(&args[i]));
            }
            arg if arg.starts_with('-') => {
                eprintln!("[docgen] Error: Unrecognized option '{arg}'");
                print_usage();
                std::process::exit(1);
            }
            arg => {
                inputs.push(PathBuf::from(arg));
            }
        }
        i += 1;
    }

    if inputs.is_empty() {
        let default_docs = PathBuf::from("docs");
        if default_docs.exists() {
            inputs.push(default_docs);
        } else {
            inputs.push(PathBuf::from("."));
        }
    }

    let mut targets = Vec::new();
    for input in &inputs {
        if let Err(e) = discover_dt_md_files(input, &mut targets) {
            eprintln!("[docgen] Error: {e}");
            std::process::exit(1);
        }
    }

    if targets.is_empty() {
        println!(
            "[docgen] No *.dt.md files found in {}.",
            inputs
                .iter()
                .map(|p| format!("'{}'", p.display()))
                .collect::<Vec<_>>()
                .join(", ")
        );
        return;
    }

    if (output_path.is_some() || html_output_path.is_some()) && targets.len() > 1 {
        eprintln!(
            "[docgen] Error: --output / --html-output can only be used when compiling a single .dt.md file."
        );
        std::process::exit(1);
    }

    // Resolve output paths & format: `-o foo.html` acts as HTML output path
    let mut final_md_path = None;
    let mut final_html_path = html_output_path;
    let format = if let Some(out) = output_path {
        if is_html_path(&out) {
            final_html_path = Some(out);
            explicit_format.unwrap_or(DocgenFormat::Html)
        } else {
            final_md_path = Some(out);
            explicit_format.unwrap_or(DocgenFormat::Both)
        }
    } else {
        explicit_format.unwrap_or(DocgenFormat::Both)
    };

    let options = DocgenCompileOptions {
        format,
        output_md_path: final_md_path,
        output_html_path: final_html_path,
        html_options: HtmlOptions {
            title: None,
            sidebar_toc,
            site_nav: None,
        },
    };

    let ok = compile_targets(&targets, &options);
    if !ok && !watch {
        std::process::exit(1);
    }

    if watch {
        println!("[docgen] Watching for changes... (Press Ctrl+C to stop)");
        let (tx, rx) = channel();
        let mut watcher = notify::recommended_watcher(move |res| {
            let _ = tx.send(res);
        })
        .expect("Failed to create filesystem watcher");

        for input in &inputs {
            let watch_target = if input.is_file() {
                input.parent().unwrap_or(Path::new(".")).to_path_buf()
            } else {
                input.clone()
            };
            watcher
                .watch(&watch_target, RecursiveMode::Recursive)
                .expect("Failed to watch path");
        }

        while let Ok(Ok(event)) = rx.recv() {
            if matches!(event.kind, EventKind::Modify(_) | EventKind::Create(_)) {
                let is_doc_source = event.paths.iter().any(|p| {
                    p.file_name()
                        .and_then(|s| s.to_str())
                        .map(|s| s.ends_with(".dt.md") || s == "docgen.toml")
                        .unwrap_or(false)
                });
                if is_doc_source {
                    // Drain any rapid consecutive events
                    std::thread::sleep(Duration::from_millis(60));
                    while rx.try_recv().is_ok() {}
                    let mut refreshed_targets = Vec::new();
                    for input in &inputs {
                        let _ = discover_dt_md_files(input, &mut refreshed_targets);
                    }
                    compile_targets(&refreshed_targets, &options);
                }
            }
        }
    }
}
