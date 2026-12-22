import "./styles.css";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  commandError,
  exportLayout,
  exportPdf,
  exportPng,
  exportSvg,
  listCatalog,
  listExamples,
  openSpecFile,
  openSpecPath,
  operatingPoint,
  renderSvg,
  resolveLayout,
  saveSpecFile,
  validateSpec,
  type CatalogPart,
  type CommandError,
  type DrawingOptions,
  type Example,
  type Issue,
  type OperatingPointValues,
  type SpecFile,
} from "./backend";
import {
  addFlowchartNode,
  adjacentNodeId,
  adjacentWireIndex,
  circuitSummaryText,
  documentNeedsReplacementGuard,
  duplicateParallelPart,
  insertGround,
  insertParallelPart,
  insertSeriesPart,
  measurementText,
  ohmLawText,
  outwardTextPlacement,
  parsePropertyInput,
  pinPotentials,
  powerRatingText,
  propertyDisplayName,
  propertyInputValue,
  quickFixForIssue,
  removeFlowchartNode,
  removeTransition,
  removePart,
  renameNode,
  replacePartKind,
  rotatePart,
  setTransition,
  specDropPath,
  starterFlowchartSpec,
  starterSpec,
  steadyStateExplanation,
  updateNodeDetails,
  updateSpecTitle,
  wirePotentialText,
} from "./editing";
import { DocumentHistory } from "./history";
import type { ResolvedLayout } from "./generated/layout";
import type { DiagramSpec } from "./generated/spec";
import { counts, displayJson, findNode, formatSpec, issueRange, parseSpec } from "./spec";

type IssueItem = Issue & { source: "validation" | "layout" };

const DOCUMENT_KEY = "plzdiagram.document";
const DOCUMENT_PATH_KEY = "plzdiagram.documentPath";
const DOCUMENT_SAVED_SOURCE_KEY = "plzdiagram.documentSavedSource";
const MEASUREMENTS_KEY = "plzdiagram.measurements";
const SHOW_TITLE_KEY = "plzdiagram.showTitle";
const HIGH_CONTRAST_KEY = "plzdiagram.highContrast";
const LARGE_TEXT_KEY = "plzdiagram.largeText";
const EDITOR_VISIBLE_KEY = "plzdiagram.editorVisible";

const root = document.querySelector<HTMLElement>("#app");
if (!root) throw new Error("missing #app");

root.innerHTML = `
  <div class="shell">
    <header class="topbar">
      <div class="chrome-row">
        <div class="document-tab"><span id="document-tab-title">Untitled circuit</span></div>
        <span id="domain-label" class="chrome-meta">Circuit design</span>
      </div>
      <div class="ribbon-row">
        <div class="ribbon-tabs" aria-hidden="true">
          <span>DESIGN</span>
          <span id="domain-tab" class="active">CIRCUIT</span>
          <span>TOOLS</span>
        </div>
        <div class="ribbon-controls">
          <div class="ribbon-group workspace-group">
            <label class="example-picker">
              <span>Example</span>
              <select id="example-select" aria-label="Load example"></select>
            </label>
            <button id="editor-toggle" type="button" title="Show or hide the JSON editor (Ctrl/⌘+B)" aria-pressed="true">JSON</button>
          </div>
          <div class="top-actions ribbon-group">
            <select id="part-select" aria-label="Component to insert"></select>
            <select id="insert-mode" aria-label="Insertion mode">
              <option value="series">in series</option>
              <option value="parallel">in parallel</option>
            </select>
            <select id="insert-pin" aria-label="Series insertion pin" disabled>
              <option>pin</option>
            </select>
            <button id="add-part-button" type="button" disabled>Insert part</button>
            <button id="render-button" class="primary" type="button">Render</button>
          </div>
        </div>
      </div>
    </header>

    <div class="workspace">
      <section class="editor-panel" aria-labelledby="editor-heading">
        <div class="panel-heading">
          <div>
            <h1 id="editor-heading">Specification</h1>
            <p id="spec-counts">No valid spec</p>
          </div>
          <span class="editor-language">JSON</span>
        </div>
        <div class="editor-toolbar" aria-label="Document actions">
          <button id="new-button" type="button" title="Start a simple editable diagram">New</button>
          <button id="open-button" type="button" title="Open a spec file (Ctrl/⌘+O)">Open</button>
          <button id="save-button" type="button" title="Save to the linked file (Ctrl/⌘+S)">Save</button>
          <button id="save-as-button" type="button" title="Choose a spec file (Ctrl/⌘+Shift+S)">Save as</button>
          <button id="revert-button" type="button" title="Reload the last saved file" disabled>Revert</button>
          <button id="undo-button" type="button" title="Undo (Ctrl/⌘+Z)" disabled>Undo</button>
          <button id="redo-button" type="button" title="Redo (Ctrl/⌘+Shift+Z or Ctrl+Y)" disabled>Redo</button>
          <button id="format-button" type="button">Format</button>
          <button id="copy-button" type="button">Copy JSON</button>
        </div>
        <textarea id="editor" spellcheck="false" aria-label="Diagram JSON editor"></textarea>
        <div class="editor-status">
          <span id="cursor-position">Ln 1, Col 1</span>
          <span id="document-file">No linked file</span>
          <span id="document-state">Ready</span>
        </div>
      </section>

      <section class="preview-panel" aria-labelledby="preview-heading">
        <div class="preview-toolbar">
          <div>
            <h1 id="preview-heading">Circuit preview</h1>
            <p id="preview-subtitle">Click parts to edit or wires for their potential</p>
          </div>
          <div class="preview-actions">
            <span id="status-pill" class="status-pill">Starting</span>
            <button id="zoom-out" type="button" aria-label="Zoom out" title="Zoom out (-)">−</button>
            <span id="zoom-label" class="zoom-label">100%</span>
            <button id="zoom-in" type="button" aria-label="Zoom in" title="Zoom in (+)">+</button>
            <button id="fit-button" type="button" title="Fit diagram (0)">Fit</button>
            <button id="measurements-button" type="button" title="Show nominal measurements" aria-pressed="true">Values</button>
          </div>
        </div>
        <div id="viewport" class="viewport" aria-label="Interactive circuit canvas">
          <div id="stage" class="stage"></div>
          <div id="empty-state" class="empty-state">
            <strong>No drawing yet</strong>
            <span id="empty-state-copy">Fix the issues, render a valid circuit, or drop a spec JSON file here.</span>
          </div>
          <div id="toast" class="toast" role="status" hidden></div>
        </div>
        <div class="export-bar" aria-label="Export drawing">
          <span>Export</span>
          <button id="export-svg" type="button" title="Save the rendered SVG">SVG</button>
          <button id="export-png" type="button" title="Save a PNG image">PNG</button>
          <button id="export-pdf" type="button" title="Save a vector PDF">PDF</button>
          <button id="export-layout" type="button" title="Save the resolved layout JSON">JSON</button>
          <button id="copy-summary" type="button" title="Copy a plain-text circuit summary">Summary</button>
        </div>
      </section>

      <aside class="side-panel">
        <section class="issues-card" aria-labelledby="issues-heading">
          <div class="side-heading">
            <h1 id="issues-heading">Issues</h1>
            <span id="issue-count" class="count-badge">0</span>
          </div>
          <div id="issues" class="issues-list"></div>
        </section>
        <section class="inspector-card" aria-labelledby="inspector-heading">
          <div class="side-heading">
            <h1 id="inspector-heading">Inspector</h1>
          </div>
          <div id="inspector" class="inspector-content"></div>
        </section>
      </aside>
    </div>
    <div id="unsaved-dialog" class="dialog-backdrop" hidden>
      <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="unsaved-title">
        <h2 id="unsaved-title">Save this unsaved diagram?</h2>
        <p>The current diagram has unsaved changes. Replacing it will discard any edits that are not saved.</p>
        <div class="dialog-actions">
          <button id="unsaved-save" class="primary" type="button">Save</button>
          <button id="unsaved-discard" type="button">Discard</button>
          <button id="unsaved-cancel" type="button">Cancel</button>
        </div>
      </div>
    </div>
  </div>
`;

function element<T extends HTMLElement>(selector: string): T {
  const found = document.querySelector<T>(selector);
  if (!found) throw new Error(`missing ${selector}`);
  return found;
}

