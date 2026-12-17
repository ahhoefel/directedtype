pub mod html;

use std::fs;
use std::path::{Path, PathBuf};

use vello::kurbo::{Affine, Cap, Line, Stroke};
use vello::peniko::{Brush, Color};
use vello::Scene;

pub use html::{
    expand_markdown_toc, extract_headings, render_markdown_to_html_page, slugify_heading,
    HtmlOptions, SiteNav, SiteNavPage, SiteNavSection, TocEntry,
};

use crate::compiler::{CompiledDocument, FsResolver, ResolvedLayout};
use crate::component::ComponentRegistry;
use crate::parser::{parse_document, parse_document_with_file};
use crate::render::color::parse_color;
use crate::render::{HeadlessRenderer, SceneOptions};

/// Compilation / rendering mode for a ```dt code block in a `.dt.md` template.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DocBlockMode {
    /// Emits the ```dt code block verbatim without compiling or rendering.
    #[default]
    Plain,
    /// Compiles the ```dt code block and asserts that it compiles without error (no image rendered).
    Compiles,
    /// Compiles the ```dt code block, asserts that it fails to compile, and outputs the error message.
    CompileError,
    /// Compiles and renders the ```dt code block to a PNG image and embeds it in the Markdown output.
    Render,
}

/// Layout presentation mode for a rendered `.dt` code block in generated Markdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DocBlockLayout {
    /// Emits the ```dt code block followed by the rendered image below it.
    #[default]
    Stacked,
    /// Emits a two-column HTML `<table>` with the ```dt code block on the left and image on the right.
    SideBySide,
    /// Emits only the rendered image without the code block.
    ImageOnly,
}

/// Fixed logical gap (in px) between each page corner and the inner tip of its crop marks.
pub const CROP_MARK_GAP: f64 = 4.0;
/// Fixed logical length (in px) of each printer crop mark line.
pub const CROP_MARK_LENGTH: f64 = 10.0;
/// Fixed logical outer margin (in px) between the outer tip of a crop mark and the image edge.
pub const CROP_MARK_OUTER_MARGIN: f64 = 4.0;
/// Total fixed logical padding (in px) added to each side of a rendered `dt render` page for crop marks.
pub const CROP_MARK_PADDING: u32 = 18;
const CROP_MARK_STROKE_WIDTH: f64 = 1.0;
const CROP_MARK_COLOR: Color = Color::from_rgb8(0x64, 0x74, 0x8b);

/// Parsed configuration options from a ```` ```dt ... ```` code fence info string.
#[derive(Debug, Clone, PartialEq)]
pub struct DocBlockOptions {
    pub mode: DocBlockMode,
    pub render: bool,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub padding: u32,
    pub crop_marks: bool,
    pub background: Option<Color>,
    pub scale_factor: f64,
    pub layout: DocBlockLayout,
    pub name: Option<String>,
    pub alt: Option<String>,
}

impl Default for DocBlockOptions {
    fn default() -> Self {
        Self {
            mode: DocBlockMode::Plain,
            render: false,
            width: None,
            height: None,
            padding: 0,
            crop_marks: true,
            background: Some(Color::WHITE),
            scale_factor: 2.0,
            layout: DocBlockLayout::Stacked,
            name: None,
            alt: None,
        }
    }
}

impl DocBlockOptions {
    /// Returns the effective logical padding (in px) added around the page bounds.
    /// When `crop_marks` is enabled, guarantees at least `CROP_MARK_PADDING` so crop marks fit cleanly.
    pub fn effective_padding(&self) -> u32 {
        if self.crop_marks {
            self.padding.max(CROP_MARK_PADDING)
        } else {
            self.padding
        }
    }

    /// Parses space-separated attributes after `dt` on a code fence line, e.g.:
    /// `dt render width=500 height=200 padding=16 no-crop-marks bg=#f8fafc side-by-side name=intro alt="Intro box"`
    pub fn parse_info_string(info: &str) -> Result<Option<Self>, String> {
        let trimmed = info.trim();
        let mut chars = trimmed.chars();
        // Check if it starts with "dt" followed by end-of-string or whitespace
        if !trimmed.starts_with("dt") {
            return Ok(None);
        }
        let after_dt = &trimmed[2..];
        if !after_dt.is_empty() && !after_dt.starts_with(char::is_whitespace) {
            return Ok(None);
        }
        let _ = &mut chars;

        let mut opts = DocBlockOptions::default();
        let tokens = tokenize_fence_attrs(after_dt.trim());

        for token in tokens {
            if token == "render" {
                opts.mode = DocBlockMode::Render;
                opts.render = true;
            } else if token == "compiles" || token == "compile" {
                opts.mode = DocBlockMode::Compiles;
                opts.render = false;
            } else if token == "compile-error" || token == "compile_error" {
                opts.mode = DocBlockMode::CompileError;
                opts.render = false;
            } else if token == "norender" || token == "ignore" {
                opts.mode = DocBlockMode::Plain;
                opts.render = false;
            } else if token == "side-by-side" || token == "side_by_side" {
                opts.layout = DocBlockLayout::SideBySide;
            } else if token == "hide-code" || token == "hide_code" || token == "image-only" || token == "image_only" {
                opts.layout = DocBlockLayout::ImageOnly;
            } else if token == "crop-marks" || token == "crop_marks" {
                opts.crop_marks = true;
            } else if token == "no-crop-marks" || token == "no_crop_marks" {
                opts.crop_marks = false;
            } else if let Some((key, val)) = token.split_once('=') {
                match key {
                    "width" | "w" => {
                        opts.width = Some(parse_px_u32(val, key)?);
                    }
                    "height" | "h" => {
                        opts.height = Some(parse_px_u32(val, key)?);
                    }
                    "padding" | "pad" => {
                        opts.padding = parse_px_u32(val, key)?;
                    }
                    "crop-marks" | "crop_marks" => {
                        opts.crop_marks = parse_bool_attr(val, key)?;
                    }
                    "scale" => {
                        let s: f64 = val
                            .parse()
                            .map_err(|_| format!("Invalid scale value '{val}'"))?;
                        if s <= 0.0 {
                            return Err(format!("scale must be positive, got '{val}'"));
                        }
                        opts.scale_factor = s;
                    }
                    "bg" | "background" => {
                        if val.eq_ignore_ascii_case("transparent") || val.eq_ignore_ascii_case("none") {
                            opts.background = None;
                        } else {
                            opts.background = Some(parse_color(val));
                        }
                    }
                    "layout" => match val {
                        "stacked" | "below" => opts.layout = DocBlockLayout::Stacked,
                        "side-by-side" | "side_by_side" => opts.layout = DocBlockLayout::SideBySide,
                        "image-only" | "hide-code" => opts.layout = DocBlockLayout::ImageOnly,
                        other => {
                            return Err(format!(
                                "Unknown layout '{other}' (expected 'stacked', 'side-by-side', or 'hide-code')"
                            ))
                        }
                    },
                    "name" | "id" => {
                        if val.is_empty() {
                            return Err("Image name cannot be empty".to_string());
                        }
                        opts.name = Some(val.to_string());
                    }
                    "alt" => {
                        opts.alt = Some(val.to_string());
                    }
                    other => {
                        return Err(format!("Unknown dt code fence attribute '{other}={val}'"));
                    }
                }
            } else {
                return Err(format!("Unknown dt code fence attribute '{token}'"));
            }
        }

        Ok(Some(opts))
    }
}

