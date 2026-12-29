const STORAGE_KEY = "dt_playground_files_v1";

const STARTER_FILES = [
  {
    name: "welcome.dt",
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
    name: "material_controls.dt",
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
    name: "typography.dt",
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
    name: "layout_equations.dt",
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
  {
    name: "animations_and_scroll.dt",
    source: `\\use std:Align
\\use std:layout/VStack
\\use std:layout/VStackStretch
\\use std:layout/HStack
\\use std:layout/ScrollView
\\use { LinkStyle, Link } from std:text/Link
\\use { Switch } from material:Switch
\\use { Paper } from material:Paper
\\use { H5, Subtitle2, Body2 } from material:Typography
\\use { material_primary, material_text_secondary } from material:Palette

\\env link_style = \\LinkStyle(
    color: #2563eb,
    underline: false,
    bg: #00000000,
    hover_color: #1d4ed8,
    hover_underline: true,
    hover_bg: #dbeafe66,
    focused_color: #1e40af,
    focused_underline: true,
    focused_bg: #bfdbfe99
);

\\Component MorphGlyph(progress: Float, bar_color: Color, x: Distance, y: Distance) {
    \\alias width = 72px;
    \\alias height = 60px;

    \\let cx = x + 36px;
    \\let cy = y + 30px;
    \\let half = 16px;
    \\let angle = progress * 0.78539816;
    \\let dx = half * cos(angle);
    \\let dy_rot = half * sin(angle);
    \\let sep = (1.0 - progress) * 11px;

    \\Rect(
        x: x,
        y: y,
        width: 72px,
        height: 60px,
        color: #0f172a,
        radius: 10px
    )
    \\Line(
        x1: cx - dx,
        y1: (cy - sep) - dy_rot,
        x2: cx + dx,
        y2: (cy - sep) + dy_rot,
        thickness: 6px,
        cap: LineCap.Round,
        color: bar_color
    )
    \\Line(
        x1: cx - half,
        y1: cy,
        x2: cx + half,
        y2: cy,
        thickness: 6px,
        cap: LineCap.Round,
        color: bar_color,
        opacity: clamp(1.0 - progress, 0.0, 1.0)
    )
    \\Line(
        x1: cx - dx,
        y1: (cy + sep) + dy_rot,
        x2: cx + dx,
        y2: (cy + sep) - dy_rot,
        thickness: 6px,
        cap: LineCap.Round,
        color: bar_color
    )
}

\\Rect(
    x: 0,
    y: 0,
    width: max(window.width, page.right + 32px),
    height: max(window.height, page.bottom + 32px),
    color: #f8fafc
)

\\let panel_w = min(max(window.width - 64px, 340px), 620px);

\\let page = \\VStack(x: 32px, y: 28px, gap: 18px) {
    \\H5(color: material_primary.main) {
        Transitions & ScrollView
    }
    \\Body2(color: material_text_secondary) {
        Toggle the switch for a spring-animated morph, or scroll inside the clipped pane and click section links.
    }

    \\Paper("anim_card"; elevation: 1, radius: 10px, padding_x: 20px, padding_y: 18px) {
        \\VStack(min_width: panel_w - 40px, gap: 14px) {
            \\Subtitle2(color: material_text_secondary) { SPRING TRANSITION (BOUNCE) }
            \\HStack(gap: 24px, align: Align.Center) {
                \\let toggle = \\Switch("morph_sw";) { Morph Glyph };
                \\let progress = \\Transition(
                    target: toggle.active_checked ? 1.0 : 0.0,
                    duration: 500ms,
                    bounce: 0.45
                );
                \\let bar_color = \\Transition(
                    target: toggle.active_checked ? #f472b6 : #38bdf8,
                    duration: 500ms,
                    bounce: 0.45
                );
                \\MorphGlyph(progress: progress, bar_color: bar_color)
            }
        }
    }

    \\Paper("scroll_card"; elevation: 1, radius: 10px, padding_x: 20px, padding_y: 18px) {
        \\VStack(min_width: panel_w - 40px, gap: 10px) {
            \\HStack(gap: 16px, align: Align.Center) {
                \\Subtitle2(color: material_text_secondary) { SCROLLVIEW }
                \\Text(font: \\Font(size: 13px, color: #2563eb)) {
                    \\Link(url: "#sec1", view: demo_pane) { Section 1 }
                }
                \\Text(font: \\Font(size: 13px, color: #2563eb)) {
                    \\Link(url: "#sec2", view: demo_pane) { Section 2 }
                }
                \\Text(font: \\Font(size: 13px, color: #2563eb)) {
                    \\Link(url: "#sec3", view: demo_pane) { Section 3 }
                }
            }

            \\let demo_pane = \\ScrollView(
                "demo_scroll";
                width: panel_w - 40px,
                height: 210px,
                padding: 16px,
                radius: 8px,
                border_width: 1px,
                border_color: #cbd5e1,
                bg: #ffffff
            ) {
                \\VStackStretch(width: panel_w - 88px, gap: 16px) {
                    \\Anchor(name: "sec1") {
                        \\Text(font: \\Font(size: 16px, weight: 700, color: #0f172a)) {
                            1. Hardware-Clipped Scroll Pane
                        }
                    }
                    \\Text(font: \\Font(size: 14px, line_height: 22px, color: #475569)) {
                        Wheel events over this pane scroll only the inner ScrollView without scrolling the outer viewport. You can also drag the inner scrollbar thumb directly.
                    }

                    \\Anchor(name: "sec2") {
                        \\Text(font: \\Font(size: 16px, weight: 700, color: #0f172a)) {
                            2. Targeted Anchor Navigation
                        }
                    }
                    \\Text(font: \\Font(size: 14px, line_height: 22px, color: #475569)) {
                        Clicking Section 1, 2, or 3 above emits a ScrollToNode action bound to demo_pane, jumping this ScrollView straight to the anchor node.
                    }

                    \\Anchor(name: "sec3") {
                        \\Text(font: \\Font(size: 16px, weight: 700, color: #0f172a)) {
                            3. Keyboard Focus & Activation
                        }
                    }
                    \\Text(font: \\Font(size: 14px, line_height: 22px, color: #475569)) {
                        Click the preview canvas and press Tab or Shift+Tab to cycle focus through controls, and Enter or Space to activate them.
                    }
                }
            };
        }
    }
}
`,
  },
];

const editor = document.getElementById("editor");
const diagnosticsEl = document.getElementById("diagnostics");
const stage = document.getElementById("stage");
const canvas = document.getElementById("dt-canvas");
const overlay = document.getElementById("dt-overlay");
const findBar = document.getElementById("find-bar");
const findInput = document.getElementById("find-input");
const findCountEl = document.getElementById("find-count");
const findCaseBtn = document.getElementById("find-case-btn");
const findPrevBtn = document.getElementById("find-prev-btn");
const findNextBtn = document.getElementById("find-next-btn");
const findCloseBtn = document.getElementById("find-close-btn");
const splitter = document.getElementById("splitter");
const editorPane = document.querySelector(".editor-pane");

const fileMenuBtn = document.getElementById("file-menu-btn");
const activeFileLabel = document.getElementById("active-file-label");
const dirtyDot = document.getElementById("dirty-dot");
const filePopover = document.getElementById("file-popover");
const fileListEl = document.getElementById("file-list");
const fileEmptyEl = document.getElementById("file-empty");
const popoverFooterEl = document.getElementById("popover-footer");
const restoreExamplesBtn = document.getElementById("restore-examples-btn");
const newFileBtn = document.getElementById("new-file-btn");
const saveBtn = document.getElementById("save-btn");

const modalBackdrop = document.getElementById("modal-backdrop");
const modalTitle = document.getElementById("modal-title");
const modalMessage = document.getElementById("modal-message");
const saveAsForm = document.getElementById("save-as-form");
const saveNameInput = document.getElementById("save-name-input");
const saveNameError = document.getElementById("save-name-error");
const saveCancelBtn = document.getElementById("save-cancel-btn");
const confirmActions = document.getElementById("confirm-actions");
const confirmCancelBtn = document.getElementById("confirm-cancel-btn");
const confirmDiscardBtn = document.getElementById("confirm-discard-btn");

const ctx2d = canvas.getContext("2d", { alpha: false });
const overlayCtx = overlay.getContext("2d");
const encoder = new TextEncoder();
const decoder = new TextDecoder();

let wasm = null;
let scrollX = 0;
let scrollY = 0;
let maxScrollX = 0;
let maxScrollY = 0;
let contentWidth = 0;
let contentHeight = 0;
let rafId = null;
let lastTickTs = 0;
let compileDebounce = null;
let saveFeedbackTimer = null;

// Viewport overlay scrollbar interaction state
const SB_THICKNESS = 8;
const SB_MARGIN = 3;
const SB_HIT_PAD = 6;
const SB_MIN_THUMB = 28;
let hoveredScrollbar = null; // "v" | "h" | null
let scrollbarDrag = null; // { axis: "v" | "h", grabOffset: number } | null
let selectionRects = [];
let findRects = [];
let findActiveRects = [];
let findCaseSensitive = false;
let findTotal = 0;
let findActiveIndex = null;

// File store state
let files = [];
let activeFileId = null;
let suggestedUnsavedName = "untitled.dt";
let isDirty = false;
let renamingFileId = null;
let confirmingDeleteId = null;
let confirmingRevertId = null;
let pendingDiscardCallback = null;

function generateId() {
  if (typeof crypto !== "undefined" && crypto.randomUUID) {
    return crypto.randomUUID();
  }
  return `f_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 8)}`;
}

function loadStore() {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (raw !== null) {
      const parsed = JSON.parse(raw);
      if (parsed && Array.isArray(parsed.files)) {
        files = parsed.files;
        activeFileId =
          parsed.activeFileId && files.some((f) => f.id === parsed.activeFileId)
            ? parsed.activeFileId
            : files[0]?.id ?? null;
        return;
      }
    }
  } catch (err) {
    console.warn("Failed to read localStorage, seeding starter files:", err);
  }

  const now = Date.now();
  files = STARTER_FILES.map((f, idx) => ({
    id: generateId(),
    name: f.name,
    starterId: f.name,
    source: f.source,
    updatedAt: now - idx * 1000,
  }));
  activeFileId = files[0]?.id ?? null;
  persistStore();
}

