const EXAMPLES = [
  {
    id: "welcome",
    name: "Welcome Card (std:layout)",
    source: `\\use std:layout/PadOut
\\use std:layout/VStackStretch
\\use std:layout/HStack
\\use std:layout/ZStack
\\use std:layout/HDivider

\\PadOut(padding: 32px, x: 0, y: 0) {
    \\VStackStretch(
        width: min(max(window.width - 64px, 440px), 680px),
        gap: 18px
    ) {
        \\Text(font: \\Font(size: 32px, weight: 700, color: #0f172a)) {
            DirectedType in the Browser
        }

        \\Text(font: \\Font(size: 15px, color: #475569)) {
            Compiled directly to WebAssembly and rasterized with vello_cpu + Parley. Edit any value on the left to re-solve the layout DAG in real time.
        }

        \\ZStack {
            \\Rect(
                x: parent.x,
                y: parent.y,
                width: parent.width,
                height: card_body.height + 40px,
                color: #0f172a,
                radius: 12px,
                border_width: 1.5px,
                border_color: #38bdf8,
                shadow: \\Shadow(offset_y: 8px, blur: 20px, color: #0f172a28)
            )
            \\let card_body = \\VStackStretch(
                x: parent.x + 20px,
                y: parent.y + 20px,
                width: parent.width - 40px,
                gap: 8px
            ) {
                \\Text(font: \\Font(size: 12px, weight: 700, letter_spacing: 0.8px, color: #38bdf8)) {
                    SINGLE-PASS DAG LAYOUT
                }
                \\Text(font: \\Font(size: 14px, color: #e2e8f0)) {
                    Every box coordinate is an explicit edge in a topological dependency graph — no cascading stylesheets and no multi-pass reflow loops.
                }
                \\Text(font: \\Font(family: "JetBrains Mono", size: 13px, color: #94a3b8)) {
                    window.width = \\(window.width.to_px().to_fixed(0))px
                }
            };
        }

        \\HDivider(thickness: 1px, color: #e2e8f0)

        \\HStack(gap: 12px) {
            \\Text(font: \\Font(size: 13px, weight: 600, color: #2563eb)) {
                Parley Shaping
            }
            \\Text(font: \\Font(size: 13px, color: #94a3b8)) { • }
            \\Text(font: \\Font(size: 13px, weight: 600, color: #059669)) {
                vello_cpu 2D
            }
            \\Text(font: \\Font(size: 13px, color: #94a3b8)) { • }
            \\Text(font: \\Font(size: 13px, weight: 600, color: #7c3aed)) {
                Zero Server Compute
            }
        }
    }
}
`,
  },
  {
    id: "material",
    name: "Material Interactive Controls",
    source: `\\use std:Align
\\use std:layout/VStack
\\use std:layout/HStack
\\use { MaterialColor, material_primary, material_text_secondary } from material:Palette
\\use { Button, ButtonVariant } from material:Button
\\use { Paper } from material:Paper
\\use { H5, Subtitle2, Body2 } from material:Typography
\\use { Switch } from material:Switch
\\use { Checkbox } from material:Checkbox
\\use { Slider, SliderValueLabelDisplay } from material:Slider

\\Rect(
    x: 0,
    y: 0,
    width: max(window.width, page.right + 32px),
    height: max(window.height, page.bottom + 32px),
    color: #f5f5f5
)

\\let card_width = min(max(window.width - 64px, 320px), 640px);

\\let page = \\VStack(x: 32px, y: 28px, gap: 16px) {
    \\H5(color: material_primary.main) {
        Interactive Material Controls
    }
    \\Body2(color: material_text_secondary) {
        Hover, click, toggle switches, and drag the slider — all running client-side inside WASM.
    }

    \\Paper("buttons_card"; elevation: 1, radius: 10px, padding_x: 20px, padding_y: 18px) {
        \\VStack(min_width: card_width - 40px, gap: 12px) {
            \\Subtitle2(color: material_text_secondary) { BUTTONS }
            \\HStack(gap: 12px, align: Align.Center) {
                \\Button("b1"; variant: ButtonVariant.Contained, color: MaterialColor.Primary) { Primary }
                \\Button("b2"; variant: ButtonVariant.Contained, color: MaterialColor.Secondary) { Secondary }
                \\Button("b3"; variant: ButtonVariant.Outlined, color: MaterialColor.Primary) { Outlined }
                \\Button("b4"; variant: ButtonVariant.Text, color: MaterialColor.Success) { Success }
            }
        }
    }

    \\Paper("toggles_card"; elevation: 1, radius: 10px, padding_x: 20px, padding_y: 18px) {
        \\VStack(min_width: card_width - 40px, gap: 12px) {
            \\Subtitle2(color: material_text_secondary) { SWITCHES & CHECKBOXES }
            \\HStack(gap: 20px, align: Align.Center) {
                \\Switch("sw1"; checked: true) { Active }
                \\Switch("sw2"; color: MaterialColor.Secondary) { Accent }
                \\Checkbox("cb1"; checked: true) { Checked }
                \\Checkbox("cb2"; color: MaterialColor.Success) { Ready }
            }
        }
    }

    \\Paper("slider_card"; elevation: 1, radius: 10px, padding_x: 20px, padding_y: 18px) {
        \\VStack(min_width: card_width - 40px, gap: 12px) {
            \\Subtitle2(color: material_text_secondary) { SLIDER }
            \\Slider("sl1"; width: card_width - 40px, value: 42, value_label_display: SliderValueLabelDisplay.Auto)
        }
    }
}
`,
  },
  {
    id: "typography",
    name: "Knuth-Plass Typography & Spans",
    source: `\\use std:Align
\\use std:layout/PadOut
\\use std:layout/VStackStretch
\\use std:layout/HDivider
\\use std:text/Bold
\\use std:text/Italic
\\use std:text/Code

\\let body_font = \\Font(size: 16px, line_height: 26px, color: #1e293b);

\\PadOut(padding: 36px, x: 0, y: 0) {
    \\VStackStretch(
        width: min(max(window.width - 72px, 320px), 560px),
        gap: 16px
    ) {
        \\Text(font: \\Font(size: 28px, weight: 700, color: #0f172a)) {
            Optimal Paragraph Breaking
        }

        \\HDivider(thickness: 1px, color: #cbd5e1)

        \\Text(
            font: body_font,
            paragraph_style: \\ParagraphStyle(align: Align.Justify, line_break: LineBreak.Optimal, hyphens: Hyphens.Auto)
        ) {
            DirectedType runs the \\Bold { Knuth–Plass } optimal line-breaking algorithm together with \\Italic { Parley } OpenType shaping and automatic hyphenation. Inline spans such as \\Code { ParagraphStyle } preserve exact baseline alignment and metric-driven layout bounds.
        }

        \\Text(
            font: body_font,
            paragraph_style: \\ParagraphStyle(align: Align.Justify, indent: 24px, line_break: LineBreak.Optimal, hyphens: Hyphens.Auto)
        ) {
            Drag the center splitter left and right to watch the paragraph continuously re-optimize every line break in real time using the exact same Rust text engine that powers the native desktop viewer and PDF backend.
        }
    }
}
`,
  },
  {
    id: "equations",
    name: "Direct Layout Equations (DAG)",
    source: `\\let a = \\Rect(
    x: 40px,
    y: 40px,
    width: 160px,
    height: 90px,
    color: #2563eb,
    radius: 10px
);

\\let b = \\Rect(
    x: a.right + 24px,
    y: a.top + 20px,
    width: max(window.width - a.right - 104px, 140px),
    height: a.height,
    color: #059669,
    radius: 10px
);

\\let connector = \\Line(
    x1: a.right,
    y1: a.top + (a.height / 2),
    x2: b.left,
    y2: b.top + (b.height / 2),
    thickness: 3px,
    color: #64748b
);

\\Text(
    x: a.left + 16px,
    y: a.top + 36px,
    font: \\Font(size: 15px, weight: 700, color: #ffffff)
) { Box A (\\(a.width.to_px().to_fixed(0))px) }

\\Text(
    x: b.left + 16px,
    y: b.top + 36px,
    font: \\Font(size: 15px, weight: 700, color: #ffffff)
) { Box B (\\(b.width.to_px().to_fixed(0))px) }

\\Rect(
    x: a.left,
    y: max(a.bottom, b.bottom) + 28px,
    width: b.right - a.left,
    height: 52px,
    color: #f8fafc,
    border_width: 1.5px,
    border_color: #cbd5e1,
    radius: 8px
)

\\Text(
    x: a.left + 16px,
    y: max(a.bottom, b.bottom) + 46px,
    font: \\Font(family: "JetBrains Mono", size: 13px, color: #334155)
) { Span = b.right - a.left = \\((b.right - a.left).to_px().to_fixed(0))px }
`,
  },
];

