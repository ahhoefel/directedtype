//! Self-contained HTML renderer for `docgen` Markdown output.
//!
//! Converts compiled Markdown (including rendered `<img>` figures, fenced `dt`
//! code blocks, compile-error blocks, and side-by-side HTML tables) into a
//! standalone, responsive HTML document with:
//! - A floating sticky sidebar Table of Contents with active-section scroll-spy
//! - Optional inline Table of Contents expansion via `<!-- toc -->`
//! - DirectedType (`dt`) syntax highlighting and one-click copy buttons
//! - Automatic light / dark theme support with manual toggle

use std::collections::HashMap;

/// A heading extracted from a Markdown document for TOC generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TocEntry {
    /// Heading level (`1..=6`).
    pub level: u8,
    /// Plain display text of the heading (Markdown inline markers stripped).
    pub text: String,
    /// Unique HTML `id` / anchor slug for the heading.
    pub id: String,
}

/// A single page entry inside a site navigation section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteNavPage {
    /// Display title of the page/chapter.
    pub title: String,
    /// Relative URL from the current HTML page to this target (e.g. `intro.html`).
    pub href: String,
    /// True when this entry represents the page currently being rendered.
    pub is_current: bool,
    /// True for sequential doc chapters eligible for Previous / Next footer links.
    pub is_chapter: bool,
}

/// A titled group of pages inside the collapsible chapter switcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteNavSection {
    /// Optional section heading (e.g. `"Part I: Core Language & Layout"`).
    pub title: Option<String>,
    /// Pages belonging to this section in reading order.
    pub pages: Vec<SiteNavPage>,
}

/// Site-wide multi-page navigation attached to an HTML document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteNav {
    /// Overall documentation/book title (e.g. `"DirectedType Tutorial"`).
    pub site_title: String,
    /// Optional relative URL to the top-level site index/home page (e.g. `index.html`).
    pub home_href: Option<String>,
    /// True when the page currently being rendered is the site index/home page itself.
    pub is_home: bool,
    /// Ordered sections and chapters displayed inside the collapsible chapter switcher.
    pub sections: Vec<SiteNavSection>,
    /// Previous sequential chapter, if any.
    pub prev: Option<SiteNavPage>,
    /// Next sequential chapter, if any.
    pub next: Option<SiteNavPage>,
}

/// Options controlling HTML generation.
#[derive(Debug, Clone)]
pub struct HtmlOptions {
    /// Explicit page `<title>`. When `None`, derived from the first `h1` heading
    /// or falls back to `"DirectedType Documentation"`.
    pub title: Option<String>,
    /// Include the floating sidebar Table of Contents when headings are present.
    pub sidebar_toc: bool,
    /// Optional site-wide chapter navigation (discovered from `docgen.toml`).
    pub site_nav: Option<SiteNav>,
}

impl Default for HtmlOptions {
    fn default() -> Self {
        Self {
            title: None,
            sidebar_toc: true,
            site_nav: None,
        }
    }
}

/// Result of rendering Markdown into an HTML body + extracted TOC entries.
#[derive(Debug, Clone)]
pub struct RenderedHtmlBody {
    pub body_html: String,
    pub toc: Vec<TocEntry>,
    pub title: Option<String>,
}

/// Generates a GitHub-compatible heading anchor slug (before deduplication).
pub fn slugify_heading(text: &str) -> String {
    let mut slug = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch.is_alphanumeric() || ch == '-' || ch == '_' {
            for lower in ch.to_lowercase() {
                slug.push(lower);
            }
        } else if ch == ' ' {
            slug.push('-');
        }
        // All other punctuation is stripped, matching GitHub's anchor algorithm.
    }
    if slug.is_empty() {
        "section".to_string()
    } else {
        slug
    }
}

/// Deduplicates a heading slug against previously seen slugs (`slug`, `slug-1`, `slug-2`, ...).
fn unique_slug(base: &str, counts: &mut HashMap<String, usize>) -> String {
    let count = counts.entry(base.to_string()).or_insert(0);
    let result = if *count == 0 {
        base.to_string()
    } else {
        format!("{base}-{}", *count)
    };
    *count += 1;
    result
}

/// Extracts all headings (`#`..`######`) outside fenced code blocks from Markdown source.
pub fn extract_headings(markdown: &str) -> Vec<TocEntry> {
    let mut entries = Vec::new();
    let mut slug_counts: HashMap<String, usize> = HashMap::new();
    let lines: Vec<&str> = markdown.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];
        if let Some((fence_char, fence_len)) = parse_fence_open(line) {
            i += 1;
            while i < lines.len() && !is_fence_close(lines[i], fence_char, fence_len) {
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            continue;
        }

        if let Some((level, raw_text)) = parse_atx_heading(line) {
            let plain = strip_inline_markdown(raw_text);
            let base = slugify_heading(&plain);
            let id = unique_slug(&base, &mut slug_counts);
            entries.push(TocEntry {
                level,
                text: plain,
                id,
            });
        }
        i += 1;
    }

    entries
}

/// Expands `<!-- toc -->` marker lines in Markdown into a nested Markdown bullet list
/// of anchor links to `h2`..`h4` headings (or all headings if no `h2+` exist).
pub fn expand_markdown_toc(markdown: &str) -> String {
    if !markdown.lines().any(|l| is_toc_marker(l)) {
        return markdown.to_string();
    }

    let headings = extract_headings(markdown);
    let toc_md = build_markdown_toc(&headings);

    let mut out_lines: Vec<String> = Vec::new();
    let lines: Vec<&str> = markdown.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if let Some((fence_char, fence_len)) = parse_fence_open(line) {
            out_lines.push(line.to_string());
            i += 1;
            while i < lines.len() {
                out_lines.push(lines[i].to_string());
                let closed = is_fence_close(lines[i], fence_char, fence_len);
                i += 1;
                if closed {
                    break;
                }
            }
            continue;
        }
        if is_toc_marker(line) {
            if !toc_md.is_empty() {
                out_lines.push(toc_md.clone());
            }
        } else {
            out_lines.push(line.to_string());
        }
        i += 1;
    }

    let mut result = out_lines.join("\n");
    if markdown.ends_with('\n') && !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

fn is_toc_marker(line: &str) -> bool {
    let t = line.trim();
    t.eq_ignore_ascii_case("<!-- toc -->") || t.eq_ignore_ascii_case("<!--toc-->")
}

fn toc_nav_entries(headings: &[TocEntry]) -> Vec<&TocEntry> {
    let sub: Vec<&TocEntry> = headings.iter().filter(|h| h.level >= 2 && h.level <= 4).collect();
    if !sub.is_empty() {
        sub
    } else {
        headings.iter().filter(|h| h.level <= 4).collect()
    }
}

fn build_markdown_toc(headings: &[TocEntry]) -> String {
    let items = toc_nav_entries(headings);
    if items.is_empty() {
        return String::new();
    }
    let min_level = items.iter().map(|h| h.level).min().unwrap_or(2);
    let mut lines = Vec::with_capacity(items.len());
    for h in items {
        let indent = "  ".repeat(h.level.saturating_sub(min_level) as usize);
        lines.push(format!("{indent}- [{}](#{})", h.text, h.id));
    }
    lines.join("\n")
}

/// Renders a Markdown document into a complete, self-contained HTML5 page with
/// a floating sidebar Table of Contents, scroll-spy, responsive mobile drawer,
/// and DirectedType syntax highlighting.
pub fn render_markdown_to_html_page(markdown: &str, opts: &HtmlOptions) -> String {
    let rendered = render_markdown_body(markdown);
    let page_title = opts
        .title
        .clone()
        .or(rendered.title.clone())
        .unwrap_or_else(|| "DirectedType Documentation".to_string());

    let nav_entries = toc_nav_entries(&rendered.toc);
    let has_sidebar = opts.sidebar_toc && (!nav_entries.is_empty() || opts.site_nav.is_some());
    let sidebar_html = if has_sidebar {
        render_sidebar_nav(&nav_entries, &page_title, opts.site_nav.as_ref())
    } else {
        String::new()
    };

    let pager_html = opts
        .site_nav
        .as_ref()
        .map(render_chapter_pager)
        .unwrap_or_default();

    let topbar_title_html = if let Some(nav) = &opts.site_nav {
        if nav.is_home {
            format!(
                "<div class=\"dt-topbar-crumb\"><a class=\"dt-topbar-title\" href=\"#\">{site}</a></div>",
                site = escape_html(&nav.site_title),
            )
        } else {
            let home_href = nav
                .home_href
                .as_deref()
                .or_else(|| {
                    nav.sections
                        .iter()
                        .flat_map(|s| s.pages.iter())
                        .find(|p| p.is_chapter)
                        .map(|p| p.href.as_str())
                })
                .unwrap_or("#");
            format!(
                "<div class=\"dt-topbar-crumb\"><a class=\"dt-topbar-site\" href=\"{home}\">{site}</a><span class=\"dt-topbar-sep\" aria-hidden=\"true\">/</span><a class=\"dt-topbar-title\" href=\"#\">{page}</a></div>",
                home = escape_html(home_href),
                site = escape_html(&nav.site_title),
                page = escape_html(&page_title),
            )
        }
    } else {
        format!(
            "<a class=\"dt-topbar-title\" href=\"#\">{page}</a>",
            page = escape_html(&page_title),
        )
    };

    let doc_title_tag = if let Some(nav) = &opts.site_nav {
        if nav.is_home || page_title == nav.site_title {
            nav.site_title.clone()
        } else {
            format!("{page_title} — {}", nav.site_title)
        }
    } else {
        page_title.clone()
    };

    let layout_class = if has_sidebar {
        "dt-layout has-sidebar"
    } else {
        "dt-layout no-sidebar"
    };

    let mobile_toc_button = if has_sidebar {
        r#"<button class="dt-menu-btn" id="dt-menu-btn" type="button" aria-label="Toggle table of contents" aria-expanded="false">
        <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><line x1="3" y1="6" x2="21" y2="6"/><line x1="3" y1="12" x2="21" y2="12"/><line x1="3" y1="18" x2="15" y2="18"/></svg>
        <span>Contents</span>
      </button>"#
    } else {
        ""
    };

    let mobile_backdrop = if has_sidebar {
        r#"<div class="dt-backdrop" id="dt-backdrop" hidden></div>"#
    } else {
        ""
    };

    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{doc_title_escaped}</title>
  <style>
{css}
  </style>
</head>
<body>
  <header class="dt-topbar">
    <div class="dt-topbar-inner">
      {mobile_toc_button}
      {topbar_title_html}
      <button class="dt-theme-btn" id="dt-theme-btn" type="button" aria-label="Toggle color theme" title="Toggle light/dark theme">
        <span class="dt-theme-icon" aria-hidden="true">◐</span>
      </button>
    </div>
  </header>
  {mobile_backdrop}
  <div class="{layout_class}">
    {sidebar_html}
    <main class="dt-content" id="dt-content">
      <article class="dt-article">
{body}
      </article>
{pager_html}
    </main>
  </div>
  <script>
{js}
  </script>
</body>
</html>
"##,
        doc_title_escaped = escape_html(&doc_title_tag),
        css = HTML_STYLESHEET,
        mobile_toc_button = mobile_toc_button,
        topbar_title_html = topbar_title_html,
        mobile_backdrop = mobile_backdrop,
        layout_class = layout_class,
        sidebar_html = sidebar_html,
        body = rendered.body_html,
        pager_html = pager_html,
        js = HTML_SCRIPT,
    )
}