const editor = element<HTMLTextAreaElement>("#editor");
const editorToggle = element<HTMLButtonElement>("#editor-toggle");
const workspace = element<HTMLElement>(".workspace");
const exampleSelect = element<HTMLSelectElement>("#example-select");
const partSelect = element<HTMLSelectElement>("#part-select");
const insertMode = element<HTMLSelectElement>("#insert-mode");
const insertPin = element<HTMLSelectElement>("#insert-pin");
const addPartButton = element<HTMLButtonElement>("#add-part-button");
const formatButton = element<HTMLButtonElement>("#format-button");
const copyButton = element<HTMLButtonElement>("#copy-button");
const newButton = element<HTMLButtonElement>("#new-button");
const openButton = element<HTMLButtonElement>("#open-button");
const saveButton = element<HTMLButtonElement>("#save-button");
const saveAsButton = element<HTMLButtonElement>("#save-as-button");
const revertButton = element<HTMLButtonElement>("#revert-button");
const undoButton = element<HTMLButtonElement>("#undo-button");
const redoButton = element<HTMLButtonElement>("#redo-button");
const renderButton = element<HTMLButtonElement>("#render-button");
const specCounts = element<HTMLElement>("#spec-counts");
const cursorPosition = element<HTMLElement>("#cursor-position");
const documentState = element<HTMLElement>("#document-state");
const documentFile = element<HTMLElement>("#document-file");
const documentTabTitle = element<HTMLElement>("#document-tab-title");
const domainLabel = element<HTMLElement>("#domain-label");
const domainTab = element<HTMLElement>("#domain-tab");
const previewHeading = element<HTMLElement>("#preview-heading");
const previewSubtitle = element<HTMLElement>("#preview-subtitle");
const emptyStateCopy = element<HTMLElement>("#empty-state-copy");
const statusPill = element<HTMLElement>("#status-pill");
const zoomOut = element<HTMLButtonElement>("#zoom-out");
const zoomIn = element<HTMLButtonElement>("#zoom-in");
const zoomLabel = element<HTMLElement>("#zoom-label");
const fitButton = element<HTMLButtonElement>("#fit-button");
const measurementsButton = element<HTMLButtonElement>("#measurements-button");
const exportSvgButton = element<HTMLButtonElement>("#export-svg");
const exportPngButton = element<HTMLButtonElement>("#export-png");
const exportPdfButton = element<HTMLButtonElement>("#export-pdf");
const exportLayoutButton = element<HTMLButtonElement>("#export-layout");
const copySummaryButton = element<HTMLButtonElement>("#copy-summary");
const toast = element<HTMLElement>("#toast");
const viewport = element<HTMLElement>("#viewport");
const stage = element<HTMLElement>("#stage");
const emptyState = element<HTMLElement>("#empty-state");
const issueCount = element<HTMLElement>("#issue-count");
const issuesElement = element<HTMLElement>("#issues");
const inspector = element<HTMLElement>("#inspector");
const unsavedDialog = element<HTMLElement>("#unsaved-dialog");
const unsavedSaveButton = element<HTMLButtonElement>("#unsaved-save");
const unsavedDiscardButton = element<HTMLButtonElement>("#unsaved-discard");
const unsavedCancelButton = element<HTMLButtonElement>("#unsaved-cancel");

let catalog: CatalogPart[] = [];
let examples: Example[] = [];
let latestSpec: DiagramSpec | undefined;
let latestLayout: ResolvedLayout | undefined;
let latestOperatingPoint: OperatingPointValues | undefined;
let selectedNode: string | undefined;
let selectedWire: number | undefined;
let issueNodeIds = new Set<string>();
let documentPath: string | undefined;
let savedFileSource: string | undefined;
let renderTimer: number | undefined;
let renderRevision = 0;
let renderedSource: string | undefined;
let inspectorSource: string | undefined;
let toastTimer: number | undefined;
let typingTimer: number | undefined;
let typingSnapshot: string | undefined;
let zoom = 1;
function storedBoolean(key: string, fallback: boolean): boolean {
  try {
    const value = localStorage.getItem(key);
    return value === null ? fallback : value === "on";
  } catch {
    return fallback;
  }
}

function storeBoolean(key: string, value: boolean) {
  try {
    localStorage.setItem(key, value ? "on" : "off");
  } catch {
    // Persistence is optional.
  }
}

let showMeasurements = storedBoolean(MEASUREMENTS_KEY, true);
let showTitle = storedBoolean(SHOW_TITLE_KEY, false);
let highContrast = storedBoolean(HIGH_CONTRAST_KEY, false);
let largeText = storedBoolean(LARGE_TEXT_KEY, false);
let editorVisible = storedBoolean(EDITOR_VISIBLE_KEY, true);
let panX = 0;
let panY = 0;
let autoFit = true;
const history = new DocumentHistory();

function escapeHtml(value: string): string {
  return value.replace(/[&<>"]/g, (character) => {
    switch (character) {
      case "&":
        return "&amp;";
      case "<":
        return "&lt;";
      case ">":
        return "&gt;";
      default:
        return "&quot;";
    }
  });
}

function setStatus(text: string, tone: "working" | "ok" | "error" | "stale") {
  statusPill.textContent = text;
  statusPill.className = `status-pill ${tone}`;
}

function saveDocument() {
  documentFile.textContent = documentPath ? pathFilename(documentPath) : "No linked file";
  documentFile.title = documentPath ?? "Open or save the spec to link a file";
  try {
    localStorage.setItem(DOCUMENT_KEY, editor.value);
    if (documentPath) {
      localStorage.setItem(DOCUMENT_PATH_KEY, documentPath);
    } else {
      localStorage.removeItem(DOCUMENT_PATH_KEY);
    }
  } catch {
    // Persistence is a convenience; rendering must keep working without it.
  }
}

function savedDocument(): string | undefined {
  try {
    return localStorage.getItem(DOCUMENT_KEY) ?? undefined;
  } catch {
    return undefined;
  }
}

function savedDocumentPath(): string | undefined {
  try {
    return localStorage.getItem(DOCUMENT_PATH_KEY) ?? undefined;
  } catch {
    return undefined;
  }
}

function persistedFileSource(): string | undefined {
  try {
    return localStorage.getItem(DOCUMENT_SAVED_SOURCE_KEY) ?? undefined;
  } catch {
    return undefined;
  }
}

function setLinkedFile(path: string | undefined, source: string | undefined) {
  documentPath = path;
  savedFileSource = source;
  try {
    if (path && source !== undefined) {
      localStorage.setItem(DOCUMENT_SAVED_SOURCE_KEY, source);
    } else {
      localStorage.removeItem(DOCUMENT_SAVED_SOURCE_KEY);
    }
  } catch {
    // Persistence is a convenience; rendering must keep working without it.
  }
}

function updateHistoryButtons() {
  undoButton.disabled = !history.canUndo;
  redoButton.disabled = !history.canRedo;
}

function flushTypingHistory() {
  window.clearTimeout(typingTimer);
  typingTimer = undefined;
  if (typingSnapshot !== undefined) {
    history.record(typingSnapshot, editor.value);
    typingSnapshot = undefined;
    updateHistoryButtons();
  }
}

function writeDocument(source: string) {
  editor.value = source;
  saveDocument();
  updateDocumentState();
  updateCursor();
  scheduleRefresh(0);
}

function commitDocument(source: string) {
  flushTypingHistory();
  history.record(editor.value, source);
  writeDocument(source);
  updateHistoryButtons();
}

type UnsavedChoice = "save" | "discard" | "cancel";
let resolveUnsavedChoice: ((choice: UnsavedChoice) => void) | undefined;

function starterDocumentSource(spec: DiagramSpec = starterSpec()) {
  return `${JSON.stringify(spec, null, 2)}\n`;
}

function replacementNeedsGuard() {
  return documentNeedsReplacementGuard(editor.value, savedFileSource, [
    ...examples.map((example) => example.source),
    starterDocumentSource(),
    starterDocumentSource(starterFlowchartSpec()),
  ]);
}

function settleUnsavedChoice(choice: UnsavedChoice) {
  resolveUnsavedChoice?.(choice);
  resolveUnsavedChoice = undefined;
  unsavedDialog.hidden = true;
}

async function confirmDocumentReplacement() {
  if (!replacementNeedsGuard()) return true;
  if (resolveUnsavedChoice) return false;
  unsavedDialog.hidden = false;
  unsavedSaveButton.focus();
  const choice = await new Promise<UnsavedChoice>((resolve) => {
    resolveUnsavedChoice = resolve;
  });
  if (choice === "cancel") return false;
  if (choice === "discard") return true;
  return saveDocumentFile();
}

unsavedSaveButton.addEventListener("click", () => settleUnsavedChoice("save"));
unsavedDiscardButton.addEventListener("click", () => settleUnsavedChoice("discard"));
unsavedCancelButton.addEventListener("click", () => settleUnsavedChoice("cancel"));

function dropMissingSelection() {
  if (selectedNode && (!latestSpec || !findNode(latestSpec, selectedNode))) {
    selectedNode = undefined;
  }
  if (selectedWire !== undefined && (latestSpec?.edges?.length ?? 0) <= selectedWire) {
    selectedWire = undefined;
  }
}

function undoDocument() {
  flushTypingHistory();
  const previous = history.undo(editor.value);
  if (previous === undefined) return;
  writeDocument(previous);
  dropMissingSelection();
  updateHistoryButtons();
}

function redoDocument() {
  flushTypingHistory();
  const next = history.redo(editor.value);
  if (next === undefined) return;
  writeDocument(next);
  dropMissingSelection();
  updateHistoryButtons();
}

