// Which images src/accessibility/js/is_ornament.js takes for an ornament (#1435).
import assert from "node:assert/strict";
import test from "node:test";
import vm from "node:vm";
import { source } from "./harness.mjs";

const isOrnament = vm.runInNewContext(`(${source("src/accessibility/js/is_ornament.js")})`);

/** An `<img>` rendered at `width` x `height` inside `control`. */
function img(width, height, { natural = [width, height], control = null, ...rest } = {}) {
  return {
    complete: true,
    naturalWidth: natural[0],
    naturalHeight: natural[1],
    useMap: "",
    onclick: null,
    getBoundingClientRect: () => ({ width, height }),
    closest: () => control,
    ...rest,
  };
}

function control({ text = "", attrs = {}, alts = [] } = {}) {
  return {
    textContent: text,
    getAttribute: (name) => attrs[name] ?? null,
    querySelectorAll: () => alts.map((alt) => ({ alt })),
  };
}

test("border graphics, rules and spacers are ornaments", () => {
  assert.equal(isOrnament.call(img(10, 10)), true);
  assert.equal(isOrnament.call(img(158, 7)), true);
  assert.equal(isOrnament.call(img(200, 40, { natural: [1, 1] })), true);
});

test("a larger image may show something", () => {
  assert.equal(isOrnament.call(img(16, 16)), false);
  assert.equal(isOrnament.call(img(443, 86)), false);
});

test("an image that is not loaded or not rendered is not judged", () => {
  assert.equal(isOrnament.call(img(10, 10, { complete: false })), false);
  assert.equal(isOrnament.call(img(10, 10, { natural: [0, 0] })), false);
  assert.equal(isOrnament.call(img(0, 0, { natural: [10, 10] })), false);
});

test("an image that names or is a control needs its description", () => {
  assert.equal(isOrnament.call(img(10, 10, { control: control({ text: " \n " }) })), false);
  assert.equal(isOrnament.call(img(10, 10, { useMap: "#map" })), false);
  assert.equal(isOrnament.call(img(10, 10, { onclick: () => {} })), false);
});

test("next to the name of its control it is an ornament", () => {
  for (const named of [{ text: "Read more" }, { attrs: { "aria-label": "Home" } }, { alts: ["Home"] }]) {
    assert.equal(isOrnament.call(img(10, 10, { control: control(named) })), true);
  }
});
