(() => {
  // Paint order by hit test: for every element with own text or an interactive
  // role in the viewport, who is topmost at its centre and four inset corners
  // (clipped to the viewport)? Result: [el, el, ..., "<json>"], the json being
  // [[candidate index, [hit index, ...]], ...] into the leading elements.
  // `elementFromPoint` skips `pointer-events: none` layers: such a layer is no
  // cover. Same sampling as barrierlab's visual-audit collector.
  const vw = window.innerWidth, vh = window.innerHeight;
  const interactive = 'a[href],button,input,select,textarea,summary,[role],[tabindex]';
  const ownText = (el) => Array.prototype.some.call(el.childNodes,
    (c) => c.nodeType === 3 && c.nodeValue.trim() !== '');
  const topAt = (x, y) => {
    let top = document.elementFromPoint(x, y);
    while (top && top.shadowRoot) {
      const inner = top.shadowRoot.elementFromPoint(x, y);
      if (!inner || inner === top) break;
      top = inner;
    }
    return top;
  };
  const els = [];
  const index = new Map();
  const at = (el) => {
    let i = index.get(el);
    if (i === undefined) { i = els.length; els.push(el); index.set(el, i); }
    return i;
  };
  const table = [];
  let seen = 0;
  const walker = document.createTreeWalker(document.documentElement, NodeFilter.SHOW_ELEMENT);
  for (let el = walker.currentNode; el && seen < 1500; el = walker.nextNode()) {
    if (el === document.documentElement || el === document.body) continue;
    if (!(ownText(el) || el.matches(interactive))) continue;
    const b = el.getBoundingClientRect();
    const x0 = Math.max(b.left, 0), y0 = Math.max(b.top, 0);
    const x1 = Math.min(b.right, vw), y1 = Math.min(b.bottom, vh);
    const w = x1 - x0, h = y1 - y0;
    if (!(w > 0 && h > 0)) continue;
    seen++;
    const inset = Math.min(2, w / 4, h / 4);
    const pts = [
      [x0 + w / 2, y0 + h / 2],
      [x0 + inset, y0 + inset], [x1 - inset, y0 + inset],
      [x0 + inset, y1 - inset], [x1 - inset, y1 - inset],
    ];
    const hits = new Set();
    for (const [x, y] of pts) {
      const hit = topAt(x, y);
      if (hit) hits.add(at(hit));
    }
    table.push([at(el), [...hits]]);
  }
  els.push(JSON.stringify(table));
  return els;
})()