function updateDocumentState() {
  latestSpec = parseSpec(editor.value);
  specCounts.textContent = counts(latestSpec);
  const flowchart = latestSpec?.domain === "flowchart";
  const circuit = latestSpec?.domain === "electrical";
  const noun = flowchart ? "flowchart" : "circuit";
  domainLabel.textContent = flowchart ? "Flowchart design" : "Circuit design";
  domainTab.textContent = flowchart ? "FLOWCHART" : "CIRCUIT";
  previewHeading.textContent = flowchart ? "Flowchart preview" : "Circuit preview";
  previewSubtitle.textContent = flowchart
    ? "Select a node to connect it or an arrow to edit it"
    : "Click parts to edit or wires for their potential";
  emptyStateCopy.textContent = flowchart
    ? "Fix the issues, render a valid flowchart, or drop a spec JSON file here."
    : "Fix the issues, render a valid circuit, or drop a spec JSON file here.";
  viewport.setAttribute("aria-label", `Interactive ${noun} canvas`);
  measurementsButton.hidden = !circuit;
  copySummaryButton.hidden = !circuit;
  const tabTitle = documentPath
    ? pathFilename(documentPath)
    : (latestSpec?.title?.trim() || `Untitled ${noun}`);
  documentTabTitle.textContent = tabTitle;
  documentTabTitle.title = tabTitle;
  if (!latestSpec) {
    documentState.textContent = "Invalid JSON";
    documentState.className = "error-text";
  } else if (documentPath && editor.value !== savedFileSource) {
    documentState.textContent = "Unsaved changes";
    documentState.className = "warning-text";
  } else if (documentPath) {
    documentState.textContent = "Saved";
    documentState.className = "ok-text";
  } else {
    documentState.textContent = "Valid JSON";
    documentState.className = "ok-text";
  }

  revertButton.disabled =
    !documentPath || savedFileSource === undefined || editor.value === savedFileSource;
  const example = examples.find((item) => item.source === editor.value);
  exampleSelect.value = example?.id ?? "";
}

function updateCursor() {
  const before = editor.value.slice(0, editor.selectionStart);
  const lines = before.split("\n");
  cursorPosition.textContent = `Ln ${lines.length}, Col ${lines.at(-1)!.length + 1}`;
}

function applyTransform() {
  stage.style.transform = `translate(${panX}px, ${panY}px) scale(${zoom})`;
  zoomLabel.textContent = `${Math.round(zoom * 100)}%`;
}

function currentSvg(): SVGSVGElement | undefined {
  return stage.querySelector<SVGSVGElement>("svg") ?? undefined;
}

function fitDiagram() {
  const svg = currentSvg();
  if (!svg) return;
  const box = svg.viewBox.baseVal;
  const rect = viewport.getBoundingClientRect();
  const nextZoom = Math.min(
    (rect.width - 48) / Math.max(box.width, 1),
    (rect.height - 48) / Math.max(box.height, 1),
    3,
  );
  zoom = Math.max(0.1, nextZoom);
  panX = (rect.width - box.width * zoom) / 2;
  panY = (rect.height - box.height * zoom) / 2;
  autoFit = true;
  applyTransform();
}

function zoomAt(centerX: number, centerY: number, factor: number) {
  const nextZoom = Math.min(8, Math.max(0.1, zoom * factor));
  if (nextZoom === zoom) return;
  const worldX = (centerX - panX) / zoom;
  const worldY = (centerY - panY) / zoom;
  zoom = nextZoom;
  panX = centerX - worldX * zoom;
  panY = centerY - worldY * zoom;
  autoFit = false;
  applyTransform();
}

function zoomButton(factor: number) {
  const rect = viewport.getBoundingClientRect();
  zoomAt(rect.width / 2, rect.height / 2, factor);
}

function addHitTargets(svg: SVGSVGElement) {
  for (const part of svg.querySelectorAll<SVGGElement>(".part[data-node]")) {
    const box = part.getBBox();
    const hit = document.createElementNS("http://www.w3.org/2000/svg", "rect");
    hit.setAttribute("x", String(box.x - 8));
    hit.setAttribute("y", String(box.y - 8));
    hit.setAttribute("width", String(box.width + 16));
    hit.setAttribute("height", String(box.height + 16));
    hit.setAttribute("fill", "#000");
    hit.setAttribute("fill-opacity", "0");
    hit.setAttribute("stroke", "none");
    hit.setAttribute("pointer-events", "all");
    hit.classList.add("hit-target");
    part.insertBefore(hit, part.firstChild);
  }

  const flowchart = latestSpec?.domain === "flowchart";
  const wires = [...svg.querySelectorAll<SVGPolylineElement>(flowchart ? ".edges > polyline" : ".wires > polyline")];
  for (const [index, wire] of wires.entries()) {
    wire.dataset.wire = String(index);
    const title = document.createElementNS("http://www.w3.org/2000/svg", "title");
    const edge = latestSpec?.edges?.[index];
    title.textContent = flowchart && edge
      ? `${edge.from} → ${edge.to}`
      : wirePotentialText(latestOperatingPoint?.wireVoltages[index]);
    wire.appendChild(title);

    const hit = wire.cloneNode(false) as SVGPolylineElement;
    hit.dataset.wire = String(index);
    hit.setAttribute("stroke", "#000");
    hit.setAttribute("stroke-opacity", "0");
    hit.setAttribute("stroke-width", "12");
    hit.setAttribute("fill", "none");
    hit.setAttribute("pointer-events", "stroke");
    hit.setAttribute("cursor", flowchart ? "pointer" : "help");
    hit.classList.add("wire-hit");
    svg.appendChild(hit);
  }
}




function updateEditorVisibility() {
  workspace.classList.toggle("editor-collapsed", !editorVisible);
  editorToggle.setAttribute("aria-pressed", String(editorVisible));
  editorToggle.classList.toggle("active", editorVisible);
}

function setEditorVisible(visible: boolean) {
  editorVisible = visible;
  storeBoolean(EDITOR_VISIBLE_KEY, editorVisible);
  updateEditorVisibility();
  if (autoFit) fitDiagram();
}

function drawingOptions(): DrawingOptions {
  return { measurements: showMeasurements, showTitle, highContrast, largeText };
}

function updateMeasurementsButton() {
  measurementsButton.setAttribute("aria-pressed", String(showMeasurements));
  measurementsButton.classList.toggle("active", showMeasurements);
}

function setMeasurementsVisible(visible: boolean) {
  showMeasurements = visible;
  storeBoolean(MEASUREMENTS_KEY, visible);
  updateMeasurementsButton();
  scheduleRefresh(0);
}

function showSvg(svgText: string) {
  stage.innerHTML = svgText;
  const svg = currentSvg();
  if (!svg) return;
  const box = svg.viewBox.baseVal;
  svg.setAttribute("width", String(box.width));
  svg.setAttribute("height", String(box.height));
  svg.classList.add("diagram-svg");
  addHitTargets(svg);
  emptyState.hidden = true;
  viewport.classList.remove("is-empty", "has-error");
  if (autoFit) fitDiagram();
  highlightSelection();
}

function clearSvg() {
  stage.replaceChildren();
  emptyState.hidden = false;
  viewport.classList.add("is-empty");
}

function mergeIssues(validation: Issue[], layout: Issue[]): IssueItem[] {
  const merged = new Map<string, IssueItem>();
  for (const [source, issues] of [
    ["validation", validation],
    ["layout", layout],
  ] as const) {
    for (const issue of issues) {
      const key = `${issue.code}\0${issue.path}\0${issue.message}`;
      const existing = merged.get(key);
      merged.set(key, {
        ...issue,
        source: existing ? existing.source : source,
      });
    }
  }
  return [...merged.values()];
}

function issueElements(items: IssueItem[], errors: CommandError[]) {
  issuesElement.replaceChildren();
  issueCount.textContent = String(items.length + errors.length);
  issueNodeIds = new Set(
    items
      .map((item) => item.path.match(/^\/nodes\/(\d+)/)?.[1])
      .flatMap((index) => {
        const node = index === undefined ? undefined : latestSpec?.nodes[Number(index)];
        return node ? [node.id] : [];
      }),
  );

  for (const error of errors) {
    const card = document.createElement("div");
    card.className = "error-card";
    const title = document.createElement("strong");
    title.textContent = error.message;
    const code = document.createElement("span");
    code.textContent = error.code;
    card.append(title, code);
    issuesElement.append(card);
  }

  if (items.length === 0 && errors.length === 0) {
    const empty = document.createElement("div");
    empty.className = "issue-empty";
    empty.innerHTML = "<strong>No issues</strong><span>The Rust validator accepts this spec.</span>";
    issuesElement.append(empty);
    return;
  }

  for (const item of items) {
    const card = document.createElement("div");
    card.className = "issue-card";
    const button = document.createElement("button");
    button.type = "button";
    button.className = "issue-open";
    button.innerHTML = `
      <span class="issue-meta"><strong>${escapeHtml(item.code)}</strong><code>${escapeHtml(item.path)}</code></span>
      <span class="issue-message">${escapeHtml(item.message)}</span>
      <span class="issue-hint">${escapeHtml(item.hint)}</span>
      <span class="issue-source">${item.source === "validation" ? "Validation" : "Layout"}</span>
    `;
    button.addEventListener("click", () => revealIssue(item));
    card.append(button);

    const fix = quickFixForIssue(item, latestSpec);
    if (fix) {
      const fixButton = document.createElement("button");
      fixButton.type = "button";
      fixButton.className = "issue-fix";
      fixButton.textContent = fix.label;
      fixButton.addEventListener("click", () => applyIssueQuickFix(fix));
      card.append(fixButton);
    }
    issuesElement.append(card);
  }
}

function revealIssue(issue: IssueItem) {
  const match = issue.path.match(/^\/nodes\/(\d+)/);
  const index = match?.[1] === undefined ? undefined : Number(match[1]);
  const node = index === undefined ? undefined : latestSpec?.nodes[index];
  if (node) selectNode(node.id);
  const edge = issue.path.match(/^\/edges\/(\d+)/)?.[1];
  if (latestSpec?.domain === "flowchart" && edge !== undefined && latestSpec.edges?.[Number(edge)]) {
    selectWire(Number(edge));
  }

  const range = issueRange(editor.value, issue.path);
  if (!range) return;
  editor.focus();
  editor.setSelectionRange(range.start, range.end);
  const line = editor.value.slice(0, range.start).split("\n").length;
  const lineHeight = Number.parseFloat(getComputedStyle(editor).lineHeight) || 18;
  editor.scrollTop = Math.max(0, (line - 4) * lineHeight);
  updateCursor();
}

