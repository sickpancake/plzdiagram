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
    if (typeof value !== "object" || value === null || Array.isArray(value)) {
      return undefined;
    }
    const spec = value as Record<string, unknown>;
    const objectItems = (items: unknown[]) =>
      items.every((item) => typeof item === "object" && item !== null && !Array.isArray(item));
    if (!Array.isArray(spec.nodes) || !objectItems(spec.nodes)) return undefined;
    if (spec.edges !== undefined && !Array.isArray(spec.edges)) return undefined;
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