fn render_sidebar_nav(entries: &[&TocEntry], title: &str, site_nav: Option<&SiteNav>) -> String {
    let min_level = entries.iter().map(|e| e.level).min().unwrap_or(2);
    let mut out = String::new();
    out.push_str("<aside class=\"dt-sidebar\" id=\"dt-sidebar\" aria-label=\"Navigation and Table of Contents\">\n");

    if let Some(nav) = site_nav {
        let total_chapters = nav
            .sections
            .iter()
            .flat_map(|s| s.pages.iter())
            .filter(|p| p.is_chapter)
            .count();
        let current_chapter_num = nav
            .sections
            .iter()
            .flat_map(|s| s.pages.iter())
            .filter(|p| p.is_chapter)
            .position(|p| p.is_current)
            .map(|idx| idx + 1);
        let eyebrow = match current_chapter_num {
            Some(n) if total_chapters > 0 => format!("Chapter {n} of {total_chapters}"),
            _ if nav.is_home && total_chapters > 0 => format!("{total_chapters} Chapters"),
            _ => nav.site_title.clone(),
        };

        let open_attr = if nav.is_home { " open" } else { "" };
        out.push_str(&format!(
            "  <details class=\"dt-chapter-switcher\" id=\"dt-chapter-switcher\"{open_attr}>\n"
        ));
        out.push_str("    <summary class=\"dt-chapter-summary\" title=\"Switch chapter\">\n");
        out.push_str("      <span class=\"dt-chapter-summary-text\">\n");
        out.push_str(&format!(
            "        <span class=\"dt-sidebar-eyebrow\">{eyebrow}</span>\n",
            eyebrow = escape_html(&eyebrow)
        ));
        out.push_str(&format!(
            "        <span class=\"dt-sidebar-title\">{title}</span>\n",
            title = escape_html(title)
        ));
        out.push_str("      </span>\n");
        out.push_str("      <svg class=\"dt-chapter-chevron\" width=\"16\" height=\"16\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><polyline points=\"6 9 12 15 18 9\"/></svg>\n");
        out.push_str("    </summary>\n");
        out.push_str("    <nav class=\"dt-chapter-menu\" aria-label=\"Chapters\">\n");

        for section in &nav.sections {
            if let Some(sec_title) = &section.title {
                out.push_str(&format!(
                    "      <div class=\"dt-chapter-section-title\">{}</div>\n",
                    escape_html(sec_title)
                ));
            }
            out.push_str("      <ul class=\"dt-chapter-list\">\n");
            for page in &section.pages {
                let active_cls = if page.is_current { " is-current" } else { "" };
                let aria_cur = if page.is_current {
                    " aria-current=\"page\""
                } else {
                    ""
                };
                out.push_str(&format!(
                    "        <li class=\"dt-chapter-item\"><a class=\"dt-chapter-link{active_cls}\" href=\"{href}\"{aria_cur}>{text}</a></li>\n",
                    active_cls = active_cls,
                    href = escape_html(&page.href),
                    aria_cur = aria_cur,
                    text = escape_html(&page.title),
                ));
            }
            out.push_str("      </ul>\n");
        }

        out.push_str("    </nav>\n");
        out.push_str("  </details>\n");

        if !entries.is_empty() {
            out.push_str("  <div class=\"dt-toc-section\">\n");
            out.push_str("    <div class=\"dt-sidebar-eyebrow dt-toc-eyebrow\">On this page</div>\n");
            out.push_str("    <nav class=\"dt-toc\">\n      <ul class=\"dt-toc-list\">\n");
            for entry in entries {
                let depth = entry.level.saturating_sub(min_level).min(3);
                out.push_str(&format!(
                    "        <li class=\"dt-toc-item dt-toc-depth-{depth}\"><a class=\"dt-toc-link\" href=\"#{id}\" data-target=\"{id}\">{text}</a></li>\n",
                    depth = depth,
                    id = escape_html(&entry.id),
                    text = escape_html(&entry.text),
                ));
            }
            out.push_str("      </ul>\n    </nav>\n");
            out.push_str("  </div>\n");
        }
    } else {
        out.push_str("  <div class=\"dt-sidebar-header\">\n");
        out.push_str("    <div class=\"dt-sidebar-eyebrow\">On this page</div>\n");
        out.push_str(&format!(
            "    <a class=\"dt-sidebar-title\" href=\"#\">{title}</a>\n",
            title = escape_html(title)
        ));
        out.push_str("  </div>\n");
        out.push_str("  <nav class=\"dt-toc\">\n    <ul class=\"dt-toc-list\">\n");

        for entry in entries {
            let depth = entry.level.saturating_sub(min_level).min(3);
            out.push_str(&format!(
                "      <li class=\"dt-toc-item dt-toc-depth-{depth}\"><a class=\"dt-toc-link\" href=\"#{id}\" data-target=\"{id}\">{text}</a></li>\n",
                depth = depth,
                id = escape_html(&entry.id),
                text = escape_html(&entry.text),
            ));
        }

        out.push_str("    </ul>\n  </nav>\n");
    }

    out.push_str("</aside>\n");
    out
}

fn render_chapter_pager(nav: &SiteNav) -> String {
    if nav.prev.is_none() && nav.next.is_none() {
        return String::new();
    }
    let mut out = String::new();
    out.push_str("      <nav class=\"dt-pager\" aria-label=\"Chapter navigation\">\n");
    if let Some(prev) = &nav.prev {
        out.push_str(&format!(
            "        <a class=\"dt-pager-card dt-pager-prev\" href=\"{href}\"><span class=\"dt-pager-label\">← Previous</span><span class=\"dt-pager-title\">{title}</span></a>\n",
            href = escape_html(&prev.href),
            title = escape_html(&prev.title),
        ));
    } else {
        out.push_str("        <div class=\"dt-pager-spacer\"></div>\n");
    }
    if let Some(next) = &nav.next {
        out.push_str(&format!(
            "        <a class=\"dt-pager-card dt-pager-next\" href=\"{href}\"><span class=\"dt-pager-label\">Next →</span><span class=\"dt-pager-title\">{title}</span></a>\n",
            href = escape_html(&next.href),
            title = escape_html(&next.title),
        ));
    } else {
        out.push_str("        <div class=\"dt-pager-spacer\"></div>\n");
    }
    out.push_str("      </nav>\n");
    out
}

fn render_inline_toc_html(headings: &[TocEntry]) -> String {
    let entries = toc_nav_entries(headings);
    if entries.is_empty() {
        return String::new();
    }
    let min_level = entries.iter().map(|e| e.level).min().unwrap_or(2);
    let mut out = String::new();
    out.push_str("<nav class=\"dt-inline-toc\" aria-label=\"Table of Contents\">\n");
    out.push_str("  <div class=\"dt-inline-toc-title\">Table of Contents</div>\n");
    out.push_str("  <ul>\n");
    for entry in entries {
        let depth = entry.level.saturating_sub(min_level).min(3);
        out.push_str(&format!(
            "    <li class=\"dt-inline-toc-depth-{depth}\"><a href=\"#{id}\">{text}</a></li>\n",
            depth = depth,
            id = escape_html(&entry.id),
            text = escape_html(&entry.text),
        ));
    }
    out.push_str("  </ul>\n</nav>\n");
    out
}

/// Renders Markdown source into HTML fragment + extracted TOC headings.
pub fn render_markdown_body(markdown: &str) -> RenderedHtmlBody {
    let pre_headings = extract_headings(markdown);
    let mut slug_counts: HashMap<String, usize> = HashMap::new();
    let mut toc: Vec<TocEntry> = Vec::new();
    let mut title: Option<String> = None;

    let lines: Vec<&str> = markdown.lines().collect();
    let body_html = render_blocks(&lines, &pre_headings, &mut slug_counts, &mut toc, &mut title);

    RenderedHtmlBody {
        body_html,
        toc,
        title,
    }
}