fn parse_px_u32(val: &str, key: &str) -> Result<u32, String> {
    let stripped = val.strip_suffix("px").unwrap_or(val);
    stripped
        .parse::<u32>()
        .map_err(|_| format!("Invalid {key} value '{val}' (expected positive integer)"))
}

fn parse_bool_attr(val: &str, key: &str) -> Result<bool, String> {
    match val.to_ascii_lowercase().as_str() {
        "true" | "on" | "yes" | "1" => Ok(true),
        "false" | "off" | "no" | "0" => Ok(false),
        _ => Err(format!(
            "Invalid {key} value '{val}' (expected 'true' or 'false')"
        )),
    }
}

/// Splits fence attributes by whitespace while respecting quoted strings (e.g. `alt="Hello world"`).
fn tokenize_fence_attrs(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut quote_char = '"';

    for ch in input.chars() {
        if in_quotes {
            if ch == quote_char {
                in_quotes = false;
            } else {
                current.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            in_quotes = true;
            quote_char = ch;
        } else if ch.is_whitespace() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// Splits a raw `.dt` code block into `(compiler_source, display_source)` by processing
/// Rustdoc-style `# ` hidden lines:
/// - Lines whose trimmed start is `# ` (or whose trimmed content is `#`) have the `# ` removed
///   in `compiler_source` and are omitted from `display_source`.
/// - Lines whose trimmed start is `## ` are unescaped to `# ` in both `compiler_source` and `display_source`.
pub fn split_hidden_lines(raw_code: &str) -> (String, String) {
    let mut compiler_lines = Vec::new();
    let mut display_lines = Vec::new();

    for line in raw_code.lines() {
        let trimmed_start = line.trim_start();
        let leading_ws = &line[..line.len() - trimmed_start.len()];

        if trimmed_start == "#" {
            compiler_lines.push(String::new());
        } else if let Some(rest) = trimmed_start.strip_prefix("# ") {
            compiler_lines.push(format!("{leading_ws}{rest}"));
        } else if let Some(rest) = trimmed_start.strip_prefix("## ") {
            let unescaped = format!("{leading_ws}# {rest}");
            compiler_lines.push(unescaped.clone());
            display_lines.push(unescaped);
        } else {
            compiler_lines.push(line.to_string());
            display_lines.push(line.to_string());
        }
    }

    (compiler_lines.join("\n"), display_lines.join("\n"))
}

/// Maps a trailing ` (line:col)` suffix in an error message from `compiler_source` line numbers
/// to `display_source` line numbers when `# ` hidden lines are present.
fn remap_error_line_to_display(err_msg: &str, raw_code: &str) -> String {
    let mut map = vec![1usize];
    let mut display_line = 0usize;
    let mut has_hidden = false;
    for line in raw_code.lines() {
        let trimmed = line.trim_start();
        if trimmed == "#" || trimmed.starts_with("# ") {
            has_hidden = true;
        } else {
            display_line += 1;
        }
        map.push(display_line.max(1));
    }
    if !has_hidden {
        return err_msg.to_string();
    }
    if let Some(open_paren) = err_msg.rfind(" (") {
        if err_msg.ends_with(')') {
            let inner = &err_msg[open_paren + 2..err_msg.len() - 1];
            if let Some((line_str, col_str)) = inner.split_once(':') {
                if let (Ok(comp_line), Ok(col)) = (line_str.parse::<usize>(), col_str.parse::<usize>()) {
                    let disp_line = map.get(comp_line).copied().unwrap_or(comp_line);
                    return format!("{} ({disp_line}:{col})", &err_msg[..open_paren]);
                }
            }
        }
    }
    err_msg.to_string()
}

/// Computes the 1x logical viewport `(width, height)` (including effective padding)
/// and `scroll_offset` for a `ResolvedLayout` according to `DocBlockOptions`
/// (auto-sizing to content bounds when `width` or `height` is omitted).
pub fn compute_logical_geometry(layout: &ResolvedLayout, opts: &DocBlockOptions) -> (u32, u32, (f64, f64)) {
    let eff_pad = opts.effective_padding();
    let pad = eff_pad as f64;

    if let (Some(w), Some(h)) = (opts.width, opts.height) {
        let total_w = (w + 2 * eff_pad).max(1);
        let total_h = (h + 2 * eff_pad).max(1);
        return (total_w, total_h, (-pad, -pad));
    }

    // Collect bounding box of all rendered primitives (or non-window spatial nodes if no primitives).
    // When `crop_marks` is enabled, we use exact `node.rect` bounds (without half-border inflation)
    // so elements aligned to `(0, 0)` keep exact page edges collinear with the printer crop marks.
    // When `crop_marks` is disabled and `padding == 0`, include half-border extents so strokes don't clip.
    let include_half_border = !opts.crop_marks;
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    let mut found_any = false;
    for node in &layout.nodes {
        if !node.is_paint_primitive() && node.name != "PadOut" && node.name != "Box" {
            continue;
        }
        let half_border = if !include_half_border {
            0.0
        } else if node.name == "Rect" || node.name == "Image" {
            node.properties
                .get("border_width")
                .or_else(|| node.properties.get("stroke_width"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0)
                .max(0.0)
                / 2.0
        } else if node.name == "Line" {
            node.properties
                .get("thickness")
                .or_else(|| node.properties.get("stroke_width"))
                .or_else(|| node.properties.get("border_width"))
                .and_then(|v| v.as_f64())
                .unwrap_or(1.0)
                .max(0.0)
                / 2.0
        } else {
            0.0
        };
        let x0 = node.rect.x - half_border;
        let y0 = node.rect.y - half_border;
        let x1 = node.rect.x + node.rect.width + half_border;
        let y1 = node.rect.y + node.rect.height + half_border;

        if x1 > x0 || y1 > y0 {
            min_x = min_x.min(x0);
            min_y = min_y.min(y0);
            max_x = max_x.max(x1);
            max_y = max_y.max(y1);
            found_any = true;
        }
    }

    if !found_any {
        for node in &layout.nodes {
            if node.id.is_window() {
                continue;
            }
            if node.rect.width > 0.0 || node.rect.height > 0.0 {
                min_x = min_x.min(node.rect.x);
                min_y = min_y.min(node.rect.y);
                max_x = max_x.max(node.rect.x + node.rect.width);
                max_y = max_y.max(node.rect.y + node.rect.height);
                found_any = true;
            }
        }
    }

    if !found_any {
        let w = opts.width.unwrap_or(400) + 2 * eff_pad;
        let h = opts.height.unwrap_or(100) + 2 * eff_pad;
        return (w.max(1), h.max(1), (-pad, -pad));
    }

    // Determine horizontal geometry
    let (final_w, scroll_x) = if let Some(w) = opts.width {
        ((w + 2 * eff_pad).max(1), -pad)
    } else if min_x >= 0.0 && min_x <= 64.0 {
        // Content is positioned near the left origin (0..=64px): preserve origin (0,0) and add symmetric right margin `min_x`
        let auto_w = (max_x + min_x).ceil().max(1.0) as u32 + 2 * eff_pad;
        (auto_w, -pad)
    } else {
        // Content has negative coordinates or was centered far inside the default window: crop around [min_x..max_x]
        let content_w = (max_x - min_x).ceil().max(1.0) as u32 + 2 * eff_pad;
        (content_w, min_x - pad)
    };

    // Determine vertical geometry
    let (final_h, scroll_y) = if let Some(h) = opts.height {
        ((h + 2 * eff_pad).max(1), -pad)
    } else if min_y >= 0.0 && min_y <= 64.0 {
        // Content is positioned near the top origin (0..=64px): preserve origin (0,0) and add symmetric bottom margin `min_y`
        let auto_h = (max_y + min_y).ceil().max(1.0) as u32 + 2 * eff_pad;
        (auto_h, -pad)
    } else {
        // Content has negative coordinates or was centered far inside the default window: crop around [min_y..max_y]
        let content_h = (max_y - min_y).ceil().max(1.0) as u32 + 2 * eff_pad;
        (content_h, min_y - pad)
    };

    (final_w, final_h, (scroll_x, scroll_y))
}

/// Appends printer crop marks to a scaled `vello::Scene` outside the page rectangle
/// `[padding, padding] .. [logical_w - padding, logical_h - padding]`.
///
/// The 8 short line segments (2 per corner) align collinearly with the four edges of the page.
pub fn append_crop_marks(
    scene: &mut Scene,
    logical_w: u32,
    logical_h: u32,
    padding: u32,
    scale_factor: f64,
) {
    let pad = padding as f64;
    let left = pad;
    let top = pad;
    let right = (logical_w as f64) - pad;
    let bottom = (logical_h as f64) - pad;

    if right <= left || bottom <= top {
        return;
    }

    let gap = CROP_MARK_GAP;
    let len = CROP_MARK_LENGTH;

    let lines = [
        // Top-left corner
        Line::new((left, top - gap - len), (left, top - gap)),
        Line::new((left - gap - len, top), (left - gap, top)),
        // Top-right corner
        Line::new((right, top - gap - len), (right, top - gap)),
        Line::new((right + gap, top), (right + gap + len, top)),
        // Bottom-left corner
        Line::new((left, bottom + gap), (left, bottom + gap + len)),
        Line::new((left - gap - len, bottom), (left - gap, bottom)),
        // Bottom-right corner
        Line::new((right, bottom + gap), (right, bottom + gap + len)),
        Line::new((right + gap, bottom), (right + gap + len, bottom)),
    ];

    let scale = if scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let transform = Affine::scale(scale);
    let stroke = Stroke::new(CROP_MARK_STROKE_WIDTH).with_caps(Cap::Butt);
    let brush = Brush::Solid(CROP_MARK_COLOR);

    for line in &lines {
        scene.stroke(&stroke, transform, &brush, None, line);
    }
}

/// Computes the physical render viewport `(width, height)` (scaled by `opts.scale_factor`) and `scroll_offset`
/// for a `ResolvedLayout` according to `DocBlockOptions`.
pub fn compute_render_geometry(layout: &ResolvedLayout, opts: &DocBlockOptions) -> (u32, u32, (f64, f64)) {
    let (logical_w, logical_h, scroll) = compute_logical_geometry(layout, opts);
    let scale = opts.scale_factor;
    let scaled_w = ((logical_w as f64) * scale).ceil().max(1.0) as u32;
    let scaled_h = ((logical_h as f64) * scale).ceil().max(1.0) as u32;
    (scaled_w, scaled_h, scroll)
}

/// Output format(s) emitted when compiling a `.dt.md` document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DocgenFormat {
    /// Emit only Markdown (`.md`).
    Markdown,
    /// Emit only standalone HTML (`.html`).
    Html,
    /// Emit both Markdown (`.md`) and standalone HTML (`.html`).
    #[default]
    Both,
}

impl DocgenFormat {
    pub fn emits_markdown(self) -> bool {
        matches!(self, DocgenFormat::Markdown | DocgenFormat::Both)
    }

    pub fn emits_html(self) -> bool {
        matches!(self, DocgenFormat::Html | DocgenFormat::Both)
    }
}

/// Options for compiling a `.dt.md` file to disk.
#[derive(Debug, Clone, Default)]
pub struct DocgenCompileOptions {
    pub format: DocgenFormat,
    pub output_md_path: Option<PathBuf>,
    pub output_html_path: Option<PathBuf>,
    pub html_options: HtmlOptions,
}

/// Output summary from compiling a `.dt.md` file.
#[derive(Debug, Clone)]
pub struct DocgenOutput {
    pub markdown: String,
    pub html: Option<String>,
    pub written_md: Option<PathBuf>,
    pub written_html: Option<PathBuf>,
    pub rendered_images: Vec<PathBuf>,
}

/// Derives the default output `.md` path for a given `.dt.md` input path.
/// For example: `docs/tutorial.dt.md` -> `docs/tutorial.md`.
pub fn default_output_md_path(input_path: &Path) -> PathBuf {
    let file_name = input_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("output.md");
    if let Some(stem) = file_name.strip_suffix(".dt.md") {
        input_path.with_file_name(format!("{stem}.md"))
    } else if file_name.ends_with(".md") {
        input_path.with_file_name(format!("{file_name}.out.md"))
    } else {
        input_path.with_extension("md")
    }
}

/// Derives the default output `.html` path for a given `.dt.md` input path.
/// For example: `docs/tutorial/intro.dt.md` -> `docs/tutorial/intro.html`.
pub fn default_output_html_path(input_path: &Path) -> PathBuf {
    let file_name = input_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("output.html");
    if let Some(stem) = file_name.strip_suffix(".dt.md") {
        input_path.with_file_name(format!("{stem}.html"))
    } else {
        input_path.with_extension("html")
    }
}

/// Derives the document stem used for the `images/<stem>/` subfolder.
pub fn doc_stem_from_path(input_path: &Path) -> String {
    let file_name = input_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("doc");
    if let Some(stem) = file_name.strip_suffix(".dt.md") {
        stem.to_string()
    } else {
        input_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("doc")
            .to_string()
    }
}

/// Compiles a `.dt.md` file on disk according to `options` (Markdown, HTML, or both)
/// and writes rendered PNG images into `images/<doc>/`.
pub fn compile_doc_file(
    input_path: &Path,
    options: &DocgenCompileOptions,
) -> Result<DocgenOutput, String> {
    let source = fs::read_to_string(input_path)
        .map_err(|e| format!("Failed to read '{}': {e}", input_path.display()))?;

    let out_md = if options.format.emits_markdown() {
        Some(
            options
                .output_md_path
                .clone()
                .unwrap_or_else(|| default_output_md_path(input_path)),
        )
    } else {
        None
    };

    let out_html = if options.format.emits_html() {
        Some(
            options
                .output_html_path
                .clone()
                .unwrap_or_else(|| match &out_md {
                    Some(md_path) if options.output_md_path.is_some() => {
                        md_path.with_extension("html")
                    }
                    _ => default_output_html_path(input_path),
                }),
        )
    } else {
        None
    };

    let primary_out = out_md
        .as_deref()
        .or(out_html.as_deref())
        .unwrap_or(input_path);
    let out_parent = primary_out.parent().unwrap_or_else(|| Path::new("."));
    let doc_stem = doc_stem_from_path(input_path);
    let image_dir = out_parent.join("images").join(&doc_stem);
    let rel_image_prefix = format!("images/{doc_stem}");

    let base_dir = input_path.parent().unwrap_or_else(|| Path::new("."));

    let mut renderer: Option<HeadlessRenderer> = None;
    let mut output = compile_markdown_str(
        &source,
        input_path,
        base_dir,
        &image_dir,
        &rel_image_prefix,
        &mut renderer,
    )?;

    let raw_markdown = output.markdown.clone();
    let expanded_markdown = expand_markdown_toc(&raw_markdown);
    output.markdown = expanded_markdown;

    if let Some(md_path) = out_md {
        if let Some(parent) = md_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!("Failed to create output directory '{}': {e}", parent.display())
                })?;
            }
        }
        fs::write(&md_path, &output.markdown)
            .map_err(|e| format!("Failed to write '{}': {e}", md_path.display()))?;
        output.written_md = Some(md_path);
    }

    if let Some(html_path) = out_html {
        let mut html_opts = options.html_options.clone();
        if html_opts.site_nav.is_none() {
            html_opts.site_nav = load_site_nav_for_file(input_path)?;
        }
        let html_page = render_markdown_to_html_page(&raw_markdown, &html_opts);
        if let Some(parent) = html_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!("Failed to create output directory '{}': {e}", parent.display())
                })?;
            }
        }
        fs::write(&html_path, &html_page)
            .map_err(|e| format!("Failed to write '{}': {e}", html_path.display()))?;
        output.html = Some(html_page);
        output.written_html = Some(html_path);
    }

    Ok(output)
}

