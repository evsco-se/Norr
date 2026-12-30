// Shared guards for visual steps and the JavaScript page API.
function createElementTools(active, signal) {
  const sensitive = /password|passwd|passcode|\b(pass|pwd|user|key)\b|lösenord|inlogg|logga ?in|user.?name|login|sign.?in|account|credential|secret|token|(?:api|private|access).?key|auth|otp|one.time|engångskod|pin\b|2fa|mfa|verify|verifi|credit|debit|card|kort|cvv|cvc|iban|bank|billing|payment|betal|cc-|e.?mail|e.?post|phone|telefo|address|adress|personnummer|ssn|birth|födelse|säkerhet|security/i;
  const privateFields = 'input[type=password],input[type=file],[autocomplete^="cc-"],[autocomplete="one-time-code"]';
  const describe = el => ["id", "name", "autocomplete", "placeholder", "aria-label", "title", "data-testid"]
    .map(key => el.getAttribute(key) || "").join(" ");
  const labelledBy = el => (el.getAttribute("aria-labelledby") || "").split(/\s+/).slice(0, 12)
    .map(id => id && document.getElementById(id)?.textContent || "").join(" ").trim();
  function allowed(el, kind) {
    if (!(el instanceof HTMLElement) || !el.isConnected || el.isContentEditable ||
        el.closest("html > head, script, style, iframe, object, embed, [inert], [hidden], [aria-disabled=true], [aria-hidden=true]") ||
        el.matches("html, body, :disabled") || el.closest(privateFields)) return false;
    const field = el.closest("input, textarea, select, [role=textbox]");
    if (field) {
      const text = field.matches("textarea, input") && ["text", "search", "textarea"].includes(field.type);
      const dropdown = field instanceof HTMLSelectElement && !field.multiple;
      const button = field instanceof HTMLInputElement && field.type === "button";
      if (!(text || dropdown || button) || (kind === "click" && !button) ||
          field.readOnly || !["", "on", "off"].includes(field.autocomplete) ||
          sensitive.test(describe(field)) || sensitive.test(labelledBy(field))) return false;
      for (const label of field.labels || []) {
        // Inspect only the text of the label itself. A wrapping label can
        // also contain the initial contents of a textarea.
        for (const child of label.childNodes) {
          if (child.nodeType === Node.TEXT_NODE && sensitive.test(child.data)) return false;
        }
      }
    }
    const label = el.closest("label");
    if (label?.control && !field) return false;
    const form = el.form || el.closest("form");
    if (form && (form.querySelector(privateFields) || sensitive.test(describe(form)) ||
        Array.from(form.elements).some(control => control.matches(privateFields)))) return false;
    if (kind === "click") {
      if (el.closest("a, label, [formaction], button[type=submit], button[type=reset]") ||
          el.matches("form, input:not([type=button]), textarea, select") ||
          (el instanceof HTMLButtonElement && el.type !== "button" && el.form)) return false;
    }
    return true;
  }

  const unsafe = /delete|erase|remove|destroy|radera|ta bort|buy|purchase|order|pay|checkout|köp|betala|beställ|confirm|bekräft|submit|send|skicka|publish|publicera|save|spara|subscribe|prenumerera|donate|transfer|upload|download|ladda (upp|ner)|sign.?in|log.?in|logga|logout|password|lösenord|cancel|avbryt|accept|godkänn|allow|tillåt|access|authorize|permission|consent|install|reset/i;
  const buttons = 'button, input[type="button"], [role=button], [role=tab], [role=switch], summary';
  const clean = text => (text || "").normalize("NFC").trim().replace(/\s+/g, " ").toLowerCase();
  const buttonText = el => el instanceof HTMLInputElement ? el.getAttribute("value") : el.innerText;
  const visible = el => el instanceof HTMLElement && el.isConnected &&
    !el.closest('[hidden], [inert], [aria-hidden=true]') &&
    el.checkVisibility({checkOpacity: true, checkVisibilityCSS: true}) &&
    el.getClientRects().length > 0;
  const disabled = el => el.matches(":disabled") || !!el.closest("[aria-disabled=true]");

  // Keep identifiers literal in the editor even when the CSS lookup needs escaping.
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

  function resolveOption(found, value, matchValue = false) {
    if (!(found instanceof HTMLSelectElement) || found.multiple) {
      return { error: "Välj en rullista med ett val." };
    }
    const wanted = clean(value);
    let option;
    for (const item of found.options) {
      if (item.closest("[hidden]") || (clean(item.label) !== wanted && !(matchValue && item.value === value))) continue;
      if (option) return { error: matchValue ? "Flera alternativ matchar." : "Flera alternativ har samma text." };
      option = item;
    }
    if (!option || disabled(option)) return { retry: "Alternativet saknas eller är inaktiverat." };
    return { el: found, option };
  }

  function canClick(el) {
    const control = el.closest(buttons) || el;
    if (!allowed(control, "click") || !visible(control) ||
        control.querySelector("input,textarea,select") || el.closest("[contenteditable]")) return false;
    const caption = [describe(el), describe(control), labelledBy(control), buttonText(control)].join(" ");
    return !unsafe.test(caption);
  }

  // Catch synchronous submissions caused by site handlers. Do not intercept
  // the user's own actions during waits, and always remove the listener.
  const preventSubmit = event => {
    event.preventDefault();
    event.stopImmediatePropagation();
  };
  function interact(action) {
    window.addEventListener("submit", preventSubmit, { capture: true, signal });
    try {
      action();
    } finally {
      window.removeEventListener("submit", preventSubmit, true);
    }
  }
  function change(el, proto, property, value) {
    interact(() => {
      Object.getOwnPropertyDescriptor(proto, property).set.call(el, value);
      el.dispatchEvent(new Event("input", { bubbles: true }));
      if (active() && allowed(el)) el.dispatchEvent(new Event("change", { bubbles: true }));
    });
  }

  return { allowed, sensitive, locatorFor, labelledBy, buttons, clean, buttonText, visible, disabled, resolveOption, canClick, interact, change };
}
