new Promise(function (resolve) {
  // Scroll pass: after the load measurement, scrolls the page top to
  // bottom in fifth-viewport steps and reports the layout shifts and long animation
  // frames that happened meanwhile. The observers of vitals_observers_install.js
  // are already running; this script only slices their lists at its own start
  // time. Bounded by __BUDGET_MS__ and MAX_STEPS; restores the scroll position.
  var BUDGET_MS = __BUDGET_MS__;
  // Human pace (about 600 to 800 px/s on a phone): a faster scroll outruns lazy
  // loading, so blocks arrive empty inside the viewport and shift (land.nrw: 1.0
  // at 4200 px/s, 0.29 at 600 px/s).
  var STEP_FRACTION = 5; // viewport height / 5 per step
  var MAX_STEPS = 240; // a safety net for endless feeds; the budget normally ends the pass first
  var SETTLE_MS = 250;
  var FINAL_SETTLE_MS = 800;
  var MIN_SCROLLABLE = 1.2; // page height / viewport height

  function done(result) {
    resolve(JSON.stringify(result));
  }
  if (window.__ams_observers !== true) {
    done({ applicable: false, reason: 'observer_not_installed' });
    return;
  }
  var doc = document.documentElement;
  var viewport = window.innerHeight || doc.clientHeight || 0;
  function pageHeight() {
    return Math.max(doc.scrollHeight, document.body ? document.body.scrollHeight : 0);
  }
  if (viewport <= 0 || pageHeight() < viewport * MIN_SCROLLABLE) {
    done({ applicable: false, reason: 'page_not_scrollable' });
    return;
  }

  var startY = window.scrollY;
  var t0 = performance.now();
  var deadline = Date.now() + BUDGET_MS;
  var steps = 0;
  var y = 0;
  var maxY = 0;

  function finish() {
    setTimeout(function () {
      var shifts = (window.__ams_cls_shifts || []).filter(function (s) { return s.startTime >= (window.__ams_read_at || t0); });
      var frames = (window.__ams_loaf || []).filter(function (f) { return f.start >= t0; });
      var elapsed = performance.now() - t0;
      window.scrollTo({ left: 0, top: startY, behavior: 'instant' });
      done({
        applicable: true,
        steps: steps,
        scrolledPx: Math.round(maxY),
        pageHeightPx: Math.round(pageHeight()),
        viewportHeightPx: Math.round(viewport),
        durationMs: Math.round(elapsed),
        budgetExhausted: Date.now() >= deadline,
        clsAvailable: window.__ams_cls_available === true,
        loafAvailable: window.__ams_loaf_available === true,
        shifts: shifts,
        longFrames: frames
      });
    }, FINAL_SETTLE_MS);
  }
  function step() {
    var bottom = Math.max(0, pageHeight() - viewport);
    if (steps >= MAX_STEPS || Date.now() >= deadline || y >= bottom) {
      finish();
      return;
    }
    y = Math.min(y + Math.floor(viewport / STEP_FRACTION), bottom);
    window.scrollTo({ left: 0, top: y, behavior: 'instant' });
    maxY = Math.max(maxY, y);
    steps++;
    setTimeout(step, SETTLE_MS);
  }
  step();
})
