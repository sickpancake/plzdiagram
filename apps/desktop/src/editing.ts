import type { CatalogPart, Issue, OperatingPointValues } from "./backend";
import type { DiagramSpec } from "./generated/spec";

const PREFIXES: Record<string, string> = {
  ammeter: "A",
  battery: "B",
  capacitor: "C",
  diode: "D",
  ground: "G",
  inductor: "L",
  lamp: "LA",
  led: "D",
  resistor: "R",
  switch: "SW",
  voltmeter: "V",
};

function copySpec(spec: DiagramSpec): DiagramSpec {
  return JSON.parse(JSON.stringify(spec)) as DiagramSpec;
}


const PROPERTY_UNITS: Array<[string, string]> = [
  ["_ah", "Ah"],
  ["_ohm", "Ω"],
  ["_v", "V"],
  ["_a", "A"],
  ["_w", "W"],
  ["_f", "F"],
  ["_h", "H"],
];

function titleWords(value: string): string {
  return value
    .split("_")
    .filter(Boolean)
    .map((word) => `${word[0]!.toUpperCase()}${word.slice(1)}`)
    .join(" ");
}

export function propertyDisplayName(name: string): string {
  for (const [suffix, unit] of PROPERTY_UNITS) {
    if (name.endsWith(suffix)) {
      return `${titleWords(name.slice(0, -suffix.length))} (${unit})`;
    }
  }
  return titleWords(name);
}



export function specDropPath(paths: readonly string[]): string | undefined {
  return paths.find((path) => path.toLowerCase().endsWith(".json"));
}

export function documentNeedsReplacementGuard(
  source: string,
  savedSource: string | undefined,
  templateSources: readonly string[],
): boolean {
  if (savedSource !== undefined) return source !== savedSource;
  return source.trim().length > 0 && !templateSources.includes(source);
}

export function circuitSummaryText(
  spec: DiagramSpec,
  point: OperatingPointValues,
  catalog: CatalogPart[],
): string {
  const lines = [spec.title?.trim() || "Untitled circuit"];
  if (point.status !== "complete") {
    lines.push(`Nominal ideal linear DC analysis: ${point.status}`);
    return lines.join("\n");
  }

  const circuit: string[] = [];
  if (point.loadResistanceOhm !== undefined) {
    circuit.push(`equivalent load ${measurementText(point.loadResistanceOhm, "Ω")}`);
  }
  if (point.suppliedPowerW !== undefined) circuit.push(`supplied ${measurementText(point.suppliedPowerW, "W")}`);
  if (point.absorbedPowerW !== undefined) circuit.push(`absorbed ${measurementText(point.absorbedPowerW, "W")}`);
  if (circuit.length) lines.push(`Circuit: ${circuit.join("; ")}`);

  const batteryValues = point.parts.find(
    (part) => spec.nodes.find((node) => node.id === part.id)?.type === "battery",
  );
  const calculation = ohmLawText(
    batteryValues?.voltageV === undefined ? undefined : Math.abs(batteryValues.voltageV),
    point.loadResistanceOhm,
    batteryValues?.currentA === undefined ? undefined : Math.abs(batteryValues.currentA),
  );
  if (calculation) lines.push(`Ohm's law: ${calculation}`);

  lines.push("Components:");
  for (const values of point.parts) {
    const node = spec.nodes.find((item) => item.id === values.id);
    if (!node) continue;
    const props = (node.props ?? {}) as Record<string, unknown>;
    const details: string[] = [];
    if (node.type === "battery" && Number(props.internal_resistance_ohm ?? 0) > 0) {
      const source = Number(props.voltage_v);
      if (Number.isFinite(source)) details.push(`ideal source ${measurementText(source, "V")}`);
    }
    if (values.voltageV !== undefined) {
      const label = node.type === "battery" ? "terminal" : "voltage";
      details.push(`${label} ${measurementText(values.voltageV, "V")}`);
    }
    if (values.currentA !== undefined) {
      const current = node.type === "battery" ? Math.abs(values.currentA) : values.currentA;
      details.push(`${node.type === "battery" ? "supplies" : "current"} ${measurementText(current, "A")}`);
    }
    if (values.voltageV !== undefined && values.currentA !== undefined) {
      details.push(`power ${measurementText(Math.abs(values.voltageV * values.currentA), "W")}`);
    }
    if (node.type === "resistor" && values.voltageV !== undefined && values.currentA !== undefined) {
      const rating = powerRatingText(
        Math.abs(values.voltageV * values.currentA),
        Number.isFinite(Number(props.power_w)) ? Number(props.power_w) : undefined,
      );
      if (rating) details.push(`rating use ${rating}`);
    }
    const ports = catalog.find((part) => part.kind === node.type)?.ports ?? [];
    const pins = pinPotentials(spec, node.id, ports, point.wireVoltages)
      .map((pin) => (typeof pin.voltage === "number" ? `${pin.port} ${measurementText(pin.voltage, "V")}` : ""))
      .filter(Boolean)
      .join(", ");
    if (pins) details.push(`pins ${pins}`);
    if (details.length) lines.push(`- ${node.id} ${node.type}: ${details.join("; ")}`);
  }

  const wires = (spec.edges ?? [])
    .map((edge, index) => {
      const voltage = point.wireVoltages[index];
      return typeof voltage === "number" ? `- ${edge.from} ↔ ${edge.to}: ${measurementText(voltage, "V")}` : "";
    })
    .filter(Boolean);
  if (wires.length) lines.push("Wire potentials:", ...wires);
  return lines.join("\n");
}

