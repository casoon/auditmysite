(function () {
    // Remembers how every focusable element and what can carry its focus
    // indicator look while nothing is focused, so each Tab step can tell what
    // the focus changed: a permanent card shadow is no indicator, one that
    // appears with the focus is (#1392). `focus_indicator.js` asks
    // `window.__amsFocusState.judge`; `focus_baseline_remove.js` drops it.
    var MAX_FOCUSABLES = 1500;
    var MAX_DESCENDANTS = 40;
    var baseline = new WeakMap();

    function clear(color) {
        return color === 'transparent' || /^rgba\(.*,\s*0\)$/.test(color);
    }
    // The lines and shadows a focus ring is made of.
    function ring(style) {
        var parts = [style.boxShadow];
        parts.push(style.outlineStyle === 'none' || clear(style.outlineColor)
            ? '' : style.outlineStyle + style.outlineWidth + style.outlineColor);
        ['Top', 'Right', 'Bottom', 'Left'].forEach(function (side) {
            var width = style['border' + side + 'Width'];
            var color = style['border' + side + 'Color'];
            parts.push(width === '0px' || clear(color) ? '' : style['border' + side + 'Style'] + width + color);
        });
        return parts.join('|');
    }
    function look(style) {
        return [
            style.backgroundColor, style.backgroundImage, style.backgroundSize, style.backgroundPosition,
            style.color, style.textDecorationLine, style.textDecorationColor, style.textDecorationStyle,
            style.textDecorationThickness, style.opacity, style.visibility, style.display, style.filter,
            style.transform, style.clip, style.clipPath, style.fill, style.stroke,
        ].join('|');
    }
    function read(node) {
        return [null, '::before', '::after'].map(function (pseudo) {
            var style = window.getComputedStyle(node, pseudo);
            if (pseudo && (!style.content || style.content === 'none' || style.content === 'normal')) {
                return { ring: '', look: '' };
            }
            return {
                ring: ring(style),
                look: look(style) + (pseudo ? '|' + style.content + style.width + style.height : ''),
            };
        });
    }
    function withDescendants(node) {
        return [node].concat(Array.from(node.querySelectorAll('*')).slice(0, MAX_DESCENDANTS));
    }
    // What belongs to the control itself: its content, its labels and, for
    // an input, the siblings that draw it (`input:focus + .box`).
    function ownParts(el, withoutSelf) {
        var parts = withoutSelf ? [] : withDescendants(el);
        Array.from(el.labels || []).forEach(function (label) {
            parts = parts.concat(withDescendants(label));
        });
        if (el.tagName === 'INPUT') {
            for (var next = el.nextElementSibling, i = 0; next && i < 3; next = next.nextElementSibling, i++) {
                parts = parts.concat(withDescendants(next));
            }
        }
        return parts.filter(function (part) { return !withoutSelf || part !== el; });
    }
    function ancestors(el) {
        var list = [];
        for (var n = el.parentElement; n && n !== document.body && n !== document.documentElement; n = n.parentElement) {
            list.push(n);
        }
        return list;
    }

    Array.from(document.querySelectorAll(
        'a[href], area[href], button, input:not([type="hidden"]), select, textarea, summary, iframe, ' +
        '[tabindex], [contenteditable], audio[controls], video[controls]'
    )).slice(0, MAX_FOCUSABLES).forEach(function (el) {
        ownParts(el, false).concat(ancestors(el)).forEach(function (node) {
            if (!baseline.has(node)) baseline.set(node, read(node));
        });
    });

    function differs(node, key) {
        var before = baseline.get(node);
        return !!before && read(node).some(function (now, i) { return now[key] !== before[i][key]; });
    }
    window.__amsFocusState = {
        // 'changed': the control, its label or an ancestor's outline, shadow
        // or border looks different than without focus. 'unchanged': nothing
        // does. 'unclear': the element was not there before the walk, or only
        // an ancestor's colours changed, which may have another cause.
        judge: function (el, withoutSelf) {
            if (!baseline.has(el)) return 'unclear';
            var parts = ownParts(el, withoutSelf);
            var around = ancestors(el);
            if (parts.some(function (n) { return differs(n, 'ring') || differs(n, 'look'); })) return 'changed';
            if (around.some(function (n) { return differs(n, 'ring'); })) return 'changed';
            if (around.some(function (n) { return differs(n, 'look'); })) return 'unclear';
            return 'unchanged';
        },
    };
    return true;
})()
