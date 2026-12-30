function() {
        // Whether the image is too small to show anything a text could describe: a side
        // of at most 10 CSS pixels (a border graphic, a rule) or a single pixel (a
        // spacer), and nothing depends on its alternative. False when that is not
        // known, for example before the image has loaded.
        const MAX_SIDE = 10;
        const box = this.getBoundingClientRect();
        if (!this.complete || !this.naturalWidth || !box.width || !box.height) return false;
        const pixel = this.naturalWidth === 1 && this.naturalHeight === 1;
        if (Math.min(box.width, box.height) > MAX_SIDE && !pixel) return false;
        if (this.useMap || this.onclick) return false;
        // As the only content of a control the image is its name.
        const control = this.closest('a[href], button, summary, label, [role="button"], [role="link"], [role="menuitem"], [role="tab"]');
        if (!control) return true;
        const named = (name) => (control.getAttribute(name) || '').trim() !== '';
        return control.textContent.trim() !== '' || named('aria-label') || named('aria-labelledby')
            || Array.from(control.querySelectorAll('img[alt]')).some((img) => img.alt.trim() !== '');
    }
