import assert from "node:assert/strict";
import test from "node:test";
import { counts, displayJson, findNode, formatSpec, parseSpec } from "../src/spec.ts";

const source = JSON.stringify({
  domain: "electrical",
  nodes: [
    { id: "B1", type: "battery", props: { voltage_v: 9 } },
    { id: "R1", type: "resistor", props: { resistance_ohm: 470 } },
  ],
  edges: [{ from: "B1.positive", to: "R1.a" }],
});

test("parseSpec accepts objects and rejects malformed input", () => {
  assert.equal(parseSpec(source)?.domain, "electrical");
  assert.equal(parseSpec("not json"), undefined);
  assert.equal(parseSpec("[]"), undefined);
});

test("formatSpec pretty prints without changing the document", () => {
  const formatted = formatSpec(source);
  assert.ok(formatted?.startsWith('{\n  "domain": "electrical"'));
  assert.deepEqual(JSON.parse(formatted!), JSON.parse(source));
  assert.equal(formatSpec("{"), undefined);
});

test("counts and findNode summarize the spec for the GUI", () => {
  const spec = parseSpec(source);
  assert.equal(counts(spec), "2 nodes · 1 wire");
  assert.equal(findNode(spec, "R1")?.type, "resistor");
  assert.equal(findNode(spec, "missing"), undefined);
  assert.equal(counts(undefined), "No valid spec");
});

test("displayJson defaults missing properties to an empty object", () => {
  assert.equal(displayJson(undefined), "{}");
  assert.equal(displayJson({ voltage_v: 9 }), '{\n  "voltage_v": 9\n}');
});