fn render_blocks(
    lines: &[&str],
    pre_headings: &[TocEntry],
    slug_counts: &mut HashMap<String, usize>,
    toc: &mut Vec<TocEntry>,
    title: &mut Option<String>,
) -> String {
    let mut out = String::new();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        // Blank line
        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // Inline TOC marker
        if is_toc_marker(line) {
            out.push_str(&render_inline_toc_html(pre_headings));
            i += 1;
            continue;
        }

        // Fenced code block
        if let Some((fence_char, fence_len)) = parse_fence_open(line) {
            let info = fence_info_string(line, fence_char, fence_len);
            let lang = info.split_whitespace().next().unwrap_or("");
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() && !is_fence_close(lines[i], fence_char, fence_len) {
                code_lines.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            let code = code_lines.join("\n");
            out.push_str(&render_code_block(lang, &code));
            continue;
        }

        // ATX Heading
        if let Some((level, raw_text)) = parse_atx_heading(line) {
            let plain = strip_inline_markdown(raw_text);
            if level == 1 && title.is_none() {
                *title = Some(plain.clone());
            }
            let base = slugify_heading(&plain);
            let id = unique_slug(&base, slug_counts);
            toc.push(TocEntry {
                level,
                text: plain,
                id: id.clone(),
            });
            let inner = render_inline(raw_text);
            if level >= 2 {
                out.push_str(&format!(
                    "<h{level} id=\"{id}\">{inner}<a class=\"dt-anchor\" href=\"#{id}\" aria-label=\"Link to section\">#</a></h{level}>\n",
                    level = level,
                    id = escape_html(&id),
                    inner = inner,
                ));
            } else {
                out.push_str(&format!(
                    "<h{level} id=\"{id}\">{inner}</h{level}>\n",
                    level = level,
                    id = escape_html(&id),
                    inner = inner,
                ));
            }
            i += 1;
            continue;
        }

        // Horizontal rule
        if is_horizontal_rule(trimmed) {
            out.push_str("<hr>\n");
            i += 1;
            continue;
        }

        // Standalone <img ...> block emitted by docgen
        if trimmed.starts_with("<img ") && trimmed.ends_with('>') {
            out.push_str(&format!(
                "<figure class=\"dt-figure\">{trimmed}</figure>\n"
            ));
            i += 1;
            continue;
        }

        // Raw HTML <table>...</table> block (e.g. docgen side-by-side layout)
        if trimmed.eq_ignore_ascii_case("<table>") || trimmed.starts_with("<table ") {
            let start = i;
            let mut depth = 0isize;
            while i < lines.len() {
                let t = lines[i].trim().to_ascii_lowercase();
                if t.starts_with("<table") {
                    depth += 1;
                }
                if t.contains("</table>") {
                    depth -= 1;
                    i += 1;
                    if depth <= 0 {
                        break;
                    }
                    continue;
                }
                i += 1;
            }
            out.push_str(&render_raw_html_table(
                &lines[start..i],
                pre_headings,
                slug_counts,
                toc,
                title,
            ));
            continue;
        }

        // Raw HTML comment
        if trimmed.starts_with("<!--") {
            while i < lines.len() {
                let done = lines[i].contains("-->");
                i += 1;
                if done {
                    break;
                }
            }
            continue;
        }

        // Blockquote
        if trimmed.starts_with('>') {
            let mut quote_lines = Vec::new();
            while i < lines.len() {
                let t = lines[i].trim_start();
                if let Some(rest) = t.strip_prefix('>') {
                    quote_lines.push(rest.strip_prefix(' ').unwrap_or(rest));
                    i += 1;
                } else {
                    break;
                }
            }
            let inner = render_blocks(&quote_lines, pre_headings, slug_counts, toc, title);
            out.push_str(&format!("<blockquote>\n{inner}</blockquote>\n"));
            continue;
        }

        // GFM Pipe Table
        if i + 1 < lines.len() && is_gfm_table_header(lines[i], lines[i + 1]) {
            let (table_html, next_i) = parse_gfm_table(lines, i);
            out.push_str(&table_html);
            i = next_i;
            continue;
        }

        // Unordered or Ordered List
        if parse_list_marker(line).is_some() {
            let (list_html, next_i) = parse_list(lines, i);
            out.push_str(&list_html);
            i = next_i;
            continue;
        }

        // Paragraph: collect contiguous non-block lines
        let mut para_lines = Vec::new();
        while i < lines.len() {
            let l = lines[i];
            let t = l.trim();
            if t.is_empty()
                || parse_fence_open(l).is_some()
                || parse_atx_heading(l).is_some()
                || is_horizontal_rule(t)
                || is_toc_marker(l)
                || t.starts_with('>')
                || (t.starts_with("<img ") && t.ends_with('>'))
                || t.eq_ignore_ascii_case("<table>")
                || t.starts_with("<table ")
                || parse_list_marker(l).is_some()
            {
                break;
            }
            para_lines.push(t);
            i += 1;
        }
        if !para_lines.is_empty() {
            let joined = para_lines.join(" ");
            out.push_str(&format!("<p>{}</p>\n", render_inline(&joined)));
        }
    }

    out
}

/// Renders a raw HTML `<table>...</table>` block (such as `docgen`'s `side-by-side` layout),
/// recursively converting Markdown content inside `<td>...</td>` cells.
fn render_raw_html_table(
    lines: &[&str],
    pre_headings: &[TocEntry],
    slug_counts: &mut HashMap<String, usize>,
    toc: &mut Vec<TocEntry>,
    title: &mut Option<String>,
) -> String {
    let mut out = String::new();
    let mut i = 0;

    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.eq_ignore_ascii_case("<table>") {
            out.push_str("<div class=\"dt-side-by-side\"><table>\n");
            i += 1;
        } else if trimmed.eq_ignore_ascii_case("</table>") {
            out.push_str("</table></div>\n");
            i += 1;
        } else if trimmed.eq_ignore_ascii_case("<td>") {
            i += 1;
            let start = i;
            while i < lines.len() && !lines[i].trim().eq_ignore_ascii_case("</td>") {
                i += 1;
            }
            let cell_html =
                render_blocks(&lines[start..i], pre_headings, slug_counts, toc, title);
            out.push_str("<td>\n");
            out.push_str(&cell_html);
            out.push_str("</td>\n");
            if i < lines.len() {
                i += 1;
            }
        } else {
            out.push_str(trimmed);
            out.push('\n');
            i += 1;
        }
    }

    out
}

fn parse_fence_open(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start();
    let ch = trimmed.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == ch).count();
    if count >= 3 {
        Some((ch, count))
    } else {
        None
    }
}

fn fence_info_string(line: &str, ch: char, count: usize) -> &str {
    let trimmed = line.trim_start();
    let prefix_len = ch.len_utf8() * count;
    trimmed[prefix_len..].trim()
}

fn is_fence_close(line: &str, ch: char, min_len: usize) -> bool {
    let trimmed = line.trim();
    let count = trimmed.chars().take_while(|&c| c == ch).count();
    count >= min_len && count == trimmed.chars().count()
}