function selectNode(id: string | undefined) {
  selectedNode = id;
  selectedWire = undefined;
  highlightSelection();
  renderInspector();
}

function selectWire(index: number | undefined) {
  selectedWire = index;
  selectedNode = undefined;
  highlightSelection();
  renderInspector();
}


function selectAdjacentPart(direction: number) {
  if (!latestSpec) return;
  selectNode(adjacentNodeId(latestSpec.nodes.map((node) => node.id), selectedNode, direction));
}

function highlightSelection() {
  stage.querySelector(".pin-overlay")?.remove();
  for (const part of stage.querySelectorAll<SVGGElement>(".part.selected, .part.issue")) {
    part.classList.remove("selected", "issue");
  }
  for (const wire of stage.querySelectorAll<SVGPolylineElement>("polyline.wire-selected")) {
    wire.classList.remove("wire-selected");
  }
  if (selectedWire !== undefined && renderedSource === editor.value) {
    for (const wire of stage.querySelectorAll<SVGPolylineElement>(`polyline[data-wire="${selectedWire}"]`)) {
      wire.classList.add("wire-selected");
    }
  }
  for (const id of issueNodeIds) {
    stage.querySelector<SVGGElement>(`.part[data-node="${CSS.escape(id)}"]`)?.classList.add("issue");
  }
  if (!selectedNode) return;
  const selector = `.part[data-node="${CSS.escape(selectedNode)}"]`;
  const selected = stage.querySelector<SVGGElement>(selector);
  selected?.classList.add("selected");
  const svg = currentSvg();
  const placement =
    latestLayout?.geometry.dimension === "2d" ? latestLayout.geometry.scene.nodes[selectedNode] : undefined;
  if (!svg || !selected || !placement) return;
  const overlay = document.createElementNS("http://www.w3.org/2000/svg", "g");
  overlay.classList.add("pin-overlay");
  for (const [name, point] of Object.entries(placement.ports)) {
    const at = outwardTextPlacement(point, placement.min, placement.max);
    const dot = document.createElementNS("http://www.w3.org/2000/svg", "circle");
    dot.setAttribute("cx", String(point[0]));
    dot.setAttribute("cy", String(point[1]));
    dot.setAttribute("r", "1.8");
    dot.classList.add("pin-dot");
    const label = document.createElementNS("http://www.w3.org/2000/svg", "text");
    label.setAttribute("x", String(at.x));
    label.setAttribute("y", String(at.y));
    label.setAttribute("text-anchor", at.anchor);
    label.classList.add("pin-label");
    label.textContent = name;
    overlay.append(dot, label);
  }
  svg.appendChild(overlay);
}

const BRANCH_KINDS = ["resistor", "capacitor", "inductor", "switch", "lamp", "led", "diode"];

function branchParts(): CatalogPart[] {
  return catalog.filter((part) => part.ports.length === 2 && BRANCH_KINDS.includes(part.kind));
}

function insertableParts(): CatalogPart[] {
  const kinds =
    insertMode.value === "parallel"
      ? [...BRANCH_KINDS, "voltmeter"]
      : [...BRANCH_KINDS, "battery", "ammeter", "ground"];
  return catalog.filter(
    (part) =>
      kinds.includes(part.kind) &&
      (part.kind === "ground" ? part.ports.length === 1 : part.ports.length === 2),
  );
}

function updateInsertState() {
  const electrical = latestSpec?.domain === "electrical";
  const flowchart = latestSpec?.domain === "flowchart";
  insertMode.hidden = insertPin.hidden = !electrical;
  partSelect.hidden = addPartButton.hidden = !electrical && !flowchart;
  partSelect.setAttribute("aria-label", flowchart ? "Node type to add" : "Component to insert");
  addPartButton.textContent = flowchart ? "Add node" : "Insert part";
  const insertable = flowchart
    ? catalog.filter((part) => part.domain === "flowchart")
    : insertableParts();
  const kindSignature = insertable.map((part) => part.kind).join("\0");
  if (partSelect.dataset.kinds !== kindSignature) {
    const previous = partSelect.value;
    partSelect.dataset.kinds = kindSignature;
    partSelect.replaceChildren(
      ...insertable.map((part) => {
        const option = document.createElement("option");
        option.value = part.kind;
        option.textContent = part.kind;
        return option;
      }),
    );
    if (insertable.some((part) => part.kind === previous)) partSelect.value = previous;
  }

  if (!electrical) {
    addPartButton.disabled = !flowchart || insertable.length === 0;
    return;
  }
  const node = selectedNode && latestSpec ? findNode(latestSpec, selectedNode) : undefined;
  const part = catalog.find((item) => item.kind === node?.type);
  const ports = insertMode.value === "series" && part?.ports.length === 2 ? part.ports : [];
  const signature = ports.join("\0");
  if (insertPin.dataset.ports !== signature) {
    insertPin.dataset.ports = signature;
    insertPin.replaceChildren(
      ...(ports.length ? ports : ["pin"]).map((port) => {
        const option = document.createElement("option");
        option.value = port;
        option.textContent = port === "pin" ? port : `at ${port}`;
        return option;
      }),
    );
  }
  insertPin.disabled = ports.length === 0;
  addPartButton.disabled = part?.ports.length !== 2 || insertable.length === 0;
}

function propertyControl(
  name: string,
  argument: string,
  choices: string[],
  value: unknown,
): string {
  const current = propertyInputValue(value);
  const data = `data-prop="${escapeHtml(name)}" data-argument="${escapeHtml(argument)}"`;
  if (argument === "choice") {
    const options = ["", ...choices]
      .map((choice) => {
        const selected = choice === current ? " selected" : "";
        const label = choice || "Unset";
        return `<option value="${escapeHtml(choice)}"${selected}>${escapeHtml(label)}</option>`;
      })
      .join("");
    return `<select ${data}>${options}</select>`;
  }
  const mode = argument === "across" ? "text" : "decimal";
  const hint = argument === "across" ? "" : ' title="Numbers may use k, M, m, µ/u, n or p suffixes"';
  return `<input ${data} inputmode="${mode}"${hint} value="${escapeHtml(current)}" />`;
}

function propertiesEditor(node: NonNullable<ReturnType<typeof findNode>>): string {
  const part = catalog.find((item) => item.kind === node.type);
  const props = (node.props ?? {}) as Record<string, unknown>;
  if (!part) {
    return Object.keys(props).length
      ? `<pre>${escapeHtml(displayJson(node.props))}</pre>`
      : "<p class=\"muted-text\">No editable properties.</p>";
  }
  const fields = part.properties
    .map(
      (property) => `
        <label class="property-field">
          <span>${escapeHtml(propertyDisplayName(property.name))}</span>
          ${propertyControl(property.name, property.argument, property.choices, props[property.name])}
        </label>`,
    )
    .join("");
  const known = new Set(part.properties.map((property) => property.name));
  const extra = Object.fromEntries(Object.entries(props).filter(([name]) => !known.has(name)));
  const extraHtml = Object.keys(extra).length
    ? `<h2>Other properties</h2><pre>${escapeHtml(displayJson(extra))}</pre>`
    : "";
  return `${fields || "<p class='muted-text'>No typed properties.</p>"}${extraHtml}`;
}


function nominalReading(node: NonNullable<ReturnType<typeof findNode>>): number | undefined {
  if (node.props?.mode === "ac") return undefined;
  const values = latestOperatingPoint?.parts.find((part) => part.id === node.id);
  const reading =
    node.type === "ammeter"
      ? values?.currentA
      : node.type === "voltmeter"
        ? values?.voltageV
        : undefined;
  return reading === undefined ? undefined : Number(reading.toPrecision(9));
}

