async ({ active, signal, finish, allowed, labelledBy, buttons, clean, buttonText,
         visible, disabled, resolveOption, canClick, interact, change }, steps) => {
  // A wrapping label can contain a dropdown or textarea. Match the label
  // itself without treating option names or the initial text as its caption.
  function labelText(label) {
    const walker = document.createTreeWalker(label, NodeFilter.SHOW_TEXT);
    const parts = [];
    while (walker.nextNode()) {
      const node = walker.currentNode;
      if (!node.parentElement.closest('input, textarea, select, button, script, style, [hidden], [aria-hidden=true]')) {
        parts.push(node.data);
      }
    }
    return clean(parts.join(''));
  }

  // Only CSS steps interpret selectors. Treat literal IDs, names, etc. as
  // data, including punctuation, quotes, and IDs starting with a number.
  function locator({ by = "css", selector }) {
    const term = clean(selector);
    switch (by) {
      case "css": return { query: selector };
      case "id": return { query: "#" + CSS.escape(selector.replace(/^#/, "")) };
      case "name":
      case "placeholder":
      case "testid": {
        const attr = by === "testid" ? "data-testid" : by;
        return { query: "[" + attr + '="' + CSS.escape(selector) + '"]' };
      }
      case "button": return {
        query: buttons,
        matches: el => clean(buttonText(el)) === term
      };
      case "label": return {
        query: "[aria-label], [aria-labelledby], input, textarea, select, button",
        matches: el => clean(el.getAttribute("aria-label")) === term || clean(labelledBy(el)) === term ||
          Array.from(el.labels || []).some(label => labelText(label) === term)
      };
      default: throw Error("Okänt söksätt");
    }
  }

  const ambiguous = "Flera synliga träffar. Välj ett unikt ID eller en mer exakt väljare.";
  function resolve(step, target) {
    let found;
    for (const candidate of document.querySelectorAll(target.query)) {
      if (!visible(candidate) || (target.matches && !target.matches(candidate))) continue;
      if (found) return { error: ambiguous };
      found = candidate;
    }
    if (!found) return { missing: true, retry: "Hittade inget synligt element." };
    if (disabled(found)) return { retry: "Elementet är inte aktiverat." };
    if (!allowed(found, step.kind)) return { error: "Skyddat eller otillgängligt element." };
    if (step.kind === "select") return resolveOption(found, step.value);
    return { el: found };
  }

  const pause = ms => new Promise(resolve => {
    const done = () => {
      clearTimeout(timer);
      signal.removeEventListener("abort", done);
      resolve();
    };
    const timer = setTimeout(done, ms);
    signal.addEventListener("abort", done, { once: true });
  });
  let number = 0, skipped = 0;
  const fail = reason => finish(false, "Steg " + number + ": " + reason);

  // Validate all CSS syntax before any interaction. Resolve elements again
  // for every step so earlier clicks may replace or insert controls.
  const targets = [];
  for (const [index, step] of steps.entries()) {
    if (!step.selector) continue;
    try {
      const target = locator(step);
      document.querySelector(target.query);
      targets[index] = target;
    } catch {
      return finish(false, "Ogiltig väljare i steg " + (index + 1) + ".");
    }
  }

  for (const step of steps) {
    number++;
    if (!active()) return fail("Webbplatsen ändrades.");
    const { kind, selector, value } = step;
    if (!selector && kind === "wait") {
      await pause(Number(value));
      continue;
    }
    const autoWait = ["click", "fill", "select", "focus", "wait"].includes(kind);
    const deadline = performance.now() + (step.timeout ?? (autoWait ? 5000 : 0));
    let result;
    while (active()) {
      result = resolve(step, targets[number - 1]);
      const left = deadline - performance.now();
      if (!result.retry || left <= 0) break;
      await pause(Math.min(140, left));
    }
    if (!active()) return fail("Webbplatsen ändrades.");
    if (result.missing && step.optional) {
      skipped++;
      continue;
    }
    if (result.error || result.retry) return fail(result.error || result.retry);
    const { el, option } = result;

    switch (kind) {
      case "wait":
        break;
      case "hide":
        el.style.setProperty("display", "none", "important");
        break;
      case "highlight":
        el.scrollIntoView({ block: "nearest", inline: "nearest" });
        el.animate([{ outline: "3px solid #00a78d", outlineOffset: "3px" },
                    { outline: "3px solid transparent", outlineOffset: "7px" }], 2400);
        break;
      case "scroll":
        el.scrollIntoView({ block: "center", behavior: "smooth" });
        break;
      case "click":
        if (!canClick(el)) return fail("Klicket är spärrat av säkerhetsskäl.");
        interact(() => el.click());
        break;
      case "focus":
        interact(() => el.focus());
        if (active() && document.activeElement !== el) return fail("Elementet kan inte få fokus.");
        break;
      case "select":
        change(el, HTMLSelectElement.prototype, "selectedIndex", option.index);
        break;
      case "fill": {
        if (!el.matches('input, textarea') || !["text", "search", "textarea"].includes(el.type)) {
          return fail("Välj ett vanligt text- eller sökfält.");
        }
        const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
        change(el, proto, "value", value);
        break;
      }
      default:
        return fail("Okänd åtgärd.");
    }
  }
  if (!active()) return fail("Webbplatsen ändrades.");
  const summary = (number - skipped) + " av " + number + " steg kördes.";
  finish(true, "Klart! " + summary + (skipped ? " Övriga mål saknades." : ""));
}
