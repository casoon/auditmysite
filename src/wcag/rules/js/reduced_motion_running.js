  // Runs with `prefers-reduced-motion: reduce` already emulated (see
  // reduced_motion_running.rs). Returns { running: [{name, selector, count}],
  // control: bool }: the endless animations that still run, grouped by
  // animation name, and whether the page offers a visible pause/stop control.
  if (typeof document.getAnimations !== 'function') {
    throw new Error('document.getAnimations is not available');
  }
  var MAX_GROUPS = 5;
  var PAUSE = /\b(pause|stop|freeze|halt)\b|\b(disable|turn off|reduce|no)\s+(the\s+)?(animations?|motion)\b|anhalten|pausieren|stoppen|animationen?\s+(aus|deaktivieren|stoppen)|bewegung\s+(aus|stoppen|reduzieren)/i;

  function rendered(el) {
    if (el.checkVisibility && !el.checkVisibility({ checkVisibilityCSS: true })) return false;
    var r = el.getBoundingClientRect();
    if (r.width <= 0 && r.height <= 0) return false;
    // Parked far outside the page (negative offsets) moves nothing anybody sees.
    return r.right + window.scrollX > 0 && r.bottom + window.scrollY > 0;
  }

  var groups = [];
  var byName = {};
  var all = document.getAnimations();
  for (var i = 0; i < all.length; i++) {
    var a = all[i];
    if (a.playState !== 'running' || !a.effect) continue;
    var timing = a.effect.getComputedTiming();
    if (timing.iterations !== Infinity) continue;
    var el = a.effect.target;
    if (!el || el.nodeType !== 1 || !rendered(el)) continue;
    var name = a.animationName || 'script';
    var g = byName[name];
    if (!g) {
      if (groups.length >= MAX_GROUPS) continue;
      g = byName[name] = { name: name, selector: __amsCssSelector(el), count: 0 };
      groups.push(g);
    }
    g.count += 1;
  }

  var control = false;
  var candidates = document.querySelectorAll('button, a[href], [role="button"], [role="switch"], input[type="button"], input[type="checkbox"], summary');
  for (var c = 0; c < candidates.length && !control; c++) {
    var b = candidates[c];
    var label = [b.textContent, b.getAttribute('aria-label'), b.getAttribute('title'), b.value].join(' ');
    if (PAUSE.test(label) && rendered(b)) control = true;
  }
  return { running: groups, control: control };