function operatingSection(node: NonNullable<ReturnType<typeof findNode>>): string {
  const values = latestOperatingPoint?.parts.find((part) => part.id === node.id);
  if (!values) {
    const part = catalog.find((item) => item.kind === node.type);
    if (
      !latestOperatingPoint ||
      latestOperatingPoint.status === "complete" ||
      part?.ports.length !== 2 ||
      node.type === "battery"
    ) {
      return "";
    }
    const reason =
      latestOperatingPoint.status === "short"
        ? "Unavailable because the ideal circuit shorts its battery."
        : "Unavailable for this nonlinear, incomplete or unsupported circuit.";
    return `
      <section>
        <h2>Nominal DC</h2>
        <p class="muted-text">${reason}</p>
      </section>`;
  }
  const rows: string[] = [];
  const props = (node.props ?? {}) as Record<string, unknown>;
  if (values.voltageV !== undefined) {
    const label = node.type === "battery" ? "Terminal voltage" : "Voltage";
    rows.push(`<dt>${label}</dt><dd>${measurementText(values.voltageV, "V")}</dd>`);
  }
  if (values.currentA !== undefined) {
    const supplied = node.type === "battery" && values.currentA < 0;
    const current = node.type === "battery" ? Math.abs(values.currentA) : values.currentA;
    rows.push(
      `<dt>${supplied ? "Current supplied" : "Current"}</dt><dd>${measurementText(current, "A")}</dd>`,
    );
  }
  let powerW: number | undefined;
  if (values.voltageV !== undefined && values.currentA !== undefined) {
    powerW = Math.abs(values.voltageV * values.currentA);
    const label = node.type === "battery" && values.currentA < 0 ? "Power supplied" : "Power";
    rows.push(`<dt>${label}</dt><dd>${measurementText(powerW, "W")}</dd>`);
  }
  const internalResistance = Number(props.internal_resistance_ohm ?? 0);
  const sourceVoltage = Number(props.voltage_v);
  const loadedBattery = node.type === "battery" && internalResistance > 0 && Number.isFinite(sourceVoltage);
  if (loadedBattery) {
    rows.unshift(`<dt>Ideal source</dt><dd>${measurementText(sourceVoltage, "V")}</dd>`);
  }
  if (node.type === "resistor") {
    const ratingW = Number(props.power_w);
    const ratingUse = powerRatingText(powerW, Number.isFinite(ratingW) ? ratingW : undefined);
    if (ratingUse) {
      const stress = powerW !== undefined && powerW > ratingW ? ' class="warning-text"' : "";
      rows.push(`<dt>Rating use</dt><dd${stress}>${ratingUse}</dd>`);
    }
  }
  const ports = catalog.find((part) => part.kind === node.type)?.ports ?? [];
  const pins = latestSpec ? pinPotentials(latestSpec, node.id, ports, latestOperatingPoint?.wireVoltages) : [];
  const pinText = pins
    .map((pin) =>
      typeof pin.voltage === "number" ? `${escapeHtml(pin.port)} ${measurementText(pin.voltage, "V")}` : "",
    )
    .filter(Boolean)
    .join(" · ");
  if (pinText) rows.push(`<dt>Pin potentials</dt><dd>${pinText}</dd>`);
  if (rows.length === 0) return "";
  const steadyState = steadyStateExplanation(node.type);
  const reading = nominalReading(node);
  const readingKey = node.type === "ammeter" ? "reading_a" : node.type === "voltmeter" ? "reading_v" : "";
  const useReading =
    reading !== undefined && props[readingKey] !== reading
      ? `<div class="inspector-actions"><button data-action="use-nominal" type="button">Use nominal reading</button></div>`
      : "";
  return `
    <section>
      <h2>Nominal DC</h2>
      <dl class="detail-grid">${rows.join("")}</dl>
      ${useReading}
      <p class="muted-text">Ideal linear steady state</p>
      ${loadedBattery ? `<p class="muted-text">Terminal voltage includes the internal-resistance drop.</p>` : ""}
      ${steadyState ? `<p class="muted-text">${steadyState}</p>` : ""}
    </section>`;
}




function circuitOperatingSection(): string {
  if (!latestOperatingPoint || !latestSpec?.nodes.length) return "";
  if (latestOperatingPoint.status === "complete") {
    if (
      latestOperatingPoint.suppliedPowerW === undefined ||
      latestOperatingPoint.absorbedPowerW === undefined
    ) {
      return "";
    }
    const battery = latestOperatingPoint.parts.find(
      (part) => latestSpec?.nodes.find((node) => node.id === part.id)?.type === "battery",
    );
    const calculation = ohmLawText(
      battery?.voltageV === undefined ? undefined : Math.abs(battery.voltageV),
      latestOperatingPoint.loadResistanceOhm,
      battery?.currentA === undefined ? undefined : Math.abs(battery.currentA),
    );
    return `
      <section>
        <h2>Circuit power</h2>
        <dl class="detail-grid">
          ${latestOperatingPoint.loadResistanceOhm !== undefined ? `<dt>Equivalent load</dt><dd>${measurementText(latestOperatingPoint.loadResistanceOhm, "Ω")}</dd>` : ""}
          <dt>Supplied</dt><dd>${measurementText(latestOperatingPoint.suppliedPowerW, "W")}</dd>
          <dt>Absorbed</dt><dd>${measurementText(latestOperatingPoint.absorbedPowerW, "W")}</dd>
        </dl>
        ${calculation ? `<p class="circuit-formula">${escapeHtml(calculation)}</p>` : ""}
        <p class="muted-text">Ideal linear steady state; equivalent load excludes battery internal resistance, whose loss is included in absorbed power</p>
      </section>`;
  }
  const reason =
    latestOperatingPoint.status === "short"
      ? "Nominal power is unavailable because the ideal circuit shorts its battery."
      : "Nominal power is unavailable for this nonlinear, incomplete or unsupported circuit.";
  return `
    <section>
      <h2>Circuit power</h2>
      <p class="muted-text">${reason}</p>
    </section>`;
}

function documentSection(): string {
  if (!latestSpec) return "";
  const title = latestSpec.title ?? "";
  return `
    <section>
      <h2>Document</h2>
      <label class="property-field">
        <span>Title</span>
        <input data-document-title value="${escapeHtml(title)}" placeholder="Untitled ${latestSpec.domain === "flowchart" ? "flowchart" : "circuit"}" />
      </label>
      <label class="check-field">
        <input type="checkbox" data-drawing-option="title" ${showTitle ? "checked" : ""} />
        <span>Show title in drawing</span>
      </label>
      <label class="check-field">
        <input type="checkbox" data-drawing-option="contrast" ${highContrast ? "checked" : ""} />
        <span>High contrast</span>
      </label>
      <label class="check-field">
        <input type="checkbox" data-drawing-option="largeText" ${largeText ? "checked" : ""} />
        <span>Large text</span>
      </label>
      <p class="muted-text">Used for the preview and native exports.</p>
    </section>`;
}

function componentPicker(): string {
  if (!latestSpec?.nodes.length) return "";
  const buttons = latestSpec.nodes
    .map((node) => {
      const issue = issueNodeIds.has(node.id) ? " issue" : "";
      return `<button class="component-choice${issue}" data-select="${escapeHtml(node.id)}" type="button">
        <span>${escapeHtml(node.id)}</span><small>${escapeHtml(node.type)}</small>
      </button>`;
    })
    .join("");
  const label = latestSpec.domain === "flowchart" ? "Nodes" : "Components";
  return `<div class="component-list" aria-label="${label}">${buttons}</div>`;
}



function transitionForm(index?: number): string {
  const spec = latestSpec;
  if (!spec) return "";
  const edge = index === undefined ? undefined : spec.edges?.[index];
  const options = (value?: string) => spec.nodes.map(({ id }) =>
    `<option value="${escapeHtml(id)}"${value === id ? " selected" : ""}>${escapeHtml(id)}</option>`,
  ).join("");
  return `
    <form class="transition-form">
      <h2>${edge ? "Edit transition" : "New transition"}</h2>
      <label class="property-field">
        <span>From</span>
        <select name="from" required>
          <option value="">Choose a node</option>
          ${options(edge?.from ?? selectedNode)}
        </select>
      </label>
      <label class="property-field">
        <span>To</span>
        <select name="to" required>
          <option value="">Choose a node</option>
          ${options(edge?.to)}
        </select>
      </label>
      <label class="property-field">
        <span>Label</span>
        <input name="label" value="${escapeHtml(edge?.label ?? "")}" placeholder="Optional" />
      </label>
      <div class="error-text" role="alert"></div>
      <button class="primary" type="submit">${edge ? "Apply changes" : "Add transition"}</button>
      ${edge ? '<button class="danger-button" type="button" data-action="delete-transition">Delete transition</button>' : ""}
    </form>`;
}

async function saveTransition(form: HTMLFormElement) {
  const source = editor.value;
  const index = selectedWire;
  if (latestSpec?.domain !== "flowchart" || form.inert || inspectorSource !== source) return;
  const fields = new FormData(form);
  const next = setTransition(
    latestSpec,
    String(fields.get("from")),
    String(fields.get("to")),
    String(fields.get("label")),
    index,
  );
  const alert = form.querySelector<HTMLElement>('[role="alert"]')!;
  if (!next) {
    alert.textContent = "Choose two existing, unambiguous node IDs.";
    return;
  }
  form.inert = true;
  try {
    const issues = await validateSpec(JSON.stringify(next));
    if (issues.length) {
      const previous = await validateSpec(source);
      const path = `/edges/${index ?? next.edges!.length - 1}/`;
      const issue = issues.find((item) => item.path.startsWith(path) ||
        !previous.some((old) => old.path === item.path && old.code === item.code && old.message === item.message));
      if (issue) {
        alert.textContent = `${issue.message} ${issue.hint}`;
        return;
      }
    }
    if (editor.value !== source || !form.isConnected) return;
    selectedNode = undefined;
    selectedWire = index ?? next.edges!.length - 1;
    autoFit = true;
    replaceDocument(next);
  } catch (error) {
    alert.textContent = commandError(error).message;
  } finally {
    form.inert = false;
  }
}

function deleteSelectedTransition() {
  if (!latestSpec || selectedWire === undefined || inspectorSource !== editor.value) return;
  const next = removeTransition(latestSpec, selectedWire);
  if (!next) return;
  selectedNode = undefined;
  selectedWire = undefined;
  autoFit = true;
  replaceDocument(next);
}

