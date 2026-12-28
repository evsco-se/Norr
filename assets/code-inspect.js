// Turn what the user pointed at into a CSS selector.
function pickedCss(by, text) {
  // An ID can start with a digit or contain CSS punctuation. Use a quoted
  // attribute selector for literals that cannot follow # without escapes.
  let css = '';
  if (by === 'css') css = text;
  else if (by === 'id' && /^[a-zA-Z_][\w-]*$/.test(text)) css = '#' + text;
  else {
    const attr = {id: 'id', name: 'name', testid: 'data-testid'}[by];
    const quote = text.includes('"') ? "'" : '"';
    if (attr && !text.includes(quote) && !/[\\<>\x00-\x1f]/.test(text)) {
      css = '[' + attr + '=' + quote + text + quote + ']';
    }
  }
  if (!css) toast(tr('Det valda attributet innehåller specialtecken. Ange en annan CSS-väljare.'));
  return css;
}

// Build a snippet from a locator. The drawer never executes the preview.
function codeInspect(insert, pick) {
  const actions = [
    ['one', tr('Läs första'), 'eye', tr('Första synliga träffen')],
    ['all', tr('Läs alla'), 'tabs', tr('Upp till 100 träffar')],
    ['highlight', tr('Markera'), 'target', tr('Rulla fram och markera ett element i några sekunder.')],
    ['click', tr('Klicka'), 'bolt', tr('Klicka på en unik knapp. Länkar och skicka-knappar är spärrade.')],
    ['wait', tr('Vänta'), 'moon', tr('Vänta tills elementet syns')],
    ['fill', tr('Fyll i'), 'edit', tr('Text till ett vanligt text- eller sökfält')],
    ['select', tr('Välj i lista'), 'chevronDown', tr('Alternativets text eller värde')],
    ['scroll', tr('Rulla till'), 'down', tr('Rulla tills ett unikt element hamnar mitt på sidan.')]
  ];
  let method = 'one';
  let source = '';
  const pickButton = btn([icon('target', 15), tr('Välj på sidan')], () => pick());
  pickButton.dataset.inspect = 'pick';
  const selector = h('input', {type: 'text', maxlength: 512, autocomplete: 'off', spellcheck: 'false',
    placeholder: '#visa-mer, h1, .pris', 'aria-label': tr('CSS-väljare'), onInput: preview});
  const methods = h('div', {class: 'inspect-methods', role: 'group', 'aria-label': tr('Åtgärd')},
    actions.map(([op, title, symbol, hint]) => {
      const button = btn([icon(symbol, 14), title], () => choose(op), 'inspect-method');
      button.dataset.method = op;
      button.title = hint;
      return button;
    }));
  const prop = h('select', {'aria-label': tr('Vad ska läsas?'), onChange: preview},
    [['', tr('Alla egenskaper')], ['text', tr('Text')], ['href', tr('Länkadress')], ['id', 'ID'], ['tag', tr('Taggnamn')]]
      .map(([value, name]) => h('option', {value}, name)));
  const timeout = h('input', {type: 'number', min: 0, max: 120000, step: 1, value: '5000',
    'aria-label': tr('Väntetid i millisekunder'), onInput: preview});
  const values = {
    fill: h('input', {maxlength: 2000, autocomplete: 'off', placeholder: tr('Text att fylla i. Lämna tomt för att rensa.'),
      'aria-label': tr('Text att fylla i'), onInput: preview}),
    select: h('input', {maxlength: 256, autocomplete: 'off', placeholder: tr('Alternativets text eller värde'),
      'aria-label': tr('Alternativets text eller värde'), onInput: preview})
  };
  const options = h('div', {class: 'inspect-options row'});
  const code = h('code', {'aria-label': tr('Förhandsvisning av kod'), dir: 'ltr'});
  const add = btn([icon('plus', 14), tr('Infoga')], () => { if (source) insert(source); }, 'btn primary');
  add.dataset.inspect = 'insert';
  const node = h('div', {class: 'code-inspect'},
    h('style', {}, `
      .code-inspect { display: grid; gap: 7px; grid-template-columns: minmax(0, 1fr); container-type: inline-size }
      .code-inspect .row { gap: 7px }
      .code-inspect .btn, .code-inspect input:not([type=checkbox],[type=radio]), .code-inspect select {
        height: 29px; min-height: 29px; font-size: 12.5px; padding: 3px 9px; border-radius: 5px;
      }
      .code-inspect .inspect-css { flex: 1; position: relative; display: flex; align-items: center }
      .code-inspect .inspect-css span { position: absolute; left: 10px; font-size: 11px; color: var(--accent);
        font-weight: 650; pointer-events: none }
      .code-inspect .inspect-css input[type=text] { padding-left: 39px; font-family: "Cascadia Mono", Consolas, monospace }
      .code-inspect .inspect-methods { display: grid; grid-template-columns: repeat(4, minmax(0,1fr)); gap: 4px }
      .code-inspect .inspect-method {
        display: flex; align-items: center; justify-content: center; gap: 6px; height: 27px; padding: 2px 3px;
        border: 1px solid var(--line); background: #21232e; color: #d3d5e6; border-radius: 5px; font-size: 12px;
      }
      .code-inspect .inspect-method[aria-pressed=true] { border-color: #9c87d6; color: #e5dbff; background: #393051 }
      .code-inspect .inspect-method svg { color: var(--muted) }
      .code-inspect .inspect-method[aria-pressed=true] svg { color: var(--accent) }
      .code-inspect .inspect-options { min-height: 29px; color: var(--muted); font-size: 12px }
      .code-inspect .inspect-options select { width: auto; margin-left: auto; color: var(--text) }
      .code-inspect input[type=number] { width: 96px; margin-left: auto }
      .code-inspect .inspect-options input { color: var(--text) }
      .code-inspect code { flex: 1; padding: 5px 8px; border-radius: 5px; white-space: pre; overflow-x: auto;
        scrollbar-width: thin; color: #e2e8ff; background: #10111a; user-select: text;
        font: 12.5px/19px "Cascadia Mono", Consolas, monospace }
      .code-inspect code.hint { color: var(--muted); font: 12px/19px "Segoe UI", sans-serif; white-space: normal }
      .code-inspect .key { color: #d3b0ff }
      .code-inspect .fn { color: #8ed3ff }
      .code-inspect .string { color: #a4e7c6 }
      .code-inspect .number { color: #ffc98f; display: inline; font: inherit; letter-spacing: inherit }
      /* Leave room for longer localized action names. */
      .code-inspect:not(:lang(sv)) .inspect-method { height: auto; min-height: 27px; white-space: normal }
      @container (max-width: 470px) {
        .code-inspect:is(:lang(de), :lang(es), :lang(fr)) .inspect-methods { grid-template-columns: repeat(2, minmax(0, 1fr)) }
      }
      @container (max-width: 368px) {
        .code-inspect .inspect-method svg { display: none }
        .code-inspect .inspect-options { flex-wrap: wrap }
      }
      @container (max-width: 285px) {
        .code-inspect .inspect-methods { grid-template-columns: repeat(2, minmax(0, 1fr)) }
        .code-inspect .inspect-bar { flex-wrap: wrap }
        .code-inspect .inspect-css { flex-basis: 100% }
      }
    `),
    h('div', {class: 'row inspect-bar'}, h('label', {class: 'inspect-css'}, h('span', {}, 'CSS'), selector), pickButton),
    methods, options, h('div', {class: 'row'}, code, add));

  function choose(op) {
    method = op;
    for (const button of methods.children) button.setAttribute('aria-pressed', button.dataset.method === op);
    const hint = actions.find(([key]) => key === op)[3];
    if (op === 'one' || op === 'all') options.replaceChildren(hint, prop);
    else if (op === 'wait') options.replaceChildren(hint, timeout, 'ms');
    else if (op === 'fill' || op === 'select') options.replaceChildren(values[op]);
    else options.replaceChildren(hint);
    preview();
  }

  function preview() {
    const css = selector.value.trim();
    const notice = message => {
      add.disabled = true;
      source = '';
      code.className = 'hint';
      code.textContent = message;
    };
    if (!css) return notice(tr('Välj ett element på sidan eller ange en CSS-väljare.'));
    try {
      document.createDocumentFragment().querySelector(css);
    } catch {
      return notice(tr('Kontrollera CSS-väljaren.'));
    }
    const args = [JSON.stringify(css)];
    if (method === 'wait') {
      if (!timeout.value || !timeout.validity.valid) return notice(tr('Ange 0–120 000 ms i hela tal.'));
      args.push(String(timeout.valueAsNumber));
    } else if (method === 'fill' || method === 'select') {
      const value = values[method].value;
      if (method === 'select' && !value.trim()) return notice(tr('Välj vilket alternativ som ska användas.'));
      args.push(JSON.stringify(value));
    }
    const call = 'await page.' + method + '(' + args.join(', ') + ')';
    if (method === 'one' || method === 'all') {
      const result = !prop.value ? call : method === 'one'
        ? '(' + call + ')?.' + prop.value + ' ?? null'
        : '(' + call + ').map(el => el.' + prop.value + ')';
      source = 'log(' + result + ');';
    } else source = call + ';';
    add.disabled = false;
    code.className = '';
    paintCode(code, source);
    code.scrollLeft = 0;
  }

  function picked(css) {
    selector.value = css;
    preview();
  }
  node.addEventListener('keydown', event => {
    if (event.key !== 'Enter' || event.isComposing || event.ctrlKey || event.altKey || event.shiftKey ||
        event.metaKey || event.target.tagName !== 'INPUT' || add.disabled) return;
    event.preventDefault();
    add.click();
  });
  choose(method);
  return {node, picked};
}
