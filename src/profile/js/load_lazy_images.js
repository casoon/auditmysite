new Promise(function (resolve) {
  // Makes the lazy images of a sample page load before its bytes are measured
  // (`auditmysite profile`, #1291): scrolls each `loading="lazy"` image that is
  // not complete into view, waits for them together within the budget and
  // restores the scroll position.
  var BUDGET_MS = __BUDGET_MS__;
  var MAX_IMAGES = 80;
  var DWELL_MS = 60;
  var started = Date.now();
  var deadline = started + BUDGET_MS;

  var waiting = Array.from(document.images)
    .filter(function (img) {
      return (img.getAttribute('loading') || '').trim().toLowerCase() === 'lazy' && !img.complete;
    })
    .slice(0, MAX_IMAGES);
  if (waiting.length === 0) {
    resolve({ candidates: 0, loaded: 0, waited_ms: 0 });
    return;
  }

  var scrollX = window.scrollX;
  var scrollY = window.scrollY;
  function loaded() {
    var n = 0;
    for (var i = 0; i < waiting.length; i++) if (waiting[i].complete) n++;
    return n;
  }
  function finish() {
    window.scrollTo({ left: scrollX, top: scrollY, behavior: 'instant' });
    resolve({ candidates: waiting.length, loaded: loaded(), waited_ms: Date.now() - started });
  }
  var index = 0;
  function visit() {
    if (index >= waiting.length || Date.now() >= deadline) {
      poll();
      return;
    }
    waiting[index++].scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' });
    setTimeout(visit, DWELL_MS);
  }
  function poll() {
    if (loaded() === waiting.length || Date.now() >= deadline) {
      finish();
      return;
    }
    setTimeout(poll, 50);
  }
  visit();
})
