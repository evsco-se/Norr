// Only installed when generic hiding applies. The early stylesheet already
// covers common ad containers, so discover the remaining names at idle.
url => {
  'use strict';
  const hide = Symbol.for('norr.hide');
  if (location.href !== url || window[hide]) return;
  Object.defineProperty(window, hide, {value(css) {
    const style = document.createElement('style');
    style.textContent = css;
    (document.head || document.documentElement).append(style);
  }});

  const limit = 12000;
  const seen = new Set();
  const found = [];
  function add(name) {
    if (name.length > 120 || seen.size >= limit || seen.has(name)) return;
    seen.add(name);
    found.push(name);
  }
  const space = /[\t\n\f\r ]+/;
  function read(element) {
    if (!element.hasAttributes()) return;
    const id = element.id;
    if (id && !/\s/.test(id)) add('#' + id);
    const classes = element.getAttribute('class');
    if (!classes) return;
    if (!space.test(classes)) add('.' + classes);
    else for (const name of classes.split(space)) if (name) add('.' + name);
  }

  // true means a new subtree, false means only this element's id/class changed.
  let pending = new Map([[document.documentElement, true]]);
  // Yield only at the existing time checks. Keep the live NodeIterator
  // between idle slices so detached or moved rows are handled as before.
  function* readBatch(batch) {
    let count = 0;
    for (const [node, subtree] of batch) {
      if (!node.isConnected) continue;
      let parent = node.parentElement;
      while (parent && !batch.get(parent)) parent = parent.parentElement;
      if (parent) continue; // An ancestor already covers the whole subtree.
      const it = subtree && node.firstElementChild
        ? document.createNodeIterator(node, NodeFilter.SHOW_ELEMENT) : null;
      let next = it ? it.nextNode() : node;
      while (next) {
        read(next);
        if (seen.size >= limit) return;
        if (++count === 128) {
          count = 0;
          yield;
        }
        next = it && node.isConnected && it.nextNode();
      }
    }
  }
  function idle() {
    if (window.requestIdleCallback) requestIdleCallback(scan, {timeout: 600});
    else setTimeout(scan, 16);
  }
  let current;
  let scheduled = true;
  function scan(deadline) {
    if (!current) {
      // Start observing just before walking the live tree. Until then all
      // additions will already be included in the pending full scan.
      if (stop && pending.get(document.documentElement)) observe();
      current = readBatch(pending);
      pending = new Map();
    }
    const until = performance.now() + 4;
    while (seen.size < limit) {
      if (current.next().done) {
        current = null;
        break;
      }
      if (performance.now() >= until ||
          (deadline && !deadline.didTimeout && deadline.timeRemaining() < 1)) break;
    }
    // Even 500 names of 120 three-byte characters fit the host's byte limit.
    for (let i = 0; i < found.length; i += 500) {
      window.chrome.webview.postMessage('norr:names:' + found.slice(i, i + 500).join(' '));
    }
    found.length = 0;
    if (seen.size >= limit) {
      observer.disconnect();
      clearTimeout(stop);
      removeEventListener('scroll', scroll, true);
      current = null;
      pending.clear();
      seen.clear();
    } else if (current) idle();
    else {
      scheduled = false;
      if (pending.size) later();
    }
  }
  function later() {
    if (scheduled) return;
    scheduled = true;
    setTimeout(idle, 250);
  }
  function rescan() {
    // A renderer replacing thousands of rows can otherwise keep allocating
    // mutation records for the whole debounce interval. Resume at scan start.
    observer.disconnect();
    pending.clear();
    pending.set(document.documentElement, true);
    later();
  }
  const observer = new MutationObserver(records => {
    if (records.length >= 3000) return rescan();
    for (const record of records) {
      if (record.type === 'attributes') {
        if (!pending.has(record.target)) pending.set(record.target, false);
      } else {
        // Text replacement cannot introduce a selector on a leaf element.
        if (!record.target.firstElementChild) continue;
        const nodes = record.addedNodes;
        if (nodes.length >= 3000) return rescan();
        for (let i = 0; i < nodes.length; ++i) {
          const node = nodes[i];
          if (node.nodeType === 1) pending.set(node, true);
          if (pending.size >= 3000) return rescan();
        }
      }
      if (pending.size >= 3000) return rescan();
    }
    if (pending.size) later();
  });
  let stop, last = 0;
  function observe() {
    observer.observe(document.documentElement, {
      childList: true, subtree: true, attributeFilter: ['class', 'id']
    });
  }
  function watch(ms) {
    clearTimeout(stop);
    stop = setTimeout(() => {
      observer.disconnect();
      stop = 0;
    }, ms);
  }
  function scroll() {
    const now = performance.now();
    if (stop && now - last < 5000) return;
    last = now;
    // Catch up only when there was a gap in observation.
    if (!stop) rescan();
    watch(15000);
  }
  watch(30000);
  addEventListener('scroll', scroll, {passive: true, capture: true});
  idle();
}
