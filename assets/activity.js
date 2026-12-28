// The only information sent out of a frame is a veto or a media transition.
// Edits and potential calls stay protected until the next document. An SPA URL
// change, submit event or a message from a page cannot clear this protection.
(() => {
  const key = Symbol.for("norr.safeToSleep");
  if (document[key] || location.origin === "https://norr.invalid") return;
  // An early navigation may race document-start registration. Missing the
  // first scripts means a call could already exist, so leave this frame awake.
  if (document.readyState !== "loading" || document.scripts.length) return;

  const channel = window.chrome.webview;
  const post = channel.postMessage.bind(channel);
  function send(status) {
    try { post(status); } catch { /* The controller may already be closing. */ }
  }
  let retained = false;
  function retain() {
    if (retained) return;
    retained = true;
    send("norr:media:retain");
  }
  for (const type of ["beforeinput", "input", "change"]) {
    addEventListener(type, event => {
      if (event.isTrusted) retain();
    }, {capture: true, passive: true});
  }

  // Capture the first sign of WebRTC and device use, including a muted call or
  // a screen share. Do not retain streams, devices, peer connections or tracks.
  const rtc = window.RTCPeerConnection;
  if (rtc) {
    const guarded = new Proxy(rtc, {
      construct(target, args, ctor) {
        const peer = Reflect.construct(target, args, ctor);
        retain();
        return peer;
      }
    });
    if (window.webkitRTCPeerConnection === rtc) window.webkitRTCPeerConnection = guarded;
    window.RTCPeerConnection = guarded;
  }
  for (const method of ["getUserMedia", "getDisplayMedia"]) {
    const devices = window.MediaDevices?.prototype;
    if (typeof devices?.[method] !== "function") continue;
    devices[method] = new Proxy(devices[method], {
      apply(target, receiver, args) {
        const result = Reflect.apply(target, receiver, args);
        retain();
        return result;
      }
    });
  }

  // The runtime's IsDocumentPlayingAudio flag excludes silent video. Track
  // transitions without keeping removed players alive or sending progress.
  const playing = new WeakSet();
  let count = 0;
  function playback(event) {
    const media = event.target;
    if (!event.isTrusted || !(media instanceof HTMLMediaElement)) return;
    if (media.paused || media.ended || media.error) {
      if (playing.delete(media) && --count === 0) send("norr:media:paused");
    } else if (!playing.has(media)) {
      playing.add(media);
      if (++count === 1) send("norr:media:playing");
    }
  }
  for (const type of ["play", "playing", "pause", "ended", "emptied", "error"]) {
    addEventListener(type, playback, {capture: true, passive: true});
  }

  // One check when idle, never a timer. Inspect shadow roots, silent players
  // and programmatically edited controls without serializing any field values.
  // Report only a frame count so the host can verify full frame coverage.
  Object.defineProperty(document, key, {
    value() {
      if (retained || count || window.opener || document.pictureInPictureElement ||
          navigator.mediaSession?.playbackState === "playing") return null;
      const roots = [document];
      for (const root of roots) {
        const walk = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT);
        for (let el = walk.nextNode(); el; el = walk.nextNode()) {
          if (el.shadowRoot) roots.push(el.shadowRoot);
          if (el instanceof HTMLMediaElement && !el.paused && !el.ended) return null;
          if (el instanceof HTMLInputElement && el.type !== "hidden") {
            // A checkbox without a value attribute reports "on" even when
            // untouched. Its checked state is what the user can change.
            const toggle = el.type === "checkbox" || el.type === "radio";
            if (toggle ? el.checked !== el.defaultChecked : el.value !== el.defaultValue) return null;
          }
          if (el instanceof HTMLTextAreaElement && el.value !== el.defaultValue) return null;
          if (el instanceof HTMLOptionElement && el.selected !== el.defaultSelected &&
              (el.index !== 0 || el.closest("select")?.multiple)) return null;
        }
      }
      return window.frames.length;
    }
  });
})();
