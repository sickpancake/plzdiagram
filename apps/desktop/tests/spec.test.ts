import assert from "node:assert/strict";
import test from "node:test";
import { counts, displayJson, findNode, formatSpec, issueRange, parseSpec } from "../src/spec.ts";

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

test("parseSpec rejects missing or malformed node and edge arrays", () => {
  assert.equal(parseSpec("{}"), undefined);
  assert.equal(parseSpec('{"domain":"electrical"}'), undefined);
  assert.equal(parseSpec('{"domain":"electrical","nodes":{}}'), undefined);
  assert.equal(parseSpec('{"domain":"electrical","nodes":[null]}'), undefined);
  assert.equal(parseSpec('{"domain":"electrical","nodes":[],"edges":{}}'), undefined);
});

test("parseSpec rejects malformed fields the GUI reads", () => {
  assert.equal(parseSpec('{"domain":"electrical","nodes":[{}]}'), undefined);
  assert.equal(parseSpec('{"domain":"electrical","nodes":[{"id":"R1"}]}'), undefined);
  assert.equal(parseSpec('{"domain":"electrical","title":3,"nodes":[]}'), undefined);
  assert.equal(parseSpec('{"domain":"electrical","nodes":[],"edges":[{}]}'), undefined);
  assert.equal(parseSpec('{"domain":"electrical","nodes":[{"id":"R1","type":"resistor","props":null}]}'), undefined);
  assert.equal(parseSpec('{"domain":"electrical","nodes":[{"id":"R1","type":"resistor","label":3}]}'), undefined);
  assert.equal(parseSpec('{"domain":"electrical","nodes":[],"edges":[{"from":"B1.positive","to":3}]}'), undefined);
  assert.equal(parseSpec('{"domain":"electrical","nodes":[{"id":"R1","type":"resistor","props":{}}],"edges":[]}')?.domain, "electrical");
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
  const flowchart = parseSpec('{"domain":"flowchart","nodes":[],"edges":[{"from":"a","to":"b"},{"from":"b","to":"c"}]}');
  assert.equal(counts(flowchart), "0 nodes · 2 transitions");
  assert.equal(findNode(spec, "R1")?.type, "resistor");
  assert.equal(findNode(spec, "missing"), undefined);
  assert.equal(counts(undefined), "No valid spec");
});


test("issueRange finds exact node, property and edge keys in JSON", () => {
  const pretty = formatSpec(source)!;
  const node = issueRange(pretty, "/nodes/1");
  assert.equal(pretty.slice(node?.start, node?.start + 1), "{");

  const type = issueRange(pretty, "/nodes/1/type");
  assert.equal(pretty.slice(type?.start, type?.end), '"type"');

  const resistance = issueRange(pretty, "/nodes/1/props/resistance_ohm");
  assert.equal(pretty.slice(resistance?.start, resistance?.end), '"resistance_ohm"');

  const edgeEnd = issueRange(pretty, "/edges/0/to");
  assert.equal(pretty.slice(edgeEnd?.start, edgeEnd?.end), '"to"');
  assert.equal(issueRange(pretty, "/nodes/4/type"), undefined);
});

test("displayJson defaults missing properties to an empty object", () => {
  assert.equal(displayJson(undefined), "{}");
  assert.equal(displayJson({ voltage_v: 9 }), '{\n  "voltage_v": 9\n}');
});
