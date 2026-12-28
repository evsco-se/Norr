(origin, token, op, args) => {
  "use strict";
  /*ELEMENTS*/
  const active = () => window === top && location.origin === origin;
  const fail = error => ({ ok: false, error });
  const ok = value => ({ ok: true, value });
  if (!active()) return fail("Webbplatsen har ändrats.");
  if (!Array.isArray(args) || !token || typeof token !== "string") return fail("Ogiltigt anrop.");
  const { allowed, visible, disabled, resolveOption, canClick, interact, change } = createElementTools(active);

  // The page can see and modify everything here. This map only coordinates
  // a script's own overlay across ExecuteScript calls. It grants no access.
  const key = Symbol.for("norr.webbskript.overlays");
  const closed = { button: null, input: "", values: {} };

  function show(config) {
    const { title = "Webbskript", text = "", buttons = [], input, position = "top-left", fields = [], progress } = config ?? {};
    const kinds = ["text", "number", "checkbox", "select", "textarea"];
    if (!Array.isArray(fields) || fields.length > 12 || (fields.length && !buttons.length) ||
        fields.some(f => !f || typeof f.name !== "string" || !f.name || f.name.length > 80 || !kinds.includes(f.type ?? "text") ||
          String(f.label ?? "").length > 120 || (f.type === "select" && (!Array.isArray(f.options) || !f.options.length || f.options.length > 50)))) {
      return fail("Ange högst tolv fält med namn, och typen text, number, checkbox, select eller textarea.");
    }
    if (progress) {
      // Update the same box, so it neither blinks nor jumps back.
      const open = document[key]?.get(token)?.update;
      if (open) { open(progress); return ok(true); }
    }
    if (typeof title !== "string" || title.length > 120 || typeof text !== "string" || text.length > 16384) {
      return fail("Ange en rubrik på högst 120 tecken och en text på högst 16 384 tecken.");
    }
    if (!Array.isArray(buttons) || buttons.length > 6 || new Set(buttons).size !== buttons.length ||
        buttons.some(s => typeof s !== "string" || !s.trim() || s.length > 64)) {
      return fail("Ange högst sex olika knapptexter med 1–64 tecken.");
    }
    if (input !== undefined && (typeof input !== "string" || input.length > 128 || !buttons.length)) {
      return fail("Ange en ledtext på högst 128 tecken och minst en knapp för inmatning.");
    }
    if (!["top-left", "top-right", "bottom-left", "bottom-right"].includes(position)) {
      return fail("Välj top-left, top-right, bottom-left eller bottom-right.");
    }
    const host = document.createElement("div");
    host[key] = true;
    const style = (name, value) => host.style.setProperty(name, value, "important");
    style("all", "initial");
    style("position", "fixed");
    style("display", "block");
    style("z-index", "2147483647");
    style("direction", "ltr");
    for (const edge of position.split("-")) style(edge, "12px");
    const shadow = host.attachShadow({ mode: "closed" });
    const css = new CSSStyleSheet();
    css.replaceSync(`
      * { box-sizing: border-box; min-width: 0 }
      section {
        width: min(328px, 100vw - 24px); max-height: calc(100vh - 24px);
        display: flex; flex-direction: column; overflow: auto; overscroll-behavior: contain;
        background: #1d1e29; color: #f2f1fc; color-scheme: dark; border-radius: 14px;
        border: 1px solid #494b5d; box-shadow: 0 8px 34px #090a164d, 0 2px 6px #090a1629;
        font: 14px/1.45 "Segoe UI Variable", "Segoe UI", sans-serif;
        scrollbar-color: #505267 transparent; scrollbar-width: thin; overflow-wrap: anywhere;
      }
      header { display: flex; gap: 10px; align-items: center; padding: 9px 10px 9px 13px;
        background: #282a38; touch-action: none; user-select: none; cursor: grab }
      header::before { content: ""; flex: 0 0 10px; height: 15px;
        background: radial-gradient(circle, #c3acff 1px, transparent 1.5px) 0 0 / 5px 5px }
      header:active { cursor: grabbing }
      strong { font-size: 15px; font-weight: 625; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; flex: 1 }
      p { margin: 0; padding: 13px 15px; white-space: pre-wrap; overflow: auto; min-height: 48px; user-select: text }
      input, button { font: inherit; color: inherit; border: 1px solid transparent; border-radius: 8px }
      input { margin: 12px 14px 0; padding: 7px 10px; background: #11121a; border-color: #4a4b60 }
      small { margin: 6px 14px 0; color: #b7b7cb }
      footer { display: flex; flex-wrap: wrap; gap: 7px; padding: 13px 14px; justify-content: flex-end }
      .fields { display: grid; gap: 11px; padding: 13px 14px 0; overflow: auto }
      p + .fields { padding-top: 0 }
      .fields label { display: grid; gap: 4px; font-size: 13px }
      .fields label.check { display: flex; align-items: center; gap: 8px }
      .fields :is(input, select, textarea) { margin: 0; width: 100%; font: inherit; color: inherit; padding: 7px 10px;
        background: #11121a; border: 1px solid #4a4b60; border-radius: 8px }
      .fields input[type=checkbox] { width: 16px; height: 16px; accent-color: #c3acff }
      .fields textarea { min-height: 70px; resize: vertical }
      .bar { height: 7px; margin: 0 15px 15px; border-radius: 4px; background: #3a3c4e; overflow: hidden }
      .bar i { display: block; height: 100%; width: 0; background: #c3acff; transition: width .2s }
      p + footer { padding-top: 0 }
      p + input { margin-top: 0 }
      button { background: #333543; padding: 6px 12px; font-size: 13px; font-weight: 600; cursor: pointer }
      header button { font: 20px/1 "Segoe UI", sans-serif; width: 28px; height: 28px; padding: 0; background: transparent }
      button:hover { background: #46495d }
      footer button:first-child { background: #c3acff; color: #1d1531 }
      footer button:first-child:hover { background: #d3c2ff }
      :focus-visible { outline: 2px solid #c3acff; outline-offset: 2px }
    `);
    shadow.adoptedStyleSheets = [css];
    function element(tag, value) {
      const node = document.createElement(tag);
      if (value !== undefined) node.textContent = value;
      return node;
    }
    const card = element("section");
    const header = element("header");
    card.lang = "sv";
    card.setAttribute("role", buttons.length ? "dialog" : "status");
    card.setAttribute("aria-label", title || "Webbskript");
    const close = element("button", "×");
    close.type = "button";
    close.setAttribute("aria-label", "Stäng");
    header.append(element("strong", title || "Webbskript"), close);
    card.append(header);
    let update;
    if (progress) {
      const line = element("p");
      const track = element("div");
      const fill = element("i");
      track.className = "bar";
      track.append(fill);
      card.append(line, track);
      update = ({ text: label, value, max }) => {
        const part = Math.max(0, Math.min(1, value / max || 0));
        line.textContent = String(label).slice(0, 500) + "  " + Math.round(part * 100) + " %";
        fill.style.width = part * 100 + "%";
      };
      update(progress);
    }
    if (text) card.append(element("p", text));
    const inputs = [];
    if (fields.length) {
      const box = element("div");
      box.className = "fields";
      for (const { name, label, type = "text", options = [], value } of fields) {
        const control = element(type === "select" || type === "textarea" ? type : "input");
        if (control.localName === "input") control.type = type;
        for (const option of type === "select" ? options : []) control.append(element("option", String(option).slice(0, 200)));
        if (type === "checkbox") control.checked = !!value;
        else if (value != null) control.value = String(value).slice(0, 2000);
        if (type !== "select") control.autocomplete = "off";
        if (type === "text" || type === "textarea") control.maxLength = 2000;
        const row = element("label");
        const caption = element("span", String(label || name));
        if (type === "checkbox") { row.className = "check"; row.append(control, caption); } else row.append(caption, control);
        inputs.push([name, () => type === "checkbox" ? control.checked : type === "number" ? (control.value === "" ? null : control.valueAsNumber) : control.value]);
        box.append(row);
      }
      card.append(box, element("small", "Skriv inga lösenord eller andra hemligheter här."));
    }
    const values = () => Object.fromEntries(inputs.map(([name, read]) => [name, read()]));
    let field;
    if (input !== undefined) {
      field = element("input");
      field.placeholder = input;
      field.setAttribute("aria-label", input || "Svar");
      field.autocomplete = "off";
      field.maxLength = 2000;
      card.append(field, element("small", "Skriv inga lösenord eller andra hemligheter här."));
    }
    if (buttons.length) {
      const actions = element("footer");
      for (const label of buttons) {
        const button = element("button", label);
        button.type = "button";
        button.addEventListener("click", () => finish({ button: label, input: field?.value || "", values: values() }));
        actions.append(button);
      }
      card.append(actions);
    }
    shadow.append(card);
    close.addEventListener("click", () => finish(closed));
    card.addEventListener("keydown", event => {
      event.stopPropagation();
      if (event.key === "Escape") finish(closed);
    });
    card.addEventListener("click", event => event.stopPropagation());

    let drag;
    const clamp = (x, y) => {
      const bounds = host.getBoundingClientRect();
      style("right", "auto");
      style("bottom", "auto");
      style("left", Math.max(0, Math.min(x, innerWidth - bounds.width)) + "px");
      style("top", Math.max(0, Math.min(y, innerHeight - bounds.height)) + "px");
    };
    header.addEventListener("pointerdown", event => {
      if (event.target === close || event.button || !event.isPrimary) return;
      const bounds = host.getBoundingClientRect();
      header.setPointerCapture(event.pointerId);
      drag = { x: event.clientX - bounds.left, y: event.clientY - bounds.top };
    });
    header.addEventListener("pointermove", event => {
      if (!drag || !header.hasPointerCapture(event.pointerId)) return;
      clamp(event.clientX - drag.x, event.clientY - drag.y);
      // Keep the requested corner pinned on resize until the user moves it.
      window.addEventListener("resize", resize);
    });
    header.addEventListener("lostpointercapture", () => { drag = null; });
    const resize = () => {
      const bounds = host.getBoundingClientRect();
      clamp(bounds.left, bounds.top);
    };
    const overlays = document[key] ??= new Map();
    function dispose() {
      window.removeEventListener("resize", resize);
      window.removeEventListener("pagehide", dispose);
      host.remove();
      overlays.delete(token);
    }
    function finish(result) {
      dispose();
      if (buttons.length) overlays.set(token, { result });
    }
    overlays.get(token)?.dispose?.();
    document.documentElement.append(host);
    overlays.set(token, { host, dispose, update });
    shadow.querySelector(".fields :is(input, select, textarea)")?.focus();
    window.addEventListener("pagehide", dispose);
    return ok(true);
  }

  // Never read control values, even when the script reads a containing div.
  // Limit text traversal as well as result size on very large pages.
  const privateText = "input, textarea, select, [role=textbox], [contenteditable], script, style, noscript, template";
  let remaining = 12000;
  function snapshot(el, limit) {
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    let text = "";
    while (text.length < limit && remaining > 0 && walker.nextNode()) {
      --remaining;
      const parent = walker.currentNode.parentElement;
      if (parent.closest(privateText) || !visible(parent)) continue;
      text += walker.currentNode.data.slice(0, limit - text.length) + " ";
    }
    const href = el instanceof HTMLAnchorElement && /^https?:$/.test(el.protocol) &&
      !el.username && !el.password && el.hasAttribute("href") && el.href.length <= 2048 ? el.href : "";
    return { tag: el.localName.slice(0, 80), id: el.id.slice(0, 256), text: text.trim().replace(/\s+/g, " "), href };
  }

  try {
    if (op === "title") return ok(document.title.slice(0, 1024));
    if (op === "overlay") return show(args[0]);
    const [selector, value] = args;
    if (typeof selector !== "string" || !selector.trim() || selector.length > 512) {
      return fail("Ange en CSS-väljare på högst 512 tecken.");
    }
    let candidates;
    try {
      candidates = document.querySelectorAll(selector);
    } catch {
      return fail("Ogiltig CSS-väljare.");
    }
    if (op === "table") {
      const table = [...candidates].find(el => el instanceof HTMLTableElement && visible(el));
      if (!table) return fail("Hittade ingen synlig tabell.");
      const cells = row => [...row.cells].map(cell => snapshot(cell, 500).text);
      const lines = [...table.rows].filter(visible).slice(0, 1000).map(cells).filter(row => row.some(Boolean));
      const heads = table.querySelector("th") ? lines.shift() : lines[0]?.map((_, i) => "Kolumn " + (i + 1));
      const rows = [];
      let bytes = 0;
      for (const line of lines) {
        const row = {};
        line.forEach((text, i) => { row[heads[i] || "Kolumn " + (i + 1)] = text; });
        bytes += JSON.stringify(row).length * 2;
        if (bytes > 200000) break;
        rows.push(row);
      }
      return ok(rows);
    }
    const reads = op === "one" || op === "all";
    const results = [];
    let found, size = 0;
    for (const el of candidates) {
      if (el[key] || !visible(el)) continue;
      if (!reads) {
        if (found) return fail("Flera synliga träffar. Välj ett unikt ID eller en mer exakt väljare.");
        found = el;
        continue;
      }
      if (!allowed(el, "highlight") && el !== document.body) continue;
      const item = snapshot(el, op === "one" ? 5000 : 1000);
      if (op === "one") return ok(item);
      size += new TextEncoder().encode(JSON.stringify(item)).length + 1;
      if (size > 47000) break;
      results.push(item);
      if (results.length >= 100 || !remaining) break;
    }
    if (reads) return ok(op === "one" ? null : results);
    if (!found) return fail("Hittade inget synligt element.");
    if (disabled(found) || !allowed(found, op)) return fail("Skyddat eller otillgängligt element.");
    switch (op) {
      case "highlight":
        found.scrollIntoView({ block: "nearest", inline: "nearest" });
        found.animate([{ outline: "3px solid #00a78d", outlineOffset: "3px" },
                       { outline: "3px solid transparent", outlineOffset: "7px" }], 2400);
        break;
      case "scroll":
        found.scrollIntoView({ block: "center", behavior: "smooth" });
        break;
      case "click":
        if (!canClick(found)) return fail("Klicket är spärrat av säkerhetsskäl.");
        interact(() => found.click());
        break;
      case "fill": {
        if (typeof value !== "string" || value.length > 2000) return fail("Ange högst 2 000 tecken.");
        if (!found.matches("input, textarea") || !["text", "search", "textarea"].includes(found.type)) {
          return fail("Välj ett vanligt text- eller sökfält.");
        }
        const proto = found instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
        change(found, proto, "value", value);
        break;
      }
      case "select": {
        if (typeof value !== "string" || !value.trim() || value.length > 256) return fail("Ange ett alternativ.");
        const { option, error, retry } = resolveOption(found, value, true);
        if (!option) return fail(error || retry);
        change(found, HTMLSelectElement.prototype, "selectedIndex", option.index);
        break;
      }
      default:
        return fail("Okänd åtgärd.");
    }
    return ok(true);
  } catch {
    return fail("Sidan tillät inte åtgärden.");
  }
}