function findStarterForFile(file) {
  if (!file) return null;
  if (file.starterId) {
    const byId = STARTER_FILES.find((s) => s.name === file.starterId);
    if (byId) return byId;
  }
  return STARTER_FILES.find((s) => s.name === file.name) || null;
}

function isFileModifiedFromStarter(file) {
  const starter = findStarterForFile(file);
  if (!starter) return false;
  const currentSrc = file.id === activeFileId ? editor.value : file.source;
  return currentSrc !== starter.source;
}

function getMissingStarters() {
  return STARTER_FILES.filter(
    (s) => !files.some((f) => f.starterId === s.name || f.name === s.name)
  );
}

function revertStarterFile(fileId) {
  const file = files.find((f) => f.id === fileId);
  const starter = findStarterForFile(file);
  confirmingRevertId = null;
  if (!file || !starter) {
    renderFileList();
    return;
  }
  file.starterId = starter.name;
  file.source = starter.source;
  file.updatedAt = Date.now();
  persistStore();

  if (activeFileId === file.id) {
    isDirty = false;
    editor.value = starter.source;
    updateFileChrome();
    compileSource(true);
  }
  renderFileList();
}

function restoreMissingStarters() {
  const missing = getMissingStarters();
  if (missing.length === 0) return;
  const now = Date.now();
  for (let i = 0; i < missing.length; i++) {
    const s = missing[i];
    files.push({
      id: generateId(),
      name: makeUniqueName(s.name),
      starterId: s.name,
      source: s.source,
      updatedAt: now - i * 1000,
    });
  }
  persistStore();
  renderFileList();
}