export function outwardTextPlacement(
  point: [number, number],
  min: [number, number],
  max: [number, number],
): { x: number; y: number; anchor: "start" | "middle" | "end" } {
  const centerX = (min[0] + max[0]) / 2;
  const centerY = (min[1] + max[1]) / 2;
  const across = point[0] - centerX;
  const down = point[1] - centerY;
  if (Math.abs(across) > Math.abs(down)) {
    const side = across >= 0 ? 1 : -1;
    return { x: point[0] + side * 5, y: point[1] + 3, anchor: side > 0 ? "start" : "end" };
  }
  return { x: point[0] - 4, y: point[1] + 2, anchor: "end" };
}

export interface PinPotential {
  port: string;
  voltage: number | null | undefined;
}

export function pinPotentials(
  spec: DiagramSpec,
  nodeId: string,
  ports: string[],
  wireVoltages: (number | null)[] | undefined,
): PinPotential[] {
  return ports.map((port) => {
    const endpoint = `${nodeId}.${port}`;
    const index = (spec.edges ?? []).findIndex((edge) => edge.from === endpoint || edge.to === endpoint);
    return {
      port,
      voltage: index >= 0 ? wireVoltages?.[index] : undefined,
    };
  });
}

export function powerRatingText(powerW: number | undefined, ratingW: number | undefined): string | undefined {
  if (powerW === undefined || ratingW === undefined || powerW < 0 || ratingW <= 0) return undefined;
  const percent = (powerW / ratingW) * 100;
  const rounded = percent < 10 ? percent.toFixed(1) : String(Math.round(percent));
  return `${rounded.replace(/\.0$/, "")}% of ${measurementText(ratingW, "W")}`;
}

export function ohmLawText(
  voltageV: number | undefined,
  resistanceOhm: number | undefined,
  currentA: number | undefined,
): string | undefined {
  if (
    voltageV === undefined ||
    resistanceOhm === undefined ||
    currentA === undefined ||
    voltageV <= 0 ||
    resistanceOhm <= 0 ||
    currentA < 0
  ) {
    return undefined;
  }
  return `${measurementText(voltageV, "V")} / ${measurementText(resistanceOhm, "Ω")} = ${measurementText(currentA, "A")}`;
}

