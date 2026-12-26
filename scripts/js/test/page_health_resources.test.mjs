// Fonts count only when the page loaded them (#1394, #1415); vector images are
// never oversized (#1403).
import assert from "node:assert/strict";
import test from "node:test";
import { run } from "./harness.mjs";

const ORIGIN = "https://x.test/";

function page({ rules = [], images = [], resources = [] }) {
  const document = new Proxy(
    {
      baseURI: ORIGIN,
      querySelectorAll: (sel) => (sel === "img" ? images : []),
      querySelector: () => null,
      documentElement: { getAttribute: () => null },
      styleSheets: [{ href: `${ORIGIN}css/site.css`, cssRules: rules }],
      scripts: [],
    },
    { get: (t, k) => (k in t ? t[k] : () => []) },
  );
  return {
    document,
    performance: {
      getEntriesByType: (type) => (type === "resource" ? resources : []),
    },
    location: { host: "x.test", href: ORIGIN },
    innerHeight: 800,
    getComputedStyle: () => ({}),
    URL,
    CSSRule: { FONT_FACE_RULE: 5 },
  };
}

function health(input) {
  const out = run("src/seo/page_health/js/dom_inspection.js", page(input));
  return typeof out === "string" ? JSON.parse(out) : out;
}

const face = (src, display = "") => ({
  type: 5,
  style: { getPropertyValue: (name) => ({ src, "font-display": display })[name] ?? "" },
});
const loaded = (path, contentType = "") => ({ name: ORIGIN + path, contentType });

test("a declared font the page never requests is no finding", () => {
  const r = health({ rules: [face('url("a.woff2") format("woff2")')] });
  assert.equal(r.fontDisplayIssues, 0);
  assert.equal(r.fontFaceCount, 0);
  assert.equal(r.fontsWithoutPreloadCount, 0);
});

test("a loaded font without font-display is a finding, one with swap is not", () => {
  const resources = [loaded("css/a.woff2"), loaded("css/b.woff2")];
  const r = health({ rules: [face('url("a.woff2")'), face('url("b.woff2")', "swap")], resources });
  assert.equal(r.fontDisplayIssues, 1);
  assert.equal(r.fontFaceCount, 2);
});

test("the loaded file counts wherever it stands in src", () => {
  const src = 'url("a.eot"), url("a.woff2") format("woff2"), url("a.ttf")';
  const r = health({ rules: [face(src)], resources: [loaded("css/a.woff2")] });
  assert.equal(r.fontDisplayIssues, 1);
  assert.equal(r.fontFaceCount, 1);
});

test("an embedded font is no request", () => {
  const r = health({ rules: [face("url(data:font/woff2;base64,AAAA)")] });
  assert.equal(r.fontDisplayIssues, 0);
  assert.equal(r.fontFaceCount, 0);
});

const image = (src) => ({
  src,
  currentSrc: src,
  naturalWidth: 2000,
  naturalHeight: 2000,
  clientWidth: 100,
  clientHeight: 100,
  getAttribute: (name) => (name === "src" ? src : null),
  hasAttribute: () => false,
  closest: () => null,
  getBoundingClientRect: () => ({ top: 0, bottom: 100, left: 0, right: 100, width: 100, height: 100 }),
});
const VECTORS = [`${ORIGIN}logo.svg`, `${ORIGIN}logo.SVG?v=2`, "data:image/svg+xml,%3Csvg/%3E", `${ORIGIN}logo`];
const RASTER = `${ORIGIN}photo.jpg`;
const TYPES = [loaded("logo", "image/svg+xml"), loaded("photo.jpg", "image/jpeg")];

test("page health counts only raster images as oversized", () => {
  const r = health({ images: [...VECTORS, RASTER].map(image), resources: TYPES });
  assert.equal(r.oversizedImages, 1);
});

test("the image inventory marks vector images", () => {
  const out = run("src/seo/js/image_efficiency.js", page({ images: [...VECTORS, RASTER].map(image), resources: TYPES }));
  assert.deepEqual(JSON.parse(out).map((i) => i.isSvg), [true, true, true, true, false]);
});
