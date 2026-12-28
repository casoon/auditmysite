// The stylesheets handed to the shared rules carry a name the reader finds
// again: the URL of a linked sheet, the number of a <style> element (#1419).
import assert from "node:assert/strict";
import test from "node:test";
import { run } from "./harness.mjs";

const rule = (cssText) => ({ cssText });
const read = (styleSheets) => run("src/accessibility/js/stylesheets.js", { document: { styleSheets } });

test("a linked sheet is named by its URL, a <style> element by its number", () => {
  const sheets = read([
    { href: null, cssRules: [rule("a { color: red; }")] },
    { href: "https://x.test/app.css", cssRules: [rule("p { margin: 0px; }"), rule("b { top: 0px; }")] },
    { href: null, cssRules: [rule("i { color: blue; }")] },
  ]);
  assert.deepStrictEqual(sheets, [
    { source: "<style> 1", css: "a { color: red; }" },
    { source: "https://x.test/app.css", css: "p { margin: 0px; }\nb { top: 0px; }" },
    { source: "<style> 2", css: "i { color: blue; }" },
  ]);
});

test("a sheet that cannot be read is left out and shifts no name", () => {
  const foreign = {
    href: "https://cdn.test/lib.css",
    get cssRules() {
      throw new Error("SecurityError");
    },
  };
  const sheets = read([foreign, { href: "https://x.test/app.css", cssRules: [rule("a { top: 0px; }")] }]);
  assert.deepStrictEqual(sheets, [{ source: "https://x.test/app.css", css: "a { top: 0px; }" }]);
});

test("a sheet embedded as a data: URL is not named by its whole content", () => {
  const sheets = read([{ href: "data:text/css,a%7Bcolor:red%7D", cssRules: [rule("a { color: red; }")] }]);
  assert.equal(sheets[0].source, "data: stylesheet");
});