fn parse_atx_heading(line: &str) -> Option<(u8, &str)> {
    let trimmed = line.trim_start();
    let hashes = trimmed.chars().take_while(|&c| c == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &trimmed[hashes..];
    if !rest.is_empty() && !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    let content = rest.trim().trim_end_matches('#').trim();
    Some((hashes as u8, content))
}

fn is_horizontal_rule(trimmed: &str) -> bool {
    let chars: Vec<char> = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if chars.len() < 3 {
        return false;
    }
    let first = chars[0];
    (first == '-' || first == '*' || first == '_') && chars.iter().all(|&c| c == first)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListKind {
    Unordered,
    Ordered,
}

fn parse_list_marker(line: &str) -> Option<(usize, ListKind, &str)> {
    let indent = line.chars().take_while(|&c| c == ' ').count();
    let rest = &line[indent..];

    if let Some(after) = rest
        .strip_prefix("* ")
        .or_else(|| rest.strip_prefix("- "))
        .or_else(|| rest.strip_prefix("+ "))
    {
        return Some((indent, ListKind::Unordered, after));
    }

    let digit_count = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digit_count > 0 && digit_count <= 9 {
        let after_digits = &rest[digit_count..];
        if let Some(after) = after_digits.strip_prefix(". ").or_else(|| after_digits.strip_prefix(") ")) {
            return Some((indent, ListKind::Ordered, after));
        }
    }

    None
}

fn parse_list(lines: &[&str], start: usize) -> (String, usize) {
    let (base_indent, kind, _) = parse_list_marker(lines[start]).unwrap();
    let tag = match kind {
        ListKind::Unordered => "ul",
        ListKind::Ordered => "ol",
    };

    let mut out = format!("<{tag}>\n");
    let mut i = start;

    while i < lines.len() {
        let Some((indent, item_kind, first_text)) = parse_list_marker(lines[i]) else {
            break;
        };
        if indent < base_indent || (indent == base_indent && item_kind != kind) {
            break;
        }
        if indent > base_indent {
            break;
        }

        let mut item_parts = vec![first_text.trim().to_string()];
        let mut nested_html = String::new();
        i += 1;

        while i < lines.len() {
            let line = lines[i];
            let trimmed = line.trim();
            if trimmed.is_empty() {
                // Check if list continues after blank line at same or deeper indent
                if i + 1 < lines.len() {
                    if let Some((next_indent, _, _)) = parse_list_marker(lines[i + 1]) {
                        if next_indent >= base_indent {
                            i += 1;
                            continue;
                        }
                    }
                }
                break;
            }

            if let Some((next_indent, _, _)) = parse_list_marker(line) {
                if next_indent > base_indent {
                    let (sub_html, next_i) = parse_list(lines, i);
                    nested_html.push_str(&sub_html);
                    i = next_i;
                    continue;
                } else {
                    break;
                }
            }

            if parse_fence_open(line).is_some()
                || parse_atx_heading(line).is_some()
                || is_horizontal_rule(trimmed)
                || trimmed.starts_with('>')
            {
                break;
            }

            // Lazy or indented continuation line of the current list item
            item_parts.push(trimmed.to_string());
            i += 1;
        }

        let item_text = item_parts.join(" ");
        out.push_str("  <li>");
        out.push_str(&render_inline(&item_text));
        if !nested_html.is_empty() {
            out.push('\n');
            out.push_str(&nested_html);
        }
        out.push_str("</li>\n");
    }

    out.push_str(&format!("</{tag}>\n"));
    (out, i)
}

fn is_gfm_table_header(header_line: &str, delim_line: &str) -> bool {
    if !header_line.contains('|') || !delim_line.contains('|') {
        return false;
    }
    let cells = split_table_row(delim_line);
    if cells.is_empty() {
        return false;
    }
    cells.iter().all(|c| {
        let t = c.trim();
        let inner = t.trim_start_matches(':').trim_end_matches(':');
        inner.len() >= 1 && inner.chars().all(|ch| ch == '-')
    })
}

fn split_table_row(line: &str) -> Vec<String> {
    let mut trimmed = line.trim();
    if let Some(rest) = trimmed.strip_prefix('|') {
        trimmed = rest;
    }
    if let Some(rest) = trimmed.strip_suffix('|') {
        // Only strip trailing pipe if it is not escaped (`\|`)
        if !rest.ends_with('\\') {
            trimmed = rest;
        }
    }

    let mut cells = Vec::new();
    let mut current = String::new();
    let mut chars = trimmed.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' && chars.peek() == Some(&'|') {
            chars.next();
            current.push('|');
        } else if ch == '|' {
            cells.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }
    cells.push(current);
    cells
}

fn parse_gfm_table(lines: &[&str], start: usize) -> (String, usize) {
    let headers = split_table_row(lines[start]);
    let delims = split_table_row(lines[start + 1]);
    let aligns: Vec<&str> = delims
        .iter()
        .map(|c| {
            let t = c.trim();
            match (t.starts_with(':'), t.ends_with(':')) {
                (true, true) => " style=\"text-align:center\"",
                (false, true) => " style=\"text-align:right\"",
                (true, false) => " style=\"text-align:left\"",
                (false, false) => "",
            }
        })
        .collect();

    let mut out = String::from("<div class=\"dt-table-wrap\"><table>\n<thead>\n<tr>");
    for (idx, cell) in headers.iter().enumerate() {
        let align = aligns.get(idx).copied().unwrap_or("");
        out.push_str(&format!("<th{align}>{}</th>", render_inline(cell.trim())));
    }
    out.push_str("</tr>\n</thead>\n<tbody>\n");

    let mut i = start + 2;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.is_empty() || !trimmed.contains('|') {
            break;
        }
        let cells = split_table_row(lines[i]);
        out.push_str("<tr>");
        for idx in 0..headers.len() {
            let align = aligns.get(idx).copied().unwrap_or("");
            let content = cells.get(idx).map(|c| c.trim()).unwrap_or("");
            out.push_str(&format!("<td{align}>{}</td>", render_inline(content)));
        }
        out.push_str("</tr>\n");
        i += 1;
    }

    out.push_str("</tbody>\n</table></div>\n");
    (out, i)
}

fn render_code_block(lang: &str, code: &str) -> String {
    let is_compiler_error = lang == "text"
        && (code.starts_with("Compile error:") || code.starts_with("Parse error:"));

    if is_compiler_error {
        return format!(
            "<div class=\"dt-code-block dt-error-block\">\n  <div class=\"dt-code-header\"><span class=\"dt-code-lang\">Compiler Error</span></div>\n  <pre><code>{}</code></pre>\n</div>\n",
            escape_html(code)
        );
    }

    let highlighted = if lang.eq_ignore_ascii_case("dt") || lang.eq_ignore_ascii_case("directedtype") {
        highlight_dt_code(code)
    } else {
        escape_html(code)
    };

    let lang_label = if lang.is_empty() { "code" } else { lang };
    let lang_class = if lang.is_empty() {
        String::new()
    } else {
        format!(" class=\"language-{}\"", escape_html(lang))
    };

    format!(
        "<div class=\"dt-code-block\">\n  <div class=\"dt-code-header\"><span class=\"dt-code-lang\">{lang_label}</span><button class=\"dt-copy-btn\" type=\"button\" aria-label=\"Copy code\">Copy</button></div>\n  <pre><code{lang_class}>{highlighted}</code></pre>\n</div>\n",
        lang_label = escape_html(lang_label),
        lang_class = lang_class,
        highlighted = highlighted,
    )
}

/// Lightweight syntax highlighter for DirectedType (`.dt`) code blocks.
pub fn highlight_dt_code(code: &str) -> String {
    let mut out = String::with_capacity(code.len() * 2);
    let chars: Vec<char> = code.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        let ch = chars[i];

        // Line comment: // ...
        if ch == '/' && i + 1 < len && chars[i + 1] == '/' {
            let start = i;
            while i < len && chars[i] != '\n' {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            out.push_str("<span class=\"tok-comment\">");
            out.push_str(&escape_html(&text));
            out.push_str("</span>");
            continue;
        }

        // String literal: "..."
        if ch == '"' {
            let start = i;
            i += 1;
            while i < len {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if chars[i] == '"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            out.push_str("<span class=\"tok-string\">");
            out.push_str(&escape_html(&text));
            out.push_str("</span>");
            continue;
        }

        // Backslash directive or component literal: \Component, \let, \Text, \\Text
        if ch == '\\' && i + 1 < len && (chars[i + 1].is_ascii_alphabetic() || chars[i + 1] == '_') {
            let start = i;
            i += 1;
            while i < len && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let class = match word.as_str() {
                "\\Component" | "\\let" | "\\alias" | "\\env" | "\\state" | "\\use" | "\\assert"
                | "\\Children" | "\\match" | "\\for" | "\\if" | "\\else" => "tok-keyword",
                _ => "tok-component",
            };
            out.push_str(&format!("<span class=\"{class}\">{}</span>", escape_html(&word)));
            continue;
        }

        // Hex color literal: #RGB, #RGBA, #RRGGBB, #RRGGBBAA
        if ch == '#' && i + 1 < len && chars[i + 1].is_ascii_hexdigit() {
            let start = i;
            i += 1;
            while i < len && chars[i].is_ascii_hexdigit() {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            let hex_len = text.len() - 1;
            if matches!(hex_len, 3 | 4 | 6 | 8) {
                out.push_str(&format!(
                    "<span class=\"tok-color\"><span class=\"tok-swatch\" style=\"background:{c}\"></span>{c}</span>",
                    c = escape_html(&text)
                ));
            } else {
                out.push_str(&escape_html(&text));
            }
            continue;
        }

        // Number + optional unit (16px, 12pt, 1.5em, 50%)
        if ch.is_ascii_digit()
            && (i == 0 || !(chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '_'))
        {
            let start = i;
            while i < len && chars[i].is_ascii_digit() {
                i += 1;
            }
            if i + 1 < len && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
                i += 1;
                while i < len && chars[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if i < len && (chars[i].is_ascii_alphabetic() || chars[i] == '%') {
                while i < len && (chars[i].is_ascii_alphabetic() || chars[i] == '%') {
                    i += 1;
                }
            }
            let text: String = chars[start..i].iter().collect();
            out.push_str(&format!("<span class=\"tok-number\">{}</span>", escape_html(&text)));
            continue;
        }

        // Identifier / keyword / type / property name
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = i;
            while i < len && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();

            // Look ahead for ':' (property key) ignoring spaces
            let mut look = i;
            while look < len && chars[look] == ' ' {
                look += 1;
            }
            let is_prop_key = look < len && chars[look] == ':';

            let class = match word.as_str() {
                "env" | "as" | "true" | "false" | "parent" | "self" | "children" | "prev"
                | "next" => {
                    Some("tok-keyword")
                }
                "only" | "min" | "max" | "sum" | "avg" | "count" => Some("tok-fn"),
                "Distance" | "Float" | "Integer" | "String" | "Boolean" | "Color" | "Area"
                | "Font" | "Angle" => Some("tok-type"),
                _ if is_prop_key => Some("tok-prop"),
                _ => None,
            };

            if let Some(cls) = class {
                out.push_str(&format!("<span class=\"{cls}\">{}</span>", escape_html(&word)));
            } else {
                out.push_str(&escape_html(&word));
            }
            continue;
        }

        out.push_str(&escape_html_char(ch));
        i += 1;
    }

    out
}

/// Renders inline Markdown formatting (`code`, **bold**, *italic*, ~~strike~~, links, images, escapes).
pub fn render_inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        let ch = text[i..].chars().next().unwrap();

        // Backslash escape for ASCII punctuation
        if ch == '\\' && i + 1 < len {
            let next = text[i + 1..].chars().next().unwrap();
            if matches!(
                next,
                '\\' | '`' | '*' | '_' | '{' | '}' | '[' | ']' | '(' | ')' | '#' | '+' | '-'
                    | '.' | '!' | '|' | '~' | '<' | '>'
            ) {
                out.push_str(&escape_html_char(next));
                i += 1 + next.len_utf8();
                continue;
            }
        }

        // Inline code span (`...` or ``...``)
        if ch == '`' {
            let ticks = text[i..].chars().take_while(|&c| c == '`').count();
            let delim = &text[i..i + ticks];
            if let Some(rel_end) = text[i + ticks..].find(delim) {
                let raw = &text[i + ticks..i + ticks + rel_end];
                let content = if raw.len() >= 2 && raw.starts_with(' ') && raw.ends_with(' ') && raw.chars().any(|c| c != ' ') {
                    &raw[1..raw.len() - 1]
                } else {
                    raw
                };
                out.push_str("<code>");
                out.push_str(&escape_html(content));
                out.push_str("</code>");
                i += ticks + rel_end + ticks;
                continue;
            }
        }

        // Inline image: ![alt](url)
        if ch == '!' && i + 1 < len && bytes[i + 1] == b'[' {
            if let Some((alt, url, consumed)) = parse_link_or_image(&text[i + 1..]) {
                out.push_str(&format!(
                    "<img src=\"{}\" alt=\"{}\">",
                    escape_html(url),
                    escape_html(alt)
                ));
                i += 1 + consumed;
                continue;
            }
        }

        // Inline link: [label](url)
        if ch == '[' {
            if let Some((label, url, consumed)) = parse_link_or_image(&text[i..]) {
                out.push_str(&format!(
                    "<a href=\"{}\">{}</a>",
                    escape_html(url),
                    render_inline(label)
                ));
                i += consumed;
                continue;
            }
        }

        // Strikethrough: ~~...~~
        if text[i..].starts_with("~~") {
            if let Some(rel_end) = text[i + 2..].find("~~") {
                if rel_end > 0 {
                    out.push_str("<del>");
                    out.push_str(&render_inline(&text[i + 2..i + 2 + rel_end]));
                    out.push_str("</del>");
                    i += 4 + rel_end;
                    continue;
                }
            }
        }

        // Bold + Italic: ***...***
        if text[i..].starts_with("***") {
            if let Some(rel_end) = text[i + 3..].find("***") {
                if rel_end > 0 {
                    out.push_str("<strong><em>");
                    out.push_str(&render_inline(&text[i + 3..i + 3 + rel_end]));
                    out.push_str("</em></strong>");
                    i += 6 + rel_end;
                    continue;
                }
            }
        }

        // Bold: **...**
        if text[i..].starts_with("**") {
            if let Some(rel_end) = find_closing_delim(&text[i + 2..], "**") {
                if rel_end > 0 {
                    out.push_str("<strong>");
                    out.push_str(&render_inline(&text[i + 2..i + 2 + rel_end]));
                    out.push_str("</strong>");
                    i += 4 + rel_end;
                    continue;
                }
            }
        }

        // Italic: *...*
        if ch == '*' && !text[i..].starts_with("**") {
            if let Some(rel_end) = find_closing_single_star(&text[i + 1..]) {
                if rel_end > 0 {
                    out.push_str("<em>");
                    out.push_str(&render_inline(&text[i + 1..i + 1 + rel_end]));
                    out.push_str("</em>");
                    i += 2 + rel_end;
                    continue;
                }
            }
        }

        // Italic with underscores at word boundaries: _..._
        if ch == '_' && !text[i..].starts_with("__") {
            let prev_is_alnum = i > 0
                && text[..i]
                    .chars()
                    .next_back()
                    .map(|c| c.is_alphanumeric())
                    .unwrap_or(false);
            if !prev_is_alnum {
                if let Some(rel_end) = find_closing_underscore(&text[i + 1..]) {
                    if rel_end > 0 {
                        out.push_str("<em>");
                        out.push_str(&render_inline(&text[i + 1..i + 1 + rel_end]));
                        out.push_str("</em>");
                        i += 2 + rel_end;
                        continue;
                    }
                }
            }
        }

        // Pass through safe inline HTML tags (<img ...>, <br>, <kbd>, <a>, <sup>, <sub>, <span>)
        if ch == '<' {
            if let Some(tag_len) = match_inline_html_tag(&text[i..]) {
                out.push_str(&text[i..i + tag_len]);
                i += tag_len;
                continue;
            }
        }

        out.push_str(&escape_html_char(ch));
        i += ch.len_utf8();
    }

    out
}

