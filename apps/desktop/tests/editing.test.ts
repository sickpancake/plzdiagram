import assert from "node:assert/strict";
import test from "node:test";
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
  nextNodeId,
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
  updateNodeKind,
  updateSpecTitle,
  wirePotentialText,
} from "../src/editing.ts";
import type { CatalogPart } from "../src/backend.ts";
import type { DiagramSpec } from "../src/generated/spec.ts";

const catalog: CatalogPart[] = [
  { domain: "electrical", kind: "battery", ports: ["positive", "negative"], properties: [] },
  {
    domain: "electrical",
    kind: "resistor",
    ports: ["a", "b"],
    properties: [
      { name: "resistance_ohm", argument: "nonnegative", choices: [] },
      { name: "power_w", argument: "positive", choices: [] },
    ],
  },
  {
    domain: "electrical",
    kind: "lamp",
    ports: ["a", "b"],
    properties: [
      { name: "resistance_ohm", argument: "nonnegative", choices: [] },
      { name: "power_w", argument: "positive", choices: [] },
    ],
  },
  { domain: "electrical", kind: "led", ports: ["anode", "cathode"], properties: [] },
  { domain: "electrical", kind: "ammeter", ports: ["positive", "negative"], properties: [] },
  { domain: "electrical", kind: "voltmeter", ports: ["positive", "negative"], properties: [] },
  { domain: "electrical", kind: "ground", ports: ["gnd"], properties: [] },
];

const spec: DiagramSpec = {
  domain: "electrical",
  nodes: [
    { id: "B1", type: "battery" },
    { id: "R1", type: "resistor" },
  ],
  edges: [{ from: "B1.positive", to: "R1.a" }],
};

test("insertSeriesPart splices a two-pin part into an existing wire", () => {
  const result = insertSeriesPart(spec, "B1", "resistor", catalog);
  assert.equal(result?.id, "R2");
  assert.deepEqual(result?.spec.edges, [
    { from: "B1.positive", to: "R2.a" },
    { from: "R2.b", to: "R1.a" },
  ]);
  assert.deepEqual(
    result?.spec.nodes.map((node) => node.id),
    ["B1", "R2", "R1"],
  );
  assert.deepEqual(result?.spec.nodes[1]?.props, { resistance_ohm: 1000, power_w: 0.25 });
  assert.equal(spec.edges?.length, 1);
});

test("insertSeriesPart adds an ammeter without a false zero reading", () => {
  const result = insertSeriesPart(spec, "B1", "ammeter", catalog);
  assert.equal(result?.id, "A1");
  assert.deepEqual(result?.spec.nodes[1]?.props, { mode: "dc" });
});

test("insertSeriesPart keeps diode polarity on a load's input side", () => {
  const result = insertSeriesPart(spec, "R1", "led", catalog);
  assert.equal(result?.id, "D1");
  assert.deepEqual(result?.spec.edges, [
    { from: "B1.positive", to: "D1.anode" },
    { from: "D1.cathode", to: "R1.a" },
  ]);
});

test("insertSeriesPart can target the selected pin", () => {
  const loop: DiagramSpec = {
    domain: "electrical",
    nodes: [
      { id: "B1", type: "battery" },
      { id: "R1", type: "resistor" },
    ],
    edges: [
      { from: "B1.positive", to: "R1.a" },
      { from: "R1.b", to: "B1.negative" },
    ],
  };
  const result = insertSeriesPart(loop, "R1", "led", catalog, "b");
  assert.deepEqual(result?.spec.edges, [
    { from: "B1.positive", to: "R1.a" },
    { from: "R1.b", to: "D1.anode" },
    { from: "D1.cathode", to: "B1.negative" },
  ]);
});

test("insertSeriesPart orientates an inserted battery as a source", () => {
  const loop: DiagramSpec = {
    domain: "electrical",
    nodes: [
      { id: "B1", type: "battery" },
      { id: "R1", type: "resistor" },
    ],
    edges: [
      { from: "B1.positive", to: "R1.a" },
      { from: "R1.b", to: "B1.negative" },
    ],
  };
  const result = insertSeriesPart(loop, "R1", "battery", catalog, "b");
  assert.deepEqual(result?.spec.edges, [
    { from: "B1.positive", to: "R1.a" },
    { from: "R1.b", to: "B2.negative" },
    { from: "B2.positive", to: "B1.negative" },
  ]);
});