export function wirePotentialText(voltage: number | null | undefined): string {
  if (voltage === null || voltage === undefined) return "Nominal wire potential unavailable";
  return `Nominal wire potential ${measurementText(voltage, "V")}`;
}


export function adjacentWireIndex(
  edgeCount: number,
  current: number | undefined,
  direction: 1 | -1,
): number | undefined {
  if (edgeCount <= 0) return undefined;
  if (current === undefined || current < 0 || current >= edgeCount) {
    return direction === 1 ? 0 : edgeCount - 1;
  }
  return (current + direction + edgeCount) % edgeCount;
}

export function adjacentNodeId(ids: string[], current: string | undefined, direction: number): string | undefined {
  if (ids.length === 0 || direction === 0) return undefined;
  const index = current === undefined ? -1 : ids.indexOf(current);
  if (index === -1) return direction > 0 ? ids[0] : ids[ids.length - 1];
  return ids[(index + direction + ids.length) % ids.length];
}

export function steadyStateExplanation(type: string): string | undefined {
  if (type === "capacitor") {
    return "An ideal capacitor is an open circuit in DC steady state; these are final values, not the charging transient.";
  }
  if (type === "inductor") {
    return "An ideal inductor is a short circuit in DC steady state; these are final values, not the starting transient.";
  }
  return undefined;
}

export function measurementText(value: number, unit: string): string {
  const magnitude = Math.abs(value);
  if (magnitude > 0 && magnitude < 1e-12) return `${value.toExponential()} ${unit}`;
  const [scaled, prefix] =
    magnitude >= 1e6
      ? [value / 1e6, "M"]
      : magnitude >= 1e3
        ? [value / 1e3, "k"]
        : magnitude >= 1
          ? [value, ""]
          : magnitude >= 1e-3
            ? [value / 1e-3, "m"]
            : magnitude >= 1e-6
              ? [value / 1e-6, "µ"]
              : magnitude >= 1e-9
                ? [value / 1e-9, "n"]
                : magnitude > 0
                  ? [value / 1e-12, "p"]
                  : [value, ""];
  const digits = Math.abs(scaled) >= 100 ? 0 : Math.abs(scaled) >= 10 ? 1 : 2;
  const text = scaled
    .toFixed(digits)
    .replace(/\.0+$|(\.\d*?)0+$/, "$1");
  return `${text} ${prefix}${unit}`;
}

export function nextNodeId(spec: DiagramSpec, kind: string): string {
  const prefix = PREFIXES[kind] ?? kind.slice(0, 1).toUpperCase();
  const used = new Set(spec.nodes.map((node) => node.id));
  let index = 1;
  while (used.has(`${prefix}${index}`)) index += 1;
  return `${prefix}${index}`;
}

// Voltmeter probes tap a net without changing series/parallel connectivity.
function isVoltmeterEndpoint(source: DiagramSpec, endpoint: string): boolean {
  const node = source.nodes.find((item) => item.id === endpoint.split(".")[0]);
  return node?.type === "voltmeter";
}

function structuralWireMatches(
  source: DiagramSpec,
  edges: NonNullable<DiagramSpec["edges"]>,
  endpoint: string,
) {
  return edges
    .map((edge, index) => ({ edge, index }))
    .filter(({ edge }) => edge.from === endpoint || edge.to === endpoint)
    .filter(({ edge }) => {
      const other = edge.from === endpoint ? edge.to : edge.from;
      return !isVoltmeterEndpoint(source, other);
    });
}


const INSERTION_PROPS: Record<string, Record<string, unknown>> = {
  battery: { voltage_v: 9 },
  resistor: { resistance_ohm: 1000, power_w: 0.25 },
  capacitor: { capacitance_f: 0.00001, rated_voltage_v: 16 },
  inductor: { inductance_h: 0.01, resistance_ohm: 0 },
  switch: { state: "closed" },
  lamp: { voltage_v: 6, power_w: 3, resistance_ohm: 12 },
  led: { color: "red", forward_voltage_v: 2, current_a: 0.02 },
  diode: { forward_voltage_v: 0.7, rated_current_a: 1 },
  ammeter: { mode: "dc" },
  voltmeter: { mode: "dc" },
  ground: { symbol: "earth" },
};