fn parse_link_or_image(s: &str) -> Option<(&str, &str, usize)> {
    if !s.starts_with('[') {
        return None;
    }
    let mut depth = 0usize;
    let mut close_bracket = None;
    for (idx, ch) in s.char_indices() {
        match ch {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    close_bracket = Some(idx);
                    break;
                }
            }
            _ => {}
        }
    }
    let cb = close_bracket?;
    let rest = &s[cb + 1..];
    if !rest.starts_with('(') {
        return None;
    }
    let mut paren_depth = 0usize;
    let mut close_paren = None;
    for (idx, ch) in rest.char_indices() {
        match ch {
            '(' => paren_depth += 1,
            ')' => {
                paren_depth -= 1;
                if paren_depth == 0 {
                    close_paren = Some(idx);
                    break;
                }
            }
            _ => {}
        }
    }
    let cp = close_paren?;
    let label = &s[1..cb];
    let url = rest[1..cp].trim();
    Some((label, url, cb + 1 + cp + 1))
}

fn find_closing_delim(s: &str, delim: &str) -> Option<usize> {
    if s.starts_with(' ') {
        return None;
    }
    let mut idx = 0;
    while let Some(pos) = s[idx..].find(delim) {
        let abs = idx + pos;
        if abs > 0 && !s[..abs].ends_with(' ') {
            return Some(abs);
        }
        idx = abs + delim.len();
    }
    None
}

