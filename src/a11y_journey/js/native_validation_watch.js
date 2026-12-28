function () {
    // The browser shows its validation message for the first invalid field and
    // focuses it, unless a handler cancels the "invalid" event. The one other
    // source of that event is checkValidity(), which shows nothing.
    const root = this.getRootNode();
    const invalid = [];
    let checking = 0;
    const record = (event) => {
        if (!checking) invalid.push({ event, field: event.target });
    };
    root.addEventListener('invalid', record, true);
    const checks = [HTMLFormElement, HTMLInputElement, HTMLSelectElement, HTMLTextAreaElement]
        .map((type) => ({ proto: type.prototype, original: type.prototype.checkValidity }));
    checks.forEach(({ proto, original }) => {
        proto.checkValidity = function () {
            checking++;
            try { return original.call(this); } finally { checking--; }
        };
    });
    return function messageShown() {
        root.removeEventListener('invalid', record, true);
        checks.forEach(({ proto, original }) => { proto.checkValidity = original; });
        return invalid.some(({ event, field }) =>
            !event.defaultPrevented && root.activeElement === field);
    };
}
