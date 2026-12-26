(function() {
  // Undoes `text_ink_hide.js`; without it nothing happens. The ink comes back
  // while transitions are still off, or it would fade in.
  var state = window.__amsTextInk;
  if (!state) return;
  delete window.__amsTextInk;
  function drop(sheet) {
    state.roots.forEach(function (root) {
      root.adoptedStyleSheets = Array.from(root.adoptedStyleSheets).filter(function (s) { return s !== sheet; });
    });
    void document.documentElement.offsetWidth;
  }
  drop(state.ink);
  drop(state.still);
})()
