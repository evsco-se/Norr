// The host installs this only on protected YouTube pages, before the player loads.
() => {
    'use strict';
    const watched = new WeakMap();
    const adState = '.ad-showing, .ad-interrupting, #shorts-player.ad-created';
    const skip = ':is(button, [role="button"]):is(.ytp-skip-ad-button, .ytp-ad-skip-button-modern, .ytp-ad-skip-button)';

    function usable(button) {
        if (button.matches(':disabled, [disabled]') || button.form
            || button.closest('a, [href], [hidden], [inert], [aria-hidden="true"], [aria-disabled="true"]')) return false;
        if (!button.checkVisibility?.({checkOpacity: true, checkVisibilityCSS: true})) return false;
        const {x, y, width, height} = button.getBoundingClientRect();
        if (width < 4 || height < 4) return false;
        const hit = document.elementFromPoint(x + width / 2, y + height / 2);
        return hit && button.contains(hit) && !hit.closest('a, [href]');
    }

    function watch(player) {
        if (!player) return;
        const recheck = watched.get(player);
        if (recheck) return recheck();

        let pending = 0, clicked = new WeakSet(), inAd = false;
        function schedule() {
            if (inAd && !pending) pending = setTimeout(check, 90);
        }
        watched.set(player, schedule);
        const controls = new MutationObserver(schedule);
        function check() {
            pending = 0;
            if (!player.isConnected || !player.matches(adState)) return;
            const button = Array.from(player.querySelectorAll(skip)).find(usable);
            if (button && !clicked.has(button)) {
                clicked.add(button);
                button.click();
            }
        }

        // Watch only the player class during normal playback. An ad may reveal
        // its skip control later, or reuse the same control for the next break.
        function sync() {
            const showing = player.matches(adState);
            if (inAd === showing) return;
            inAd = showing;
            if (inAd) {
                controls.observe(player, {
                    childList: true, subtree: true, attributes: true,
                    attributeFilter: ['class', 'style', 'disabled', 'hidden', 'inert', 'aria-hidden', 'aria-disabled']
                });
                player.addEventListener('transitionend', schedule);
                // An overlay outside the player can disappear without a DOM
                // change here. Capture non-bubbling media events only during ads.
                player.addEventListener('timeupdate', schedule, true);
                schedule();
            } else {
                controls.disconnect();
                player.removeEventListener('transitionend', schedule);
                player.removeEventListener('timeupdate', schedule, true);
                clearTimeout(pending);
                pending = 0;
                clicked = new WeakSet();
            }
        }
        new MutationObserver(sync).observe(player, {attributeFilter: ['class']});
        sync();
    }

    // YouTube replaces players on in-page navigations. Use navigation and
    // media lifecycle events instead of observing every change in the feed.
    function discover() {
        watch(document.getElementById('movie_player'));
        watch(document.getElementById('shorts-player'));
    }
    for (const event of ['DOMContentLoaded', 'yt-navigate-finish', 'yt-player-updated', 'pageshow']) {
        window.addEventListener(event, discover, true);
    }
    function mediaReady(event) {
        if (event.target instanceof HTMLVideoElement) {
            watch(event.target.closest('.html5-video-player, #movie_player, #shorts-player'));
        }
    }
    document.addEventListener('loadstart', mediaReady, true);
    document.addEventListener('loadedmetadata', mediaReady, true);
    document.addEventListener('playing', mediaReady, true);
    discover();
}