test("insertSeriesPart ignores voltmeter probes when finding the series wire", () => {
  const measured: DiagramSpec = {
    domain: "electrical",
    nodes: [
      { id: "B1", type: "battery" },
      { id: "R1", type: "resistor" },
      { id: "V1", type: "voltmeter", props: { across: ["R1"] } },
    ],
    edges: [
      { from: "B1.positive", to: "R1.a" },
      { from: "R1.b", to: "B1.negative" },
      { from: "B1.positive", to: "V1.positive" },
      { from: "V1.negative", to: "B1.negative" },
    ],
  };
  const result = insertSeriesPart(measured, "R1", "resistor", catalog, "b");
  assert.equal(result?.id, "R2");
  assert.ok(
    result?.spec.edges?.some(
      (edge) => edge.from === "V1.negative" && edge.to === "B1.negative",
    ),
  );
});

test("insertSeriesPart rejects a selected pin shared by several wires", () => {
  const parallel: DiagramSpec = {
    domain: "electrical",
    nodes: [
      { id: "B1", type: "battery" },
      { id: "R1", type: "resistor" },
      { id: "D1", type: "led" },
      { id: "D2", type: "led" },
    ],
    edges: [
      { from: "B1.positive", to: "R1.a" },
      { from: "R1.b", to: "D1.anode" },
      { from: "R1.b", to: "D2.anode" },
      { from: "D1.cathode", to: "B1.negative" },
      { from: "D2.cathode", to: "B1.negative" },
    ],
  };
  assert.equal(insertSeriesPart(parallel, "R1", "led", catalog, "b"), undefined);
  assert.notEqual(insertSeriesPart(parallel, "R1", "led", catalog, "a"), undefined);
});

test("insertParallelPart adds a matching branch across a two-pin part", () => {
  const loop: DiagramSpec = {
    domain: "electrical",
    nodes: [
      { id: "B1", type: "battery" },
      { id: "R1", type: "resistor" },
    ],
    edges: [
      { from: "B1.positive", to: "R1.a" },
      { from: "R1.b", to: "B1.negative" },
    ],
  };
  const result = insertParallelPart(loop, "R1", "led", catalog);
  assert.equal(result?.id, "D1");
  assert.deepEqual(result?.spec.edges?.slice(-2), [
    { from: "B1.positive", to: "D1.anode" },
    { from: "D1.cathode", to: "B1.negative" },
  ]);
  assert.deepEqual(
    result?.spec.nodes.map((node) => node.id),
    ["B1", "R1", "D1"],
  );
});

test("insertParallelPart wires a voltmeter across the selected part", () => {
  const loop: DiagramSpec = {
    domain: "electrical",
    nodes: [
      { id: "B1", type: "battery" },
      { id: "R1", type: "resistor" },
    ],
    edges: [
      { from: "B1.positive", to: "R1.a" },
      { from: "R1.b", to: "B1.negative" },
    ],
  };
  const result = insertParallelPart(loop, "R1", "voltmeter", catalog);
  assert.equal(result?.id, "V1");
  assert.deepEqual(result?.spec.nodes.at(-1)?.props, {
    mode: "dc",
    across: ["R1"],
  });
  assert.deepEqual(result?.spec.edges?.slice(-2), [
    { from: "B1.positive", to: "V1.positive" },
    { from: "V1.negative", to: "B1.negative" },
  ]);
});

test("insertParallelPart ignores voltmeter probes at measured pin junctions", () => {
  const measured: DiagramSpec = {
    domain: "electrical",
    nodes: [
      { id: "B1", type: "battery" },
      { id: "R1", type: "resistor" },
      { id: "V1", type: "voltmeter", props: { across: ["R1"] } },
    ],
    edges: [
      { from: "B1.positive", to: "R1.a" },
      { from: "R1.b", to: "B1.negative" },
      { from: "B1.positive", to: "V1.positive" },
      { from: "V1.negative", to: "B1.negative" },
    ],
  };
  const result = insertParallelPart(measured, "R1", "led", catalog);
  assert.equal(result?.id, "D1");
  assert.deepEqual(result?.spec.edges?.slice(-2), [
    { from: "B1.positive", to: "D1.anode" },
    { from: "D1.cathode", to: "B1.negative" },
  ]);
});

