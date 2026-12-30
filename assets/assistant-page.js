(origin, op, token) => {
  "use strict";
  const active = () => window === top && location.origin === origin && /^https?:\/\//.test(origin);
  if (!active()) return null;

  // Like overlays, this state lives in an untrusted page. It grants no
  // privileges. Only the host polls for data, never a page-initiated message.
  const key = Symbol.for("norr.assistant.recording");
  const empty = {steps: [], active: false};
  if (op !== "summary" && op !== "targets") {
    if (!token || typeof token !== "string") return null;
    const current = document[key];
    if (op === "poll" || op === "stop" || op === "cancel") {
      return current?.token === token ? current.read(op) : empty;
    }
    if (op !== "start") return null;
    current?.read("cancel");
  }

  /*ELEMENTS*/
  const {allowed, visible, canClick, buttons, sensitive, locatorFor} = createElementTools(active);
  const editable = "[contenteditable], [role=combobox], [role=listbox], [role=option], [aria-haspopup=listbox]";
  const privateContent = editable + ", input, textarea, select, option, output, datalist, " +
    "[role=textbox], [role=searchbox], script, style, noscript, iframe, object, embed, template";
  const skip = privateContent + ", form, label, button, nav, [role=navigation], [role=dialog]";
  const url = /(?:(?:\b[a-z][a-z0-9+.-]*:)?\/\/|\b(?:www\.|mailto:|tel:|data:))\S+/gi;
  const tidy = text => text.replace(url, "").replace(/\s+/g, " ").trim();
  // Walk visible text nodes instead of serializing HTML or a whole subtree.
  // In particular a label can wrap a select or a pre-filled textarea.
  function readText(root, limit, excluded) {
    if (!root) return {text: "", truncated: false};
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    let text = "", seen = 0, block;
    while (walker.nextNode()) {
      if (++seen > 12000) return {text, truncated: true};
      const {parentElement: el, data} = walker.currentNode;
      if (!visible(el) || el.isContentEditable || el.closest(excluded)) continue;
      const part = tidy(data.slice(0, limit + 1));
      if (part) {
        const line = el.closest("p, li, div, section, article, h1, h2, h3, h4, h5, h6, tr, pre");
        text += (text ? line === block ? " " : "\n" : "") + part;
        block = line;
      }
      if (text.length > limit || data.length > limit + 1) {
        return {text: text.slice(0, limit).replace(/[\ud800-\udbff]$/, ""), truncated: true};
      }
    }
    return {text, truncated: false};
  }
  if (op === "summary") {
    for (const main of document.querySelectorAll("main, [role=main]")) {
      if (visible(main) && !main.closest(skip)) return readText(main, 12000, skip);
    }
    const articles = document.querySelectorAll("article");
    if (articles.length === 1 && visible(articles[0]) && !articles[0].closest(skip)) {
      return readText(articles[0], 12000, skip);
    }
    return readText(document.body, 12000, skip);
  }

  const fields = "textarea, input:not([type]), input[type=text], input[type=search]";
  const headings = "h1, h2, h3, h4, h5, h6, [role=heading]";
  function describe(el, kind) {
    if (!visible(el) || el.closest(editable) || !allowed(el, kind) || (kind === "click" && !canClick(el))) return null;
    const locator = locatorFor(el);
    if (!locator || sensitive.test(locator.selector) || locator.selector.search(url) >= 0) return null;
    const caption = kind === "fill" || kind === "select" ? el.labels?.[0] : el;
    const label = tidy(el.getAttribute("aria-label") || readText(caption, 100, privateContent).text ||
      el.getAttribute("placeholder") || "").slice(0, 100).replace(/[\ud800-\udbff]$/, "");
    if (sensitive.test(label)) return null;
    return op === "targets" ? {kind, ...locator, label} : {kind, ...locator};
  }
  if (op === "targets") {
    const targets = [];
    let seen = 0;
    for (const el of document.querySelectorAll([buttons, fields, "select", headings].join(", "))) {
      if (++seen > 500 || targets.length === 50) break;
      const kind = el.matches(fields) ? "fill" : el.matches("select") ? "select" :
        el.matches(buttons) ? "click" : "highlight";
      const target = describe(el, kind);
      if (target) targets.push(target);
    }
    return {targets};
  }

  const controller = new AbortController();
  const {signal} = controller;
  const steps = [];
  let lastField, timer;
  function clear() {
    controller.abort();
    clearTimeout(timer);
    if (document[key] === recording) delete document[key];
  }
  function finish() {
    controller.abort();
    clearTimeout(timer);
    // Let the next poll pick up the final snapshot even after auto-stop.
    timer = setTimeout(clear, 15000);
  }
  const recording = {
    token,
    read(action) {
      if (action !== "poll" || signal.aborted) clear();
      return action === "cancel" ? empty : {steps: steps.slice(), active: !signal.aborted};
    }
  };
  function capture(event) {
    if (!event.isTrusted || signal.aborted || !(event.target instanceof Element)) return;
    if (!active()) return clear();
    let el = event.target;
    let kind;
    if (event.type === "click") {
      el = el.closest(buttons);
      if (!el) return;
      kind = "click";
    } else {
      // Capture the field once per edit, never keystrokes or its value.
      if (el === lastField) return;
      if (event.type === "input" && el.matches(fields)) kind = "fill";
      else if (event.type === "change" && el.matches("select")) kind = "select";
      else return;
    }
    const step = describe(el, kind);
    if (!step) return;
    lastField = kind === "click" ? null : el;
    steps.push(step);
    if (steps.length === 30) finish();
  }
  document[key] = recording;
  for (const type of ["click", "input", "change"]) {
    window.addEventListener(type, capture, {capture: true, passive: true, signal});
  }
  window.addEventListener("pagehide", clear, {signal});
  timer = setTimeout(finish, 180000);
  return recording.read("poll");
}