function wireInspectorContent(index: number): string {
  const edge = latestSpec?.edges?.[index];
  if (!edge) {
    return `
      <div class="inspector-empty">
        <strong>Wire missing</strong>
        <span>The selected wire is no longer in the spec.</span>
      </div>`;
  }
  if (latestSpec?.domain === "flowchart") return transitionForm(index);
  const voltage = latestOperatingPoint?.wireVoltages[index];
  const potential = voltage === null || voltage === undefined ? "Unavailable" : measurementText(voltage, "V");
  return `
    <section class="component-summary">
      <span class="component-type">wire</span>
      <div class="wire-endpoints"><code>${escapeHtml(edge.from)}</code><span>↔</span><code>${escapeHtml(edge.to)}</code></div>
    </section>
    <section>
      <h2>Nominal DC</h2>
      <dl class="detail-grid">
        <dt>Potential</dt><dd>${potential}</dd>
      </dl>
      <p class="muted-text">Relative to the battery negative terminal; ideal wires have no voltage drop.</p>
    </section>
    ${componentPicker()}`;
}

function shortcutSection(): string {
  const electrical = latestSpec?.domain === "electrical";
  return `
    <details class="shortcut-help">
      <summary>Keyboard shortcuts</summary>
      <dl>
        <dt>←/→</dt><dd>Select ${electrical ? "parts" : "nodes"}</dd>
        ${electrical ? "<dt>W / V / C</dt><dd>Wires / values / copy summary</dd>" : ""}
        ${electrical ? "<dt>R / D</dt><dd>Rotate / duplicate</dd>" : ""}
        ${latestSpec?.domain === "flowchart" ? "<dt>W / Shift+W</dt><dd>Next / previous transition</dd>" : ""}
        <dt>Delete</dt><dd>Delete ${electrical ? "part" : "node or transition"}</dd>
        <dt>+ / − / 0</dt><dd>Zoom / fit</dd>
        <dt>Ctrl/⌘+B</dt><dd>JSON editor</dd>
        <dt>Ctrl/⌘+O/S</dt><dd>Open / save</dd>
      </dl>
    </details>`;
}

function setInspectorContent(key: string, html: string) {
  const scrollTop = inspector.scrollTop;
  const sameContent = inspector.dataset.contentKey === key;
  inspector.innerHTML = html;
  inspector.dataset.contentKey = key;
  inspector.scrollTop = sameContent ? scrollTop : 0;
}

function renderInspector() {
  inspectorSource = editor.value;
  updateInsertState();
  if (selectedWire !== undefined) {
    setInspectorContent(`wire:${selectedWire}`, wireInspectorContent(selectedWire));
    return;
  }
  if (!selectedNode) {
    setInspectorContent(
      "empty",
      `
      <div class="inspector-empty">
        <strong>Select a ${latestSpec?.domain === "flowchart" ? "node" : "component"}</strong>
        <span>Click a ${latestSpec?.domain === "flowchart" ? "node" : "symbol"} in the preview or choose one below.</span>
      </div>
      ${circuitOperatingSection()}
      ${componentPicker()}
      ${documentSection()}
      ${shortcutSection()}`,
    );
    return;
  }
  const node = findNode(latestSpec, selectedNode);
  if (!node) {
    setInspectorContent(
      "missing",
      `
      <div class="inspector-empty">
        <strong>Component missing</strong>
        <span>The selected component is no longer in the spec.</span>
      </div>`,
    );
    return;
  }

  let geometry = "";
  if (latestLayout?.geometry.dimension === "2d") {
    const placement = latestLayout.geometry.scene.nodes[selectedNode];
    if (placement) {
      const width = placement.max[0] - placement.min[0];
      const height = placement.max[1] - placement.min[1];
      const ports = Object.entries(placement.ports)
        .map(([name, [x, y]]) => `<li><code>${escapeHtml(name)}</code><span>${x}, ${y}</span></li>`)
        .join("");
      geometry = `
        <section>
          <h2>Geometry</h2>
          <dl class="detail-grid">
            <dt>Position</dt><dd>${placement.min[0]}, ${placement.min[1]}</dd>
            <dt>Size</dt><dd>${width} × ${height}</dd>
          </dl>
          <ul class="port-list">${ports}</ul>
        </section>`;
    }
  }

  const flowchart = latestSpec?.domain === "flowchart";
  const choices = flowchart
    ? catalog.filter((part) => part.domain === "flowchart")
    : branchParts();
  const kinds = choices.map((part) => part.kind);
  if (flowchart && !kinds.includes(node.type)) kinds.unshift(node.type);
  const typeControl = kinds.includes(node.type)
    ? `<label class="type-field">
        <span>Type</span>
        <select data-edit="kind">
          ${kinds.map((kind) =>
            `<option value="${escapeHtml(kind)}"${kind === node.type ? " selected" : ""}>${escapeHtml(kind)}</option>`,
          ).join("")}
        </select>
      </label>`
    : `<span class="component-type">${escapeHtml(node.type)}</span>`;
  const incident = flowchart
    ? latestSpec?.edges?.filter((edge) => edge.from === node.id || edge.to === node.id).length ?? 0
    : 0;

  setInspectorContent(
    `part:${selectedNode}`,
    `
    <section class="component-summary">
      ${typeControl}
      <label class="id-field">
        <span>ID</span>
        <input data-edit="id" value="${escapeHtml(node.id)}" pattern="[A-Za-z0-9_-]+" />
      </label>
      <label class="label-field">
        <span>Label</span>
        <input data-edit="label" value="${escapeHtml(node.label ?? "")}" placeholder="No label" />
      </label>
      <div class="inspector-actions">
        ${
          !flowchart && kinds.includes(node.type)
            ? `<button class="wide-action" data-action="duplicate" type="button" title="Duplicate this branch in parallel (D)">Duplicate parallel</button>`
            : ""
        }
        ${
          !flowchart && catalog.find((part) => part.kind === node.type)?.ports.length === 2
            ? `<button data-action="rotate" type="button" title="Rotate the selected part (R)">Rotate part</button>`
            : ""
        }
        ${
          flowchart
            ? `<button class="danger-button" data-action="delete" type="button">Delete node${incident ? ` and ${incident} transition${incident === 1 ? "" : "s"}` : ""}</button>`
            : catalog.find((part) => part.kind === node.type)?.ports.length === 2 || node.type === "ground"
              ? `<button class="danger-button" data-action="delete" type="button" title="Delete the selected part (Delete)">Delete part</button>`
              : ""
        }
      </div>
    </section>
    ${flowchart ? transitionForm() : `
      ${operatingSection(node)}
      <section>
        <h2>Properties</h2>
        ${propertiesEditor(node)}
      </section>`}
    ${geometry}
  `,
  );
}

function scheduleRefresh(delay = 350) {
  window.clearTimeout(renderTimer);
  renderTimer = window.setTimeout(() => void refresh(), delay);
}

async function refresh() {
  const revision = ++renderRevision;
  const source = editor.value;
  updateDocumentState();
  setStatus("Rendering", "working");

  const electrical = latestSpec?.domain === "electrical";
  const [validation, svg, layout, operating] = await Promise.allSettled([
    validateSpec(source),
    renderSvg(source, drawingOptions()),
    resolveLayout(source),
    electrical ? operatingPoint(source) : Promise.resolve(undefined),
  ]);
  if (revision !== renderRevision || source !== editor.value) return;

  const validationIssues = validation.status === "fulfilled" ? validation.value : [];
  const layoutIssues = svg.status === "rejected" ? commandError(svg.reason).issues : [];
  const errors: CommandError[] = [];

  if (validation.status === "rejected") {
    const error = commandError(validation.reason);
    if (error.issues.length === 0) errors.push(error);
  }
  if (svg.status === "rejected") {
    const error = commandError(svg.reason);
    if (error.issues.length === 0 && errors.every((existing) => existing.message !== error.message)) {
      errors.push(error);
    }
  }

  latestLayout = layout.status === "fulfilled" ? layout.value : undefined;
  latestOperatingPoint = operating.status === "fulfilled" ? operating.value : undefined;
  issueElements(mergeIssues(validationIssues, layoutIssues), errors);
  highlightSelection();

  if (svg.status === "fulfilled") {
    renderedSource = source;
    showSvg(svg.value);
    setStatus(validationIssues.length ? "Rendered with issues" : "Rendered", validationIssues.length ? "stale" : "ok");
  } else {
    if (!currentSvg()) clearSvg();
    viewport.classList.add("has-error");
    setStatus("Render blocked", "error");
  }

  renderInspector();
}

function revertDocument() {
  if (!documentPath || savedFileSource === undefined || editor.value === savedFileSource) return;
  selectedNode = undefined;
  selectedWire = undefined;
  autoFit = true;
  commitDocument(savedFileSource);
  showToast(`Reverted to ${pathFilename(documentPath)}`);
}

async function loadExample(id: string) {
  const example = examples.find((item) => item.id === id);
  if (!example) return;
  if (!(await confirmDocumentReplacement())) {
    updateDocumentState();
    return;
  }
  setLinkedFile(undefined, undefined);
  selectedNode = undefined;
  selectedWire = undefined;
  autoFit = true;
  commitDocument(example.source);
  // Native selects regain focus after the picker closes.
  setTimeout(() => exampleSelect.blur());
}

function replaceDocument(spec: DiagramSpec) {
  commitDocument(`${JSON.stringify(spec, null, 2)}\n`);
}


async function newStarterDiagram() {
  if (!(await confirmDocumentReplacement())) return;
  const flowchart = latestSpec?.domain === "flowchart";
  setLinkedFile(undefined, undefined);
  selectedNode = flowchart ? "work" : "R1";
  selectedWire = undefined;
  autoFit = true;
  replaceDocument(flowchart ? starterFlowchartSpec() : starterSpec());
  showToast(`New starter ${flowchart ? "flowchart" : "circuit"} — Undo restores the previous document`);
}