const editor = document.getElementById("editor");
const exampleSelect = document.getElementById("example-select");
const diagnosticsEl = document.getElementById("diagnostics");
const stage = document.getElementById("stage");
const canvas = document.getElementById("dt-canvas");
const overlay = document.getElementById("dt-overlay");
const splitter = document.getElementById("splitter");
const editorPane = document.querySelector(".editor-pane");

const ctx2d = canvas.getContext("2d", { alpha: false });
const encoder = new TextEncoder();
const decoder = new TextDecoder();

let wasm = null;
let scrollX = 0;
let scrollY = 0;
let contentWidth = 0;
let contentHeight = 0;
let rafId = null;
let lastTickTs = 0;
let compileDebounce = null;

function showDiagnostics(error, warnings) {
  const parts = [];
  if (error) parts.push(`Error: ${error}`);
  if (warnings && warnings.length > 0) {
    for (const w of warnings) parts.push(`Warning: ${w}`);
  }
  if (parts.length === 0) {
    diagnosticsEl.classList.add("hidden");
    diagnosticsEl.textContent = "";
  } else {
    diagnosticsEl.classList.remove("hidden");
    diagnosticsEl.textContent = parts.join("\n\n");
  }
}

function readResultJson() {
  const ptr = wasm.pg_result_ptr();
  const len = wasm.pg_result_len();
  if (!len) return {};
  const bytes = new Uint8Array(wasm.memory.buffer, ptr, len);
  return JSON.parse(decoder.decode(bytes));
}