test("insertParallelPart rejects a pin shared by several wires", () => {
  const parallel: DiagramSpec = {
    domain: "electrical",
    nodes: [
      { id: "B1", type: "battery" },
      { id: "R1", type: "resistor" },
      { id: "D1", type: "led" },
      { id: "D2", type: "led" },
    ],
    edges: [
      { from: "B1.positive", to: "R1.a" },
      { from: "R1.b", to: "D1.anode" },
      { from: "R1.b", to: "D2.anode" },
      { from: "D1.cathode", to: "B1.negative" },
      { from: "D2.cathode", to: "B1.negative" },
    ],
  };
  assert.equal(insertParallelPart(parallel, "R1", "led", catalog), undefined);
  assert.notEqual(insertParallelPart(parallel, "D1", "led", catalog), undefined);
});

test("duplicateParallelPart copies the branch and its editable details", () => {
  const loop: DiagramSpec = {
    domain: "electrical",
    nodes: [
      { id: "B1", type: "battery" },
      { id: "R1", type: "resistor", label: "470 Ω", props: { resistance_ohm: 470 } },
    ],
    edges: [
      { from: "B1.positive", to: "R1.a" },
      { from: "R1.b", to: "B1.negative" },
    ],
  };
  const result = duplicateParallelPart(loop, "R1", catalog);
  assert.equal(result?.id, "R2");
  assert.deepEqual(result?.spec.nodes[2], {
    id: "R2",
    type: "resistor",
    label: "470 Ω",
    props: { resistance_ohm: 470 },
  });
  assert.deepEqual(result?.spec.edges?.slice(-2), [
    { from: "B1.positive", to: "R2.a" },
    { from: "R2.b", to: "B1.negative" },
  ]);
});

test("insertGround taps the chosen pin and removal drops only the ground", () => {
  const loop: DiagramSpec = {
    domain: "electrical",
    nodes: [
      { id: "B1", type: "battery" },
      { id: "R1", type: "resistor" },
    ],
    edges: [
      { from: "B1.positive", to: "R1.a" },
      { from: "R1.b", to: "B1.negative" },
    ],
  };
  const grounded = insertGround(loop, "B1", catalog, "negative");
  assert.equal(grounded?.id, "G1");
  assert.deepEqual(grounded?.spec.nodes.find((node) => node.id === "G1")?.props, { symbol: "earth" });
  assert.deepEqual(grounded?.spec.edges?.at(-1), { from: "B1.negative", to: "G1.gnd" });

  const removed = removePart(grounded!.spec, "G1", catalog);
  assert.deepEqual(removed, loop);
});

test("removePart reverses a series insertion", () => {
  const inserted = insertSeriesPart(spec, "B1", "resistor", catalog);
  const removed = removePart(inserted!.spec, inserted!.id, catalog);
  assert.deepEqual(removed, spec);
});

test("removePart ignores probes, restores the series wire and drops their meter", () => {
  const measured: DiagramSpec = {
    domain: "electrical",
    nodes: [
      { id: "B1", type: "battery" },
      { id: "D1", type: "led" },
      { id: "V1", type: "voltmeter", props: { across: ["D1"] } },
    ],
    edges: [
      { from: "B1.positive", to: "D1.anode" },
      { from: "D1.cathode", to: "B1.negative" },
      { from: "B1.positive", to: "V1.positive" },
      { from: "V1.negative", to: "D1.cathode" },
    ],
  };
  const removed = removePart(measured, "D1", catalog);
  assert.deepEqual(removed?.nodes.map((node) => node.id), ["B1"]);
  assert.deepEqual(removed?.edges, [{ from: "B1.positive", to: "B1.negative" }]);
  assert.ok(
    !removed?.edges?.some(
      (edge) => edge.from.startsWith("D1.") || edge.to.startsWith("D1."),
    ),
  );
});

