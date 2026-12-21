import assert from "node:assert/strict";
import test from "node:test";
import { DocumentHistory } from "../src/history.ts";

test("document history undoes and redoes snapshots", () => {
  const history = new DocumentHistory();
  history.record("one", "two");
  history.record("two", "three");
  assert.equal(history.undo("three"), "two");
  assert.equal(history.undo("two"), "one");
  assert.equal(history.undo("one"), undefined);
  assert.equal(history.redo("one"), "two");
  assert.equal(history.redo("two"), "three");
  assert.equal(history.redo("three"), undefined);
});

test("a new edit clears redo and ignores unchanged snapshots", () => {
  const history = new DocumentHistory();
  history.record("one", "two");
  history.record("same", "same");
  assert.equal(history.undo("two"), "one");
  history.record("one", "edited");
  assert.equal(history.canRedo, false);
  assert.equal(history.redo("edited"), undefined);
});
