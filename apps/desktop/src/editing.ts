import type { CatalogPart } from "./backend";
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
  const [scaled, prefix] =
    magnitude > 0 && magnitude < 0.001
      ? [value * 1_000_000, "µ"]
      : magnitude > 0 && magnitude < 1
        ? [value * 1_000, "m"]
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
  spec.nodes.splice(nodeIndex + 1, 0, { id, type: newKind });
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
  const addedNode: DiagramSpec["nodes"][number] = { id, type: newKind };
  if (newKind === "voltmeter") addedNode.props = { across: [selectedId] };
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
  spec.nodes.splice(nodeIndex + 1, 0, { id, type: "ground" });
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
  if (
    !node ||
    node.type === newKind ||
    oldPart?.ports.length !== 2 ||
    newPart?.ports.length !== 2
  ) {
    return undefined;
  }

  const spec = copySpec(source);
  const editNode = spec.nodes.find((item) => item.id === id)!;
  editNode.type = newKind;
  const allowedProps = new Set(newPart.properties.map((property) => property.name));
  editNode.props = Object.fromEntries(
    Object.entries((editNode.props ?? {}) as Record<string, unknown>).filter(([name]) =>
      allowedProps.has(name),
    ),
  );

  const portMap = new Map(
    oldPart.ports.map((port, index) => [`${id}.${port}`, `${id}.${newPart.ports[index]}`]),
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




export function currentArrowEndpoints(
  center: [number, number],
  port: [number, number],
  currentA: number,
): [[number, number], [number, number]] | undefined {
  if (!Number.isFinite(currentA) || Math.abs(currentA) < 1e-12) return undefined;
  const inwardX = center[0] - port[0];
  const inwardY = center[1] - port[1];
  const length = Math.hypot(inwardX, inwardY);
  if (length === 0) return undefined;
  const outwardX = -inwardX / length;
  const outwardY = -inwardY / length;
  const near: [number, number] = [port[0] + outwardX * 4, port[1] + outwardY * 4];
  const far: [number, number] = [port[0] + outwardX * 14, port[1] + outwardY * 14];
  return currentA > 0 ? [far, near] : [near, far];
}

export function measurementSummary(
  type: string,
  props: Record<string, unknown> | undefined,
  voltageV: number | undefined,
  currentA: number | undefined,
): string {
  if (type === "battery") {
    const values: string[] = [];
    if (voltageV !== undefined) values.push(measurementText(voltageV, "V"));
    if (currentA !== undefined) values.push(measurementText(Math.abs(currentA), "A"));
    return values.join(" · ");
  }
  const meterReading =
    type === "ammeter" ? currentA : type === "voltmeter" ? voltageV : undefined;
  if (meterReading !== undefined) {
    const nominal = Number(meterReading.toPrecision(9));
    const key = type === "ammeter" ? "reading_a" : "reading_v";
    if (props?.[key] === nominal) return "";
    const unit = type === "ammeter" ? "A" : "V";
    return `nominal ${measurementText(nominal, unit)}`;
  }
  if (type === "ammeter" || type === "voltmeter") return "";
  const values: string[] = [];
  if (voltageV !== undefined) values.push(measurementText(voltageV, "V"));
  if (currentA !== undefined) values.push(measurementText(currentA, "A"));
  return values.join(" · ");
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
  const value = Number(trimmed);
  return Number.isFinite(value) ? { ok: true, value } : { ok: false };
}

export function propertyInputValue(value: unknown): string {
  if (Array.isArray(value)) return value.join(", ");
  return value === undefined || value === null ? "" : String(value);
}