fn normalize_lexical_path(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else if !matches!(
                    out.components().next_back(),
                    Some(Component::RootDir | Component::Prefix(_))
                ) {
                    out.push(comp.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn canonical_or_normalized(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| {
        if path.is_absolute() {
            normalize_lexical_path(path)
        } else if let Ok(cwd) = std::env::current_dir() {
            normalize_lexical_path(&cwd.join(path))
        } else {
            normalize_lexical_path(path)
        }
    })
}

fn relative_posix_path(from_dir: &Path, to_path: &Path) -> String {
    let from_norm = canonical_or_normalized(from_dir);
    let to_norm = canonical_or_normalized(to_path);
    let from_comps: Vec<_> = from_norm.components().collect();
    let to_comps: Vec<_> = to_norm.components().collect();

    let mut common = 0;
    while common < from_comps.len()
        && common < to_comps.len()
        && from_comps[common] == to_comps[common]
    {
        common += 1;
    }

    let mut parts: Vec<String> = Vec::new();
    for _ in common..from_comps.len() {
        parts.push("..".to_string());
    }
    for comp in &to_comps[common..] {
        parts.push(comp.as_os_str().to_string_lossy().into_owned());
    }
    if parts.is_empty() {
        ".".to_string()
    } else {
        parts.join("/")
    }
}

fn find_docgen_manifest(start_dir: &Path) -> Option<PathBuf> {
    let mut dir = canonical_or_normalized(start_dir);
    loop {
        let candidate = dir.join("docgen.toml");
        if candidate.is_file() {
            return Some(candidate);
        }
        if dir.join("Cargo.toml").is_file() || dir.join("dt.toml").is_file() {
            return None;
        }
        if !dir.pop() {
            return None;
        }
    }
}

fn extract_doc_title_from_file(path: &Path) -> String {
    if let Ok(src) = fs::read_to_string(path) {
        if let Some(h1) = extract_headings(&src).into_iter().find(|h| h.level == 1) {
            if !h1.text.is_empty() {
                return h1.text;
            }
        }
    }
    doc_stem_from_path(path)
}

/// Discovers a `docgen.toml` manifest for `input_path` and builds its [`SiteNav`]
/// (ordered sections, chapter switcher entries, active page marker, and Prev/Next links).
pub fn load_site_nav_for_file(input_path: &Path) -> Result<Option<SiteNav>, String> {
    let input_dir = input_path.parent().unwrap_or_else(|| Path::new("."));
    let Some(manifest_path) = find_docgen_manifest(input_dir) else {
        return Ok(None);
    };
    let manifest_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));
    let raw = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("Failed to read '{}': {e}", manifest_path.display()))?;
    let parsed: toml::Value = toml::from_str(&raw)
        .map_err(|e| format!("Failed to parse '{}': {e}", manifest_path.display()))?;

    let site_title = parsed
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("DirectedType Documentation")
        .to_string();

    let current_abs = canonical_or_normalized(input_path);
    let mut home_href: Option<String> = None;
    let mut is_home = false;
    if let Some(index_rel) = parsed
        .get("index")
        .or_else(|| parsed.get("home"))
        .and_then(|v| v.as_str())
    {
        let index_src = manifest_dir.join(index_rel);
        is_home = canonical_or_normalized(&index_src) == current_abs;
        let index_target = if index_rel.ends_with(".dt.md") {
            default_output_html_path(&index_src)
        } else {
            index_src
        };
        home_href = Some(relative_posix_path(input_dir, &index_target));
    }

    let mut sections: Vec<SiteNavSection> = Vec::new();
    let mut flat_chapters: Vec<SiteNavPage> = Vec::new();

    let parse_page_list = |arr: &[toml::Value],
                           sections_pages: &mut Vec<SiteNavPage>,
                           flat_chapters: &mut Vec<SiteNavPage>|
     -> Result<(), String> {
        for item in arr {
            let (rel_path_str, explicit_title) = match item {
                toml::Value::String(s) => (s.as_str(), None),
                toml::Value::Table(tbl) => {
                    let p = tbl
                        .get("path")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| {
                            format!(
                                "Page entry in '{}' is missing required 'path' string",
                                manifest_path.display()
                            )
                        })?;
                    let t = tbl.get("title").and_then(|v| v.as_str()).map(|s| s.to_string());
                    (p, t)
                }
                other => {
                    return Err(format!(
                        "Invalid page entry in '{}': expected string or table, got {}",
                        manifest_path.display(),
                        other.type_str()
                    ));
                }
            };

            let src_path = manifest_dir.join(rel_path_str);
            let is_chapter = rel_path_str.ends_with(".dt.md");
            let is_current = canonical_or_normalized(&src_path) == current_abs;

            let title = explicit_title.unwrap_or_else(|| extract_doc_title_from_file(&src_path));
            let target_path = if is_chapter {
                default_output_html_path(&src_path)
            } else {
                src_path.clone()
            };
            let href = relative_posix_path(input_dir, &target_path);

            let page = SiteNavPage {
                title,
                href,
                is_current,
                is_chapter,
            };
            if is_chapter {
                flat_chapters.push(page.clone());
            }
            sections_pages.push(page);
        }
        Ok(())
    };

    if let Some(section_arr) = parsed.get("sections").and_then(|v| v.as_array()) {
        for sec in section_arr {
            let sec_tbl = sec.as_table().ok_or_else(|| {
                format!("Each [[sections]] entry in '{}' must be a table", manifest_path.display())
            })?;
            let sec_title = sec_tbl
                .get("title")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let mut pages = Vec::new();
            if let Some(page_arr) = sec_tbl.get("pages").and_then(|v| v.as_array()) {
                parse_page_list(page_arr, &mut pages, &mut flat_chapters)?;
            }
            if !pages.is_empty() {
                sections.push(SiteNavSection {
                    title: sec_title,
                    pages,
                });
            }
        }
    } else if let Some(page_arr) = parsed.get("pages").and_then(|v| v.as_array()) {
        let mut pages = Vec::new();
        parse_page_list(page_arr, &mut pages, &mut flat_chapters)?;
        if !pages.is_empty() {
            sections.push(SiteNavSection {
                title: None,
                pages,
            });
        }
    }

    if sections.is_empty() {
        return Ok(None);
    }

    let cur_idx = flat_chapters.iter().position(|p| p.is_current);
    let (prev, next) = if is_home {
        (None, flat_chapters.first().cloned())
    } else {
        let prev =
            cur_idx.and_then(|idx| idx.checked_sub(1).and_then(|i| flat_chapters.get(i).cloned()));
        let next = cur_idx.and_then(|idx| flat_chapters.get(idx + 1).cloned());
        (prev, next)
    };

    Ok(Some(SiteNav {
        site_title,
        home_href,
        is_home,
        sections,
        prev,
        next,
    }))
}

