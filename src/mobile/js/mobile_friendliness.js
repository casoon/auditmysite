
    (() => {
        const result = {
            viewport: {},
            touchTargets: { total: 0, small: 0, crowded: 0 },
            fonts: { base: 16, smallest: 16, legibleCount: 0, totalCount: 0 },
            content: {}
        };

        // Viewport analysis
        const viewport = document.querySelector('meta[name="viewport" i]');
        if (viewport) {
            const content = viewport.getAttribute('content') || '';
            result.viewport.content = content;
            // Keys and values are case-insensitive and may have spaces around
            // `=` (`Width = Device-Width`), as the browser parses them.
            const normalized = content.toLowerCase().replace(/\s*=\s*/g, '=');
            result.viewport.hasDeviceWidth = normalized.includes('width=device-width');
            result.viewport.hasInitialScale = normalized.includes('initial-scale=1');
            result.viewport.isScalable = !normalized.includes('user-scalable=no') &&
                                          !normalized.includes('user-scalable=0');
        }

        // Without a viewport meta tag a phone lays the page out at its ~980 px
        // fallback width and zooms it down to the device: everything measured
        // in layout pixels reaches the eye at deviceWidth / layoutWidth of its
        // size. A responsive page renders 1:1.
        const deviceWidth = window.screen.width;
        const layoutWidth = window.innerWidth;
        const scale = (!viewport && deviceWidth > 0 && layoutWidth > deviceWidth)
            ? deviceWidth / layoutWidth
            : 1;
        result.content.deviceWidth = deviceWidth;
        result.content.layoutWidth = layoutWidth;
        result.content.renderScale = scale;

        // Touch targets analysis
        const interactiveElements = document.querySelectorAll('a, button, input, select, textarea, [onclick], [role="button" i]');
        result.touchTargets.total = interactiveElements.length;
        const smallByContext = {};
        const smallTargetDetails = [];

        // Whether nothing of `el` is visible because it or an ancestor clips
        // it away: `clip`/`clip-path` emptied, or a container of at most 1 px
        // with clipped overflow (a honeypot field, a collapsed menu). Such an
        // `overflow` does not reach an absolutely positioned descendant whose
        // containing block lies further up, nor a fixed one.
        const clippedAway = el => {
            const clips = v => v === 'hidden' || v === 'clip';
            let position = 'static';
            for (let node = el; node; node = node.parentElement) {
                const style = window.getComputedStyle(node);
                const inset = /^inset\(\s*([\d.]+)%/.exec(style.clipPath || '');
                if (inset && parseFloat(inset[1]) >= 50) return true;
                const rectEdges = /^rect\(([^)]*)\)/.exec(style.clip || '');
                if (rectEdges && (style.position === 'absolute' || style.position === 'fixed') &&
                    rectEdges[1].split(/[\s,]+/).filter(Boolean).every(v => Math.abs(parseFloat(v)) <= 1)) return true;
                if (node !== el) {
                    const escapes = position === 'fixed' || (position === 'absolute' && style.position === 'static');
                    if (escapes) continue;
                    if (clips(style.overflowX) || clips(style.overflowY)) {
                        const box = node.getBoundingClientRect();
                        if (box.width <= 1 || box.height <= 1) return true;
                    }
                }
                position = style.position;
            }
            return false;
        };
        const isLarge = (width, height) => width * scale >= 44 && height * scale >= 44;
        // A pseudo-element belongs to its element, so a tap on it activates the
        // element: a link stretched over its card by `::after` is as large as
        // the card (#1405). One that lets pointers through or lies behind the
        // content is decoration.
        const hasLargePseudo = el => {
            const own = window.getComputedStyle(el);
            // The element clips its own positioned pseudo-elements.
            if (own.position !== 'static' && own.overflowX !== 'visible') return false;
            return ['::before', '::after'].some(pseudo => {
                const style = window.getComputedStyle(el, pseudo);
                if (!style.content || style.content === 'none' || style.content === 'normal') return false;
                if (style.position !== 'absolute' && style.position !== 'fixed') return false;
                if (style.display === 'none' || style.visibility !== 'visible' || style.pointerEvents === 'none') return false;
                if (parseInt(style.zIndex, 10) < 0) return false;
                const px = names => names.reduce((sum, name) => sum + (parseFloat(style[name]) || 0), 0);
                const extra = style.boxSizing === 'border-box' ? [0, 0] : [
                    px(['paddingLeft', 'paddingRight', 'borderLeftWidth', 'borderRightWidth']),
                    px(['paddingTop', 'paddingBottom', 'borderTopWidth', 'borderBottomWidth']),
                ];
                return isLarge(parseFloat(style.width) + extra[0], parseFloat(style.height) + extra[1]);
            });
        };
        // A tap on the label of a radio button or checkbox operates the control,
        // so a large enough label is the target (#1413).
        const hasLargeLabel = el => {
            if (el.tagName !== 'INPUT' || (el.type !== 'radio' && el.type !== 'checkbox')) return false;
            return Array.from(el.labels || []).some(label => {
                const box = label.getBoundingClientRect();
                if (window.getComputedStyle(label).pointerEvents === 'none' || clippedAway(label)) return false;
                return isLarge(box.width, box.height) || (box.width > 0 && hasLargePseudo(label));
            });
        };

        interactiveElements.forEach(el => {
            const box = el.getBoundingClientRect();
            // Skip elements that are fully hidden (behind hamburger, display:none, etc.)
            if (box.width === 0 && box.height === 0) return;
            // Skip visually hidden elements (sr-only pattern: clipped to 1×1px)
            if (box.width <= 1 && box.height <= 1) return;
            // Device size: what a finger meets on the phone screen.
            const rect = { width: box.width * scale, height: box.height * scale };
            if ((rect.width < 44 || rect.height < 44) &&
                !clippedAway(el) && !hasLargePseudo(el) && !hasLargeLabel(el)) {
                result.touchTargets.small++;
                // Classify context of small target
                const tag = el.tagName.toLowerCase();
                const parent = el.closest('nav, footer, header, aside, .social, [class*="social"], [class*="lang"]');
                let ctx = 'other';
                if (parent) {
                    const pTag = parent.tagName.toLowerCase();
                    if (pTag === 'nav') ctx = 'navigation';
                    else if (pTag === 'footer') ctx = 'footer';
                    else if (pTag === 'header') ctx = 'header';
                    else if (pTag === 'aside') ctx = 'sidebar';
                    else ctx = 'social/utility';
                } else if (tag === 'input' || tag === 'select' || tag === 'textarea') {
                    ctx = 'form';
                } else if (tag === 'button' || (el.getAttribute('role') || '').toLowerCase() === 'button') {
                    ctx = 'button';
                }
                smallByContext[ctx] = (smallByContext[ctx] || 0) + 1;
                // Capture selector for debugging (up to 10 samples)
                if (smallTargetDetails.length < 10) {
                    let sel = tag;
                    if (el.id) sel = '#' + el.id;
                    else if (el.className && typeof el.className === 'string') {
                        const first = el.className.trim().split(/\s+/)[0];
                        if (first) sel = tag + '.' + first;
                    }
                    smallTargetDetails.push({ selector: sel, width: Math.round(rect.width), height: Math.round(rect.height), context: ctx });
                }
            }
        });
        result.touchTargets.smallByContext = smallByContext;
        result.touchTargets.details = smallTargetDetails;

        // Font analysis
        const textElements = document.querySelectorAll('p, span, a, li, td, th, div, h1, h2, h3, h4, h5, h6');
        let smallestFont = 100;
        // The smallest size only counts text someone can read: an element
        // whose own text is just whitespace or zero-width characters (KaTeX's
        // `span.vlist-s` alignment helpers hold a lone U+200B at 1-2px, #740)
        // renders nothing to read.
        const readable = /[^\s\u200B\u200C\u200D\u2060\uFEFF]/;
        const hasOwnReadableText = el => Array.from(el.childNodes).some(n =>
            n.nodeType === Node.TEXT_NODE && readable.test(n.nodeValue));

        textElements.forEach(el => {
            const style = window.getComputedStyle(el);
            const fontSize = parseFloat(style.fontSize) * scale;
            if (fontSize > 0) {
                result.fonts.totalCount++;
                if (fontSize >= 12) {
                    result.fonts.legibleCount++;
                }
                if (fontSize < smallestFont && hasOwnReadableText(el)) {
                    smallestFont = fontSize;
                }
            }
        });

        result.fonts.smallest = smallestFont < 100 ? smallestFont : 16 * scale;
        result.fonts.base = (parseFloat(window.getComputedStyle(document.body).fontSize) || 16) * scale;

        // Count interactive elements with small font (distinguishes real violations from decorative)
        let smallInteractiveCount = 0;
        document.querySelectorAll('a, button, label, input, select, textarea').forEach(el => {
            const rect = el.getBoundingClientRect();
            if (rect.width === 0 && rect.height === 0) return;
            const style = window.getComputedStyle(el);
            const fontSize = parseFloat(style.fontSize) * scale;
            if (fontSize > 0 && fontSize < 12) smallInteractiveCount++;
        });
        result.fonts.smallInteractiveCount = smallInteractiveCount;

        // Content sizing
        result.content.viewportWidth = window.innerWidth;
        result.content.documentWidth = document.documentElement.scrollWidth;
        // Wider than the device counts as overflow: the page only fits by shrinking.
        result.content.hasHorizontalScroll = document.documentElement.scrollWidth > window.innerWidth
            || scale < 1;

        // Check for responsive images
        const images = document.querySelectorAll('img');
        let responsiveImages = 0;
        images.forEach(img => {
            if (img.srcset || img.sizes || window.getComputedStyle(img).maxWidth === '100%') {
                responsiveImages++;
            }
        });
        result.content.responsiveImages = responsiveImages;
        result.content.totalImages = images.length;

        // Check for media queries (approximate)
        let hasMediaQueries = false;
        for (const sheet of document.styleSheets) {
            try {
                for (const rule of sheet.cssRules) {
                    if (rule.type === CSSRule.MEDIA_RULE) {
                        hasMediaQueries = true;
                        break;
                    }
                }
            } catch (e) {}
            if (hasMediaQueries) break;
        }
        result.content.hasMediaQueries = hasMediaQueries;

        // Check for relative font units (em, rem, %, vw)
        let usesRelativeUnits = false;
        for (const sheet of document.styleSheets) {
            try {
                for (const rule of sheet.cssRules) {
                    if (rule.style && rule.style.fontSize) {
                        const fs = rule.style.fontSize;
                        if (fs.match(/\d+(em|rem|%|vw)/)) {
                            usesRelativeUnits = true;
                            break;
                        }
                    }
                }
            } catch (e) {}
            if (usesRelativeUnits) break;
        }
        result.fonts.usesRelativeUnits = usesRelativeUnits;

        return JSON.stringify(result);
    })()
    