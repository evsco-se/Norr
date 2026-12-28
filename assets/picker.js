({ signal, active, allowed, finish }, steps) => {
  const kind = steps?.[0]?.kind || "highlight";
  const button = "button, input[type=button], summary, [role=button], [role=tab], [role=switch]";
  const prompts = {
    click: "Välj en knapp",
    fill: "Välj ett textfält",
    select: "Välj en rullista",
    focus: "Välj ett fält eller en knapp"
  };

  // Only collect a locator on the final trusted click. Keep identifiers
  // literal in the editor even when the CSS lookup needs escaping.
  function locatorFor(target) {
    for (const [attribute, by] of [["id", "id"], ["data-testid", "testid"], ["name", "name"]]) {
      const value = target.getAttribute(attribute);
      if (!value || value.length > 160 || value !== value.trim() ||
          /[\x00-\x1f\x7f-\x9f]/.test(value) || (by === "id" && value.startsWith("#"))) continue;
      const matches = document.querySelectorAll('[' + attribute + '="' + CSS.escape(value) + '"]');
      if (matches.length === 1 && matches[0] === target) return { by, selector: value };
    }

    // Keep a structural fallback for controls without a unique identifier.
    const parts = [];
    for (let el = target; el && parts.length < 32; el = el.parentElement) {
      if (/^[A-Za-z_][A-Za-z0-9_-]{0,47}$/.test(el.id) &&
          document.querySelectorAll("#" + el.id).length === 1) {
        parts.unshift("#" + el.id);
        break;
      }
      const tag = el.localName;
      if (!/^[a-z][a-z0-9-]*$/.test(tag)) return null;
      let index = 1;
      for (let sibling = el.previousElementSibling; sibling; sibling = sibling.previousElementSibling) {
        if (sibling.localName === tag) index++;
      }
      parts.unshift(tag + ":nth-of-type(" + index + ")");
      if (document.querySelectorAll(parts.join(" > ")).length === 1) break;
    }
    const selector = parts.join(" > ");
    if (selector.length > 512) return null;
    const matches = document.querySelectorAll(selector);
    return matches.length === 1 && matches[0] === target ? { by: "css", selector } : null;
  }

  // Keep the pointer in the top-level document even over embedded frames.
  // Resolve the underlying target at each event so scrolling still works.
  const shield = document.createElement("div");
  shield.style.cssText = "position:fixed;inset:0;z-index:2147483647;cursor:crosshair;pointer-events:auto!important";
  const hint = document.createElement("span");
  hint.style.cssText = "position:fixed;top:14px;left:50%;transform:translateX(-50%);white-space:nowrap;" +
    "font:600 13px Segoe UI,sans-serif;color:#f2f1fc;background:#252733;padding:9px 16px;" +
    "border:1px solid #c3acff;border-radius:20px;box-shadow:0 3px 14px #0004";
  hint.textContent = (prompts[kind] || "Klicka för att välja") + "  ·  Esc avbryter";
  const box = document.createElement("div");
  box.style.cssText = "position:fixed;pointer-events:none!important;display:none;box-sizing:border-box;" +
    "background:#00bda322;border:2px solid #00a78d;border-radius:4px;z-index:2147483647";
  shield.append(box, hint);
  document.documentElement.appendChild(shield);
  signal.addEventListener("abort", () => shield.remove(), { once: true });

  const options = { capture: true, signal, passive: false };
  const block = event => {
    event.preventDefault();
    event.stopImmediatePropagation();
  };
  const element = event => {
    let el = shield.contains(event.target)
      ? document.elementsFromPoint(event.clientX, event.clientY).find(node => !shield.contains(node))
      : event.target;
    if (!(el instanceof Element)) return null;
    // An icon, SVG path or span inside a button belongs to the button.
    if (kind === "inspect") {
      // Selecting the caption or icon of a control should yield its usable ID.
      el = el.closest(button + ", a[href]") || el;
    } else if (kind === "click") {
      if (el.closest("a, label, [formaction], [aria-disabled=true]")) return null;
      el = el.closest(button) || el;
      if (el.closest("[href]") || el.matches("input:not([type=button]), textarea, select, form, button[type=submit], button[type=reset]") ||
          (el instanceof HTMLButtonElement && el.form && el.type !== "button")) return null;
    } else if (kind === "fill" || kind === "select" || kind === "focus") {
      const control = el.closest("label")?.control;
      if (control) el = control;
      if (kind === "fill" && !el.matches("textarea, input[type=text], input[type=search], input:not([type])")) return null;
      if (kind === "select" && !el.matches("select")) return null;
      if (kind === "focus") el = el.closest("input, textarea, select, [tabindex], " + button) || el;
    }
    while (el && !(el instanceof HTMLElement)) el = el.parentElement;
    return el && allowed(el, kind === "inspect" ? "highlight" : kind) ? el : null;
  };
  for (const type of ["pointerdown", "pointerup", "mousedown", "mouseup", "auxclick", "contextmenu"]) {
    window.addEventListener(type, block, options);
  }
  window.addEventListener("pointermove", event => {
    if (!active()) return finish(false, "Webbplatsen ändrades.");
    const el = element(event);
    if (!el) {
      box.style.display = "none";
      return;
    }
    const rect = el.getBoundingClientRect();
    Object.assign(box.style, { display: "block", top: rect.top + "px", left: rect.left + "px",
      width: rect.width + "px", height: rect.height + "px" });
  }, options);
  window.addEventListener("keydown", event => {
    if (event.key === "Escape") {
      block(event);
      finish(false, "Valet avbröts.");
    }
  }, options);
  window.addEventListener("click", event => {
    block(event);
    if (!event.isTrusted) return;
    try {
      if (!active()) return finish(false, "Webbplatsen ändrades.");
      const el = element(event);
      if (!el) return finish(false, "Elementet är skyddat eller passar inte åtgärden.");
      const locator = locatorFor(el);
      if (locator) return finish(true, locator.selector, locator.by);
    } catch { /* The target may have disappeared. */ }
    finish(false, "Hittade ingen entydig väljare. Ange ett id eller en CSS-väljare.");
  }, options);
}