function writeWasmBytes(bytes) {
  const ptr = wasm.pg_alloc(bytes.length);
  new Uint8Array(wasm.memory.buffer, ptr, bytes.length).set(bytes);
  return ptr;
}

function registerFontBytes(uint8Array, role) {
  const ptr = writeWasmBytes(uint8Array);
  wasm.pg_register_font(ptr, uint8Array.length, role);
  wasm.pg_dealloc(ptr, uint8Array.length);
}

function getViewportSize() {
  const rect = stage.getBoundingClientRect();
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const logicalW = Math.max(1, Math.floor(rect.width));
  const logicalH = Math.max(1, Math.floor(rect.height));
  return {
    logicalW,
    logicalH,
    dpr,
    physW: Math.max(1, Math.round(logicalW * dpr)),
    physH: Math.max(1, Math.round(logicalH * dpr)),
  };
}

function clampScroll() {
  const { logicalW, logicalH } = getViewportSize();
  const maxX = Math.max(0, contentWidth - logicalW);
  const maxY = Math.max(0, contentHeight - logicalH);
  scrollX = Math.min(Math.max(0, scrollX), maxX);
  scrollY = Math.min(Math.max(0, scrollY), maxY);
}

function renderFrame() {
  if (!wasm) return;
  const { physW, physH, dpr } = getViewportSize();
  if (canvas.width !== physW || canvas.height !== physH) {
    canvas.width = physW;
    canvas.height = physH;
    overlay.width = physW;
    overlay.height = physH;
  }

  const ptr = wasm.pg_render(physW, physH, dpr);
  const pixelBytes = new Uint8ClampedArray(
    wasm.memory.buffer,
    ptr,
    physW * physH * 4
  );
  // Copy into an ImageData backed by an unshared Uint8ClampedArray for putImageData
  const imgData = new ImageData(new Uint8ClampedArray(pixelBytes), physW, physH);
  ctx2d.putImageData(imgData, 0, 0);
}

function ensureTimerLoop(hasActiveTimers) {
  if (hasActiveTimers && rafId === null) {
    lastTickTs = performance.now();
    rafId = requestAnimationFrame(onAnimationFrame);
  }
}

function onAnimationFrame(ts) {
  rafId = null;
  if (!wasm) return;
  const dtMicros = Math.max(0, (ts - lastTickTs) * 1000);
  lastTickTs = ts;
  wasm.pg_tick(dtMicros);
  const res = readResultJson();
  if (res.dirty) {
    renderFrame();
  }
  if (res.has_active_timers) {
    rafId = requestAnimationFrame(onAnimationFrame);
  }
}

function compileSource(resetScroll = false) {
  if (!wasm) return;
  if (resetScroll) {
    scrollX = 0;
    scrollY = 0;
    wasm.pg_set_scroll(0, 0);
  }
  const { logicalW, logicalH } = getViewportSize();
  const srcBytes = encoder.encode(editor.value);
  const ptr = writeWasmBytes(srcBytes);
  wasm.pg_compile(ptr, srcBytes.length, logicalW, logicalH);
  wasm.pg_dealloc(ptr, srcBytes.length);

  const res = readResultJson();
  contentWidth = res.content_width || logicalW;
  contentHeight = res.content_height || logicalH;
  clampScroll();
  wasm.pg_set_scroll(scrollX, scrollY);

  if (res.ok) {
    showDiagnostics(null, res.warnings);
    renderFrame();
    ensureTimerLoop(res.has_active_timers);
  } else {
    showDiagnostics(res.error, res.warnings);
  }
}