function insertionProps(kind: string): Record<string, unknown> {
  return { ...(INSERTION_PROPS[kind] ?? {}) };
}



export function starterSpec(): DiagramSpec {
  return {
    domain: "electrical",
    title: "Simple series circuit",
    nodes: [
      { id: "B1", type: "battery", props: { voltage_v: 9 } },
      { id: "R1", type: "resistor", props: { resistance_ohm: 1000, power_w: 0.25 } },
    ],
    edges: [
      { from: "B1.positive", to: "R1.a" },
      { from: "R1.b", to: "B1.negative" },
    ],
  };
}

export function starterFlowchartSpec(): DiagramSpec {
  return {
    domain: "flowchart",
    title: "Simple flowchart",
    nodes: [
      { id: "start", type: "start", label: "Start" },
      { id: "work", type: "process", label: "Do work" },
      { id: "end", type: "end", label: "End" },
    ],
    edges: [
      { from: "start", to: "work" },
      { from: "work", to: "end" },
    ],
  };
}

export function addFlowchartNode(source: DiagramSpec, kind: string, catalog: CatalogPart[]) {
  if (source.domain !== "flowchart" ||
      !catalog.some((part) => part.domain === "flowchart" && part.kind === kind)) {
    return undefined;
  }
  const spec = copySpec(source);
  const id = nextNodeId(spec, kind);
  spec.nodes.push({ id, type: kind });
  return { spec, id };
}

export function removeFlowchartNode(source: DiagramSpec, id: string): DiagramSpec | undefined {
  if (source.domain !== "flowchart" || source.nodes.filter((node) => node.id === id).length !== 1) {
    return undefined;
  }
  const spec = copySpec(source);
  spec.nodes = spec.nodes.filter((node) => node.id !== id);
  if (spec.edges) spec.edges = spec.edges.filter((edge) => edge.from !== id && edge.to !== id);
  return spec;
}

export function setTransition(
  source: DiagramSpec,
  from: string,
  to: string,
  label: string,
  index?: number,
): DiagramSpec | undefined {
  if (source.domain !== "flowchart" || (index !== undefined && !source.edges?.[index])) return undefined;
  if ([from, to].some((id) => source.nodes.filter((node) => node.id === id).length !== 1)) return undefined;
  const spec = copySpec(source);
  const edges = (spec.edges ??= []);
  edges[index ?? edges.length] = label.trim() ? { from, to, label } : { from, to };
  return spec;
}

export function removeTransition(source: DiagramSpec, index: number): DiagramSpec | undefined {
  if (source.domain !== "flowchart" || !source.edges?.[index]) return undefined;
  const spec = copySpec(source);
  spec.edges!.splice(index, 1);
  return spec;
}

export type IssueQuickFix =
  | { action: "nominal-reading"; nodeId: string; label: string }
  | { action: "replace-kind"; nodeId: string; kind: string; label: string };

export function quickFixForIssue(issue: Issue, spec: DiagramSpec | undefined): IssueQuickFix | undefined {
  const index = issue.path.match(/^\/nodes\/(\d+)/)?.[1];
  const node = index === undefined ? undefined : spec?.nodes[Number(index)];
  if (!node) return undefined;
  if (
    issue.code === "incorrect_reading" &&
    node.props?.mode !== "ac" &&
    (node.type === "ammeter" || node.type === "voltmeter")
  ) {
    return { action: "nominal-reading", nodeId: node.id, label: "Use nominal reading" };
  }
  if (issue.code === "unknown_component") {
    const kind = issue.hint.match(/Did you mean '([^']+)'/)?.[1];
    if (kind) return { action: "replace-kind", nodeId: node.id, kind, label: `Use ${kind}` };
  }
  return undefined;
}

