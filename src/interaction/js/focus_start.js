(function () {
    // Move the sequential focus navigation starting point to the start of
    // the document, so the next Tab reaches the first element of the tab
    // sequence. Earlier steps (clicks, scrolling, focus checks) leave it
    // anywhere on the page, and blurring alone does not reset it.
    var body = document.body;
    if (!body) return false;
    var active = document.activeElement;
    if (active && active !== body && typeof active.blur === 'function') active.blur();
    var marker = document.createElement('ams-focus-start');
    marker.setAttribute('tabindex', '-1');
    body.insertBefore(marker, body.firstChild);
    marker.focus({ preventScroll: true });
    var moved = document.activeElement === marker;
    marker.remove();
    return moved;
})()