fn find_closing_single_star(s: &str) -> Option<usize> {
    if s.starts_with(' ') {
        return None;
    }
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            // Skip inline code
            if let Some(end) = s[i + 1..].find('`') {
                i = i + 1 + end + 1;
                continue;
            }
        }
        if bytes[i] == b'*' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                i += 2;
                continue;
            }
            if i > 0 && bytes[i - 1] != b' ' {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn find_closing_underscore(s: &str) -> Option<usize> {
    if s.starts_with(' ') {
        return None;
    }
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            if let Some(end) = s[i + 1..].find('`') {
                i = i + 1 + end + 1;
                continue;
            }
        }
        if bytes[i] == b'_' {
            let next_is_alnum = s[i + 1..]
                .chars()
                .next()
                .map(|c| c.is_alphanumeric())
                .unwrap_or(false);
            if i > 0 && bytes[i - 1] != b' ' && !next_is_alnum {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn match_inline_html_tag(s: &str) -> Option<usize> {
    let close = s.find('>')?;
    let inner = &s[1..close];
    let tag_name = inner
        .trim_start_matches('/')
        .split(|c: char| c.is_whitespace() || c == '/')
        .next()?;
    let lower = tag_name.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "img" | "br" | "a" | "kbd" | "sup" | "sub" | "span" | "code" | "strong" | "em" | "mark"
    ) {
        Some(close + 1)
    } else {
        None
    }
}

/// Strips inline Markdown formatting to get plain text for TOC labels and `<title>`.
fn strip_inline_markdown(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let bytes = s.as_bytes();

    while i < bytes.len() {
        let ch = s[i..].chars().next().unwrap();
        if ch == '`' {
            i += 1;
            continue;
        }
        if ch == '[' {
            if let Some((label, _url, consumed)) = parse_link_or_image(&s[i..]) {
                out.push_str(&strip_inline_markdown(label));
                i += consumed;
                continue;
            }
        }
        if ch == '*' || ch == '~' {
            i += 1;
            continue;
        }
        out.push(ch);
        i += ch.len_utf8();
    }

    out.trim().to_string()
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        out.push_str(&escape_html_char(ch));
    }
    out
}

fn escape_html_char(ch: char) -> String {
    match ch {
        '&' => "&amp;".to_string(),
        '<' => "&lt;".to_string(),
        '>' => "&gt;".to_string(),
        '"' => "&quot;".to_string(),
        _ => ch.to_string(),
    }
}

const HTML_STYLESHEET: &str = r#"    :root {
      --bg: #ffffff;
      --bg-subtle: #f8fafc;
      --surface: #f1f5f9;
      --text: #0f172a;
      --text-secondary: #475569;
      --text-muted: #64748b;
      --border: #e2e8f0;
      --accent: #2563eb;
      --accent-soft: #eff6ff;
      --code-bg: #f8fafc;
      --code-header-bg: #f1f5f9;
      --inline-code-bg: #f1f5f9;
      --inline-code-text: #0f172a;
      --error-bg: #fef2f2;
      --error-border: #fecaca;
      --error-header: #fee2e2;
      --error-text: #991b1b;
      --shadow-sm: 0 1px 2px rgba(15, 23, 42, 0.05);
      --shadow-md: 0 6px 20px rgba(15, 23, 42, 0.08);
      --tok-keyword: #7c3aed;
      --tok-component: #0369a1;
      --tok-type: #0f766e;
      --tok-prop: #1d4ed8;
      --tok-fn: #b45309;
      --tok-string: #15803d;
      --tok-number: #c2410c;
      --tok-color: #be185d;
      --tok-comment: #64748b;
      --sidebar-width: 272px;
      --topbar-height: 54px;
    }

    @media (prefers-color-scheme: dark) {
      :root:not([data-theme="light"]) {
        --bg: #0b1120;
        --bg-subtle: #0f172a;
        --surface: #1e293b;
        --text: #e2e8f0;
        --text-secondary: #cbd5e1;
        --text-muted: #94a3b8;
        --border: #1e293b;
        --accent: #60a5fa;
        --accent-soft: rgba(96, 165, 250, 0.14);
        --code-bg: #0f172a;
        --code-header-bg: #162033;
        --inline-code-bg: #1e293b;
        --inline-code-text: #e2e8f0;
        --error-bg: rgba(127, 29, 29, 0.25);
        --error-border: #7f1d1d;
        --error-header: rgba(127, 29, 29, 0.45);
        --error-text: #fecaca;
        --shadow-sm: 0 1px 2px rgba(0, 0, 0, 0.3);
        --shadow-md: 0 8px 24px rgba(0, 0, 0, 0.45);
        --tok-keyword: #c4b5fd;
        --tok-component: #7dd3fc;
        --tok-type: #5eead4;
        --tok-prop: #93c5fd;
        --tok-fn: #fcd34d;
        --tok-string: #86efac;
        --tok-number: #fdba74;
        --tok-color: #f9a8d4;
        --tok-comment: #64748b;
      }
    }

    :root[data-theme="dark"] {
      --bg: #0b1120;
      --bg-subtle: #0f172a;
      --surface: #1e293b;
      --text: #e2e8f0;
      --text-secondary: #cbd5e1;
      --text-muted: #94a3b8;
      --border: #1e293b;
      --accent: #60a5fa;
      --accent-soft: rgba(96, 165, 250, 0.14);
      --code-bg: #0f172a;
      --code-header-bg: #162033;
      --inline-code-bg: #1e293b;
      --inline-code-text: #e2e8f0;
      --error-bg: rgba(127, 29, 29, 0.25);
      --error-border: #7f1d1d;
      --error-header: rgba(127, 29, 29, 0.45);
      --error-text: #fecaca;
      --shadow-sm: 0 1px 2px rgba(0, 0, 0, 0.3);
      --shadow-md: 0 8px 24px rgba(0, 0, 0, 0.45);
      --tok-keyword: #c4b5fd;
      --tok-component: #7dd3fc;
      --tok-type: #5eead4;
      --tok-prop: #93c5fd;
      --tok-fn: #fcd34d;
      --tok-string: #86efac;
      --tok-number: #fdba74;
      --tok-color: #f9a8d4;
      --tok-comment: #64748b;
    }

    *, *::before, *::after {
      box-sizing: border-box;
    }

    html {
      scroll-behavior: smooth;
      -webkit-text-size-adjust: 100%;
    }

    body {
      margin: 0;
      background: var(--bg);
      color: var(--text);
      font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif;
      font-size: 16px;
      line-height: 1.7;
    }

    /* Top bar */
    .dt-topbar {
      position: sticky;
      top: 0;
      z-index: 40;
      height: var(--topbar-height);
      background: color-mix(in srgb, var(--bg) 88%, transparent);
      backdrop-filter: blur(10px);
      -webkit-backdrop-filter: blur(10px);
      border-bottom: 1px solid var(--border);
    }

    .dt-topbar-inner {
      max-width: 1180px;
      height: 100%;
      margin: 0 auto;
      padding: 0 24px;
      display: flex;
      align-items: center;
      gap: 12px;
    }

    .dt-topbar-title {
      font-weight: 650;
      font-size: 15px;
      color: var(--text);
      text-decoration: none;
      letter-spacing: -0.01em;
      margin-right: auto;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
    }

    .dt-menu-btn {
      display: none;
      align-items: center;
      gap: 6px;
      padding: 6px 10px;
      border-radius: 8px;
      border: 1px solid var(--border);
      background: var(--bg-subtle);
      color: var(--text);
      font: inherit;
      font-size: 13px;
      font-weight: 500;
      cursor: pointer;
    }

    .dt-theme-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 34px;
      height: 34px;
      border-radius: 8px;
      border: 1px solid var(--border);
      background: var(--bg-subtle);
      color: var(--text-secondary);
      font-size: 16px;
      cursor: pointer;
      transition: background 0.15s, color 0.15s;
    }

    .dt-theme-btn:hover {
      background: var(--surface);
      color: var(--text);
    }

    /* Page layout */
    .dt-layout {
      max-width: 1180px;
      margin: 0 auto;
      padding: 32px 24px 80px;
      display: grid;
      gap: 48px;
      align-items: start;
    }

    .dt-layout.has-sidebar {
      grid-template-columns: var(--sidebar-width) minmax(0, 1fr);
    }

    .dt-layout.no-sidebar {
      grid-template-columns: minmax(0, 800px);
      justify-content: center;
    }

    /* Floating sticky sidebar */
    .dt-sidebar {
      position: sticky;
      top: calc(var(--topbar-height) + 24px);
      max-height: calc(100vh - var(--topbar-height) - 48px);
      overflow-y: auto;
      padding: 16px 14px;
      background: var(--bg-subtle);
      border: 1px solid var(--border);
      border-radius: 12px;
      box-shadow: var(--shadow-sm);
    }

    .dt-sidebar::-webkit-scrollbar {
      width: 6px;
    }

    .dt-sidebar::-webkit-scrollbar-thumb {
      background: var(--border);
      border-radius: 999px;
    }

    .dt-sidebar-header {
      padding: 0 8px 12px;
      margin-bottom: 10px;
      border-bottom: 1px solid var(--border);
    }

    .dt-sidebar-eyebrow {
      font-size: 11px;
      font-weight: 700;
      text-transform: uppercase;
      letter-spacing: 0.08em;
      color: var(--text-muted);
      margin-bottom: 2px;
    }

    .dt-sidebar-title {
      display: block;
      font-size: 14px;
      font-weight: 650;
      color: var(--text);
      text-decoration: none;
    }

    /* Topbar site/chapter breadcrumb */
    .dt-topbar-crumb {
      display: flex;
      align-items: center;
      gap: 8px;
      min-width: 0;
      overflow: hidden;
    }

    .dt-topbar-site {
      font-size: 13.5px;
      font-weight: 600;
      color: var(--text-muted);
      text-decoration: none;
      white-space: nowrap;
      flex-shrink: 0;
    }

    .dt-topbar-site:hover {
      color: var(--accent);
    }

    .dt-topbar-sep {
      color: var(--border);
      flex-shrink: 0;
    }

    /* Collapsible chapter switcher at the top of the left sidebar */
    .dt-chapter-switcher {
      padding-bottom: 12px;
      margin-bottom: 12px;
      border-bottom: 1px solid var(--border);
    }

    .dt-chapter-summary {
      list-style: none;
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 8px 10px;
      border-radius: 8px;
      background: var(--surface);
      border: 1px solid var(--border);
      cursor: pointer;
      user-select: none;
      transition: border-color 0.15s, background 0.15s;
    }

    .dt-chapter-summary::-webkit-details-marker {
      display: none;
    }

    .dt-chapter-summary:hover {
      border-color: var(--accent);
    }

    .dt-chapter-switcher[open] .dt-chapter-summary {
      border-color: var(--accent);
      background: var(--accent-soft);
    }

    .dt-chapter-summary-text {
      min-width: 0;
      flex: 1;
    }

    .dt-chapter-summary .dt-sidebar-title {
      line-height: 1.3;
    }

    .dt-chapter-chevron {
      flex-shrink: 0;
      color: var(--text-muted);
      transition: transform 0.18s ease, color 0.15s;
    }

    .dt-chapter-switcher[open] .dt-chapter-chevron {
      transform: rotate(180deg);
      color: var(--accent);
    }

    .dt-chapter-menu {
      margin-top: 8px;
      padding: 4px 2px 2px;
    }

    .dt-chapter-section-title {
      font-size: 11px;
      font-weight: 700;
      text-transform: uppercase;
      letter-spacing: 0.06em;
      color: var(--text-muted);
      padding: 8px 8px 4px;
    }

    .dt-chapter-section-title:first-child {
      padding-top: 2px;
    }

    .dt-chapter-list {
      list-style: none;
      margin: 0;
      padding: 0;
    }

    .dt-chapter-item {
      margin: 2px 0;
    }

    .dt-chapter-link {
      display: block;
      padding: 6px 10px;
      border-radius: 7px;
      color: var(--text-secondary);
      text-decoration: none;
      font-size: 13.5px;
      line-height: 1.35;
      transition: background 0.15s, color 0.15s;
    }

    .dt-chapter-link:hover {
      background: var(--surface);
      color: var(--text);
    }

    .dt-chapter-link.is-current {
      background: var(--accent-soft);
      color: var(--accent);
      font-weight: 650;
    }

    .dt-toc-eyebrow {
      padding: 0 10px 6px;
    }

    /* Previous / Next chapter footer */
    .dt-pager {
      margin-top: 48px;
      padding-top: 24px;
      border-top: 1px solid var(--border);
      display: grid;
      grid-template-columns: repeat(2, minmax(0, 1fr));
      gap: 16px;
    }

    .dt-pager-card {
      display: flex;
      flex-direction: column;
      gap: 4px;
      padding: 14px 16px;
      border-radius: 10px;
      border: 1px solid var(--border);
      background: var(--bg-subtle);
      text-decoration: none;
      transition: border-color 0.15s, background 0.15s;
    }

    .dt-pager-card:hover {
      border-color: var(--accent);
      background: var(--accent-soft);
    }

    .dt-pager-next {
      text-align: right;
    }

    .dt-pager-label {
      font-size: 12px;
      font-weight: 600;
      color: var(--text-muted);
    }

    .dt-pager-title {
      font-size: 14.5px;
      font-weight: 600;
      color: var(--text);
    }

    .dt-pager-card:hover .dt-pager-title {
      color: var(--accent);
    }

    @media (max-width: 640px) {
      .dt-pager {
        grid-template-columns: 1fr;
      }
      .dt-topbar-site,
      .dt-topbar-sep {
        display: none;
      }
    }

    .dt-toc-list {
      list-style: none;
      margin: 0;
      padding: 0;
    }

    .dt-toc-item {
      margin: 2px 0;
    }

    .dt-toc-link {
      display: block;
      padding: 5px 10px;
      border-radius: 7px;
      border-left: 2px solid transparent;
      color: var(--text-secondary);
      text-decoration: none;
      font-size: 13.5px;
      line-height: 1.4;
      transition: background 0.15s, color 0.15s, border-color 0.15s;
    }

    .dt-toc-link:hover {
      background: var(--surface);
      color: var(--text);
    }

    .dt-toc-link.is-active {
      background: var(--accent-soft);
      color: var(--accent);
      border-left-color: var(--accent);
      font-weight: 600;
    }

    .dt-toc-depth-0 .dt-toc-link {
      font-weight: 550;
      margin-top: 6px;
    }

    .dt-toc-depth-0:first-child .dt-toc-link {
      margin-top: 0;
    }

    .dt-toc-depth-1 .dt-toc-link {
      padding-left: 20px;
      font-size: 13px;
    }

    .dt-toc-depth-2 .dt-toc-link {
      padding-left: 32px;
      font-size: 12.5px;
      color: var(--text-muted);
    }

    .dt-toc-depth-3 .dt-toc-link {
      padding-left: 42px;
      font-size: 12px;
      color: var(--text-muted);
    }

    /* Inline TOC (when <!-- toc --> is used) */
    .dt-inline-toc {
      margin: 24px 0 32px;
      padding: 18px 22px;
      background: var(--bg-subtle);
      border: 1px solid var(--border);
      border-radius: 12px;
    }

    .dt-inline-toc-title {
      font-size: 12px;
      font-weight: 700;
      text-transform: uppercase;
      letter-spacing: 0.08em;
      color: var(--text-muted);
      margin-bottom: 10px;
    }

    .dt-inline-toc ul {
      list-style: none;
      margin: 0;
      padding: 0;
    }

    .dt-inline-toc li {
      margin: 4px 0;
    }

    .dt-inline-toc a {
      color: var(--text-secondary);
      text-decoration: none;
      font-size: 14.5px;
    }

    .dt-inline-toc a:hover {
      color: var(--accent);
      text-decoration: underline;
    }

    .dt-inline-toc-depth-1 { padding-left: 16px; }
    .dt-inline-toc-depth-2 { padding-left: 32px; }
    .dt-inline-toc-depth-3 { padding-left: 48px; }

    /* Article typography */
    .dt-content {
      min-width: 0;
    }

    .dt-article {
      max-width: 780px;
    }

    .dt-article h1,
    .dt-article h2,
    .dt-article h3,
    .dt-article h4,
    .dt-article h5,
    .dt-article h6 {
      scroll-margin-top: calc(var(--topbar-height) + 24px);
      line-height: 1.3;
      letter-spacing: -0.02em;
      color: var(--text);
      position: relative;
    }

    .dt-article h1 {
      font-size: 2.25rem;
      font-weight: 750;
      margin: 0 0 20px;
      padding-bottom: 14px;
      border-bottom: 1px solid var(--border);
    }

    .dt-article h2 {
      font-size: 1.6rem;
      font-weight: 700;
      margin: 48px 0 16px;
      padding-bottom: 8px;
      border-bottom: 1px solid var(--border);
    }

    .dt-article h3 {
      font-size: 1.28rem;
      font-weight: 650;
      margin: 34px 0 12px;
    }

    .dt-article h4 {
      font-size: 1.08rem;
      font-weight: 650;
      margin: 26px 0 10px;
    }

    .dt-anchor {
      margin-left: 8px;
      color: var(--text-muted);
      text-decoration: none;
      font-weight: 400;
      opacity: 0;
      transition: opacity 0.15s, color 0.15s;
    }

    .dt-article h2:hover .dt-anchor,
    .dt-article h3:hover .dt-anchor,
    .dt-article h4:hover .dt-anchor,
    .dt-anchor:focus {
      opacity: 1;
    }

    .dt-anchor:hover {
      color: var(--accent);
    }

    .dt-article p {
      margin: 0 0 16px;
    }

    .dt-article a {
      color: var(--accent);
      text-decoration-thickness: 1px;
      text-underline-offset: 2px;
    }

    .dt-article ul,
    .dt-article ol {
      margin: 0 0 18px;
      padding-left: 24px;
    }

    .dt-article li {
      margin: 6px 0;
    }

    .dt-article hr {
      border: 0;
      border-top: 1px solid var(--border);
      margin: 32px 0;
    }

    .dt-article blockquote {
      margin: 20px 0;
      padding: 12px 18px;
      border-left: 3px solid var(--accent);
      background: var(--bg-subtle);
      border-radius: 0 8px 8px 0;
      color: var(--text-secondary);
    }

    .dt-article blockquote p:last-child {
      margin-bottom: 0;
    }

    /* Inline code */
    .dt-article :not(pre) > code {
      font-family: ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, "Liberation Mono", monospace;
      font-size: 0.875em;
      padding: 2px 6px;
      border-radius: 5px;
      background: var(--inline-code-bg);
      color: var(--inline-code-text);
      border: 1px solid var(--border);
    }

    /* Code blocks */
    .dt-code-block {
      margin: 18px 0 20px;
      border: 1px solid var(--border);
      border-radius: 10px;
      overflow: hidden;
      background: var(--code-bg);
      box-shadow: var(--shadow-sm);
    }

    .dt-code-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 6px 12px;
      background: var(--code-header-bg);
      border-bottom: 1px solid var(--border);
      font-size: 12px;
      color: var(--text-muted);
    }

    .dt-code-lang {
      font-family: ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, monospace;
      font-weight: 600;
      text-transform: uppercase;
      letter-spacing: 0.05em;
      font-size: 11px;
    }

    .dt-copy-btn {
      padding: 2px 9px;
      border-radius: 6px;
      border: 1px solid var(--border);
      background: var(--bg);
      color: var(--text-secondary);
      font: inherit;
      font-size: 11.5px;
      cursor: pointer;
      transition: background 0.15s, color 0.15s;
    }

    .dt-copy-btn:hover {
      background: var(--surface);
      color: var(--text);
    }

    .dt-code-block pre {
      margin: 0;
      padding: 14px 16px;
      overflow-x: auto;
      font-family: ui-monospace, SFMono-Regular, "SF Mono", Menlo, Consolas, "Liberation Mono", monospace;
      font-size: 13.5px;
      line-height: 1.55;
    }

    .dt-code-block code {
      font-family: inherit;
    }

    /* Error code block */
    .dt-error-block {
      border-color: var(--error-border);
      background: var(--error-bg);
    }

    .dt-error-block .dt-code-header {
      background: var(--error-header);
      border-bottom-color: var(--error-border);
      color: var(--error-text);
    }

    .dt-error-block pre {
      color: var(--error-text);
    }

    /* Syntax tokens */
    .tok-keyword { color: var(--tok-keyword); font-weight: 600; }
    .tok-component { color: var(--tok-component); font-weight: 600; }
    .tok-type { color: var(--tok-type); font-weight: 500; }
    .tok-prop { color: var(--tok-prop); }
    .tok-fn { color: var(--tok-fn); }
    .tok-string { color: var(--tok-string); }
    .tok-number { color: var(--tok-number); }
    .tok-color { color: var(--tok-color); }
    .tok-comment { color: var(--tok-comment); font-style: italic; }

    .tok-swatch {
      display: inline-block;
      width: 0.72em;
      height: 0.72em;
      margin-right: 4px;
      vertical-align: -1px;
      border-radius: 2px;
      border: 1px solid rgba(128, 128, 128, 0.45);
    }

    /* Rendered DirectedType output figures */
    .dt-figure {
      margin: 14px 0 26px;
      padding: 14px 18px;
      display: flex;
      justify-content: center;
      align-items: center;
      background: #ffffff;
      border: 1px solid var(--border);
      border-radius: 10px;
      box-shadow: var(--shadow-sm);
      overflow-x: auto;
    }

    .dt-figure img {
      display: block;
      max-width: 100%;
      height: auto;
    }

    /* Side-by-side docgen tables */
    .dt-side-by-side {
      margin: 18px 0 24px;
      overflow-x: auto;
    }

    .dt-side-by-side > table {
      width: 100%;
      border-collapse: separate;
      border-spacing: 16px 0;
      margin: 0 -16px;
    }

    .dt-side-by-side > table > tbody > tr > td,
    .dt-side-by-side > table > tr > td {
      vertical-align: top;
      width: 50%;
    }

    /* GFM data tables */
    .dt-table-wrap {
      margin: 20px 0;
      overflow-x: auto;
    }

    .dt-table-wrap table {
      width: 100%;
      border-collapse: collapse;
      font-size: 14.5px;
    }

    .dt-table-wrap th,
    .dt-table-wrap td {
      padding: 9px 12px;
      border: 1px solid var(--border);
      text-align: left;
    }

    .dt-table-wrap th {
      background: var(--bg-subtle);
      font-weight: 650;
    }

    /* Responsive drawer on narrower screens */
    .dt-backdrop {
      position: fixed;
      inset: 0;
      z-index: 45;
      background: rgba(15, 23, 42, 0.45);
    }

    @media (max-width: 960px) {
      .dt-menu-btn {
        display: inline-flex;
      }

      .dt-layout.has-sidebar {
        grid-template-columns: minmax(0, 1fr);
        gap: 0;
        padding-top: 24px;
      }

      .dt-sidebar {
        position: fixed;
        top: var(--topbar-height);
        left: 0;
        bottom: 0;
        z-index: 50;
        width: min(300px, 85vw);
        max-height: none;
        border-radius: 0;
        border-top: 0;
        border-left: 0;
        border-bottom: 0;
        transform: translateX(-100%);
        transition: transform 0.2s ease;
        box-shadow: var(--shadow-md);
      }

      .dt-sidebar.is-open {
        transform: translateX(0);
      }
    }"#;

