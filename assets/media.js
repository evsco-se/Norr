// Executed on a user command, in the document that owns each player. No
// cloning, fetching URLs or replacing players (including MSE and live video).
function media(action, probe, expected) {
  const pip = action === 'pip';
  const exiting = pip && document.pictureInPictureElement;
  let best, score = 0;
  function consider(video) {
    if (!video.videoWidth || !video.videoHeight || video.error) return;
    const rect = video.getBoundingClientRect();
    const width = Math.min(innerWidth, rect.right) - Math.max(0, rect.left);
    const height = Math.min(innerHeight, rect.bottom) - Math.max(0, rect.top);
    const visible = width > 0 && height > 0 &&
      video.checkVisibility?.({visibilityProperty: true, opacityProperty: true}) !== false;
    const area = visible ? width * height : 0;
    const playing = !video.paused && !video.ended;
    // Custom player controls often cover the video with a sibling overlay.
    const wrapper = video.parentElement;
    const pointed = video.matches(':hover') || (visible && wrapper?.matches(':hover') &&
      wrapper !== document.body && wrapper.clientWidth <= rect.width + 2 &&
      wrapper.clientHeight <= rect.height + 2);
    const rank = (pointed ? 16 : 0) + (playing ? 8 : 0) + (visible ? 4 : 0) +
      (playing && !video.muted && video.volume ? 2 : 0) + area / (area + 1);
    if (!best || rank > score) {
      best = video;
      score = rank;
    }
  }
  // Also visit open shadow trees, e.g. custom elements with their own player.
  const roots = exiting ? [] : [document];
  for (const root of roots) {
    for (const el of root.querySelectorAll('*')) {
      if (el instanceof HTMLVideoElement) consider(el);
      if (el.shadowRoot) roots.push(el.shadowRoot);
    }
  }
  if (probe) return exiting ? 100 : best ? score + 1 : 0;

  // Return data only to the host's ExecuteScript callback. A web message
  // from a page can never start Cast or specify a network destination.
  if (action === 'chromecast') {
    const source = best?.currentSrc || '';
    const declared = best && [...best.querySelectorAll('source')].find(el => el.src === source);
    const mime = declared?.type || best?.getAttribute('type') || '';
    return {
      page: location.href, source, mime,
      position: best && !best.ended && Number.isFinite(best.duration) &&
        Number.isFinite(best.currentTime) ? best.currentTime : 0,
      protected: !!(best?.mediaKeys || best?.disableRemotePlayback)
    };
  }
  if (action === 'pauseLocal') {
    if (best && location.href === expected.page && best.currentSrc === expected.source)
      best.pause();
    return;
  }

  const report = status => window.chrome.webview.postMessage('norr:media:' + status);
  // WebView2 doesn't forward transient user activation into every iframe.
  // Let the user confirm inside the player when it needs a local gesture.
  function confirmInPlayer() {
    return new Promise(resolve => {
      const button = document.createElement('button');
      button.type = 'button';
      button.textContent = pip ? 'Öppna bild-i-bild' : 'Casta video';
      button.popover = 'auto';
      button.style.cssText = 'all:initial;position:fixed;inset:0;margin:auto;box-sizing:border-box;' +
        'width:max-content;max-width:100%;height:max-content;padding:10px 18px;cursor:pointer;' +
        'font:600 14px "Segoe UI",sans-serif;border-radius:20px;text-align:center;' +
        'box-shadow:0 2px 16px #0007;color:#20192f;background:#c3acff';
      const timer = setTimeout(() => finish(false), 15000);
      function finish(accepted) {
        clearTimeout(timer);
        button.remove();
        resolve(accepted);
      }
      button.addEventListener('click', event => {
        if (event.isTrusted) {
          event.stopPropagation();
          finish(true);
        }
      });
      button.addEventListener('toggle', e => { if (e.newState === 'closed') finish(false); });
      best.scrollIntoView({block: 'nearest', inline: 'nearest'});
      document.documentElement.append(button);
      if (button.showPopover) button.showPopover();
      else button.style.zIndex = '2147483647';
      button.focus({preventScroll: true});
    });
  }

  async function run() {
    if (exiting) return document.exitPictureInPicture();
    if (!best) return 'missing';
    if (pip && (!document.pictureInPictureEnabled || !best.requestPictureInPicture)) return 'failed';
    if (!pip && (best.disableRemotePlayback || typeof best.remote?.prompt !== 'function')) return 'failed';
    if (!navigator.userActivation.isActive && !(await confirmInPlayer())) return;
    if (!best.isConnected) return 'missing';
    if (!pip) {
      try {
        await best.remote.prompt();
      } catch (error) {
        if (error.name === 'NotAllowedError' || error.name === 'AbortError') return;
        throw error;
      }
      if (best.remote.state !== 'disconnected') {
        report('casting');
        best.remote.addEventListener('disconnect', () => report('disconnected'), {once: true});
      }
      return;
    }
    // A player's opt-out is a UI hint. Honor the user's explicit choice only
    // while this video is in PiP. The engine still enforces Permissions Policy.
    const hint = best.getAttribute('disablepictureinpicture');
    const restore = () => {
      if (hint !== null && !best.disablePictureInPicture)
        best.setAttribute('disablepictureinpicture', hint);
    };
    if (hint !== null) best.removeAttribute('disablepictureinpicture');
    try {
      await best.requestPictureInPicture();
      if (!document.pictureInPictureElement) {
        restore();
        return;
      }
      report('pip');
      best.addEventListener('leavepictureinpicture', () => {
        restore();
        report('inline');
      }, {once: true});
    } catch (error) {
      restore();
      throw error;
    }
  }
  run().then(result => report(result || 'done'), () => report('failed'));
  return true;
}