export function insertSeriesPart(
  source: DiagramSpec,
  selectedId: string,
  newKind: string,
  catalog: CatalogPart[],
  preferredPort?: string,
): { spec: DiagramSpec; id: string } | undefined {
  const selected = source.nodes.find((node) => node.id === selectedId);
  const selectedPart = catalog.find((part) => part.kind === selected?.type);
  const addedPart = catalog.find((part) => part.kind === newKind);
  if (!selected || selectedPart?.ports.length !== 2 || addedPart?.ports.length !== 2) {
    return undefined;
  }

  const edges = source.edges ?? [];
  let edgeIndex = -1;
  if (preferredPort) {
    const endpoint = `${selectedId}.${preferredPort}`;
    const matches = structuralWireMatches(source, edges, endpoint);
    if (matches.length !== 1) return undefined;
    edgeIndex = matches[0]!.index;
  } else {
    edgeIndex = edges.findIndex((edge) =>
      selectedPart.ports.some((port) => {
        const endpoint = `${selectedId}.${port}`;
        if (edge.from !== endpoint && edge.to !== endpoint) return false;
        const other = edge.from === endpoint ? edge.to : edge.from;
        return !isVoltmeterEndpoint(source, other);
      }),
    );
  }
  if (edgeIndex < 0) return undefined;

  const spec = copySpec(source);
  const editEdges = spec.edges ?? [];
  const edge = editEdges[edgeIndex];
  if (!edge) return undefined;
  const selectedPort = selectedPart.ports.find(
    (port) =>
      edge.from === `${selectedId}.${port}` || edge.to === `${selectedId}.${port}`,
  );
  if (!selectedPort) return undefined;

  const id = nextNodeId(spec, newKind);
  const selectedEndpoint = `${selectedId}.${selectedPort}`;
  const otherEndpoint = edge.from === selectedEndpoint ? edge.to : edge.from;
  const nodeIndex = spec.nodes.findIndex((node) => node.id === selectedId);
  spec.nodes.splice(nodeIndex + 1, 0, {
    id,
    type: newKind,
    props: insertionProps(newKind),
  });
  const selectedIsUpstream =
    (selectedPort === selectedPart.ports[0]) === (selected.type === "battery");
  const upstream = selectedIsUpstream ? selectedEndpoint : otherEndpoint;
  const downstream = selectedIsUpstream ? otherEndpoint : selectedEndpoint;
  const inputPort = addedPart.kind === "battery" ? addedPart.ports[1] : addedPart.ports[0];
  const outputPort = addedPart.kind === "battery" ? addedPart.ports[0] : addedPart.ports[1];
  const firstWire = { from: upstream, to: `${id}.${inputPort}` };
  const secondWire = { from: `${id}.${outputPort}`, to: downstream };
  editEdges.splice(edgeIndex, 1, firstWire, secondWire);
  spec.edges = editEdges;
  return { spec, id };
}

export function insertParallelPart(
  source: DiagramSpec,
  selectedId: string,
  newKind: string,
  catalog: CatalogPart[],
): { spec: DiagramSpec; id: string } | undefined {
  const selected = source.nodes.find((node) => node.id === selectedId);
  const selectedPart = catalog.find((part) => part.kind === selected?.type);
  const addedPart = catalog.find((part) => part.kind === newKind);
  if (!selected || selectedPart?.ports.length !== 2 || addedPart?.ports.length !== 2) {
    return undefined;
  }

  const edges = source.edges ?? [];
  const sides = selectedPart.ports.map((port) => {
    const endpoint = `${selectedId}.${port}`;
    const matches = structuralWireMatches(source, edges, endpoint);
    if (matches.length !== 1) return undefined;
    const edge = matches[0]!.edge;
    return edge.from === endpoint ? edge.to : edge.from;
  });
  const [firstSide, secondSide] = sides;
  if (!firstSide || !secondSide || firstSide === secondSide) return undefined;

  const spec = copySpec(source);
  const id = nextNodeId(spec, newKind);
  const nodeIndex = spec.nodes.findIndex((node) => node.id === selectedId);
  const addedNode: DiagramSpec["nodes"][number] = {
    id,
    type: newKind,
    props: insertionProps(newKind),
  };
  if (newKind === "voltmeter") addedNode.props = { ...addedNode.props, across: [selectedId] };
  spec.nodes.splice(nodeIndex + 1, 0, addedNode);
  const editEdges = spec.edges ?? [];
  editEdges.push(
    { from: firstSide, to: `${id}.${addedPart.ports[0]}` },
    { from: `${id}.${addedPart.ports[1]}`, to: secondSide },
  );
  spec.edges = editEdges;
  return { spec, id };
}