/// Compiles a `.dt.md` file on disk into its target `.md` file and rendered PNG images.
pub fn compile_markdown_file(
    input_path: &Path,
    output_md_path: Option<&Path>,
) -> Result<DocgenOutput, String> {
    let options = DocgenCompileOptions {
        format: DocgenFormat::Markdown,
        output_md_path: output_md_path.map(|p| p.to_path_buf()),
        output_html_path: None,
        html_options: HtmlOptions::default(),
    };
    compile_doc_file(input_path, &options)
}

/// Compiles a `.dt.md` string into Markdown text and writes any rendered `.dt` code block PNGs into `image_dir`.
pub fn compile_markdown_str(
    markdown_source: &str,
    source_label: &Path,
    base_dir: &Path,
    image_dir: &Path,
    rel_image_prefix: &str,
    renderer: &mut Option<HeadlessRenderer>,
) -> Result<DocgenOutput, String> {
    let mut out_lines: Vec<String> = Vec::new();
    let mut rendered_images: Vec<PathBuf> = Vec::new();

    let lines: Vec<&str> = markdown_source.lines().collect();
    let mut i = 0;
    let mut example_counter = 0usize;

    while i < lines.len() {
        let line = lines[i];
        if let Some((fence_marker, info_str)) = parse_opening_fence(line) {
            if let Some(opts) = DocBlockOptions::parse_info_string(info_str).map_err(|e| {
                format!("{}:{}: {e}", source_label.display(), i + 1)
            })? {
                let block_start_line = i + 1;
                i += 1;
                let mut code_lines = Vec::new();
                while i < lines.len() && !is_closing_fence(lines[i], fence_marker) {
                    code_lines.push(lines[i]);
                    i += 1;
                }
                if i >= lines.len() {
                    return Err(format!(
                        "{}:{}: Unclosed ```dt code block",
                        source_label.display(),
                        block_start_line
                    ));
                }
                // Consume closing fence line
                i += 1;

                let raw_code = code_lines.join("\n");
                let (compiler_source, display_source) = split_hidden_lines(&raw_code);

                let eval_w = opts.width.unwrap_or(800) as f64;
                let eval_h = opts.height.unwrap_or(600) as f64;

                match opts.mode {
                    DocBlockMode::Plain => {
                        out_lines.push(format!("{fence_marker}dt"));
                        if !display_source.is_empty() {
                            out_lines.push(display_source);
                        }
                        out_lines.push(fence_marker.to_string());
                        continue;
                    }
                    DocBlockMode::Compiles => {
                        let padded_compiler_source =
                            format!("{}{compiler_source}", "\n".repeat(block_start_line));
                        let doc = parse_document_with_file(&padded_compiler_source, source_label)
                            .map_err(|e| {
                                format!(
                                    "{}:{}: Parse error in ```dt compiles block: {e}",
                                    source_label.display(),
                                    block_start_line
                                )
                            })?;

                        let resolver = FsResolver;
                        let mut registry = ComponentRegistry::standard();
                        registry.auto_discover_wasm(source_label, &resolver);
                        registry.auto_discover_wasm_for_document(&doc, source_label, &resolver);

                        CompiledDocument::compile_with_registry(
                            &doc,
                            eval_w,
                            eval_h,
                            base_dir,
                            &resolver,
                            &registry,
                        )
                        .map_err(|e| {
                            format!(
                                "{}:{}: Compile error in ```dt compiles block: {e}",
                                source_label.display(),
                                block_start_line
                            )
                        })?;

                        if opts.layout != DocBlockLayout::ImageOnly {
                            out_lines.push(format!("{fence_marker}dt"));
                            if !display_source.is_empty() {
                                out_lines.push(display_source);
                            }
                            out_lines.push(fence_marker.to_string());
                        }
                        continue;
                    }
                    DocBlockMode::CompileError => {
                        let compile_result: Result<(), String> = (|| {
                            let doc = parse_document(&compiler_source)
                                .map_err(|e| format!("Parse error: {e}"))?;
                            let resolver = FsResolver;
                            let mut registry = ComponentRegistry::standard();
                            registry.auto_discover_wasm(source_label, &resolver);
                            registry.auto_discover_wasm_for_document(&doc, source_label, &resolver);
                            CompiledDocument::compile_with_registry(
                                &doc,
                                eval_w,
                                eval_h,
                                base_dir,
                                &resolver,
                                &registry,
                            )
                            .map(|_| ())
                            .map_err(|e| format!("Compile error: {e}"))
                        })();

                        let raw_err = match compile_result {
                            Ok(()) => {
                                return Err(format!(
                                    "{}:{}: Expected compile error in ```dt compile-error block, but it compiled successfully",
                                    source_label.display(),
                                    block_start_line
                                ));
                            }
                            Err(e) => remap_error_line_to_display(&e, &raw_code),
                        };

                        let error_block = format!("{fence_marker}text\n{raw_err}\n{fence_marker}");

                        match opts.layout {
                            DocBlockLayout::Stacked => {
                                out_lines.push(format!("{fence_marker}dt"));
                                if !display_source.is_empty() {
                                    out_lines.push(display_source);
                                }
                                out_lines.push(fence_marker.to_string());
                                out_lines.push(String::new());
                                out_lines.push(error_block);
                            }
                            DocBlockLayout::SideBySide => {
                                out_lines.push("<table>".to_string());
                                out_lines.push("<tr>".to_string());
                                out_lines.push("<td>".to_string());
                                out_lines.push(String::new());
                                out_lines.push(format!("{fence_marker}dt"));
                                if !display_source.is_empty() {
                                    out_lines.push(display_source);
                                }
                                out_lines.push(fence_marker.to_string());
                                out_lines.push(String::new());
                                out_lines.push("</td>".to_string());
                                out_lines.push("<td>".to_string());
                                out_lines.push(String::new());
                                out_lines.push(error_block);
                                out_lines.push(String::new());
                                out_lines.push("</td>".to_string());
                                out_lines.push("</tr>".to_string());
                                out_lines.push("</table>".to_string());
                            }
                            DocBlockLayout::ImageOnly => {
                                out_lines.push(error_block);
                            }
                        }
                        continue;
                    }
                    DocBlockMode::Render => {}
                }

                example_counter += 1;
                let image_stem = opts
                    .name
                    .clone()
                    .unwrap_or_else(|| format!("example_{example_counter}"));
                let image_filename = if image_stem.ends_with(".png") {
                    image_stem.clone()
                } else {
                    format!("{image_stem}.png")
                };

                fs::create_dir_all(image_dir).map_err(|e| {
                    format!("Failed to create image directory '{}': {e}", image_dir.display())
                })?;

                let image_path = image_dir.join(&image_filename);
                let rel_image_url = format!("{rel_image_prefix}/{image_filename}");
                let alt_text = opts
                    .alt
                    .clone()
                    .unwrap_or_else(|| format!("Example {example_counter}"));

                // Parse and compile the .dt snippet, preserving line numbers from the .dt.md file
                let padded_compiler_source =
                    format!("{}{compiler_source}", "\n".repeat(block_start_line));
                let doc =
                    parse_document_with_file(&padded_compiler_source, source_label).map_err(|e| {
                        format!(
                            "{}:{}: Parse error in ```dt render block: {e}",
                            source_label.display(),
                            block_start_line
                        )
                    })?;

                let resolver = FsResolver;
                let mut registry = ComponentRegistry::standard();
                registry.auto_discover_wasm(source_label, &resolver);
                registry.auto_discover_wasm_for_document(&doc, source_label, &resolver);

                let compiled = CompiledDocument::compile_with_registry(
                    &doc,
                    eval_w,
                    eval_h,
                    base_dir,
                    &resolver,
                    &registry,
                )
                .map_err(|e| {
                    format!(
                        "{}:{}: Compile error in ```dt render block: {e}",
                        source_label.display(),
                        block_start_line
                    )
                })?;

                let layout = compiled.layout();
                let (logical_w, logical_h, scroll_offset) = compute_logical_geometry(&layout, &opts);
                let (render_w, render_h, _) = compute_render_geometry(&layout, &opts);

                let scene_options = SceneOptions {
                    background: opts.background,
                    scale_factor: opts.scale_factor,
                    scroll_offset,
                };

                if renderer.is_none() {
                    *renderer = Some(
                        HeadlessRenderer::new()
                            .map_err(|e| format!("Failed to initialize headless GPU renderer: {e}"))?,
                    );
                }
                let headless = renderer.as_mut().unwrap();
                headless.clear_caches();
                let mut scene = headless.build_layout_scene(&layout, &scene_options);
                if opts.crop_marks {
                    append_crop_marks(
                        &mut scene,
                        logical_w,
                        logical_h,
                        opts.effective_padding(),
                        opts.scale_factor,
                    );
                }
                headless
                    .render_scene_to_file(&scene, render_w, render_h, opts.scale_factor, &image_path)
                    .map_err(|e| {
                        format!(
                            "{}:{}: Render error in ```dt render block: {e}",
                            source_label.display(),
                            block_start_line
                        )
                    })?;

                rendered_images.push(image_path);

                let img_markup = if (opts.scale_factor - 1.0).abs() > 1e-4 {
                    format!(
                        "<img src=\"{rel_image_url}\" alt=\"{alt_text}\" width=\"{logical_w}\" height=\"{logical_h}\">"
                    )
                } else {
                    format!("![{alt_text}]({rel_image_url})")
                };

                match opts.layout {
                    DocBlockLayout::Stacked => {
                        out_lines.push(format!("{fence_marker}dt"));
                        if !display_source.is_empty() {
                            out_lines.push(display_source);
                        }
                        out_lines.push(fence_marker.to_string());
                        out_lines.push(String::new());
                        out_lines.push(img_markup);
                    }
                    DocBlockLayout::SideBySide => {
                        out_lines.push("<table>".to_string());
                        out_lines.push("<tr>".to_string());
                        out_lines.push("<td>".to_string());
                        out_lines.push(String::new());
                        out_lines.push(format!("{fence_marker}dt"));
                        if !display_source.is_empty() {
                            out_lines.push(display_source);
                        }
                        out_lines.push(fence_marker.to_string());
                        out_lines.push(String::new());
                        out_lines.push("</td>".to_string());
                        out_lines.push("<td>".to_string());
                        out_lines.push(String::new());
                        out_lines.push(img_markup);
                        out_lines.push(String::new());
                        out_lines.push("</td>".to_string());
                        out_lines.push("</tr>".to_string());
                        out_lines.push("</table>".to_string());
                    }
                    DocBlockLayout::ImageOnly => {
                        out_lines.push(img_markup);
                    }
                }
                continue;
            }
        }

        out_lines.push(line.to_string());
        i += 1;
    }

    let mut markdown = out_lines.join("\n");
    if markdown_source.ends_with('\n') && !markdown.ends_with('\n') {
        markdown.push('\n');
    }

    Ok(DocgenOutput {
        markdown,
        html: None,
        written_md: None,
        written_html: None,
        rendered_images,
    })
}

