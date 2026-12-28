    (() => {
        // Browsers enforce a meta policy only when the tag is in the <head>.
        const metas = document.querySelectorAll('head meta[http-equiv="content-security-policy" i][content]');
        return JSON.stringify(Array.from(metas, meta => meta.getAttribute('content').trim()).filter(Boolean));
    })()