export function insertGround(
  source: DiagramSpec,
  selectedId: string,
  catalog: CatalogPart[],
  preferredPort?: string,
): { spec: DiagramSpec; id: string } | undefined {
  const selected = source.nodes.find((node) => node.id === selectedId);
  const selectedPart = catalog.find((part) => part.kind === selected?.type);
  const groundPart = catalog.find((part) => part.kind === "ground");
  const port = preferredPort ?? selectedPart?.ports[0];
  if (!selected || !selectedPart || !port || !selectedPart.ports.includes(port)) {
    return undefined;
  }
  const groundPort = groundPart?.ports[0];
  if (groundPart?.ports.length !== 1 || !groundPort) return undefined;

  const spec = copySpec(source);
  const id = nextNodeId(spec, "ground");
  const nodeIndex = spec.nodes.findIndex((node) => node.id === selectedId);
  spec.nodes.splice(nodeIndex + 1, 0, { id, type: "ground", props: insertionProps("ground") });
  const editEdges = spec.edges ?? [];
  editEdges.push({ from: `${selectedId}.${port}`, to: `${id}.${groundPort}` });
  spec.edges = editEdges;
  return { spec, id };
}

export function removePart(
  source: DiagramSpec,
  id: string,
  catalog: CatalogPart[],
): DiagramSpec | undefined {
  const node = source.nodes.find((item) => item.id === id);
  const part = catalog.find((item) => item.kind === node?.type);
  if (!node || !(part?.ports.length === 1 || part?.ports.length === 2)) return undefined;

  const edges = source.edges ?? [];
  const incident = edges
    .map((edge, index) => {
      const port = part.ports.find(
        (name) => edge.from === `${id}.${name}` || edge.to === `${id}.${name}`,
      );
      return { edge, index, port };
    })
    .filter((item) => item.port);
  const structural = incident.filter(({ edge, port }) => {
    const endpoint = `${id}.${port}`;
    const other = edge.from === endpoint ? edge.to : edge.from;
    return !isVoltmeterEndpoint(source, other);
  });
  if (
    structural.length !== part.ports.length ||
    new Set(structural.map((item) => item.port)).size !== part.ports.length
  ) {
    return undefined;
  }

  const probeMeterIds = new Set(
    incident
      .flatMap(({ edge }) => [edge.from, edge.to])
      .map((endpoint) => endpoint.split(".")[0])
      .filter(
        (nodeId) =>
          nodeId !== id && source.nodes.find((item) => item.id === nodeId)?.type === "voltmeter",
      ),
  );
  const otherEndpoints = structural.map(({ edge, port }) => {
    const endpoint = `${id}.${port}`;
    return edge.from === endpoint ? edge.to : edge.from;
  });
  if (otherEndpoints.some((endpoint) => endpoint.startsWith(`${id}.`))) return undefined;

  const spec = copySpec(source);
  spec.nodes = spec.nodes.filter((item) => item.id !== id);
  const editEdges = spec.edges ?? [];
  for (const index of incident.map((item) => item.index).sort((a, b) => b - a)) {
    editEdges.splice(index, 1);
  }

  const meterIds = new Set(
    spec.nodes
      .filter((item) => item.type === "voltmeter")
      .filter((item) => {
        const across = (item.props as Record<string, unknown> | undefined)?.across;
        const referencesPart = Array.isArray(across) && across.includes(id);
        return referencesPart || probeMeterIds.has(item.id);
      })
      .map((item) => item.id),
  );
  if (meterIds.size) {
    spec.nodes = spec.nodes.filter((item) => !meterIds.has(item.id));
    const keptEdges = editEdges.filter((edge) => {
      const fromNode = edge.from.split(".")[0]!;
      const toNode = edge.to.split(".")[0]!;
      return !meterIds.has(fromNode) && !meterIds.has(toNode);
    });
    editEdges.splice(0, editEdges.length, ...keptEdges);
  }

  if (otherEndpoints.length === 2) {
    const hasWire = (endpoint: string) =>
      editEdges.some((edge) => {
        if (edge.from !== endpoint && edge.to !== endpoint) return false;
        const other = edge.from === endpoint ? edge.to : edge.from;
        return !isVoltmeterEndpoint(spec, other);
      });
    if (!hasWire(otherEndpoints[0]!) && !hasWire(otherEndpoints[1]!)) {
      editEdges.push({ from: otherEndpoints[0]!, to: otherEndpoints[1]! });
    }
  }
  spec.edges = editEdges;
  return spec;
}