fn parse_opening_fence(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim_start();
    let fence_char = trimmed.chars().next()?;
    if fence_char != '`' && fence_char != '~' {
        return None;
    }
    let fence_len = trimmed.chars().take_while(|&c| c == fence_char).count();
    if fence_len < 3 {
        return None;
    }
    let fence_marker = &trimmed[..fence_len];
    let info_str = trimmed[fence_len..].trim();
    Some((fence_marker, info_str))
}

fn is_closing_fence(line: &str, opening_marker: &str) -> bool {
    let trimmed = line.trim();
    let fence_char = opening_marker.chars().next().unwrap_or('`');
    if !trimmed.starts_with(opening_marker) {
        return false;
    }
    trimmed.chars().all(|c| c == fence_char)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_document;

    #[test]
    fn test_parse_doc_block_options() {
        assert_eq!(DocBlockOptions::parse_info_string("rust").unwrap(), None);
        assert_eq!(DocBlockOptions::parse_info_string("dt_other").unwrap(), None);

        let plain = DocBlockOptions::parse_info_string("dt").unwrap().unwrap();
        assert!(!plain.render);
        assert_eq!(plain.scale_factor, 2.0);

        let rendered = DocBlockOptions::parse_info_string(
            "dt render width=480 height=200px padding=12 bg=#f8fafc side-by-side name=hero alt=\"Hero Card\"",
        )
        .unwrap()
        .unwrap();
        assert!(rendered.render);
        assert_eq!(rendered.width, Some(480));
        assert_eq!(rendered.height, Some(200));
        assert_eq!(rendered.padding, 12);
        assert!(rendered.crop_marks);
        assert_eq!(rendered.effective_padding(), CROP_MARK_PADDING);
        assert_eq!(rendered.scale_factor, 2.0);
        assert_eq!(rendered.layout, DocBlockLayout::SideBySide);
        assert_eq!(rendered.name.as_deref(), Some("hero"));
        assert_eq!(rendered.alt.as_deref(), Some("Hero Card"));

        let no_crops = DocBlockOptions::parse_info_string(
            "dt render hide-code no-crop-marks padding=16px",
        )
        .unwrap()
        .unwrap();
        assert!(!no_crops.crop_marks);
        assert_eq!(no_crops.padding, 16);
        assert_eq!(no_crops.effective_padding(), 16);

        let kv_crops = DocBlockOptions::parse_info_string(
            "dt render crop-marks=false padding=24",
        )
        .unwrap()
        .unwrap();
        assert!(!kv_crops.crop_marks);
        assert_eq!(kv_crops.effective_padding(), 24);

        let large_pad_crops = DocBlockOptions::parse_info_string(
            "dt render crop-marks=true padding=32",
        )
        .unwrap()
        .unwrap();
        assert!(large_pad_crops.crop_marks);
        assert_eq!(large_pad_crops.effective_padding(), 32);
    }

    #[test]
    fn test_split_hidden_lines() {
        let raw = "\
# \\use std:layout/VStack
# \\env font = \\Font(family: \"Arial\", size: 16px);
\\VStack(width: 200px, gap: 8px) {
    # \\let secret = 10px;
    \\Text(font: \\Font(color: #1e293b)) { \"Visible\" }
}";
        let (compiler_src, display_src) = split_hidden_lines(raw);
        assert!(compiler_src.contains("\\use std:layout/VStack"));
        assert!(compiler_src.contains("\\let secret = 10px;"));
        assert!(!display_src.contains("\\use"));
        assert!(!display_src.contains("secret"));
        assert!(display_src.contains("\\Text(font: \\Font(color: #1e293b)) { \"Visible\" }"));
    }

    #[test]
    fn test_compute_render_geometry_autosize() {
        use crate::compiler::evaluate_document;

        let pad = CROP_MARK_PADDING;
        let pad_f = pad as f64;

        // 1. Default crop-marks enabled: element at (20, 15, 100x50) ->
        //    page is 140x80 plus 2*CROP_MARK_PADDING on each axis.
        let doc = parse_document(r#"\Rect(x: 20px, y: 15px, width: 100px, height: 50px, color: #3b82f6)"#).unwrap();
        let layout = evaluate_document(&doc).unwrap();
        let opts = DocBlockOptions::parse_info_string("dt render").unwrap().unwrap();
        let (lw, lh, scroll) = compute_logical_geometry(&layout, &opts);
        let (w, h, _) = compute_render_geometry(&layout, &opts);
        assert_eq!((lw, lh), (140 + 2 * pad, 80 + 2 * pad));
        assert_eq!((w, h), ((140 + 2 * pad) * 2, (80 + 2 * pad) * 2));
        assert_eq!(scroll, (-pad_f, -pad_f));

        // 2. Bordered element at origin (0, 0) with crop marks keeps exact page bounds (100x50)
        let doc2 = parse_document(
            r#"\Rect(x: 0, y: 0, width: 100px, height: 50px, color: #ffffff, border_color: #cbd5e1, border_width: 1px)"#,
        )
        .unwrap();
        let layout2 = evaluate_document(&doc2).unwrap();
        let opts2 = DocBlockOptions::parse_info_string("dt render").unwrap().unwrap();
        let (lw2, lh2, scroll2) = compute_logical_geometry(&layout2, &opts2);
        let (w2, h2, _) = compute_render_geometry(&layout2, &opts2);
        assert_eq!((lw2, lh2), (100 + 2 * pad, 50 + 2 * pad));
        assert_eq!((w2, h2), ((100 + 2 * pad) * 2, (50 + 2 * pad) * 2));
        assert_eq!(scroll2, (-pad_f, -pad_f));

        // 3. With `no-crop-marks padding=16`, uses exact requested padding (16px) without crop-mark floor
        let opts3 = DocBlockOptions::parse_info_string("dt render no-crop-marks padding=16").unwrap().unwrap();
        let (lw3, lh3, scroll3) = compute_logical_geometry(&layout, &opts3);
        assert_eq!((lw3, lh3), (172, 112));
        assert_eq!(scroll3, (-16.0, -16.0));
    }

    #[test]
    fn test_compiles_and_compile_error_directives() {
        let mut renderer = None;
        let label = Path::new("test.dt.md");
        let base_dir = Path::new(".");
        let image_dir = Path::new("images/test");

        // 1. `dt compiles` succeeds on valid code
        let valid_md = "```dt compiles\n\\Component Rectangle(area: Area, width: Distance) {\n    \\alias height = area / width;\n}\n```\n";
        let out = compile_markdown_str(valid_md, label, base_dir, image_dir, "images/test", &mut renderer)
            .expect("dt compiles should succeed on valid code");
        assert!(out.markdown.contains("```dt\n\\Component Rectangle"));
        assert!(out.rendered_images.is_empty());

        // 2. `dt compiles` fails on invalid code
        let invalid_compiles_md = "```dt compiles\n\\let x = 10px + 5;\n```\n";
        let err = compile_markdown_str(invalid_compiles_md, label, base_dir, image_dir, "images/test", &mut renderer)
            .expect_err("dt compiles should error on invalid code");
        assert!(err.contains("Compile error in ```dt compiles block"), "got: {err}");

        // 3. `dt compile-error` succeeds on invalid code and includes error output in markdown
        let expected_err_md = "\
```dt compile-error
# \\env font = \\Font(family: \"Arial\", size: 12pt)
\\Component Foo(x: Distance) {
    \\let y = 30px;
    \\Text(x, y, font: \\Font(family: \"Arial\", size: 12pt)){ Hello World!}
}

\\let f = \\Foo(x: 20px)
\\let sum = f.x + f.y;
```
";
        let out_err = compile_markdown_str(expected_err_md, label, base_dir, image_dir, "images/test", &mut renderer)
            .expect("dt compile-error should succeed when code fails to compile");
        assert!(out_err.markdown.contains("```text\nCompile error: Node 'Foo' has no public property 'y' (7:18)\n```"), "got:\n{}", out_err.markdown);

        // 4. `dt compile-error` fails when code actually compiles
        let unexpected_ok_md = "```dt compile-error\n\\let x = 10px;\n```\n";
        let err2 = compile_markdown_str(unexpected_ok_md, label, base_dir, image_dir, "images/test", &mut renderer)
            .expect_err("dt compile-error should error when code compiles");
        assert!(err2.contains("Expected compile error in ```dt compile-error block"), "got: {err2}");
    }

    #[test]
    fn test_load_site_nav_from_tutorial_docgen_toml() {
        let mid_path = Path::new("docs/tutorial/values_and_expressions.dt.md");
        let nav = load_site_nav_for_file(mid_path)
            .expect("manifest loads cleanly")
            .expect("docs/tutorial/docgen.toml discovered");

        assert_eq!(nav.site_title, "DirectedType Tutorial");
        assert!(nav.sections.len() >= 1);
        assert_eq!(nav.prev.as_ref().map(|p| p.href.as_str()), Some("intro.html"));
        assert_eq!(
            nav.next.as_ref().map(|p| p.href.as_str()),
            Some("modules_and_components.html")
        );

        let current_pages: Vec<_> = nav
            .sections
            .iter()
            .flat_map(|s| s.pages.iter())
            .filter(|p| p.is_current)
            .collect();
        assert_eq!(current_pages.len(), 1);
        assert_eq!(current_pages[0].href, "values_and_expressions.html");
    }
}