test("removePart drops a parallel branch without shorting the other branch", () => {
  const parallel: DiagramSpec = {
    domain: "electrical",
    nodes: [
      { id: "B1", type: "battery" },
      { id: "R1", type: "resistor" },
      { id: "D1", type: "led" },
      { id: "D2", type: "led" },
    ],
    edges: [
      { from: "B1.positive", to: "R1.a" },
      { from: "R1.b", to: "D1.anode" },
      { from: "R1.b", to: "D2.anode" },
      { from: "D1.cathode", to: "B1.negative" },
      { from: "D2.cathode", to: "B1.negative" },
    ],
  };
  const removed = removePart(parallel, "D1", catalog);
  assert.deepEqual(removed?.nodes.map((node) => node.id), ["B1", "R1", "D2"]);
  assert.deepEqual(removed?.edges, [
    { from: "B1.positive", to: "R1.a" },
    { from: "R1.b", to: "D2.anode" },
    { from: "D2.cathode", to: "B1.negative" },
  ]);
});

test("insertSeriesPart rejects parts without a series connection", () => {
  assert.equal(insertSeriesPart(spec, "missing", "resistor", catalog), undefined);
  assert.equal(insertSeriesPart({ ...spec, edges: [] }, "B1", "resistor", catalog), undefined);
});

test("replacePartKind remaps pins by position and keeps shared properties", () => {
  const source: DiagramSpec = {
    domain: "electrical",
    nodes: [
      { id: "B1", type: "battery" },
      { id: "LA1", type: "lamp", props: { resistance_ohm: 12, power_w: 3 } },
    ],
    edges: [{ from: "B1.positive", to: "LA1.a" }],
  };
  const replaced = replacePartKind(source, "LA1", "resistor", catalog);
  assert.equal(replaced?.nodes[1]?.type, "resistor");
  assert.deepEqual(replaced?.nodes[1]?.props, { resistance_ohm: 12, power_w: 3 });
  assert.deepEqual(replaced?.edges, [{ from: "B1.positive", to: "LA1.a" }]);

  const polar = replacePartKind(source, "LA1", "led", catalog);
  assert.deepEqual(polar?.edges, [{ from: "B1.positive", to: "LA1.anode" }]);
  assert.equal(replacePartKind(source, "LA1", "lamp", catalog), undefined);
});

test("renameNode updates wires and voltmeter references", () => {
  const measured: DiagramSpec = {
    domain: "electrical",
    nodes: [
      { id: "B1", type: "battery" },
      { id: "R1", type: "resistor" },
      { id: "V1", type: "voltmeter", props: { across: ["R1"] } },
    ],
    edges: [
      { from: "B1.positive", to: "R1.a" },
      { from: "R1.b", to: "B1.negative" },
      { from: "B1.positive", to: "V1.positive" },
      { from: "V1.negative", to: "B1.negative" },
    ],
  };
  const renamed = renameNode(measured, "R1", "R_LOAD");
  assert.equal(renamed?.nodes[1]?.id, "R_LOAD");
  assert.deepEqual(renamed?.nodes[2]?.props, { across: ["R_LOAD"] });
  assert.deepEqual(renamed?.edges?.slice(0, 2), [
    { from: "B1.positive", to: "R_LOAD.a" },
    { from: "R_LOAD.b", to: "B1.negative" },
  ]);
});

test("renameNode rejects duplicate and malformed IDs", () => {
  assert.deepEqual(renameNode(spec, "R1", "R1"), spec);
  assert.equal(renameNode(spec, "R1", "B1"), undefined);
  assert.equal(renameNode(spec, "R1", "not valid"), undefined);
  assert.equal(renameNode(spec, "R1", ""), undefined);
  assert.equal(renameNode(spec, "missing", "R2"), undefined);
});

test("rotatePart swaps both pin connections", () => {
  const rotated = rotatePart(spec, "R1", catalog);
  assert.deepEqual(rotated?.edges, [{ from: "B1.positive", to: "R1.b" }]);
  assert.deepEqual(spec.edges, [{ from: "B1.positive", to: "R1.a" }]);
  assert.equal(rotatePart(spec, "missing", catalog), undefined);
});