function persistStore() {
  try {
    localStorage.setItem(
      STORAGE_KEY,
      JSON.stringify({
        files,
        activeFileId,
      })
    );
  } catch (err) {
    showDiagnostics(`Failed to save to localStorage: ${err?.message || err}`, []);
  }
}

function getActiveFile() {
  return activeFileId ? files.find((f) => f.id === activeFileId) || null : null;
}

function nameExists(name, excludeId = null) {
  const lower = name.trim().toLowerCase();
  return files.some((f) => f.id !== excludeId && f.name.trim().toLowerCase() === lower);
}

function normalizeFileName(raw) {
  let name = raw.trim();
  if (!name) return "";
  if (!name.includes(".")) {
    name += ".dt";
  }
  return name;
}

function makeUniqueName(baseName) {
  const normalized = normalizeFileName(baseName) || "untitled.dt";
  if (!nameExists(normalized)) return normalized;
  const dotIdx = normalized.lastIndexOf(".");
  const stem = dotIdx > 0 ? normalized.slice(0, dotIdx) : normalized;
  const ext = dotIdx > 0 ? normalized.slice(dotIdx) : "";
  let n = 2;
  while (nameExists(`${stem}_${n}${ext}`)) {
    n++;
  }
  return `${stem}_${n}${ext}`;
}

function updateFileChrome() {
  const active = getActiveFile();
  if (active) {
    activeFileLabel.textContent = active.name;
    dirtyDot.classList.toggle("hidden", !isDirty);
    saveBtn.classList.toggle("needs-save", isDirty);
  } else {
    activeFileLabel.textContent = `${suggestedUnsavedName} (unsaved)`;
    dirtyDot.classList.remove("hidden");
    saveBtn.classList.add("needs-save");
  }
}

function flashSaved() {
  clearTimeout(saveFeedbackTimer);
  saveBtn.textContent = "Saved";
  saveBtn.classList.remove("needs-save");
  saveBtn.classList.add("just-saved");
  saveFeedbackTimer = setTimeout(() => {
    saveBtn.textContent = "Save";
    saveBtn.classList.remove("just-saved");
    updateFileChrome();
  }, 1100);
}

function clearCodeHashFromUrl() {
  if (window.location.hash && window.location.hash.includes("code=")) {
    history.replaceState(null, "", window.location.pathname + window.location.search);
  }
}

function openSavedFile(fileId) {
  const file = files.find((f) => f.id === fileId);
  if (!file) return;
  activeFileId = file.id;
  isDirty = false;
  editor.value = file.source;
  persistStore();
  clearCodeHashFromUrl();
  updateFileChrome();
  renderFileList();
  compileSource(true);
}

function openUnsavedDocument(source, suggestedName = "untitled.dt") {
  activeFileId = null;
  suggestedUnsavedName = normalizeFileName(suggestedName) || "untitled.dt";
  isDirty = source.length > 0;
  editor.value = source;
  updateFileChrome();
  renderFileList();
  if (wasm) {
    compileSource(true);
  }
}

function guardUnsavedChanges(onProceed) {
  const hasMeaningfulUnsaved =
    (activeFileId !== null && isDirty) ||
    (activeFileId === null && editor.value.trim().length > 0);
  if (!hasMeaningfulUnsaved) {
    onProceed();
    return;
  }
  openDiscardConfirmModal(onProceed);
}

function saveCurrentDocument() {
  const active = getActiveFile();
  if (active) {
    active.source = editor.value;
    active.updatedAt = Date.now();
    isDirty = false;
    persistStore();
    clearCodeHashFromUrl();
    updateFileChrome();
    renderFileList();
    flashSaved();
    return;
  }
  openSaveAsModal();
}

function openSaveAsModal() {
  closeFilePopover();
  pendingDiscardCallback = null;
  modalTitle.textContent = "Save Document";
  modalMessage.classList.add("hidden");
  confirmActions.classList.add("hidden");
  saveAsForm.classList.remove("hidden");
  saveNameError.classList.add("hidden");
  saveNameError.textContent = "";
  saveNameInput.value = makeUniqueName(suggestedUnsavedName);
  modalBackdrop.classList.remove("hidden");
  saveNameInput.focus();
  const dotIdx = saveNameInput.value.lastIndexOf(".");
  saveNameInput.setSelectionRange(0, dotIdx > 0 ? dotIdx : saveNameInput.value.length);
}

function openDiscardConfirmModal(onDiscard) {
  closeFilePopover();
  pendingDiscardCallback = onDiscard;
  modalTitle.textContent = "Unsaved Changes";
  modalMessage.textContent =
    "This document has unsaved changes. Discard them and continue?";
  modalMessage.classList.remove("hidden");
  saveAsForm.classList.add("hidden");
  confirmActions.classList.remove("hidden");
  modalBackdrop.classList.remove("hidden");
  confirmDiscardBtn.focus();
}

function closeModal() {
  modalBackdrop.classList.add("hidden");
  pendingDiscardCallback = null;
}

function toggleFilePopover(forceState) {
  const isOpen = !filePopover.classList.contains("hidden");
  const next = typeof forceState === "boolean" ? forceState : !isOpen;
  filePopover.classList.toggle("hidden", !next);
  fileMenuBtn.setAttribute("aria-expanded", String(next));
  if (next) {
    renamingFileId = null;
    confirmingDeleteId = null;
    confirmingRevertId = null;
    renderFileList();
  }
}

function closeFilePopover() {
  toggleFilePopover(false);
}

function commitRename(fileId, newNameRaw) {
  const file = files.find((f) => f.id === fileId);
  renamingFileId = null;
  if (!file) {
    renderFileList();
    return;
  }
  const nextName = normalizeFileName(newNameRaw);
  if (nextName && !nameExists(nextName, fileId)) {
    file.name = nextName;
    file.updatedAt = Date.now();
    persistStore();
    updateFileChrome();
  }
  renderFileList();
}

