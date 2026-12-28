(function() {
  // Takes the ink out of all text, so a screenshot shows what lies behind it.
  // Layout, colours and `currentColor` stay: only the fill of the glyphs, their
  // stroke and the text decoration turn transparent. The sheets are adopted, so
  // neither a CSP nor the DOM is touched. `text_ink_show.js` undoes it.
  // A `transition: all` would fade the ink out, hence the first sheet.
  if (typeof CSSStyleSheet !== 'function' || !('adoptedStyleSheets' in document)) return false;
  var every = '*, *::before, *::after';
  var still = new CSSStyleSheet();
  still.replaceSync(every + ' { transition: none !important; }');
  var ink = new CSSStyleSheet();
  ink.replaceSync(
    every + ', *::placeholder { -webkit-text-fill-color: transparent !important; -webkit-text-stroke-color: transparent !important; text-decoration-color: transparent !important; }' +
    'text, tspan, textPath { fill: transparent !important; stroke: transparent !important; }'
  );
  var roots = [document];
  for (var i = 0; i < roots.length; i++) {
    roots[i].querySelectorAll('*').forEach(function (el) {
      if (el.shadowRoot) roots.push(el.shadowRoot);
    });
    roots[i].adoptedStyleSheets = Array.from(roots[i].adoptedStyleSheets).concat([still, ink]);
  }
  window.__amsTextInk = { roots: roots, still: still, ink: ink };
  return true;
})()
