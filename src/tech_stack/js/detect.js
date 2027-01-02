
(function() {
  const result = {};
  const metaGenerator = (document.querySelector('meta[name="generator" i]') || {}).content || '';
  const scripts = Array.from(document.querySelectorAll('script[src]')).map(s => s.src);
  const links   = Array.from(document.querySelectorAll('link[href]')).map(l => l.href);
  const allSrc  = scripts.concat(links);

  // WordPress
  const wpMeta   = /WordPress\s*([\d.]+)?/i.exec(metaGenerator);
  const wpSrc    = allSrc.some(s => /\/wp-content\/|\/wp-includes\//.test(s));
  const wpGlobal = typeof window.wp !== 'undefined';
  const wooSrc   = allSrc.some(s => /woocommerce/.test(s));
  const wooClass = !!document.querySelector('.woocommerce, .wc-block');
  if (wpMeta || wpSrc || wpGlobal) {
    result.wordpress = {
      version: wpMeta ? (wpMeta[1] || null) : null,
      signals: [wpMeta ? 'meta generator' : null, wpSrc ? 'wp-content/wp-includes URLs' : null, wpGlobal ? 'window.wp' : null].filter(Boolean),
    };
    if (wooSrc || wooClass) {
      result.woocommerce = { signals: [wooSrc ? 'woocommerce script URLs' : null, wooClass ? '.woocommerce CSS class' : null].filter(Boolean) };
    }
  }

  // Drupal
  const drupalMeta = /Drupal\s*([\d.]+)?/i.exec(metaGenerator);
  const drupalGlob = typeof window.Drupal !== 'undefined';
  const drupalSrc  = allSrc.some(s =>
    !/\/wp-content\/|\/wp-includes\//.test(s) &&
    /\/sites\/default\/|\/core\/modules\/|\/modules\/contrib\/|\/modules\/custom\/|drupal/i.test(s)
  );
  if (drupalMeta || drupalGlob || drupalSrc) {
    result.drupal = {
      version: drupalMeta ? (drupalMeta[1] || null) : null,
      signals: [drupalMeta ? 'meta generator' : null, drupalGlob ? 'window.Drupal' : null, drupalSrc ? 'Drupal asset URLs' : null].filter(Boolean),
    };
  }

  // Joomla
  const joomlaMeta = /Joomla[!]?\s*([\d.]+)?/i.exec(metaGenerator);
  const joomlaSrc  = allSrc.some(s => /\/media\/jui\/|\/media\/system\//.test(s));
  if (joomlaMeta || joomlaSrc) {
    result.joomla = {
      version: joomlaMeta ? (joomlaMeta[1] || null) : null,
      signals: [joomlaMeta ? 'meta generator' : null, joomlaSrc ? 'Joomla media URLs' : null].filter(Boolean),
    };
  }

  // Next.js
  const nextData  = typeof window.__NEXT_DATA__ !== 'undefined';
  const nextSrc   = scripts.some(s => /\/_next\//.test(s));
  if (nextData || nextSrc) {
    const buildId = (window.__NEXT_DATA__ || {}).buildId || null;
    result.nextjs = { buildId, signals: [nextData ? 'window.__NEXT_DATA__' : null, nextSrc ? '_next script URLs' : null].filter(Boolean) };
  }

  // Nuxt.js
  const nuxtData = typeof window.__NUXT__ !== 'undefined';
  const nuxtSrc  = scripts.some(s => /\/_nuxt\//.test(s));
  if (nuxtData || nuxtSrc) {
    result.nuxt = { signals: [nuxtData ? 'window.__NUXT__' : null, nuxtSrc ? '_nuxt script URLs' : null].filter(Boolean) };
  }

  // Astro
  const astroMeta = /Astro\s*v?([\d.]+)?/i.exec(metaGenerator);
  const astroSrc  = allSrc.some(s => /\/_astro\//.test(s));
  if (astroMeta || astroSrc) {
    result.astro = {
      version: astroMeta ? (astroMeta[1] || null) : null,
      signals: [astroMeta ? 'meta generator' : null, astroSrc ? '_astro asset URLs' : null].filter(Boolean),
    };
  }

  // Gatsby
  const gatsbyGlob = typeof window.___gatsby !== 'undefined';
  const gatsbySrc  = scripts.some(s => /gatsby/.test(s));
  if (gatsbyGlob || gatsbySrc) {
    result.gatsby = { signals: [gatsbyGlob ? 'window.___gatsby' : null, gatsbySrc ? 'gatsby script URLs' : null].filter(Boolean) };
  }

  // Shopify
  const shopifyGlob = typeof window.Shopify !== 'undefined';
  const shopifyMeta = !!document.querySelector('meta[name="shopify-checkout-api-token" i]');
  if (shopifyGlob || shopifyMeta) {
    result.shopify = { signals: [shopifyGlob ? 'window.Shopify' : null, shopifyMeta ? 'shopify meta tag' : null].filter(Boolean) };
  }

  // React (standalone — not via Next/Gatsby which already capture it)
  const reactHook = typeof window.__REACT_DEVTOOLS_GLOBAL_HOOK__ !== 'undefined';
  const reactRoot = !!document.querySelector('[data-reactroot]');
  if (!result.nextjs && !result.gatsby && (reactHook || reactRoot)) {
    result.react = { signals: [reactHook ? '__REACT_DEVTOOLS_GLOBAL_HOOK__' : null, reactRoot ? 'data-reactroot attribute' : null].filter(Boolean) };
  }

  // Vue.js
  const vueHook  = typeof window.__vue_devtools_global_hook__ !== 'undefined';
  const vueAttr  = !!document.querySelector('[data-v-app]');
  const vue3glob = typeof window.__VUE__ !== 'undefined';
  if (!result.nuxt && (vueHook || vueAttr || vue3glob)) {
    result.vue = { signals: [vue3glob ? 'window.__VUE__' : null, vueAttr ? 'data-v-app attribute' : null, vueHook ? 'Vue devtools hook' : null].filter(Boolean) };
  }

  // Angular
  const ngVersion = document.querySelector('[ng-version]');
  if (ngVersion) {
    result.angular = { version: ngVersion.getAttribute('ng-version'), signals: ['ng-version attribute'] };
  }

  // Svelte
  const svelteClass = document.querySelector('[class*="svelte-"]');
  if (svelteClass) {
    result.svelte = { signals: ['svelte-* CSS classes'] };
  }

  // Accessibility Overlays / Toolbars (score-neutral detection + widget hygiene hints)
  function overlayHygiene(root) {
    const hints = ['note: overlays do not replace WCAG/BFSG conformance'];
    if (!root) return hints;
    try {
      const aButtons = root.querySelectorAll('a[role="button"]').length;
      if (aButtons > 0) {
        hints.push(`hygiene: ${aButtons} <a role="button"> element(s) instead of <button>`);
      }
      const toggleCandidates = root.querySelectorAll('a[role="button"], button');
      let missingExpanded = 0;
      let missingPressed = 0;
      let duplicateSvgTitle = 0;
      let allCapsLabels = 0;
      for (const el of toggleCandidates) {
        const cls = (el.className || '').toString();
        const isToolbarToggle = /toggle/i.test(cls) || /open|öffnen/i.test(el.textContent || '');
        if (isToolbarToggle && !el.hasAttribute('aria-expanded')) missingExpanded++;
        if (el.getAttribute('data-action-group') === 'toggle' || el.getAttribute('data-action-group') === 'schema') {
          if (!el.hasAttribute('aria-pressed')) missingPressed++;
        }
        const svgTitle = el.querySelector('svg:not([aria-hidden="true"]) title');
        if (svgTitle) {
          const t = (svgTitle.textContent || '').trim().toLowerCase();
          const vis = (el.textContent || '').replace(svgTitle.textContent || '', '').trim().toLowerCase();
          if (t && vis && vis.includes(t)) duplicateSvgTitle++;
        }
        const cs = window.getComputedStyle(el);
        if (cs && cs.textTransform === 'uppercase') allCapsLabels++;
      }
      if (missingExpanded > 0) hints.push(`hygiene: toggle missing aria-expanded (${missingExpanded})`);
      if (missingPressed > 0) hints.push(`hygiene: mode toggle(s) missing aria-pressed (${missingPressed})`);
      if (duplicateSvgTitle > 0) hints.push(`hygiene: ${duplicateSvgTitle} SVG <title> duplicating visible label text`);
      if (allCapsLabels > 0) hints.push(`hygiene: ${allCapsLabels} overlay control(s) styled uppercase`);
    } catch (err) {
      hints.push(`hygiene-error: ${err && err.message ? err.message : String(err)}`);
    }
    return hints;
  }

  const eyeAbleSrc = allSrc.some(s => /eye-able\.com|eyeAble\.js/i.test(s));
  const eyeAbleEl = document.querySelector('#eyeAble_container, .eyeAble_button, [data-eyeable]');
  if (eyeAbleSrc || eyeAbleEl || typeof window.eyeAble !== 'undefined') {
    result.eye_able = {
      signals: [
        eyeAbleSrc ? 'cdn.eye-able.com asset URL' : null,
        eyeAbleEl ? 'Eye-Able DOM widget' : null,
        typeof window.eyeAble !== 'undefined' ? 'window.eyeAble' : null,
      ].filter(Boolean).concat(overlayHygiene(eyeAbleEl)),
    };
  }

  const pojoSrc = allSrc.some(s => /pojo-accessibility/i.test(s));
  const pojoEl = document.querySelector('#pojo-a11y-toolbar, .pojo-a11y-toolbar-toggle');
  if (pojoSrc || pojoEl) {
    result.pojo_accessibility = {
      signals: [
        pojoSrc ? 'pojo-accessibility plugin asset URL' : null,
        pojoEl ? '#pojo-a11y-toolbar element' : null,
      ].filter(Boolean).concat(overlayHygiene(pojoEl)),
    };
  }

  const userwaySrc = allSrc.some(s => /cdn\.userway\.org|userway\.org\/widget/i.test(s));
  const userwayEl = document.querySelector('#userwayAccessibilityIcon, .userway_buttons_wrapper');
  if (userwaySrc || userwayEl) {
    result.userway = {
      signals: [
        userwaySrc ? 'userway.org widget URL' : null,
        userwayEl ? 'UserWay DOM widget' : null,
      ].filter(Boolean).concat(overlayHygiene(userwayEl)),
    };
  }

  const accessibeSrc = allSrc.some(s => /acsbapp\.com|accessibe\.com/i.test(s));
  const accessibeEl = document.querySelector('.acsb-trigger, [data-acsb]');
  if (accessibeSrc || accessibeEl || typeof window.acsbJS !== 'undefined') {
    result.accessibe = {
      signals: [
        accessibeSrc ? 'acsbapp.com/accessibe.com asset URL' : null,
        accessibeEl ? 'accessiBe DOM widget' : null,
        typeof window.acsbJS !== 'undefined' ? 'window.acsbJS' : null,
      ].filter(Boolean).concat(overlayHygiene(accessibeEl)),
    };
  }

  const equalwebSrc = allSrc.some(s => /equalweb\.com|cdn\.equalweb/i.test(s));
  const equalwebEl = document.querySelector('#INDbtnWrap, #INDmenu');
  if (equalwebSrc || equalwebEl || typeof window.interdeal !== 'undefined') {
    result.equalweb = {
      signals: [
        equalwebSrc ? 'equalweb.com asset URL' : null,
        equalwebEl ? 'EqualWeb DOM widget' : null,
        typeof window.interdeal !== 'undefined' ? 'window.interdeal' : null,
      ].filter(Boolean).concat(overlayHygiene(equalwebEl)),
    };
  }

  const audioeyeSrc = allSrc.some(s => /audioeye\.com/i.test(s));
  const audioeyeEl = document.querySelector('#ae_launcher, .ae-player');
  if (audioeyeSrc || audioeyeEl || typeof window.AudioEye !== 'undefined') {
    result.audioeye = {
      signals: [
        audioeyeSrc ? 'audioeye.com asset URL' : null,
        audioeyeEl ? 'AudioEye DOM widget' : null,
        typeof window.AudioEye !== 'undefined' ? 'window.AudioEye' : null,
      ].filter(Boolean).concat(overlayHygiene(audioeyeEl)),
    };
  }

  return result;
})()