test("updateSpecTitle sets or clears the document title", () => {
  const titled = updateSpecTitle(spec, "  Bench supply test  ");
  assert.equal(titled.title, "Bench supply test");
  assert.equal(updateSpecTitle(titled, " ").title, undefined);
});







test("starterSpec is a complete simple series circuit", () => {
  const starter = starterSpec();
  assert.deepEqual(
    starter.nodes.map((node) => node.id),
    ["B1", "R1"],
  );
  assert.deepEqual(starter.edges, [
    { from: "B1.positive", to: "R1.a" },
    { from: "R1.b", to: "B1.negative" },
  ]);
  assert.equal(starter.nodes[0]?.props?.voltage_v, 9);
  assert.equal(starter.nodes[1]?.props?.resistance_ohm, 1000);
});

test("starterFlowchartSpec is a complete simple flowchart", () => {
  const starter = starterFlowchartSpec();
  assert.equal(starter.domain, "flowchart");
  assert.deepEqual(
    starter.nodes.map((node) => node.type),
    ["start", "process", "end"],
  );
  assert.deepEqual(starter.edges, [
    { from: "start", to: "work" },
    { from: "work", to: "end" },
  ]);
});

test("flowchart additions use catalog types, work from empty, and never reuse a node ID", () => {
  const empty: DiagramSpec = { domain: "flowchart", nodes: [] };
  const parts = [...catalog, { domain: "flowchart", kind: "process", ports: [], properties: [] }];
  const first = addFlowchartNode(empty, "process", parts)!;
  const second = addFlowchartNode(first.spec, "process", parts)!;
  assert.deepEqual(empty.nodes, []);
  assert.deepEqual(first.spec.nodes, [{ id: "P1", type: "process" }]);
  assert.equal(second.id, "P2");
  assert.equal(second.spec.edges, undefined);
  assert.equal(addFlowchartNode(empty, "resistor", parts), undefined);
  assert.equal(addFlowchartNode(spec, "process", parts), undefined);
});

test("deleting a flowchart node removes only its transitions and rejects ambiguous IDs", () => {
  const source = starterFlowchartSpec();
  const other = { from: "start", to: "end", label: "skip" };
  source.edges!.push({ from: "work", to: "work" }, other);
  const deleted = removeFlowchartNode(source, "work")!;
  assert.deepEqual(deleted.nodes.map((n) => n.id), ["start", "end"]);
  assert.deepEqual(deleted.edges, [other]);
  assert.equal(source.edges!.length, 4);
  assert.equal(removeFlowchartNode(source, "missing"), undefined);
  assert.equal(removeFlowchartNode(spec, "R1"), undefined);
  source.nodes.push({ id: "work", type: "decision" });
  assert.equal(removeFlowchartNode(source, "work"), undefined);
});

test("a suggested flowchart type repair preserves transitions without adding electrical defaults", () => {
  const source = starterFlowchartSpec();
  source.nodes[1]!.type = "proces";
  const parts = [...catalog, { domain: "flowchart", kind: "process", ports: [], properties: [] }];
  assert.deepEqual(replacePartKind(source, "work", "process", parts), starterFlowchartSpec());
  assert.equal(replacePartKind(source, "work", "battery", parts), undefined);
  assert.equal(source.nodes[1]?.type, "proces");
});

test("updateNodeKind changes flowchart node types without touching edges", () => {
  const starter = starterFlowchartSpec();
  const updated = updateNodeKind(starter, "work", "decision");
  assert.equal(updated.nodes[1]?.type, "decision");
  assert.deepEqual(updated.edges, starter.edges);
  assert.equal(starter.nodes[1]?.type, "process");
});