function insertPart() {
  if (!latestSpec) return;
  if (latestSpec.domain === "flowchart") {
    const result = addFlowchartNode(latestSpec, partSelect.value, catalog);
    if (!result) return;
    selectedNode = result.id;
    selectedWire = undefined;
    autoFit = true;
    replaceDocument(result.spec);
    return;
  }
  if (!selectedNode || latestSpec.domain !== "electrical") return;
  const result =
    insertMode.value === "parallel"
      ? insertParallelPart(latestSpec, selectedNode, partSelect.value, catalog)
      : partSelect.value === "ground"
        ? insertGround(latestSpec, selectedNode, catalog, insertPin.value)
        : insertSeriesPart(latestSpec, selectedNode, partSelect.value, catalog, insertPin.value);
  if (!result) {
    setStatus(`Cannot insert ${insertMode.value} here`, "error");
    return;
  }
  selectedNode = result.id;
  autoFit = true;
  replaceDocument(result.spec);
}

function duplicateSelectedPart() {
  if (!latestSpec || !selectedNode) return;
  const result = duplicateParallelPart(latestSpec, selectedNode, catalog);
  if (!result) {
    setStatus("Cannot duplicate this part in parallel", "error");
    return;
  }
  selectedNode = result.id;
  autoFit = true;
  replaceDocument(result.spec);
}

function rotateSelectedPart() {
  if (!latestSpec || !selectedNode) return;
  const updated = rotatePart(latestSpec, selectedNode, catalog);
  if (!updated) {
    setStatus("Rotate needs a wired two-pin part", "error");
    return;
  }
  replaceDocument(updated);
}


function useNominalReading(nodeId = selectedNode) {
  if (!latestSpec || !nodeId) return;
  const node = findNode(latestSpec, nodeId);
  const reading = node ? nominalReading(node) : undefined;
  if (!node || reading === undefined) return;
  const key = node.type === "ammeter" ? "reading_a" : node.type === "voltmeter" ? "reading_v" : "";
  if (!key) return;
  const props = { ...((node.props ?? {}) as Record<string, unknown>) };
  props[key] = reading;
  replaceDocument(updateNodeDetails(latestSpec, nodeId, node.label ?? undefined, props));
}

function applyIssueQuickFix(fix: NonNullable<ReturnType<typeof quickFixForIssue>>) {
  if (!latestSpec) return;
  if (fix.action === "nominal-reading") {
    useNominalReading(fix.nodeId);
    return;
  }
  const updated = replacePartKind(latestSpec, fix.nodeId, fix.kind, catalog);
  if (!updated) {
    setStatus(`Cannot use ${fix.kind} here`, "error");
    return;
  }
  selectedNode = fix.nodeId;
  selectedWire = undefined;
  autoFit = true;
  replaceDocument(updated);
}

function deleteSelectedPart() {
  if (!latestSpec || !selectedNode) return;
  const flowchart = latestSpec.domain === "flowchart";
  const updated = flowchart
    ? removeFlowchartNode(latestSpec, selectedNode)
    : removePart(latestSpec, selectedNode, catalog);
  if (!updated) {
    setStatus(flowchart ? "Select a node with a unique ID" : "Cannot delete this part here", "error");
    return;
  }
  selectedNode = undefined;
  autoFit = true;
  replaceDocument(updated);
}


function applyDocumentTitle(target: HTMLInputElement) {
  if (!latestSpec) return;
  replaceDocument(updateSpecTitle(latestSpec, target.value));
}

function applyInspectorEdit(target: HTMLInputElement | HTMLSelectElement) {
  if (!latestSpec || !selectedNode) return;
  const node = findNode(latestSpec, selectedNode);
  if (!node) return;

  const props = { ...((node.props ?? {}) as Record<string, unknown>) };
  let label = node.label ?? undefined;
  if (target.dataset.edit === "kind") {
    const updated = replacePartKind(latestSpec, selectedNode, target.value, catalog);
    if (!updated) {
      setStatus("Cannot replace this part", "error");
      return;
    }
    replaceDocument(updated);
    return;
  }
  if (target.dataset.edit === "id") {
    const updated = renameNode(latestSpec, selectedNode, target.value);
    if (!updated) {
      target.classList.add("invalid");
      setStatus("Use a unique ID with letters, numbers, dashes or underscores", "error");
      return;
    }
    selectedNode = target.value.trim();
    replaceDocument(updated);
    return;
  }
  if (target.dataset.edit === "label") {
    label = target.value;
  } else if (target.dataset.prop) {
    const parsed = parsePropertyInput(target.value, target.dataset.argument ?? "");
    target.classList.toggle("invalid", !parsed.ok);
    if (!parsed.ok) return;
    if (parsed.value === undefined) {
      delete props[target.dataset.prop];
    } else {
      props[target.dataset.prop] = parsed.value;
    }
  } else {
    return;
  }

  replaceDocument(updateNodeDetails(latestSpec, selectedNode, label, props));
}

function showToast(message: string) {
  toast.textContent = message;
  toast.hidden = false;
  window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    toast.hidden = true;
  }, 4500);
}

async function exportDocument(kind: "svg" | "png" | "pdf" | "layout") {
  const labels = { svg: "SVG", png: "PNG", pdf: "PDF", layout: "Layout JSON" } as const;
  const exporters = { svg: exportSvg, png: exportPng, pdf: exportPdf, layout: exportLayout } as const;
  try {
    const path =
      kind === "layout"
        ? await exporters[kind](editor.value)
        : await exporters[kind](editor.value, drawingOptions());
    if (!path) return;
    const filename = path.split(/[\/]/).pop() ?? path;
    showToast(`${labels[kind]} saved as ${filename}`);
    setStatus("Exported", "ok");
  } catch (error) {
    const command = commandError(error);
    showToast(command.message);
    setStatus("Export failed", "error");
  }
}

function pathFilename(path: string) {
  return path.split(/[\/]/).pop() ?? path;
}

function useOpenedSpec(opened: SpecFile) {
  setLinkedFile(opened.path, opened.source);
  selectedNode = undefined;
  selectedWire = undefined;
  autoFit = true;
  commitDocument(opened.source);
  showToast(`Opened ${pathFilename(opened.path)}`);
}

async function openDocumentFile() {
  try {
    const opened = await openSpecFile();
    if (opened && (await confirmDocumentReplacement())) useOpenedSpec(opened);
  } catch (error) {
    showToast(commandError(error).message);
  }
}

async function openDroppedSpec(path: string) {
  try {
    const opened = await openSpecPath(path);
    if (await confirmDocumentReplacement()) useOpenedSpec(opened);
  } catch (error) {
    showToast(commandError(error).message);
  }
}

async function saveDocumentFile(saveAs = false) {
  try {
    const path = await saveSpecFile(editor.value, saveAs ? undefined : documentPath);
    if (!path) return false;
    setLinkedFile(path, editor.value);
    saveDocument();
    updateDocumentState();
    showToast(`Spec saved as ${pathFilename(path)}`);
    return true;
  } catch (error) {
    showToast(commandError(error).message);
    return false;
  }
}

async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const scratch = document.createElement("textarea");
    scratch.value = text;
    scratch.style.position = "fixed";
    scratch.style.opacity = "0";
    document.body.appendChild(scratch);
    scratch.select();
    document.execCommand("copy");
    scratch.remove();
  }
}

async function copyJson() {
  await copyText(editor.value);
  copyButton.textContent = "Copied";
  window.setTimeout(() => {
    copyButton.textContent = "Copy JSON";
  }, 1200);
}

async function copyCircuitSummary() {
  if (!latestSpec || !latestOperatingPoint) return;
  await copyText(circuitSummaryText(latestSpec, latestOperatingPoint, catalog));
  showToast("Circuit summary copied");
}

async function boot() {
  updateDocumentState();
  updateCursor();
  clearSvg();
  renderInspector();
  setStatus("Loading", "working");
  try {
    const [loadedExamples, loadedCatalog] = await Promise.all([listExamples(), listCatalog()]);
    examples = loadedExamples;
    catalog = loadedCatalog;
    const custom = document.createElement("option");
    custom.value = "";
    custom.textContent = "Custom document";
    custom.disabled = true;
    exampleSelect.replaceChildren(
      custom,
      ...examples.map((example) => {
        const option = document.createElement("option");
        option.value = example.id;
        option.textContent = example.title;
        return option;
      }),
    );
    updateInsertState();
    const saved = savedDocument();
    if (saved) {
      documentPath = savedDocumentPath();
      savedFileSource = persistedFileSource();
      writeDocument(saved);
    } else if (examples[0]) {
      exampleSelect.value = examples[0].id;
      selectedNode = undefined;
      selectedWire = undefined;
      autoFit = true;
      writeDocument(examples[0].source);
    }
  } catch (error) {
    const command = commandError(error);
    issueElements([], [command]);
    setStatus("Backend unavailable", "error");
  }
}

editor.addEventListener("beforeinput", () => {
  typingSnapshot ??= editor.value;
  window.clearTimeout(typingTimer);
  typingTimer = window.setTimeout(flushTypingHistory, 700);
});
editor.addEventListener("input", () => {
  selectedWire = undefined;
  saveDocument();
  updateDocumentState();
  updateCursor();
  scheduleRefresh();
});
editor.addEventListener("keyup", updateCursor);
editor.addEventListener("click", updateCursor);
editor.addEventListener("select", updateCursor);