function deleteSavedFile(fileId) {
  const idx = files.findIndex((f) => f.id === fileId);
  if (idx === -1) return;
  files.splice(idx, 1);
  confirmingDeleteId = null;

  if (activeFileId === fileId) {
    if (files.length > 0) {
      const next = files[Math.min(idx, files.length - 1)];
      activeFileId = next.id;
      isDirty = false;
      editor.value = next.source;
      persistStore();
      updateFileChrome();
      compileSource(true);
    } else {
      activeFileId = null;
      suggestedUnsavedName = "untitled.dt";
      isDirty = false;
      editor.value = "";
      persistStore();
      updateFileChrome();
      compileSource(true);
    }
  } else {
    persistStore();
  }

  renderFileList();
}

function renderFileList() {
  fileListEl.innerHTML = "";
  fileEmptyEl.classList.toggle("hidden", files.length > 0);
  popoverFooterEl.classList.toggle("hidden", getMissingStarters().length === 0);

  for (const file of files) {
    const li = document.createElement("li");
    li.className = "file-row";
    if (file.id === activeFileId) {
      li.classList.add("active");
    }
    if (file.id === confirmingDeleteId || file.id === confirmingRevertId) {
      li.classList.add("confirming");
    }

    if (file.id === renamingFileId) {
      const input = document.createElement("input");
      input.type = "text";
      input.className = "file-rename-input";
      input.value = file.name;
      input.addEventListener("click", (ev) => ev.stopPropagation());
      input.addEventListener("keydown", (ev) => {
        if (ev.key === "Enter") {
          ev.preventDefault();
          commitRename(file.id, input.value);
        } else if (ev.key === "Escape") {
          ev.preventDefault();
          renamingFileId = null;
          renderFileList();
        }
      });
      input.addEventListener("blur", () => {
        if (renamingFileId === file.id) {
          commitRename(file.id, input.value);
        }
      });
      li.appendChild(input);
      fileListEl.appendChild(li);
      requestAnimationFrame(() => {
        input.focus();
        const dotIdx = input.value.lastIndexOf(".");
        input.setSelectionRange(0, dotIdx > 0 ? dotIdx : input.value.length);
      });
      continue;
    }

    const nameSpan = document.createElement("span");
    nameSpan.className = "file-row-name";
    nameSpan.textContent = file.name;
    nameSpan.title = file.name;
    li.appendChild(nameSpan);

    const actions = document.createElement("div");
    actions.className = "file-row-actions";

    if (file.id === confirmingDeleteId) {
      const confirmBtn = document.createElement("button");
      confirmBtn.type = "button";
      confirmBtn.className = "confirm-delete-btn";
      confirmBtn.textContent = "Delete?";
      confirmBtn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        deleteSavedFile(file.id);
      });
      actions.appendChild(confirmBtn);
    } else if (file.id === confirmingRevertId) {
      const confirmBtn = document.createElement("button");
      confirmBtn.type = "button";
      confirmBtn.className = "confirm-revert-btn";
      confirmBtn.textContent = "Revert?";
      confirmBtn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        revertStarterFile(file.id);
      });
      actions.appendChild(confirmBtn);
    } else {
      if (isFileModifiedFromStarter(file)) {
        const revertBtn = document.createElement("button");
        revertBtn.type = "button";
        revertBtn.className = "icon-btn";
        revertBtn.title = "Revert to default example";
        revertBtn.setAttribute("aria-label", `Revert ${file.name} to default`);
        revertBtn.innerHTML =
          '<svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 6.5h4.2M3.5 6.5V2.3M3.7 6.3A5 5 0 1 1 3.5 10"/></svg>';
        revertBtn.addEventListener("click", (ev) => {
          ev.stopPropagation();
          renamingFileId = null;
          confirmingDeleteId = null;
          confirmingRevertId = file.id;
          renderFileList();
        });
        actions.appendChild(revertBtn);
      }

      const renameBtn = document.createElement("button");
      renameBtn.type = "button";
      renameBtn.className = "icon-btn";
      renameBtn.title = "Rename";
      renameBtn.setAttribute("aria-label", `Rename ${file.name}`);
      renameBtn.innerHTML =
        '<svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M11.5 2.5l2 2L5.5 12.5l-3 .75.75-3z"/></svg>';
      renameBtn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        confirmingDeleteId = null;
        confirmingRevertId = null;
        renamingFileId = file.id;
        renderFileList();
      });

      const deleteBtn = document.createElement("button");
      deleteBtn.type = "button";
      deleteBtn.className = "icon-btn danger";
      deleteBtn.title = "Delete";
      deleteBtn.setAttribute("aria-label", `Delete ${file.name}`);
      deleteBtn.innerHTML =
        '<svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M3 4.5h10M6 4.5V3h4v1.5M5 4.5l.6 8.5h4.8l.6-8.5"/></svg>';
      deleteBtn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        renamingFileId = null;
        confirmingRevertId = null;
        confirmingDeleteId = file.id;
        renderFileList();
      });

      actions.appendChild(renameBtn);
      actions.appendChild(deleteBtn);
    }

    li.appendChild(actions);

    li.addEventListener("click", () => {
      if (file.id === activeFileId) {
        closeFilePopover();
        return;
      }
      closeFilePopover();
      guardUnsavedChanges(() => openSavedFile(file.id));
    });

    fileListEl.appendChild(li);
  }
}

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

function syncScrollMetrics(res) {
  if (typeof res.content_width === "number") contentWidth = res.content_width;
  if (typeof res.content_height === "number") contentHeight = res.content_height;
  if (typeof res.scroll_x === "number") scrollX = res.scroll_x;
  if (typeof res.scroll_y === "number") scrollY = res.scroll_y;
  if (typeof res.max_scroll_x === "number") maxScrollX = res.max_scroll_x;
  if (typeof res.max_scroll_y === "number") maxScrollY = res.max_scroll_y;
  if (Array.isArray(res.selection_rects)) selectionRects = res.selection_rects;
  if (Array.isArray(res.find_rects)) findRects = res.find_rects;
  if (Array.isArray(res.find_active_rects)) findActiveRects = res.find_active_rects;
}