test("quickFixForIssue offers meter and unknown-component repairs", () => {
  const meter: DiagramSpec = {
    domain: "electrical",
    nodes: [{ id: "V1", type: "voltmeter" }],
  };
  const reading = { code: "incorrect_reading", path: "/nodes/0/props/reading_v", message: "", hint: "" };
  assert.deepEqual(
    quickFixForIssue(reading, meter),
    { action: "nominal-reading", nodeId: "V1", label: "Use nominal reading" },
  );
  meter.nodes[0]!.props = { mode: "ac" };
  assert.equal(quickFixForIssue(reading, meter), undefined);

  const unknown: DiagramSpec = {
    domain: "electrical",
    nodes: [{ id: "R1", type: "resistence" }],
  };
  assert.deepEqual(
    quickFixForIssue(
      {
        code: "unknown_component",
        path: "/nodes/0/type",
        message: "",
        hint: "Did you mean 'resistor'? Otherwise choose one of many parts.",
      },
      unknown,
    ),
    { action: "replace-kind", nodeId: "R1", kind: "resistor", label: "Use resistor" },
  );
});

test("replacePartKind can repair an unknown component with useful defaults", () => {
  const source: DiagramSpec = {
    domain: "electrical",
    nodes: [{ id: "R1", type: "resistence" }],
    edges: [{ from: "R1.a", to: "R1.b" }],
  };
  const replaced = replacePartKind(source, "R1", "resistor", catalog);
  assert.equal(replaced?.nodes[0]?.type, "resistor");
  assert.deepEqual(replaced?.nodes[0]?.props, { resistance_ohm: 1000, power_w: 0.25 });
  assert.deepEqual(replaced?.edges, [{ from: "R1.a", to: "R1.b" }]);
});







test("specDropPath chooses the first dropped JSON file", () => {
  assert.equal(specDropPath(["notes.txt", "Circuit.JSON", "other.json"]), "Circuit.JSON");
  assert.equal(specDropPath(["notes.txt"]), undefined);
});

test("documentNeedsReplacementGuard protects only unsaved work", () => {
  const template = '{"domain":"electrical","nodes":[]}';
  assert.equal(documentNeedsReplacementGuard(template, undefined, [template]), false);
  assert.equal(documentNeedsReplacementGuard(`${template}\n`, undefined, [template]), true);
  assert.equal(documentNeedsReplacementGuard("edited", undefined, [template]), true);
  assert.equal(documentNeedsReplacementGuard("saved", "saved", []), false);
  assert.equal(documentNeedsReplacementGuard("edited", "saved", []), true);
  assert.equal(documentNeedsReplacementGuard("  \n", undefined, []), false);
});

test("circuitSummaryText describes the solved circuit in plain text", () => {
  const loaded: DiagramSpec = {
    domain: "electrical",
    title: "Loaded battery",
    nodes: [
      { id: "B1", type: "battery", props: { voltage_v: 9, internal_resistance_ohm: 50 } },
      { id: "R1", type: "resistor", props: { resistance_ohm: 450, power_w: 0.25 } },
    ],
    edges: [
      { from: "B1.positive", to: "R1.a" },
      { from: "R1.b", to: "B1.negative" },
    ],
  };
  const summary = circuitSummaryText(
    loaded,
    {
      status: "complete",
      parts: [
        { id: "B1", voltageV: 8.1, currentA: -0.018 },
        { id: "R1", voltageV: 8.1, currentA: 0.018 },
      ],
      wireVoltages: [8.1, 0],
      loadResistanceOhm: 450,
      suppliedPowerW: 0.162,
      absorbedPowerW: 0.162,
    },
    catalog,
  );
  assert.equal(
    summary,
    [
      "Loaded battery",
      "Circuit: equivalent load 450 Ω; supplied 162 mW; absorbed 162 mW",
      "Ohm's law: 8.1 V / 450 Ω = 18 mA",
      "Components:",
      "- B1 battery: ideal source 9 V; terminal 8.1 V; supplies 18 mA; power 146 mW; pins positive 8.1 V, negative 0 V",
      "- R1 resistor: voltage 8.1 V; current 18 mA; power 146 mW; rating use 58% of 250 mW; pins a 8.1 V, b 0 V",
      "Wire potentials:",
      "- B1.positive ↔ R1.a: 8.1 V",
      "- R1.b ↔ B1.negative: 0 V",
    ].join("\n"),
  );
});

