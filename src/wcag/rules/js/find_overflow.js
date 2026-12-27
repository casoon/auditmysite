(function() {
  const vw = window.innerWidth;
  // Check if the document itself overflows horizontally
  if (document.documentElement.scrollWidth <= vw + 5) return null;
  const TWO_D = 'table:not([role="presentation" i]):not([role="none" i]), img, picture, svg, ' +
    'canvas, video, iframe, object, embed, [role="img" i], [role="table" i], [role="grid" i], ' +
    '[role="treegrid" i], [role="application" i]';
  const root = document.documentElement;
  // The viewport takes its overflow from <html>, or from <body> when <html>
  // leaves it visible; that element is then no clipping box of its own.
  const rootOverflow = getComputedStyle(root).overflowX;
  const bodySetsViewport = rootOverflow === 'visible';
  const viewportOverflow = bodySetsViewport && document.body
    ? getComputedStyle(document.body).overflowX : rootOverflow;
  const cannotScroll = viewportOverflow === 'hidden' || viewportOverflow === 'clip';

  // Whether something inside `box`, positioned as `position`, ends at a
  // clipping or scrolling box that itself fits: it does not widen the page.
  // An absolutely positioned element is only clipped from its containing
  // block upwards; a fixed one never widens the page.
  const clipped = (box, position) => {
    for (let a = box; a && a !== root && position !== 'fixed'; a = a.parentElement) {
      const s = getComputedStyle(a);
      if (position === 'absolute' && s.position === 'static' && s.transform === 'none') continue;
      const setsViewport = bodySetsViewport && a === document.body;
      if (s.overflowX !== 'visible' && !setsViewport &&
          a.getBoundingClientRect().right <= vw + 5) return true;
      position = s.position;
    }
    return position === 'fixed';
  };
  const visible = (el) => el.checkVisibility({ visibilityProperty: true });
  const describe = (el) => {
    const tag = el.tagName.toLowerCase();
    const id = el.id ? '#' + el.id : '';
    const cls = el.className && typeof el.className === 'string'
      ? '.' + el.className.trim().split(/\s+/)[0] : '';
    return tag + id + cls;
  };
  // The first element whose own visible text crosses the right edge. Text
  // that starts beyond the edge of a page that cannot scroll is off-canvas
  // content (a closed menu, the next slide), not text that is cut off.
  const overflowingText = () => {
    const walker = document.createTreeWalker(document.body || root, NodeFilter.SHOW_TEXT);
    const range = document.createRange();
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const el = node.parentElement;
      if (!el || !node.data.trim()) continue;
      range.selectNodeContents(node);
      const crosses = Array.from(range.getClientRects())
        .some((r) => r.right > vw + 5 && (!cannotScroll || r.left < vw));
      if (crosses && visible(el) && !el.closest(TWO_D) && !clipped(el, 'static')) {
        return describe(el);
      }
    }
    return null;
  };

  // A page that cannot scroll sideways never needs horizontal scrolling; it
  // fails when it cuts off text instead.
  if (cannotScroll) {
    const element = overflowingText();
    return element && { element, cut_off: true };
  }

  // Find the widest element to give a useful selector hint
  let worst = null;
  let worstRight = vw + 5;
  let exemptOverflow = false;
  for (const el of document.querySelectorAll('*')) {
    const r = el.getBoundingClientRect();
    if (r.right <= vw + 5) continue;
    if (clipped(el.parentElement, getComputedStyle(el).position)) continue;
    if (el.closest(TWO_D)) {
      exemptOverflow = true;
      continue;
    }
    // A closed off-canvas menu: nothing there to scroll to.
    if (!visible(el)) {
      exemptOverflow = true;
      continue;
    }
    if (r.right > worstRight) {
      worstRight = r.right;
      worst = describe(el);
    }
  }
  // No element box overflows, yet the document does: overflowing text such
  // as an unbroken string, or content without an element of its own. Still a
  // failure, without a better hint.
  const element = worst || overflowingText() || (exemptOverflow ? null : 'unknown element');
  return element && { element, cut_off: false };
})()
