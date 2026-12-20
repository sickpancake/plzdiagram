import type { DiagramSpec, Node } from "./generated/spec";

export function parseSpec(source: string): DiagramSpec | undefined {
  try {
    const value = JSON.parse(source) as unknown;
    if (typeof value !== "object" || value === null || Array.isArray(value)) {
      return undefined;
    }
    return value as DiagramSpec;
  } catch {
    return undefined;
  }
}

export function formatSpec(source: string): string | undefined {
  const spec = parseSpec(source);
  return spec && JSON.stringify(spec, null, 2) + "\n";
}

export function counts(spec: DiagramSpec | undefined): string {
  if (!spec || !Array.isArray(spec.nodes)) return "No valid spec";
  const edges = Array.isArray(spec.edges) ? spec.edges.length : 0;
  return `${spec.nodes.length} node${spec.nodes.length === 1 ? "" : "s"} · ${edges} wire${edges === 1 ? "" : "s"}`;
}

export function findNode(
  spec: DiagramSpec | undefined,
  id: string,
): Node | undefined {
  return spec?.nodes?.find((node) => node.id === id);
}

export function displayJson(value: unknown): string {
  return JSON.stringify(value ?? {}, null, 2);
}