function handleResize() {
  if (!wasm) return;
  const { logicalW, logicalH } = getViewportSize();
  wasm.pg_resize(logicalW, logicalH);
  const res = readResultJson();
  if (res.ok) {
    contentWidth = res.content_width || logicalW;
    contentHeight = res.content_height || logicalH;
    clampScroll();
    wasm.pg_set_scroll(scrollX, scrollY);
    renderFrame();
    ensureTimerLoop(res.has_active_timers);
  }
}

function modifierBits(ev) {
  return (
    (ev.shiftKey ? 1 : 0) |
    (ev.ctrlKey ? 2 : 0) |
    (ev.altKey ? 4 : 0) |
    (ev.metaKey ? 8 : 0)
  );
}

function dispatchPointer(kind, ev, deltaX = 0, deltaY = 0) {
  if (!wasm) return;
  const rect = canvas.getBoundingClientRect();
  const x = ev.clientX - rect.left;
  const y = ev.clientY - rect.top;
  wasm.pg_pointer_event(
    kind,
    x,
    y,
    ev.button ?? 0,
    modifierBits(ev),
    deltaX,
    deltaY
  );
  const res = readResultJson();
  canvas.style.cursor = res.cursor || "default";
  if (res.content_width) contentWidth = res.content_width;
  if (res.content_height) contentHeight = res.content_height;
  if (res.dirty) {
    renderFrame();
  }
  ensureTimerLoop(res.has_active_timers);
}

function base64UrlToBytes(b64url) {
  const b64 = b64url.replace(/-/g, "+").replace(/_/g, "/");
  const padded = b64 + "=".repeat((4 - (b64.length % 4)) % 4);
  const bin = atob(padded);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) {
    bytes[i] = bin.charCodeAt(i);
  }
  return bytes;
}

function bytesToBase64Url(bytes) {
  let bin = "";
  for (let i = 0; i < bytes.length; i++) {
    bin += String.fromCharCode(bytes[i]);
  }
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
}

async function encodeCodeHash(source) {
  const input = encoder.encode(source);
  const cs = new CompressionStream("deflate-raw");
  const writer = cs.writable.getWriter();
  writer.write(input);
  writer.close();
  const compressed = new Uint8Array(await new Response(cs.readable).arrayBuffer());
  return `#code=${bytesToBase64Url(compressed)}`;
}

async function decodeCodeHash(hash) {
  if (!hash || !hash.startsWith("#")) return null;
  const params = new URLSearchParams(hash.slice(1));
  const payload = params.get("code");
  if (!payload) return null;
  const compressed = base64UrlToBytes(payload);
  const ds = new DecompressionStream("deflate-raw");
  const writer = ds.writable.getWriter();
  writer.write(compressed);
  writer.close();
  const raw = await new Response(ds.readable).arrayBuffer();
  return decoder.decode(raw);
}

async function fetchSourceUrl(srcParam) {
  const resolved = new URL(srcParam, window.location.href);
  if (resolved.protocol !== "http:" && resolved.protocol !== "https:") {
    throw new Error(`Unsupported ?src protocol '${resolved.protocol}' (only http/https allowed).`);
  }
  const resp = await fetch(resolved.href);
  if (!resp.ok) {
    throw new Error(`Failed to fetch ?src=${srcParam} (HTTP ${resp.status}).`);
  }
  return await resp.text();
}

async function loadInitialSourceFromLocation() {
  const hashSource = await decodeCodeHash(window.location.hash);
  if (hashSource !== null) {
    return hashSource;
  }

  const params = new URLSearchParams(window.location.search);
  const srcParam = params.get("src");
  if (srcParam) {
    return await fetchSourceUrl(srcParam);
  }

  return null;
}

function initExamples() {
  const customOpt = document.createElement("option");
  customOpt.value = "__custom__";
  customOpt.textContent = "Custom";
  customOpt.hidden = true;
  exampleSelect.appendChild(customOpt);

  for (const ex of EXAMPLES) {
    const opt = document.createElement("option");
    opt.value = ex.id;
    opt.textContent = ex.name;
    exampleSelect.appendChild(opt);
  }
  exampleSelect.value = EXAMPLES[0].id;
  editor.value = EXAMPLES[0].source;
  exampleSelect.addEventListener("change", () => {
    const selected = EXAMPLES.find((e) => e.id === exampleSelect.value);
    if (selected) {
      editor.value = selected.source;
      compileSource(true);
    }
  });
}