function getViewportScrollbarRects() {
  const { logicalW, logicalH } = getViewportSize();
  const hasV = maxScrollY > 0.5;
  const hasH = maxScrollX > 0.5;
  const cornerGap = hasV && hasH ? SB_THICKNESS + SB_MARGIN * 2 : 0;

  let v = null;
  if (hasV) {
    const trackLen = Math.max(1, logicalH - SB_MARGIN * 2 - cornerGap);
    const totalH = logicalH + maxScrollY;
    const thumbLen = Math.min(trackLen, Math.max(SB_MIN_THUMB, trackLen * (logicalH / totalH)));
    const usable = Math.max(0, trackLen - thumbLen);
    const ratio = maxScrollY > 0 ? Math.min(1, Math.max(0, scrollY / maxScrollY)) : 0;
    const thumbY = SB_MARGIN + ratio * usable;
    v = {
      trackX: logicalW - SB_THICKNESS - SB_MARGIN,
      trackY: SB_MARGIN,
      trackW: SB_THICKNESS,
      trackH: trackLen,
      thumbX: logicalW - SB_THICKNESS - SB_MARGIN,
      thumbY,
      thumbW: SB_THICKNESS,
      thumbH: thumbLen,
      usable,
    };
  }

  let h = null;
  if (hasH) {
    const trackLen = Math.max(1, logicalW - SB_MARGIN * 2 - cornerGap);
    const totalW = logicalW + maxScrollX;
    const thumbLen = Math.min(trackLen, Math.max(SB_MIN_THUMB, trackLen * (logicalW / totalW)));
    const usable = Math.max(0, trackLen - thumbLen);
    const ratio = maxScrollX > 0 ? Math.min(1, Math.max(0, scrollX / maxScrollX)) : 0;
    const thumbX = SB_MARGIN + ratio * usable;
    h = {
      trackX: SB_MARGIN,
      trackY: logicalH - SB_THICKNESS - SB_MARGIN,
      trackW: trackLen,
      trackH: SB_THICKNESS,
      thumbX,
      thumbY: logicalH - SB_THICKNESS - SB_MARGIN,
      thumbW: thumbLen,
      thumbH: SB_THICKNESS,
      usable,
    };
  }

  return { v, h };
}

function hitTestViewportScrollbar(x, y) {
  const { v, h } = getViewportScrollbarRects();
  if (
    v &&
    x >= v.trackX - SB_HIT_PAD &&
    x <= v.trackX + v.trackW + SB_MARGIN &&
    y >= v.trackY &&
    y <= v.trackY + v.trackH
  ) {
    return { axis: "v", bar: v };
  }
  if (
    h &&
    y >= h.trackY - SB_HIT_PAD &&
    y <= h.trackY + h.trackH + SB_MARGIN &&
    x >= h.trackX &&
    x <= h.trackX + h.trackW
  ) {
    return { axis: "h", bar: h };
  }
  return null;
}

function drawRoundedPill(ctx, x, y, w, h, r) {
  const radius = Math.min(r, w / 2, h / 2);
  ctx.beginPath();
  ctx.moveTo(x + radius, y);
  ctx.arcTo(x + w, y, x + w, y + h, radius);
  ctx.arcTo(x + w, y + h, x, y + h, radius);
  ctx.arcTo(x, y + h, x, y, radius);
  ctx.arcTo(x, y, x + w, y, radius);
  ctx.closePath();
  ctx.fill();
}

function renderOverlay() {
  const { physW, physH, dpr } = getViewportSize();
  if (overlay.width !== physW || overlay.height !== physH) {
    overlay.width = physW;
    overlay.height = physH;
  }
  overlayCtx.setTransform(1, 0, 0, 1, 0, 0);
  overlayCtx.clearRect(0, 0, physW, physH);

  const { v, h } = getViewportScrollbarRects();
  if (
    selectionRects.length === 0 &&
    findRects.length === 0 &&
    findActiveRects.length === 0 &&
    !v &&
    !h
  ) {
    return;
  }

  overlayCtx.setTransform(dpr, 0, 0, dpr, 0, 0);

  if (findRects.length > 0) {
    overlayCtx.fillStyle = "rgba(250, 204, 21, 0.36)";
    for (const r of findRects) {
      if (r.width > 0 && r.height > 0) {
        overlayCtx.fillRect(r.x, r.y, r.width, r.height);
      }
    }
  }

  if (findActiveRects.length > 0) {
    overlayCtx.fillStyle = "rgba(249, 115, 22, 0.5)";
    overlayCtx.strokeStyle = "rgba(234, 88, 12, 0.85)";
    overlayCtx.lineWidth = 1.25;
    for (const r of findActiveRects) {
      if (r.width > 0 && r.height > 0) {
        overlayCtx.fillRect(r.x, r.y, r.width, r.height);
        overlayCtx.strokeRect(r.x + 0.5, r.y + 0.5, Math.max(0, r.width - 1), Math.max(0, r.height - 1));
      }
    }
  }

  if (selectionRects.length > 0) {
    overlayCtx.fillStyle = "rgba(59, 130, 246, 0.28)";
    for (const r of selectionRects) {
      if (r.width > 0 && r.height > 0) {
        overlayCtx.fillRect(r.x, r.y, r.width, r.height);
      }
    }
  }

  if (v) {
    const active = scrollbarDrag?.axis === "v" || hoveredScrollbar === "v";
    overlayCtx.fillStyle = active ? "rgba(15, 23, 42, 0.45)" : "rgba(15, 23, 42, 0.24)";
    drawRoundedPill(overlayCtx, v.thumbX, v.thumbY, v.thumbW, v.thumbH, v.thumbW / 2);
  }
  if (h) {
    const active = scrollbarDrag?.axis === "h" || hoveredScrollbar === "h";
    overlayCtx.fillStyle = active ? "rgba(15, 23, 42, 0.45)" : "rgba(15, 23, 42, 0.24)";
    drawRoundedPill(overlayCtx, h.thumbX, h.thumbY, h.thumbW, h.thumbH, h.thumbH / 2);
  }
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
  const imgData = new ImageData(new Uint8ClampedArray(pixelBytes), physW, physH);
  ctx2d.putImageData(imgData, 0, 0);
  renderOverlay();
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
  // Cap frame delta to 100ms so background tab resumes don't cause spring jumps
  const dtMs = Math.min(Math.max(0, ts - lastTickTs), 100);
  lastTickTs = ts;
  wasm.pg_tick(dtMs * 1000);
  const res = readResultJson();
  syncScrollMetrics(res);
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
  syncScrollMetrics(res);

  if (res.ok) {
    showDiagnostics(null, res.warnings);
    renderFrame();
    if (!findBar.classList.contains("hidden") && findInput.value.length > 0) {
      runFind(false);
    }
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
    syncScrollMetrics(res);
    renderFrame();
    if (selectionRects.length > 0 && wasm.pg_selection_rects) {
      wasm.pg_selection_rects();
      selectionRects = readResultJson();
      renderOverlay();
    }
    if (!findBar.classList.contains("hidden") && findInput.value.length > 0) {
      runFind(false);
    }
    ensureTimerLoop(res.has_active_timers);
  }
}

