(operation, site, token, steps) => {
  "use strict";
  window.dispatchEvent(new Event("norr:cancel-steps"));
  const controller = new AbortController();
  const { signal } = controller;
  const active = () => !signal.aborted && window === top && location.origin === site;
  const finish = (ok, text, by) => {
    if (signal.aborted) return;
    controller.abort();
    window.chrome.webview.postMessage(JSON.stringify({ norr: token, ok, text, by }));
  };
  const cancel = () => finish(false, "Avbrutet.");
  window.addEventListener("norr:cancel-steps", cancel, { signal });
  window.addEventListener("pagehide", cancel, { signal });
  const timer = setTimeout(() => finish(false, "Tidsgränsen på 30 sekunder nåddes."), 30000);
  signal.addEventListener("abort", () => clearTimeout(timer));

  /*ELEMENTS*/
  try {
    if (!active()) return cancel();
    Promise.resolve(operation({ active, signal, finish, ...createElementTools(active, signal) }, steps))
      .catch(() => finish(false, "Sidan tillät inte åtgärden."));
  } catch {
    finish(false, "Sidan tillät inte åtgärden.");
  }
}