function initEvents() {
  editor.addEventListener("input", () => {
    exampleSelect.value = "__custom__";
    clearTimeout(compileDebounce);
    compileDebounce = setTimeout(() => compileSource(false), 60);
  });

  window.addEventListener("hashchange", async () => {
    try {
      const hashSource = await decodeCodeHash(window.location.hash);
      if (hashSource !== null) {
        editor.value = hashSource;
        exampleSelect.value = "__custom__";
        compileSource(true);
      }
    } catch (err) {
      showDiagnostics(`Failed to decode #code hash: ${err?.message || err}`, []);
    }
  });

  // Allow Tab key indentation in the textarea
  editor.addEventListener("keydown", (ev) => {
    if (ev.key === "Tab") {
      ev.preventDefault();
      const start = editor.selectionStart;
      const end = editor.selectionEnd;
      editor.value =
        editor.value.slice(0, start) + "    " + editor.value.slice(end);
      editor.selectionStart = editor.selectionEnd = start + 4;
      editor.dispatchEvent(new Event("input"));
    }
  });

  canvas.addEventListener("pointermove", (ev) => dispatchPointer(0, ev));
  canvas.addEventListener("pointerdown", (ev) => {
    canvas.setPointerCapture(ev.pointerId);
    dispatchPointer(1, ev);
  });
  canvas.addEventListener("pointerup", (ev) => {
    if (canvas.hasPointerCapture(ev.pointerId)) {
      canvas.releasePointerCapture(ev.pointerId);
    }
    dispatchPointer(2, ev);
  });
  canvas.addEventListener("click", (ev) => dispatchPointer(3, ev));
  canvas.addEventListener("pointerleave", (ev) => dispatchPointer(5, ev));

  canvas.addEventListener(
    "wheel",
    (ev) => {
      ev.preventDefault();
      dispatchPointer(4, ev, ev.deltaX, ev.deltaY);
      scrollX += ev.deltaX;
      scrollY += ev.deltaY;
      clampScroll();
      wasm.pg_set_scroll(scrollX, scrollY);
      renderFrame();
    },
    { passive: false }
  );

  const resizeObserver = new ResizeObserver(() => handleResize());
  resizeObserver.observe(stage);

  // Draggable vertical splitter
  let dragging = false;
  splitter.addEventListener("pointerdown", (ev) => {
    dragging = true;
    splitter.classList.add("dragging");
    splitter.setPointerCapture(ev.pointerId);
  });
  splitter.addEventListener("pointermove", (ev) => {
    if (!dragging) return;
    const total = document.body.clientWidth;
    const clamped = Math.min(Math.max(ev.clientX, 260), total - 280);
    editorPane.style.width = `${clamped}px`;
  });
  splitter.addEventListener("pointerup", (ev) => {
    if (!dragging) return;
    dragging = false;
    splitter.classList.remove("dragging");
    if (splitter.hasPointerCapture(ev.pointerId)) {
      splitter.releasePointerCapture(ev.pointerId);
    }
  });
}

async function loadFont(url, role) {
  const resp = await fetch(url);
  if (!resp.ok) {
    throw new Error(`Failed to fetch font ${url}: ${resp.status}`);
  }
  const bytes = new Uint8Array(await resp.arrayBuffer());
  registerFontBytes(bytes, role);
}

window.dtEncodeCodeHash = encodeCodeHash;

async function boot() {
  initExamples();
  initEvents();

  try {
    const wasmResp = await fetch("./directedtype_playground.wasm");
    if (!wasmResp.ok) {
      throw new Error(
        `Could not load directedtype_playground.wasm (${wasmResp.status}). Run 'cargo build-playground' first.`
      );
    }
    const wasmBytes = await wasmResp.arrayBuffer();
    const { instance } = await WebAssembly.instantiate(wasmBytes, {});
    wasm = instance.exports;

    const [initialSource] = await Promise.all([
      loadInitialSourceFromLocation(),
      loadFont("./fonts/Inter-Variable.ttf", 1),
      loadFont("./fonts/Inter-Italic-Variable.ttf", 0),
      loadFont("./fonts/JetBrainsMono-Variable.ttf", 2),
    ]);

    if (initialSource !== null) {
      editor.value = initialSource;
      exampleSelect.value = "__custom__";
    }

    compileSource(true);
  } catch (err) {
    showDiagnostics(err?.message || String(err), []);
    console.error(err);
  }
}

boot();