function updateFindCountUi() {
  const hasQuery = findInput.value.length > 0;
  if (!hasQuery) {
    findCountEl.textContent = "";
    findBar.classList.remove("no-matches");
  } else if (findTotal === 0) {
    findCountEl.textContent = "0 / 0";
    findBar.classList.add("no-matches");
  } else {
    const idx = typeof findActiveIndex === "number" ? findActiveIndex + 1 : 1;
    findCountEl.textContent = `${idx} / ${findTotal}`;
    findBar.classList.remove("no-matches");
  }
}

function applyFindResponse(res) {
  syncScrollMetrics(res);
  findTotal = typeof res.total === "number" ? res.total : 0;
  findActiveIndex = typeof res.active_index === "number" ? res.active_index : null;
  updateFindCountUi();
  if (res.dirty) {
    renderFrame();
  } else {
    renderOverlay();
  }
}

function runFind(scrollToMatch = true) {
  if (!wasm || !wasm.pg_find) return;
  const queryBytes = encoder.encode(findInput.value);
  const ptr = queryBytes.length > 0 ? writeWasmBytes(queryBytes) : 0;
  wasm.pg_find(ptr, queryBytes.length, findCaseSensitive ? 1 : 0, scrollToMatch ? 1 : 0);
  if (ptr !== 0) {
    wasm.pg_dealloc(ptr, queryBytes.length);
  }
  applyFindResponse(readResultJson());
}

function stepFind(delta) {
  if (!wasm || !wasm.pg_find_step) return;
  if (findInput.value.length === 0) return;
  wasm.pg_find_step(delta);
  applyFindResponse(readResultJson());
}

function openFindBar() {
  const wasHidden = findBar.classList.contains("hidden");
  if (wasHidden) {
    const sel = readSelectedText().trim();
    if (sel.length > 0 && !sel.includes("\n") && sel.length <= 120) {
      findInput.value = sel;
    }
    findBar.classList.remove("hidden");
  }
  findInput.focus();
  findInput.select();
  if (findInput.value.length > 0) {
    runFind(true);
  } else {
    updateFindCountUi();
  }
}

function closeFindBar() {
  if (findBar.classList.contains("hidden")) return;
  findBar.classList.add("hidden");
  findBar.classList.remove("no-matches");
  findTotal = 0;
  findActiveIndex = null;
  findRects = [];
  findActiveRects = [];
  if (wasm && wasm.pg_find) {
    wasm.pg_find(0, 0, findCaseSensitive ? 1 : 0, 0);
    applyFindResponse(readResultJson());
  } else {
    renderOverlay();
  }
  canvas.focus({ preventScroll: true });
}

function modifierBits(ev) {
  return (
    (ev.shiftKey ? 1 : 0) |
    (ev.ctrlKey ? 2 : 0) |
    (ev.altKey ? 4 : 0) |
    (ev.metaKey ? 8 : 0)
  );
}

function readSelectedText() {
  if (!wasm || !wasm.pg_selected_text) return "";
  wasm.pg_selected_text();
  const ptr = wasm.pg_result_ptr();
  const len = wasm.pg_result_len();
  if (len === 0) return "";
  return decoder.decode(new Uint8Array(wasm.memory.buffer, ptr, len));
}

function applyInteractionResponse(res, updateCursor = true) {
  syncScrollMetrics(res);
  if (updateCursor) {
    canvas.style.cursor = res.cursor || "default";
  }
  if (res.open_url) {
    window.open(res.open_url, "_blank", "noopener,noreferrer");
  }
  if (res.dirty) {
    renderFrame();
  } else if (res.selection_changed) {
    renderOverlay();
  }
  ensureTimerLoop(res.has_active_timers);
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
  applyInteractionResponse(readResultJson(), true);
}

function setViewportScroll(nextX, nextY) {
  if (!wasm) return;
  wasm.pg_set_scroll(nextX, nextY);
  const res = readResultJson();
  syncScrollMetrics(res);
  if (res.dirty) {
    renderFrame();
  } else {
    renderOverlay();
  }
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
  const text = await resp.text();
  const pathSeg = resolved.pathname.split("/").filter(Boolean).pop();
  const suggestedName = pathSeg && pathSeg.length > 0 ? pathSeg : "imported.dt";
  return { source: text, suggestedName };
}

async function loadInitialSourceFromLocation() {
  const hashSource = await decodeCodeHash(window.location.hash);
  if (hashSource !== null) {
    return { source: hashSource, suggestedName: "shared.dt" };
  }

  const params = new URLSearchParams(window.location.search);
  const srcParam = params.get("src");
  if (srcParam) {
    return await fetchSourceUrl(srcParam);
  }

  return null;
}