export function duplicateParallelPart(
  source: DiagramSpec,
  selectedId: string,
  catalog: CatalogPart[],
): { spec: DiagramSpec; id: string } | undefined {
  const selected = source.nodes.find((node) => node.id === selectedId);
  if (!selected) return undefined;
  const inserted = insertParallelPart(source, selectedId, selected.type, catalog);
  if (!inserted) return undefined;
  const spec = updateNodeDetails(
    inserted.spec,
    inserted.id,
    selected.label ?? undefined,
    { ...((selected.props ?? {}) as Record<string, unknown>) },
  );
  return { spec, id: inserted.id };
}

export function rotatePart(
  source: DiagramSpec,
  id: string,
  catalog: CatalogPart[],
): DiagramSpec | undefined {
  const node = source.nodes.find((item) => item.id === id);
  const part = catalog.find((item) => item.kind === node?.type);
  if (!node || part?.ports.length !== 2) return undefined;

  const [firstPort, secondPort] = part.ports;
  const first = `${id}.${firstPort}`;
  const second = `${id}.${secondPort}`;
  const spec = copySpec(source);
  let changed = false;
  for (const edge of spec.edges ?? []) {
    if (edge.from === first) {
      edge.from = second;
      changed = true;
    } else if (edge.from === second) {
      edge.from = first;
      changed = true;
    }
    if (edge.to === first) {
      edge.to = second;
      changed = true;
    } else if (edge.to === second) {
      edge.to = first;
      changed = true;
    }
  }
  return changed ? spec : undefined;
}

export function replacePartKind(
  source: DiagramSpec,
  id: string,
  newKind: string,
  catalog: CatalogPart[],
): DiagramSpec | undefined {
  const node = source.nodes.find((item) => item.id === id);
  const oldPart = catalog.find((item) => item.kind === node?.type);
  const newPart = catalog.find((item) => item.kind === newKind);
  if (source.domain === "flowchart") {
    return node && newPart?.domain === "flowchart" ? updateNodeKind(source, id, newKind) : undefined;
  }
  if (
    !node ||
    node.type === newKind ||
    (oldPart && oldPart.ports.length !== 2) ||
    newPart?.ports.length !== 2
  ) {
    return undefined;
  }

  const spec = copySpec(source);
  const editNode = spec.nodes.find((item) => item.id === id)!;
  editNode.type = newKind;
  const allowedProps = new Set(newPart.properties.map((property) => property.name));
  editNode.props = {
    ...insertionProps(newKind),
    ...Object.fromEntries(
      Object.entries((editNode.props ?? {}) as Record<string, unknown>).filter(([name]) =>
        allowedProps.has(name),
      ),
    ),
  };

  const portMap = new Map(
    (oldPart?.ports ?? []).map((port, index) => [`${id}.${port}`, `${id}.${newPart.ports[index]}`]),
  );
  for (const edge of spec.edges ?? []) {
    edge.from = portMap.get(edge.from) ?? edge.from;
    edge.to = portMap.get(edge.to) ?? edge.to;
  }
  return spec;
}

