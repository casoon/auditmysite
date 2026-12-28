(function() {
    var el = document.activeElement;
    while (el && el.shadowRoot && el.shadowRoot.activeElement) el = el.shadowRoot.activeElement;
    if (!el || el === document.body || el === document.documentElement) return 'ambiguous';
    var state = window.__amsFocusState;
    // A transparent input whose label is what people see: its own outline is
    // as invisible as the input (#1401).
    var labelStandsIn = __LABEL_STANDS_IN__;
    var cs = window.getComputedStyle(el);
    if (!labelStandsIn) {
        var hasOutline = cs.outlineStyle !== 'none' && cs.outlineWidth !== '0px';
        if (hasOutline || cs.boxShadow !== 'none') return 'detected';
    }
    var judged = state ? state.judge(el, labelStandsIn) : 'unclear';
    if (judged === 'changed') return 'detected';
    if (judged === 'unclear') return 'ambiguous';
    if (!labelStandsIn && cs.borderWidth !== '0px') return 'ambiguous';
    return 'not_detected';
})()
