import type { DiagramSpec, Node } from "./generated/spec";

export interface TextRange {
  start: number;
  end: number;
}

function pointerEscape(value: string): string {
  return value.replace(/~/g, "~0").replace(/\//g, "~1");
}

export function issueRange(source: string, pointer: string): TextRange | undefined {
  let index = 0;
  const done = { range: undefined as TextRange | undefined };

  function skipSpace() {
    while (/\s/.test(source[index] ?? "")) index += 1;
  }

  function readString() {
    const start = index;
    if (source[index] !== '"') throw new Error("expected string");
    index += 1;
    while (index < source.length) {
      if (source[index] === "\\") {
        index += 2;
      } else if (source[index] === '"') {
        index += 1;
        return { raw: source.slice(start, index), start, end: index };
      } else {
        index += 1;
      }
    }
    throw new Error("unterminated string");
  }

  function parseValue(path: string): void {
    skipSpace();
    if (path === pointer) {
      done.range = { start: index, end: index + 1 };
      throw done;
    }
    if (source[index] === "{") {
      index += 1;
      skipSpace();
      if (source[index] === "}") {
        index += 1;
        return;
      }
      for (;;) {
        skipSpace();
        const key = readString();
        const name = JSON.parse(key.raw) as string;
        const keyPath = `${path}/${pointerEscape(name)}`;
        if (keyPath === pointer) {
          done.range = { start: key.start, end: key.end };
          throw done;
        }
        skipSpace();
        if (source[index] !== ":") throw new Error("expected colon");
        index += 1;
        parseValue(keyPath);
        skipSpace();
        if (source[index] === "}") {
          index += 1;
          return;
        }
        if (source[index] !== ",") throw new Error("expected comma");
        index += 1;
      }
    }
    if (source[index] === "[") {
      index += 1;
      skipSpace();
      if (source[index] === "]") {
        index += 1;
        return;
      }
      for (let item = 0; ; item += 1) {
        parseValue(`${path}/${item}`);
        skipSpace();
        if (source[index] === "]") {
          index += 1;
          return;
        }
        if (source[index] !== ",") throw new Error("expected comma");
        index += 1;
      }
    }
    if (source[index] === '"') {
      readString();
      return;
    }
    while (index < source.length && !/[\s,}\]]/.test(source[index]!)) index += 1;
  }

  try {
    parseValue("");
  } catch (error) {
    if (error !== done) throw error;
  }
  return done.range;
}

export function parseSpec(source: string): DiagramSpec | undefined {
  try {
    const value = JSON.parse(source) as unknown;
    const isObject = (item: unknown): item is Record<string, unknown> =>
      typeof item === "object" && item !== null && !Array.isArray(item);
    const optionalText = (item: unknown) =>
      item === undefined || item === null || typeof item === "string";
    if (!isObject(value) || typeof value.domain !== "string" || !optionalText(value.title)) {
      return undefined;
    }
    if (
      !Array.isArray(value.nodes) ||
      !value.nodes.every(
        (node) =>
          isObject(node) &&
          typeof node.id === "string" &&
          typeof node.type === "string" &&
          optionalText(node.label) &&
          (node.props === undefined || isObject(node.props)),
      )
    ) {
      return undefined;
    }
    if (
      value.edges !== undefined &&
      (!Array.isArray(value.edges) ||
        !value.edges.every(
          (edge) =>
            isObject(edge) &&
            typeof edge.from === "string" &&
            typeof edge.to === "string" &&
            optionalText(edge.label),
        ))
    ) {
      return undefined;
    }
    return value as unknown as DiagramSpec;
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
  const edgeName = spec.domain === "flowchart" ? "transition" : "wire";
  return `${spec.nodes.length} node${spec.nodes.length === 1 ? "" : "s"} · ${edges} ${edgeName}${edges === 1 ? "" : "s"}`;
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