test("outwardTextPlacement places pin labels outside a part", () => {
  assert.deepEqual(outwardTextPlacement([0, 5], [0, 0], [20, 10]), { x: -5, y: 8, anchor: "end" });
  assert.deepEqual(outwardTextPlacement([20, 5], [0, 0], [20, 10]), { x: 25, y: 8, anchor: "start" });
  assert.deepEqual(outwardTextPlacement([10, 0], [0, 0], [20, 20]), { x: 6, y: 2, anchor: "end" });
  assert.deepEqual(outwardTextPlacement([10, 20], [0, 0], [20, 20]), { x: 6, y: 22, anchor: "end" });
});

test("pinPotentials looks up the first wire touching each pin", () => {
  const divider = {
    ...spec,
    edges: [
      { from: "B1.positive", to: "R1.a" },
      { from: "R1.b", to: "B1.negative" },
    ],
  };
  assert.deepEqual(pinPotentials(divider, "R1", ["a", "b"], [9, 0]), [
    { port: "a", voltage: 9 },
    { port: "b", voltage: 0 },
  ]);
  assert.deepEqual(pinPotentials(divider, "R2", ["a"], [9, 0]), [{ port: "a", voltage: undefined }]);
});

test("powerRatingText summarizes resistor rating use", () => {
  assert.equal(powerRatingText(0.081, 0.25), "32% of 250 mW");
  assert.equal(powerRatingText(0.018, 0.25), "7.2% of 250 mW");
  assert.equal(powerRatingText(0.3, 0.25), "120% of 250 mW");
  assert.equal(powerRatingText(0.1, 0), undefined);
});

test("ohmLawText summarizes the circuit calculation", () => {
  assert.equal(ohmLawText(9, 2000, 0.0045), "9 V / 2 kΩ = 4.5 mA");
  assert.equal(ohmLawText(0, 2000, 0), undefined);
});

test("wirePotentialText explains known and unavailable potentials", () => {
  assert.equal(wirePotentialText(0.003), "Nominal wire potential 3 mV");
  assert.equal(wirePotentialText(null), "Nominal wire potential unavailable");
});

test("adjacentWireIndex cycles through wires in order", () => {
  assert.equal(adjacentWireIndex(3, undefined, 1), 0);
  assert.equal(adjacentWireIndex(3, undefined, -1), 2);
  assert.equal(adjacentWireIndex(3, 2, 1), 0);
  assert.equal(adjacentWireIndex(3, 0, -1), 2);
  assert.equal(adjacentWireIndex(0, undefined, 1), undefined);
});

test("adjacentNodeId cycles through the component order", () => {
  assert.equal(adjacentNodeId(["B1", "R1", "R2"], undefined, 1), "B1");
  assert.equal(adjacentNodeId(["B1", "R1", "R2"], undefined, -1), "R2");
  assert.equal(adjacentNodeId(["B1", "R1", "R2"], "R2", 1), "B1");
  assert.equal(adjacentNodeId(["B1", "R1", "R2"], "B1", -1), "R2");
  assert.equal(adjacentNodeId([], undefined, 1), undefined);
});

test("steadyStateExplanation describes reactive components in DC steady state", () => {
  assert.match(steadyStateExplanation("capacitor") ?? "", /open circuit/);
  assert.match(steadyStateExplanation("inductor") ?? "", /short circuit/);
  assert.equal(steadyStateExplanation("resistor"), undefined);
});

test("measurementText scales electrical units", () => {
  assert.equal(measurementText(3, "V"), "3 V");
  assert.equal(measurementText(0.003, "A"), "3 mA");
  assert.equal(measurementText(0.0000022, "A"), "2.2 µA");
  assert.equal(measurementText(0.17234, "W"), "172 mW");
  assert.equal(measurementText(2000, "Ω"), "2 kΩ");
  assert.equal(measurementText(1_200_000, "Ω"), "1.2 MΩ");
  assert.equal(measurementText(-9, "V"), "-9 V");
});

test("measurementText scales nano and pico unit boundaries", () => {
  assert.equal(measurementText(0.001, "F"), "1 mF");
  assert.equal(measurementText(0.000001, "F"), "1 µF");
  assert.equal(measurementText(0.000000001, "F"), "1 nF");
  assert.equal(measurementText(0.000000000001, "F"), "1 pF");
  assert.equal(measurementText(470e-12, "F"), "470 pF");
  assert.equal(measurementText(4.7e-10, "F"), "470 pF");
  assert.equal(measurementText(2.2e-9, "H"), "2.2 nH");
});

