(function () {
  // Signals of one sample page for `auditmysite profile` (#1291): what the
  // page says about its tooling and content. Detection happens in Rust
  // (`web_checks::tech`, `web_checks::structured_data`).
  const MAX_ASSETS = 400;
  const seen = new Set();
  const assets = [];
  const add = (url) => {
    if (url && !url.startsWith('data:') && !seen.has(url) && assets.length < MAX_ASSETS) {
      seen.add(url);
      assets.push(url);
    }
  };
  document.querySelectorAll('script[src]').forEach((el) => add(el.src));
  document.querySelectorAll('link[href]').forEach((el) => add(el.href));
  Array.from(document.images).forEach((el) => add(el.currentSrc || el.src));
  performance.getEntriesByType('resource').forEach((entry) => add(entry.name));

  const generators = Array.from(document.querySelectorAll('meta[name="generator" i]'))
    .map((el) => (el.content || '').trim())
    .filter(Boolean);
  const feeds = document.querySelectorAll(
    'link[rel~="alternate" i][type="application/rss+xml" i],' +
      'link[rel~="alternate" i][type="application/atom+xml" i],' +
      'link[rel~="alternate" i][type="application/feed+json" i]'
  ).length;
  const jsonld = Array.from(document.querySelectorAll('script[type="application/ld+json" i]'))
    .map((el) => el.textContent || '');
  const text = document.body ? document.body.innerText || '' : '';
  const lazyPending = Array.from(document.images).filter(
    (img) => (img.getAttribute('loading') || '').trim().toLowerCase() === 'lazy' && !img.complete
  ).length;

  return {
    generators,
    assets,
    feeds,
    jsonld,
    images: document.images.length,
    lazy_pending: lazyPending,
    text_chars: text.replace(/\s+/g, ' ').trim().length,
  };
})()
