// src/best_practices/js/console_errors_install.js runs inside the page's own
// console calls: it must never throw there.
import assert from "node:assert/strict";
import test from "node:test";
import { run } from "./harness.mjs";

/** Installs the collector in a fake page. */
function install() {
  const original = [];
  const listeners = {};
  const console = {
    error: (...args) => original.push(["error", ...args]),
    warn: (...args) => original.push(["warn", ...args]),
  };
  const window = { addEventListener: (type, fn) => (listeners[type] = fn) };
  run("src/best_practices/js/console_errors_install.js", { window, console });
  const messages = () => JSON.parse(JSON.stringify(window.__auditConsoleErrors));
  return { console, original, listeners, messages };
}

function circular() {
  const node = {};
  node.self = node;
  return node;
}

const unserializable = {
  circular: circular(),
  bigint: { id: 1n },
  toJSON: { toJSON() { throw new Error("no"); } },
  getter: { get value() { throw new Error("no"); } },
  toString: Object.assign(() => {}, { toString() { throw new Error("no"); } }),
};

for (const [kind, value] of Object.entries(unserializable)) {
  for (const level of ["error", "warn"]) {
    test(`console.${level} with an unserializable argument (${kind}) does not throw into the page`, () => {
      const page = install();
      assert.doesNotThrow(() => page.console[level]("failed:", value));
      assert.equal(page.original.length, 1, "the original is called");
      assert.equal(page.original[0][2], value, "with the page's own arguments");
      assert.deepEqual(page.messages(), [{ level, msg: "failed: [unserializable]" }]);
    });
  }
}

test("a rejection reason without a string form is still recorded", () => {
  const page = install();
  assert.doesNotThrow(() => page.listeners.unhandledrejection({ reason: Object.create(null) }));
  assert.deepEqual(page.messages(), [
    { level: "error", msg: "Unhandled Promise Rejection: [unserializable]" },
  ]);
});

test("serializable messages, errors and rejections are recorded as before", () => {
  const page = install();
  page.console.error("a", { b: 1 }, null, 2n, undefined);
  page.console.warn("w".repeat(300));
  page.listeners.error({ message: "boom", filename: "/a.js", lineno: 3 });
  page.listeners.unhandledrejection({ reason: new Error("late") });
  page.listeners.unhandledrejection({});
  assert.deepEqual(page.messages(), [
    { level: "error", msg: 'a {"b":1} null 2 undefined' },
    { level: "warn", msg: "w".repeat(200) },
    { level: "error", msg: "boom at /a.js:3" },
    { level: "error", msg: "Unhandled Promise Rejection: Error: late" },
    { level: "error", msg: "Unhandled Promise Rejection: unknown" },
  ]);
  assert.equal(page.original.length, 2);
});