const HTML_SCRIPT: &str = r#"    (function () {
      // 1. Light/dark theme toggle
      const root = document.documentElement;
      const themeBtn = document.getElementById('dt-theme-btn');
      const storedTheme = (() => {
        try { return localStorage.getItem('dt-doc-theme'); } catch (_) { return null; }
      })();
      if (storedTheme === 'light' || storedTheme === 'dark') {
        root.setAttribute('data-theme', storedTheme);
      }
      if (themeBtn) {
        themeBtn.addEventListener('click', () => {
          const prefersDark = window.matchMedia('(prefers-color-scheme: dark)').matches;
          const current = root.getAttribute('data-theme') || (prefersDark ? 'dark' : 'light');
          const next = current === 'dark' ? 'light' : 'dark';
          root.setAttribute('data-theme', next);
          try { localStorage.setItem('dt-doc-theme', next); } catch (_) {}
        });
      }

      // 2. Mobile drawer toggle
      const sidebar = document.getElementById('dt-sidebar');
      const menuBtn = document.getElementById('dt-menu-btn');
      const backdrop = document.getElementById('dt-backdrop');
      function setSidebarOpen(open) {
        if (!sidebar) return;
        sidebar.classList.toggle('is-open', open);
        if (menuBtn) menuBtn.setAttribute('aria-expanded', open ? 'true' : 'false');
        if (backdrop) backdrop.hidden = !open;
      }
      if (menuBtn) {
        menuBtn.addEventListener('click', () => {
          setSidebarOpen(!sidebar.classList.contains('is-open'));
        });
      }
      if (backdrop) {
        backdrop.addEventListener('click', () => setSidebarOpen(false));
      }
      document.addEventListener('keydown', (e) => {
        if (e.key === 'Escape') {
          setSidebarOpen(false);
          const switcher = document.getElementById('dt-chapter-switcher');
          if (switcher) switcher.removeAttribute('open');
        }
      });

      // 3. Active-section scroll-spy for floating sidebar TOC
      const tocLinks = Array.from(document.querySelectorAll('.dt-toc-link'));
      if (tocLinks.length > 0) {
        const sections = tocLinks
          .map((link) => {
            const id = link.getAttribute('data-target');
            const el = id ? document.getElementById(id) : null;
            return el ? { id, el, link } : null;
          })
          .filter(Boolean);

        let activeId = null;
        function setActive(id) {
          if (id === activeId) return;
          activeId = id;
          for (const s of sections) {
            const match = s.id === id;
            s.link.classList.toggle('is-active', match);
            if (match && sidebar) {
              const linkRect = s.link.getBoundingClientRect();
              const sideRect = sidebar.getBoundingClientRect();
              if (linkRect.top < sideRect.top + 40 || linkRect.bottom > sideRect.bottom - 40) {
                s.link.scrollIntoView({ block: 'nearest' });
              }
            }
          }
        }

        function updateActiveFromScroll() {
          const offset = 110;
          let current = sections[0]?.id || null;
          for (const s of sections) {
            if (s.el.getBoundingClientRect().top <= offset) {
              current = s.id;
            } else {
              break;
            }
          }
          if (window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 4) {
            current = sections[sections.length - 1]?.id || current;
          }
          setActive(current);
        }

        let ticking = false;
        window.addEventListener('scroll', () => {
          if (!ticking) {
            ticking = true;
            requestAnimationFrame(() => {
              updateActiveFromScroll();
              ticking = false;
            });
          }
        }, { passive: true });
        updateActiveFromScroll();

        for (const s of sections) {
          s.link.addEventListener('click', () => {
            setActive(s.id);
            setSidebarOpen(false);
          });
        }
      }

      // 4. Copy buttons on code blocks
      for (const btn of document.querySelectorAll('.dt-copy-btn')) {
        btn.addEventListener('click', async () => {
          const block = btn.closest('.dt-code-block');
          const code = block ? block.querySelector('pre code') : null;
          if (!code) return;
          try {
            await navigator.clipboard.writeText(code.innerText);
            const prev = btn.textContent;
            btn.textContent = 'Copied!';
            setTimeout(() => { btn.textContent = prev; }, 1400);
          } catch (_) {}
        });
      }
    })();"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_slugify_and_duplicate_headings() {
        assert_eq!(slugify_heading("Properties"), "properties");
        assert_eq!(slugify_heading("Navigating the DOM"), "navigating-the-dom");
        assert_eq!(
            slugify_heading("Thinking in DAGs: Self-Reference, Cycles & Sizing Directions"),
            "thinking-in-dags-self-reference-cycles--sizing-directions"
        );

        let md = "# Title\n\n## Intro\n\n## Intro\n\n### Intro\n";
        let headings = extract_headings(md);
        assert_eq!(headings.len(), 4);
        assert_eq!(headings[1].id, "intro");
        assert_eq!(headings[2].id, "intro-1");
        assert_eq!(headings[3].id, "intro-2");
    }

    #[test]
    fn test_expand_markdown_toc_and_inline_html_toc() {
        let md = "\
# Tutorial

<!-- toc -->

## Properties

### Types

#### Private Properties

```dt
# not a heading
\\Text { Hello }
```

## Navigating the DOM
";
        let expanded = expand_markdown_toc(md);
        assert!(expanded.contains("- [Properties](#properties)"));
        assert!(expanded.contains("  - [Types](#types)"));
        assert!(expanded.contains("    - [Private Properties](#private-properties)"));
        assert!(expanded.contains("- [Navigating the DOM](#navigating-the-dom)"));
        assert!(!expanded.contains("[not a heading]"));

        let html = render_markdown_to_html_page(md, &HtmlOptions::default());
        assert!(html.contains("<title>Tutorial</title>"));
        assert!(html.contains("<aside class=\"dt-sidebar\""));
        assert!(html.contains("<nav class=\"dt-inline-toc\""));
        assert!(html.contains("data-target=\"properties\""));
        assert!(html.contains("data-target=\"private-properties\""));
        assert!(html.contains("<h2 id=\"properties\">Properties"));
        assert!(html.contains("<h4 id=\"private-properties\">Private Properties"));
    }

    #[test]
    fn test_dt_syntax_highlighting_and_error_blocks() {
        let md = "\
```dt
// Draw a card
\\Component Card(width: Distance) {
    \\let bg = #f8fafc;
    \\Rect(width: 16px, color: bg)
}
```

```text
Compile error: Node 'Foo' has no public property 'y' (7:18)
```
";
        let body = render_markdown_body(md).body_html;
        assert!(body.contains("tok-comment"));
        assert!(body.contains("tok-keyword\">\\Component</span>"));
        assert!(body.contains("tok-type\">Distance</span>"));
        assert!(body.contains("tok-color\">"));
        assert!(body.contains("tok-number\">16px</span>"));
        assert!(body.contains("dt-error-block"));
        assert!(body.contains("Compiler Error"));
    }

    #[test]
    fn test_inline_formatting_lists_and_side_by_side_table() {
        let md = "\
Paragraph with **bold**, *italic*, `\\Text`, and `snake_case_name` plus a [link](https://example.com).

* First item
  continued on second line
* Second item with card_style untouched

<table>
<tr>
<td>

```dt
\\Rect(width: 10px)
```

</td>
<td>

<img src=\"images/intro/example_1.png\" alt=\"Example 1\" width=\"100\" height=\"50\">

</td>
</tr>
</table>
";
        let body = render_markdown_body(md).body_html;
        assert!(body.contains("<strong>bold</strong>"));
        assert!(body.contains("<em>italic</em>"));
        assert!(body.contains("<code>\\Text</code>"));
        assert!(body.contains("<a href=\"https://example.com\">link</a>"));
        assert!(body.contains("<li>First item continued on second line</li>"));
        assert!(body.contains("<li>Second item with card_style untouched</li>"));
        assert!(body.contains("dt-side-by-side"));
        assert!(body.contains("tok-component\">\\Rect</span>"));
        assert!(body.contains("dt-figure"));
    }

    #[test]
    fn test_no_sidebar_option() {
        let md = "# Doc\n\n## Section A\n\nHello.\n";
        let html = render_markdown_to_html_page(
            md,
            &HtmlOptions {
                title: Some("Custom Title".to_string()),
                sidebar_toc: false,
                site_nav: None,
            },
        );
        assert!(html.contains("<title>Custom Title</title>"));
        assert!(html.contains("no-sidebar"));
        assert!(!html.contains("<aside class=\"dt-sidebar\""));
    }

    #[test]
    fn test_site_nav_chapter_switcher_and_pager() {
        let md = "# Values & Expressions\n\n## Types\n\nHello.\n\n## Operators\n\nWorld.\n";
        let prev = SiteNavPage {
            title: "Introduction".to_string(),
            href: "intro.html".to_string(),
            is_current: false,
            is_chapter: true,
        };
        let curr = SiteNavPage {
            title: "Values & Expressions".to_string(),
            href: "values_and_expressions.html".to_string(),
            is_current: true,
            is_chapter: true,
        };
        let next = SiteNavPage {
            title: "Modules & Components".to_string(),
            href: "modules_and_components.html".to_string(),
            is_current: false,
            is_chapter: true,
        };
        let nav = SiteNav {
            site_title: "DirectedType Tutorial".to_string(),
            home_href: Some("index.html".to_string()),
            is_home: false,
            sections: vec![SiteNavSection {
                title: Some("Part I".to_string()),
                pages: vec![prev.clone(), curr, next.clone()],
            }],
            prev: Some(prev),
            next: Some(next),
        };
        let html = render_markdown_to_html_page(
            md,
            &HtmlOptions {
                title: None,
                sidebar_toc: true,
                site_nav: Some(nav),
            },
        );
        // Collapsible chapter switcher separated from page headings
        assert!(html.contains("<details class=\"dt-chapter-switcher\""));
        assert!(html.contains("Chapter 2 of 3"));
        assert!(html.contains("dt-chapter-link is-current\" href=\"values_and_expressions.html\" aria-current=\"page\""));
        assert!(html.contains("On this page"));
        assert!(html.contains("data-target=\"types\""));
        // Previous / Next chapter footer cards
        assert!(html.contains("dt-pager-prev\" href=\"intro.html\""));
        assert!(html.contains("dt-pager-next\" href=\"modules_and_components.html\""));
    }

    #[test]
    fn test_gfm_table_escaped_pipes() {
        let md = "\
| Prec | Op | Desc |
| :---: | :--- | :--- |
| 9 | `\\|\\|` | Logical OR |
";
        let body = render_markdown_body(md).body_html;
        assert!(body.contains("><code>||</code></td>"), "got:\n{body}");
        assert!(body.contains(">Logical OR</td>"), "got:\n{body}");
    }
}