function initEvents() {
  fileMenuBtn.addEventListener("click", (ev) => {
    ev.stopPropagation();
    toggleFilePopover();
  });

  document.addEventListener("click", (ev) => {
    if (!filePopover.classList.contains("hidden") && !filePopover.contains(ev.target)) {
      closeFilePopover();
    }
  });

  restoreExamplesBtn.addEventListener("click", (ev) => {
    ev.stopPropagation();
    restoreMissingStarters();
  });

  newFileBtn.addEventListener("click", () => {
    closeFilePopover();
    guardUnsavedChanges(() => {
      clearCodeHashFromUrl();
      openUnsavedDocument("", "untitled.dt");
      editor.focus();
    });
  });

  saveBtn.addEventListener("click", () => saveCurrentDocument());

  saveAsForm.addEventListener("submit", (ev) => {
    ev.preventDefault();
    const name = normalizeFileName(saveNameInput.value);
    if (!name) {
      saveNameError.textContent = "Please enter a file name.";
      saveNameError.classList.remove("hidden");
      return;
    }
    if (nameExists(name)) {
      saveNameError.textContent = `A file named "${name}" already exists.`;
      saveNameError.classList.remove("hidden");
      return;
    }

    const newFile = {
      id: generateId(),
      name,
      source: editor.value,
      updatedAt: Date.now(),
    };
    files.unshift(newFile);
    activeFileId = newFile.id;
    isDirty = false;
    persistStore();
    clearCodeHashFromUrl();
    closeModal();
    updateFileChrome();
    renderFileList();
    flashSaved();
  });

  saveCancelBtn.addEventListener("click", () => closeModal());
  confirmCancelBtn.addEventListener("click", () => closeModal());
  confirmDiscardBtn.addEventListener("click", () => {
    const cb = pendingDiscardCallback;
    closeModal();
    if (cb) cb();
  });

  modalBackdrop.addEventListener("click", (ev) => {
    if (ev.target === modalBackdrop) {
      closeModal();
    }
  });

  window.addEventListener("keydown", (ev) => {
    const primaryMod = ev.metaKey || ev.ctrlKey;
    const lowerKey = ev.key.toLowerCase();
    if (primaryMod && lowerKey === "s") {
      ev.preventDefault();
      saveCurrentDocument();
    } else if (primaryMod && lowerKey === "f") {
      const activeEl = document.activeElement;
      const inEditorOrModal =
        activeEl === editor ||
        activeEl === saveNameInput ||
        !modalBackdrop.classList.contains("hidden");
      if (!inEditorOrModal) {
        ev.preventDefault();
        openFindBar();
      }
    } else if (primaryMod && lowerKey === "g" && !findBar.classList.contains("hidden")) {
      ev.preventDefault();
      stepFind(ev.shiftKey ? -1 : 1);
    } else if (ev.key === "Escape") {
      if (!modalBackdrop.classList.contains("hidden")) {
        closeModal();
      } else if (!filePopover.classList.contains("hidden")) {
        closeFilePopover();
      } else if (!findBar.classList.contains("hidden")) {
        closeFindBar();
      }
    }
  });

  findInput.addEventListener("input", () => {
    runFind(true);
  });

  findInput.addEventListener("keydown", (ev) => {
    if (ev.key === "Enter") {
      ev.preventDefault();
      stepFind(ev.shiftKey ? -1 : 1);
    } else if (ev.key === "Escape") {
      ev.preventDefault();
      closeFindBar();
    }
  });

  findCaseBtn.addEventListener("click", () => {
    findCaseSensitive = !findCaseSensitive;
    findCaseBtn.classList.toggle("active", findCaseSensitive);
    findCaseBtn.setAttribute("aria-pressed", String(findCaseSensitive));
    runFind(true);
    findInput.focus();
  });

  findPrevBtn.addEventListener("click", () => {
    stepFind(-1);
    findInput.focus();
  });

  findNextBtn.addEventListener("click", () => {
    stepFind(1);
    findInput.focus();
  });

  findCloseBtn.addEventListener("click", () => {
    closeFindBar();
  });

  editor.addEventListener("input", () => {
    const active = getActiveFile();
    isDirty = active ? editor.value !== active.source : editor.value.length > 0;
    updateFileChrome();
    clearTimeout(compileDebounce);
    compileDebounce = setTimeout(() => compileSource(false), 60);
  });

  window.addEventListener("hashchange", async () => {
    try {
      const hashSource = await decodeCodeHash(window.location.hash);
      if (hashSource !== null) {
        openUnsavedDocument(hashSource, "shared.dt");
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

  canvas.addEventListener("pointermove", (ev) => {
    const rect = canvas.getBoundingClientRect();
    const x = ev.clientX - rect.left;
    const y = ev.clientY - rect.top;

    if (scrollbarDrag) {
      const { v, h } = getViewportScrollbarRects();
      if (scrollbarDrag.axis === "v" && v && v.usable > 0) {
        const ratio = (y - scrollbarDrag.grabOffset - v.trackY) / v.usable;
        setViewportScroll(scrollX, ratio * maxScrollY);
      } else if (scrollbarDrag.axis === "h" && h && h.usable > 0) {
        const ratio = (x - scrollbarDrag.grabOffset - h.trackX) / h.usable;
        setViewportScroll(ratio * maxScrollX, scrollY);
      }
      return;
    }

    const sbHit = hitTestViewportScrollbar(x, y);
    const nextHover = sbHit ? sbHit.axis : null;
    if (nextHover !== hoveredScrollbar) {
      hoveredScrollbar = nextHover;
      renderOverlay();
    }
    if (sbHit) {
      canvas.style.cursor = "default";
      return;
    }

    dispatchPointer(0, ev);
  });

  let lastCanvasClickTime = 0;
  let lastCanvasClickX = 0;
  let lastCanvasClickY = 0;
  let canvasClickCount = 0;
  let lastCopyEventTs = 0;

  document.addEventListener("copy", (ev) => {
    if (!wasm) return;
    const activeEl = document.activeElement;
    if (
      activeEl === editor ||
      activeEl?.tagName === "INPUT" ||
      activeEl?.tagName === "TEXTAREA"
    ) {
      return;
    }
    const domSel = window.getSelection()?.toString() || "";
    if (domSel.length > 0) return;

    const text = readSelectedText();
    if (!text) return;
    if (ev.clipboardData) {
      ev.clipboardData.setData("text/plain", text);
      ev.preventDefault();
      lastCopyEventTs = performance.now();
    }
  });

  canvas.addEventListener("pointerdown", (ev) => {
    canvas.focus({ preventScroll: true });
    const rect = canvas.getBoundingClientRect();
    const x = ev.clientX - rect.left;
    const y = ev.clientY - rect.top;

    if (ev.button === 0) {
      const sbHit = hitTestViewportScrollbar(x, y);
      if (sbHit) {
        canvasClickCount = 0;
        canvas.setPointerCapture(ev.pointerId);
        if (sbHit.axis === "v") {
          const { bar } = sbHit;
          if (y >= bar.thumbY && y <= bar.thumbY + bar.thumbH) {
            scrollbarDrag = { axis: "v", grabOffset: y - bar.thumbY };
          } else {
            scrollbarDrag = { axis: "v", grabOffset: bar.thumbH / 2 };
            const ratio = bar.usable > 0 ? (y - bar.thumbH / 2 - bar.trackY) / bar.usable : 0;
            setViewportScroll(scrollX, ratio * maxScrollY);
          }
        } else {
          const { bar } = sbHit;
          if (x >= bar.thumbX && x <= bar.thumbX + bar.thumbW) {
            scrollbarDrag = { axis: "h", grabOffset: x - bar.thumbX };
          } else {
            scrollbarDrag = { axis: "h", grabOffset: bar.thumbW / 2 };
            const ratio = bar.usable > 0 ? (x - bar.thumbW / 2 - bar.trackX) / bar.usable : 0;
            setViewportScroll(ratio * maxScrollX, scrollY);
          }
        }
        renderOverlay();
        return;
      }
    }

    let clickCount = 1;
    if (ev.button === 0) {
      const now = performance.now();
      const dist = Math.hypot(x - lastCanvasClickX, y - lastCanvasClickY);
      if (now - lastCanvasClickTime <= 450 && dist <= 6) {
        canvasClickCount = (canvasClickCount % 3) + 1;
      } else {
        canvasClickCount = 1;
      }
      lastCanvasClickTime = now;
      lastCanvasClickX = x;
      lastCanvasClickY = y;
      clickCount = canvasClickCount;
    }

    canvas.setPointerCapture(ev.pointerId);
    dispatchPointer(1, ev, clickCount, 0);
  });

  canvas.addEventListener("pointerup", (ev) => {
    if (canvas.hasPointerCapture(ev.pointerId)) {
      canvas.releasePointerCapture(ev.pointerId);
    }
    if (scrollbarDrag) {
      scrollbarDrag = null;
      renderOverlay();
      return;
    }
    dispatchPointer(2, ev);
  });

  canvas.addEventListener("pointerleave", (ev) => {
    if (hoveredScrollbar !== null) {
      hoveredScrollbar = null;
      renderOverlay();
    }
    if (!scrollbarDrag) {
      dispatchPointer(5, ev);
    }
  });

  canvas.addEventListener(
    "wheel",
    (ev) => {
      ev.preventDefault();
      if (!wasm) return;
      const { logicalH } = getViewportSize();
      const scale = ev.deltaMode === 1 ? 16 : ev.deltaMode === 2 ? logicalH : 1;
      // Negate browser WheelEvent deltas to match DirectedType/winit ScrollView convention
      const dx = -ev.deltaX * scale;
      const dy = -ev.deltaY * scale;
      dispatchPointer(4, ev, dx, dy);
    },
    { passive: false }
  );

  canvas.addEventListener("keydown", (ev) => {
    if (!wasm) return;
    const primaryMod = ev.metaKey || ev.ctrlKey;
    const lowerKey = ev.key.toLowerCase();
    if (primaryMod && lowerKey === "s") {
      return;
    }
    if (primaryMod && lowerKey === "a") {
      ev.preventDefault();
      wasm.pg_key_event(12, modifierBits(ev));
      applyInteractionResponse(readResultJson(), false);
      return;
    }
    if (primaryMod && lowerKey === "c") {
      const text = readSelectedText();
      if (text) {
        const beforeTs = lastCopyEventTs;
        setTimeout(() => {
          if (lastCopyEventTs === beforeTs && navigator.clipboard?.writeText) {
            navigator.clipboard.writeText(text).catch(() => {});
          }
        }, 0);
      }
      return;
    }
    const keyMap = {
      Tab: 0,
      Enter: 1,
      " ": 2,
      ArrowDown: 3,
      ArrowUp: 4,
      PageDown: 5,
      PageUp: 6,
      Home: 7,
      End: 8,
      Escape: 9,
      ArrowRight: 10,
      ArrowLeft: 11,
    };
    const code = keyMap[ev.key];
    if (code === undefined) return;
    ev.preventDefault();
    wasm.pg_key_event(code, modifierBits(ev));
    applyInteractionResponse(readResultJson(), false);
  });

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
  loadStore();
  initEvents();

  const active = getActiveFile();
  if (active) {
    editor.value = active.source;
    isDirty = false;
  } else {
    editor.value = "";
    isDirty = false;
  }
  updateFileChrome();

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

    const [externalDoc] = await Promise.all([
      loadInitialSourceFromLocation(),
      loadFont("./fonts/Inter-Variable.ttf", 1),
      loadFont("./fonts/Inter-Italic-Variable.ttf", 0),
      loadFont("./fonts/JetBrainsMono-Variable.ttf", 2),
    ]);

    if (externalDoc !== null) {
      openUnsavedDocument(externalDoc.source, externalDoc.suggestedName);
    } else {
      compileSource(true);
    }
  } catch (err) {
    showDiagnostics(err?.message || String(err), []);
    console.error(err);
  }
}

boot();
