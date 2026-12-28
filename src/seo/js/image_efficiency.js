
    (() => {
        const imgs = Array.from(document.querySelectorAll('img'));
        // Vector images have no resolution, whatever `naturalWidth` says (#1403).
        const svgUrls = new Set(performance.getEntriesByType('resource')
            .filter(e => /^image\/svg\+xml/i.test(e.contentType || '')).map(e => e.name));
        const isSvg = src =>
            /^data:image\/svg/i.test(src) || /\.svgz?([?#]|$)/i.test(src) || svgUrls.has(src);
        return JSON.stringify(imgs.map(img => ({
            src: (img.currentSrc || img.src || '').substring(0, 120),
            naturalWidth: img.naturalWidth || 0,
            naturalHeight: img.naturalHeight || 0,
            displayWidth: img.width || img.clientWidth || 0,
            displayHeight: img.height || img.clientHeight || 0,
            isSvg: isSvg(img.currentSrc || img.src || ''),
        })));
    })()
    