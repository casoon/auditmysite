// The page-health LCP image candidate comes from the measured LCP entry, not
// from the largest <img> in the viewport (#1308, #1318).
import assert from "node:assert/strict";
import test from "node:test";
import { run } from "./harness.mjs";

/** A stub that answers every DOM read with "nothing", so only the LCP part matters. */
function inspect(lcpEntries, preloads = []) {
  const nothing = () => [];
  const document = new Proxy(
    {
      querySelectorAll: (sel) => (sel.includes("preload") ? preloads : []),
      querySelector: () => null,
      documentElement: { getAttribute: () => null },
      styleSheets: [],
      scripts: [],
    },
    { get: (t, k) => (k in t ? t[k] : nothing) },
  );
  const performance = {
    getEntriesByType: (type) => (type === "largest-contentful-paint" ? lcpEntries : []),
  };
  const out = run("src/seo/page_health/js/dom_inspection.js", {
    document,
    performance,
    location: { host: "x.test", href: "https://x.test/" },
    innerHeight: 800,
    getComputedStyle: () => ({}),
  });
  return typeof out === "string" ? JSON.parse(out) : out;
}

/** The script reads the reflected, lower-case keywords, as the browser gives them. */
const img = (loading) => ({
  tagName: "IMG",
  src: "https://x.test/hero.webp",
  loading: (loading || "").toLowerCase() === "lazy" ? "lazy" : "eager",
  fetchPriority: "auto",
  getAttribute: (n) => (n === "loading" ? loading : null),
});

test("a lazy <img> that is the LCP element is reported", () => {
  const r = inspect([{ element: img("lazy") }]);
  assert.equal(r.lcpImageLazyLoaded, true);
  assert.equal(r.lcpImageUrl, "https://x.test/hero.webp");
});

test("a text LCP has no LCP image", () => {
  const r = inspect([{ element: { tagName: "P", getAttribute: () => null } }]);
  assert.equal(r.lcpImageLazyLoaded, false);
  assert.equal(r.lcpImageUrl, undefined);
});

test("a CSS background LCP has no LCP image even if a lazy <img> shares its URL", () => {
  const r = inspect([{ element: { tagName: "SPAN", getAttribute: () => null }, url: "https://x.test/hero.webp" }]);
  assert.equal(r.lcpImageLazyLoaded, false);
});

test("without an LCP entry there is no candidate", () => {
  assert.equal(inspect([]).lcpImageLazyLoaded, false);
});