test("propertyDisplayName uses words and electrical units", () => {
  assert.equal(propertyDisplayName("resistance_ohm"), "Resistance (Ω)");
  assert.equal(propertyDisplayName("rated_voltage_v"), "Rated Voltage (V)");
  assert.equal(propertyDisplayName("reading_a"), "Reading (A)");
  assert.equal(propertyDisplayName("capacity_ah"), "Capacity (Ah)");
  assert.equal(propertyDisplayName("tolerance"), "Tolerance");
});

test("nextNodeId chooses the first free conventional designator", () => {
  assert.equal(nextNodeId(spec, "resistor"), "R2");
  assert.equal(nextNodeId(spec, "capacitor"), "C1");
});

test("updateNodeDetails edits label and properties without changing the input", () => {
  const updated = updateNodeDetails(spec, "R1", " 470 Ω ", { resistance_ohm: 470 });
  const node = updated.nodes.find((item) => item.id === "R1");
  assert.equal(node?.label, "470 Ω");
  assert.deepEqual(node?.props, { resistance_ohm: 470 });
  assert.equal(spec.nodes[1].label, undefined);
});

test("property input parsing handles numbers, choices, arrays and deletion", () => {
  assert.deepEqual(parsePropertyInput("470", "nonnegative"), { ok: true, value: 470 });
  assert.deepEqual(parsePropertyInput("10k", "nonnegative"), { ok: true, value: 10000 });
  assert.deepEqual(parsePropertyInput("2.2 M", "nonnegative"), { ok: true, value: 2200000 });
  assert.deepEqual(parsePropertyInput("20m", "positive"), { ok: true, value: 0.02 });
  const micro = parsePropertyInput("10u", "positive");
  assert.ok(micro.ok && Math.abs(Number(micro.value) - 0.00001) < 1e-12);
  const microSign = parsePropertyInput("4.7µ", "positive");
  assert.ok(microSign.ok && Math.abs(Number(microSign.value) - 0.0000047) < 1e-12);
  assert.deepEqual(parsePropertyInput("red", "choice"), { ok: true, value: "red" });
  assert.deepEqual(parsePropertyInput("R1, R2", "across"), { ok: true, value: ["R1", "R2"] });
  assert.deepEqual(parsePropertyInput("", "positive"), { ok: true, value: undefined });
  assert.deepEqual(parsePropertyInput("abc", "positive"), { ok: false });
  assert.equal(propertyInputValue(["R1", "R2"]), "R1, R2");
  assert.equal(propertyInputValue(9), "9");
});

test("transitions can be created, redirected, labelled and removed by index", () => {
  const empty = starterFlowchartSpec();
  delete empty.edges;
  const loop = setTransition(empty, "work", "work", "repeat")!;
  assert.equal(empty.edges, undefined);
  assert.deepEqual(loop.edges, [{ from: "work", to: "work", label: "repeat" }]);
  const parallel = setTransition(loop, "work", "work", "again")!;
  const changed = setTransition(parallel, "start", "end", "   ", 0)!;
  assert.deepEqual(changed.edges, [
    { from: "start", to: "end" },
    { from: "work", to: "work", label: "again" },
  ]);
  assert.deepEqual(removeTransition(parallel, 1), loop);
  assert.deepEqual(removeTransition(loop, 0)?.edges, []);
  assert.equal(parallel.edges?.length, 2);
});

test("transition edits reject stale indices, ambiguous endpoints and other domains", () => {
  const flow = starterFlowchartSpec();
  for (const index of [-1, 1.5, 2, NaN]) {
    assert.equal(setTransition(flow, "start", "work", "", index), undefined);
    assert.equal(removeTransition(flow, index), undefined);
  }
  assert.equal(setTransition(spec, "B1", "R1", ""), undefined);
  assert.equal(removeTransition(spec, 0), undefined);
  assert.equal(setTransition(flow, "work", "missing", ""), undefined);
  flow.nodes.push({ id: "work", type: "decision" });
  assert.equal(setTransition(flow, "work", "end", ""), undefined);
});