newButton.addEventListener("click", newStarterDiagram);
openButton.addEventListener("click", () => void openDocumentFile());
saveButton.addEventListener("click", () => void saveDocumentFile());
saveAsButton.addEventListener("click", () => void saveDocumentFile(true));
revertButton.addEventListener("click", revertDocument);
undoButton.addEventListener("click", undoDocument);
redoButton.addEventListener("click", redoDocument);
exampleSelect.addEventListener("change", () => void loadExample(exampleSelect.value));
insertMode.addEventListener("change", updateInsertState);
addPartButton.addEventListener("click", insertPart);
inspector.addEventListener("submit", (event) => {
  event.preventDefault();
  if (event.target instanceof HTMLFormElement) void saveTransition(event.target);
});
inspector.addEventListener("click", (event) => {
  const target = event.target instanceof Element ? event.target : undefined;
  const choice = target?.closest<HTMLElement>("[data-select]");
  if (choice?.dataset.select) {
    selectNode(choice.dataset.select);
    return;
  }
  if (target?.closest("[data-action='use-nominal']")) useNominalReading();
  if (target?.closest("[data-action='duplicate']")) duplicateSelectedPart();
  if (target?.closest("[data-action='rotate']")) rotateSelectedPart();
  if (target?.closest("[data-action='delete']")) deleteSelectedPart();
  if (target?.closest("[data-action='delete-transition']")) deleteSelectedTransition();
});
inspector.addEventListener("change", (event) => {
  const target = event.target;
  if (target instanceof HTMLInputElement && target.dataset.documentTitle !== undefined) {
    applyDocumentTitle(target);
  } else if (target instanceof HTMLInputElement && target.dataset.drawingOption !== undefined) {
    if (target.dataset.drawingOption === "title") {
      showTitle = target.checked;
      storeBoolean(SHOW_TITLE_KEY, showTitle);
    } else if (target.dataset.drawingOption === "contrast") {
      highContrast = target.checked;
      storeBoolean(HIGH_CONTRAST_KEY, highContrast);
    } else if (target.dataset.drawingOption === "largeText") {
      largeText = target.checked;
      storeBoolean(LARGE_TEXT_KEY, largeText);
    }
    scheduleRefresh(0);
  } else if (target instanceof HTMLInputElement || target instanceof HTMLSelectElement) {
    applyInspectorEdit(target);
  }
});
editorToggle.addEventListener("click", () => setEditorVisible(!editorVisible));
formatButton.addEventListener("click", () => {
  const formatted = formatSpec(editor.value);
  if (!formatted) return;
  commitDocument(formatted);
});
copyButton.addEventListener("click", () => void copyJson());
renderButton.addEventListener("click", () => scheduleRefresh(0));
fitButton.addEventListener("click", fitDiagram);
measurementsButton.addEventListener("click", () => setMeasurementsVisible(!showMeasurements));
exportSvgButton.addEventListener("click", () => void exportDocument("svg"));
exportPngButton.addEventListener("click", () => void exportDocument("png"));
exportPdfButton.addEventListener("click", () => void exportDocument("pdf"));
exportLayoutButton.addEventListener("click", () => void exportDocument("layout"));
copySummaryButton.addEventListener("click", () => void copyCircuitSummary());
zoomOut.addEventListener("click", () => zoomButton(1 / 1.25));
zoomIn.addEventListener("click", () => zoomButton(1.25));

let panned = false;
viewport.addEventListener("click", (event) => {
  if (panned) {
    panned = false;
    return;
  }
  const target = event.target instanceof Element ? event.target : undefined;
  const edge = target?.closest<SVGElement>("polyline[data-wire], .edge-label[data-edge]");
  const index = edge?.dataset.wire ?? edge?.dataset.edge;
  if (index !== undefined) {
    if (editor.value === renderedSource && latestSpec?.edges?.[Number(index)]) selectWire(Number(index));
    return;
  }
  const part = target?.closest<SVGGElement>(".part[data-node]");
  const id = part?.dataset.node;
  const currentId = id && latestSpec && findNode(latestSpec, id) ? id : undefined;
  selectNode(currentId === selectedNode ? undefined : currentId);
});

let drag: { x: number; y: number; panX: number; panY: number } | undefined;
viewport.addEventListener("pointerdown", (event) => {
  if (event.button !== 0) return;
  drag = { x: event.clientX, y: event.clientY, panX, panY };
});
viewport.addEventListener("pointermove", (event) => {
  if (!drag) return;
  const dx = event.clientX - drag.x;
  const dy = event.clientY - drag.y;
  if (Math.hypot(dx, dy) <= 4) return;
  panned = true;
  if (!viewport.hasPointerCapture(event.pointerId)) {
    viewport.setPointerCapture(event.pointerId);
    viewport.classList.add("panning");
  }
  panX = drag.panX + dx;
  panY = drag.panY + dy;
  autoFit = false;
  applyTransform();
});
for (const eventName of ["pointerup", "pointercancel"] as const) {
  viewport.addEventListener(eventName, (event) => {
    drag = undefined;
    viewport.classList.remove("panning");
    if (viewport.hasPointerCapture(event.pointerId)) viewport.releasePointerCapture(event.pointerId);
  });
}
viewport.addEventListener(
  "wheel",
  (event) => {
    event.preventDefault();
    const rect = viewport.getBoundingClientRect();
    zoomAt(
      event.clientX - rect.left,
      event.clientY - rect.top,
      event.deltaY < 0 ? 1.12 : 1 / 1.12,
    );
  },
  { passive: false },
);
window.addEventListener("resize", () => {
  if (autoFit) fitDiagram();
});

window.addEventListener("keydown", (event) => {
  if (!unsavedDialog.hidden && event.key === "Escape") {
    event.preventDefault();
    settleUnsavedChoice("cancel");
    return;
  }
  if (!unsavedDialog.hidden) return;
  const editingText =
    event.target instanceof HTMLElement &&
    (["INPUT", "TEXTAREA", "SELECT"].includes(event.target.tagName) || event.target.isContentEditable);
  const key = event.key.toLowerCase();
  const electrical = latestSpec?.domain === "electrical";
  if (!editingText && !event.metaKey && !event.ctrlKey && !event.altKey) {
    if ((electrical || latestSpec?.domain === "flowchart") && (key === "delete" || key === "backspace")) {
      event.preventDefault();
      if (selectedWire !== undefined) deleteSelectedTransition();
      else deleteSelectedPart();
      return;
    }
    if (electrical && key === "r") {
      event.preventDefault();
      rotateSelectedPart();
      return;
    }
    if (electrical && key === "d") {
      event.preventDefault();
      duplicateSelectedPart();
      return;
    }
    if (key === "escape") {
      selectNode(undefined);
      return;
    }
    if (key === "arrowright" || key === "arrowdown") {
      event.preventDefault();
      selectAdjacentPart(1);
      return;
    }
    if (key === "arrowleft" || key === "arrowup") {
      event.preventDefault();
      selectAdjacentPart(-1);
      return;
    }
    if ((electrical || latestSpec?.domain === "flowchart") && key === "w") {
      event.preventDefault();
      const index = adjacentWireIndex(latestSpec?.edges?.length ?? 0, selectedWire, event.shiftKey ? -1 : 1);
      if (index !== undefined) selectWire(index);
      return;
    }
    if (electrical && key === "v") {
      event.preventDefault();
      setMeasurementsVisible(!showMeasurements);
      return;
    }
    if (electrical && key === "c") {
      event.preventDefault();
      void copyCircuitSummary();
      return;
    }
    if (key === "+" || key === "=") {
      event.preventDefault();
      zoomButton(1.25);
      return;
    }
    if (key === "-" || key === "_") {
      event.preventDefault();
      zoomButton(0.8);
      return;
    }
    if (key === "0") {
      event.preventDefault();
      fitDiagram();
      return;
    }
  }
  if (!(event.metaKey || event.ctrlKey) || event.altKey) return;
  if (key === "b" && !event.shiftKey) {
    event.preventDefault();
    setEditorVisible(!editorVisible);
    return;
  }
  if (key === "s") {
    event.preventDefault();
    void saveDocumentFile(event.shiftKey);
    return;
  }
  if (key === "o" && !event.shiftKey) {
    event.preventDefault();
    void openDocumentFile();
    return;
  }
  if (key === "z") {
    event.preventDefault();
    if (event.shiftKey) {
      redoDocument();
    } else {
      undoDocument();
    }
  } else if (key === "y" && event.ctrlKey) {
    event.preventDefault();
    redoDocument();
  }
});

void getCurrentWebview()
  .onDragDropEvent((event) => {
    if (event.payload.type === "enter") {
      viewport.classList.add("drop-target");
      return;
    }
    if (event.payload.type !== "drop") {
      if (event.payload.type === "leave") viewport.classList.remove("drop-target");
      return;
    }
    viewport.classList.remove("drop-target");
    const path = specDropPath(event.payload.paths);
    if (path) {
      void openDroppedSpec(path);
    } else {
      showToast("Drop a spec JSON file");
    }
  })
  .catch((error: unknown) => console.warn("drag-drop listener unavailable", error));

updateMeasurementsButton();
updateEditorVisibility();
void boot();