export function renameNode(
  source: DiagramSpec,
  id: string,
  newId: string,
): DiagramSpec | undefined {
  const trimmed = newId.trim();
  if (trimmed === id) return copySpec(source);
  if (!/^[A-Za-z0-9_-]+$/.test(trimmed) || source.nodes.some((node) => node.id === trimmed)) {
    return undefined;
  }
  const nodeIndex = source.nodes.findIndex((node) => node.id === id);
  if (nodeIndex < 0) return undefined;

  const spec = copySpec(source);
  spec.nodes[nodeIndex]!.id = trimmed;
  const endpoint = (value: string) => {
    if (value === id) return trimmed;
    if (value.startsWith(`${id}.`)) return `${trimmed}${value.slice(id.length)}`;
    return value;
  };
  for (const edge of spec.edges ?? []) {
    edge.from = endpoint(edge.from);
    edge.to = endpoint(edge.to);
  }
  for (const node of spec.nodes) {
    const props = node.props as Record<string, unknown> | undefined;
    if (Array.isArray(props?.across)) {
      props.across = props.across.map((item) => (item === id ? trimmed : item));
    }
  }
  return spec;
}




export function updateSpecTitle(source: DiagramSpec, title: string): DiagramSpec {
  const spec = copySpec(source);
  const trimmed = title.trim();
  if (trimmed) {
    spec.title = trimmed;
  } else {
    delete spec.title;
  }
  return spec;
}

export function updateNodeKind(source: DiagramSpec, id: string, kind: string): DiagramSpec {
  const spec = copySpec(source);
  const node = spec.nodes.find((item) => item.id === id);
  if (node) node.type = kind;
  return spec;
}

export function updateNodeDetails(
  source: DiagramSpec,
  id: string,
  label: string | undefined,
  props: Record<string, unknown>,
): DiagramSpec {
  const spec = copySpec(source);
  const node = spec.nodes.find((item) => item.id === id);
  if (!node) return spec;
  if (label?.trim()) {
    node.label = label.trim();
  } else {
    delete node.label;
  }
  if (Object.keys(props).length) {
    node.props = props;
  } else {
    delete node.props;
  }
  return spec;
}


const ENGINEERING_SUFFIX_EXPONENTS: Record<string, number> = {
  p: -12,
  n: -9,
  u: -6,
  µ: -6,
  m: -3,
  k: 3,
  M: 6,
};

export function parsePropertyInput(
  input: string,
  argument: string,
): { ok: true; value: unknown } | { ok: false } {
  const trimmed = input.trim();
  if (!trimmed) return { ok: true, value: undefined };
  if (argument === "choice") return { ok: true, value: trimmed };
  if (argument === "across") {
    return {
      ok: true,
      value: trimmed
        .split(",")
        .map((item) => item.trim())
        .filter(Boolean),
    };
  }
  const suffixed = trimmed.match(/^([+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?)\s*([pnuµmkM])$/i);
  if (suffixed) {
    const significand = Number(suffixed[1]);
    const suffix = suffixed[2] === "M" ? "M" : suffixed[2]!.toLowerCase();
    const exponent = ENGINEERING_SUFFIX_EXPONENTS[suffix];
    if (Number.isFinite(significand) && exponent !== undefined) {
      const value = exponent < 0 ? significand / 10 ** -exponent : significand * 10 ** exponent;
      return { ok: true, value };
    }
    return { ok: false };
  }
  const value = Number(trimmed);
  return Number.isFinite(value) ? { ok: true, value } : { ok: false };
}

export function propertyInputValue(value: unknown): string {
  if (Array.isArray(value)) return value.join(", ");
  return value === undefined || value === null ? "" : String(value);
}
