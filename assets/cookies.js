// Called by the host only for the selected tab when the user has opted in.
(expectedPage) => {
    'use strict';
    if (window !== window.top || location.href !== expectedPage) return;

    const cancelEvent = 'norr:stop-cookie-scan';
    window.dispatchEvent(new Event(cancelEvent));

    // Do not accept twice, including when a user reopens their preferences.
    const handled = Symbol.for('norr.cookieChoiceMade');
    if (document[handled]) return;
    // On large YouTube pages, avoid repeated substring searches across
    // every id and class in the feed. Keep checks for actual consent dialogs.
    const youtube = /^(?:(?:www|m|music)\.)?youtube\.com$/.test(location.hostname);
    const needsDescription = 'dialog, [role="dialog"], [role="alertdialog"], #wcpConsentBannerCtrl';
    const containers = [
        '#onetrust-banner-sdk', '#CybotCookiebotDialog', '#didomi-notice',
        '#qc-cmp2-container', '.cky-consent-container', '.cmplz-cookiebanner',
        '.cc-window', '#cookie-law-info-bar', '#cookie-notice', '#cookiebanner',
        '.cookie-notice', '.cookiebanner', '#cookie_banner', '.cookie_banner',
        '#uc-main-dialog', '[data-testid="uc-default-wall"]',
        ...(youtube ? ['ytd-consent-bump-v2-lightbox', 'yt-consent-bump-v2-lightbox'] : [
        '[id*="cookie-banner" i]', '[class*="cookie-banner" i]',
        '[id*="cookie-consent" i]', '[class*="cookie-consent" i]',
        '[id*="cookieconsent" i]', '[class*="cookieconsent" i]',
        '[aria-label*="cookie" i]']),
        needsDescription
    ].join(',');
    const widgetButtons = [
        // GitHub's WCP widget labels the all-cookies action simply "Accept".
        '#wcpConsentBannerCtrl button[type="button"]',
        '#onetrust-accept-btn-handler', '#CybotCookiebotDialogBodyLevelButtonLevelOptinAllowAll',
        '#didomi-notice-agree-button', '[data-cky-tag="accept-button"]',
        '[data-testid="uc-accept-all-button"]', '.cmplz-accept', '.cc-allow'
    ].join(',');
    const cookieWords = /\b(?:cookies?|kakor|kakorna|kakfiler|kakinställningar)\b/i;
    // Text next to inline controls can run together ("terms of useAccept all").
    // Reject mixed agreements even when no whitespace separates the elements.
    const otherTerms = /terms\s*(?:of\s*(?:service|use)|(?:and|&)\s*conditions)|användarvillkor|köpvillkor|avtalsvillkor|tjänstevillkor/i;
    const accept = /^(?:(?:accept|allow)(?: all)?(?: cookies)?|(?:godkänn|acceptera|tillåt)(?: alla)?(?: cookies| kakor)?)$/i;
    const normalize = s => (s || '').replace(/\s+/g, ' ').trim();

    function usable(button) {
        if (button.closest('a[href], [hidden], [inert], [aria-hidden="true"], [aria-disabled="true"]')
            || button.matches(':disabled, [disabled]') || button.isContentEditable
            || (button.form && button.type !== 'button')) return false;
        if (!button.checkVisibility?.({checkOpacity: true, checkVisibilityCSS: true})) return false;
        const {x, y, width, height} = button.getBoundingClientRect();
        if (width < 4 || height < 4) return false;
        const root = button.getRootNode();
        const cx = x + width / 2, cy = y + height / 2;
        if (root.host && document.elementFromPoint(cx, cy) !== root.host) return false;
        return button.contains(root.elementFromPoint(cx, cy));
    }

    const controls = 'button, input[type="button"], [role="button"]';
    function describesCookies(box) {
        const label = box.getAttribute('aria-label') || '';
        // innerText may force synchronous layout. Eliminate unrelated
        // dialogs using DOM text first, then verify the visible wording.
        if (!cookieWords.test(label) && !/cookie|kakor|kakfil|kakinställning/i.test(box.textContent)) return false;
        const context = normalize(box.innerText) + ' ' + label;
        if (!cookieWords.test(context) || otherTerms.test(context) || otherTerms.test(box.textContent)) return false;
        if (!box.matches(needsDescription)
            || /cookie|kakor|kakinställningar/i.test([box.id, box.className, label].join(' '))) return true;

        // A button followed by a footer can read as "Accept all Cookie policy".
        // Require independent evidence in the dialog's own visible description.
        const walker = document.createTreeWalker(box, NodeFilter.SHOW_TEXT);
        const description = [];
        while (walker.nextNode()) {
            const node = walker.currentNode;
            const parent = node.parentElement;
            if (parent.closest(controls + ', a, footer, [hidden], [aria-hidden="true"]')) continue;
            if (parent.checkVisibility?.({checkOpacity: true, checkVisibilityCSS: true})) {
                description.push(node.textContent);
            }
        }
        const text = normalize(description.join(' '));
        return /^(?:cookies\b|kakor\b)|\b(?:uses?|using|använder(?: oss av)?)\s+(?:(?:optional|valfria)\s+)?(?:cookies|kakor)\b/i.test(text);
    }

    function findButton(root) {
        // Avoid matching all consent-container substrings on a page with
        // no controls. Shadow roots are still checked separately below.
        if (!root.querySelector(controls)) return;
        for (const box of root.querySelectorAll(containers)) {
            if (box === document.body || box === document.documentElement) continue;
            const buttons = box.querySelectorAll(controls);
            if (!buttons.length || !describesCookies(box)) continue;
            for (const button of buttons) {
                const text = normalize(button.tagName === 'INPUT' ? button.value : button.innerText);
                const aria = normalize(button.getAttribute('aria-label'));
                // Never use a partial label match such as "accept all invitations".
                if (!accept.test(text || aria) || (aria && !accept.test(aria))) continue;
                if (/^(accept|allow|godkänn|acceptera|tillåt)$/i.test(text || aria)
                    && !button.matches(widgetButtons)) continue;
                if (usable(button)) return button;
            }
        }
    }

    // A few bounded checks catch late-loading notices without a permanent observer.
    const delays = [150, 300, 550, 1000, 1500, 2500, 4000, 5000];
    let timer;
    function stop() {
        clearTimeout(timer);
        window.removeEventListener(cancelEvent, stop);
        window.removeEventListener('pagehide', stop);
        document.removeEventListener('visibilitychange', stop);
        document.removeEventListener('pointerdown', manualChoice, true);
        document.removeEventListener('keydown', manualChoice, true);
    }
    function manualChoice(event) {
        if (event.isTrusted && event.composedPath().some(node =>
            node.matches?.(containers) && (!node.matches(needsDescription) || describesCookies(node)))) {
            document[handled] = true;
            stop();
        }
    }
    function scan() {
        // A same-document URL update can precede a delayed banner. The initial
        // URL check guards injection and pagehide stops retries on navigation.
        if (document.hidden || document[handled]) return stop();
        let button = findButton(document);
        // Check a few known consent widget hosts without walking every shadow tree.
        if (!button) {
            for (const host of document.querySelectorAll('#usercentrics-root, #usercentrics-cmp-ui, #cmpwrapper')) {
                if (host.shadowRoot) button = findButton(host.shadowRoot);
                if (button) break;
            }
        }
        if (button) {
            stop();
            document[handled] = true;
            button.click();
        } else if (delays.length) {
            timer = setTimeout(scan, delays.shift());
        } else {
            stop();
        }
    }
    window.addEventListener(cancelEvent, stop);
    window.addEventListener('pagehide', stop);
    document.addEventListener('visibilitychange', stop);
    document.addEventListener('pointerdown', manualChoice, true);
    document.addEventListener('keydown', manualChoice, true);
    scan();
}
