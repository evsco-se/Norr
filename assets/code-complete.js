// Static completions for norrWorker. The editor never evaluates the source.
function codeComplete(editor, layer) {
  // Paired | marks select the first editable argument when a suggestion is accepted.
  const api = {
    global: [
      ['page', '.', '.', 'Läs och påverka element på sidan.'],
      ['gui', '.', '.', 'Visa en flyttbar ruta med text eller knappar.'],
      ['file', '.', '.', 'Läs en fil som användaren väljer.'],
      ['ai', '.', '.', 'Anropa en lokal modell eller ett API.'],
      ['log', '(...values)', '("|Hej|")', 'Skriv ett eller flera värden i loggen.'],
      ['sleep', '(ms)', '(|500|)', 'Pausa i ett antal millisekunder.']
    ],
    page: [
      ['one', '(css)', '("|h1|")', 'Hämta första synliga träffen eller null.'],
      ['all', '(css)', '("|h2|")', 'Hämta upp till 100 synliga träffar som en lista.'],
      ['exists', '(css)', '("|#resultat|")', 'true om ett synligt element matchar.'],
      ['count', '(css)', '("|h2|")', 'Antal synliga träffar, högst 100.'],
      ['texts', '(css)', '("|h2|")', 'Texten i alla träffar som en lista.'],
      ['table', '(css)', '("|table|")', 'Läs en tabell som en lista med objekt.'],
      ['click', '(css)', '("|#visa-mer|")', 'Klicka på en unik synlig knapp.'],
      ['fill', '(css, text)', '("|#sok|", "Kaffe")', 'Fyll i ett textfält eller ett sökfält.'],
      ['select', '(css, value)', '("|#stad|", "Stockholm")', 'Välj ett alternativ med exakt text eller värde.'],
      ['wait', '(css, ms = 5000)', '("|#resultat|", 5000)', 'Vänta på en träff eller få ett fel när tiden tar slut.'],
      ['highlight', '(css)', '("|h1|")', 'Markera ett unikt element tillfälligt.'],
      ['scroll', '(css)', '("|h1|")', 'Rulla till ett unikt element.'],
      ['title', '()', '()', 'Läs sidans titel.']
    ],
    gui: [
      ['show', '(config)', '({ title: "Norr", text: "|Hej!|" })', 'Visa en ruta. Lägg till buttons för att vänta på svar.'],
      ['form', '(config)', '({ title: "|Norr|", fields: [{ name: "ord", label: "Sökord", type: "text" }] })', 'Visa ett formulär och vänta på svar i values.'],
      ['progress', '(text, value, max)', '("|Arbetar|", 1, 10)', 'Visa eller uppdatera en förloppsstapel.'],
      ['close', '()', '()', 'Stäng skriptets ruta.']
    ],
    file: [
      ['readText', '()', '()', 'Låt användaren välja en textfil i UTF-8.'],
      ['readJSON', '()', '()', 'Välj en fil och tolka innehållet som JSON.'],
      ['readCSV', '()', '()', 'Välj en CSV-fil och få en lista med objekt.'],
      ['save', '(name, data)', '("|resultat.csv|", rader)', 'Spara en lista eller text. Du väljer var.']
    ],
    ai: [
      ['ask', '(prompt)', '("|Ställ en fråga|")', 'Visa frågan för godkännande och invänta AI-svaret.']
    ]
  };
  const style = h('style', {}, `
    .code-suggest {
      position: absolute; z-index: 5; width: min(330px, 100% - 8px);
      display: flex; flex-direction: column; border-radius: 7px;
      border: 1px solid #52566b; background: #222431; color: var(--text);
      box-shadow: 0 6px 18px #0006; overflow: hidden;
    }
    .code-suggest [role=listbox] { overflow-y: auto; min-height: 0; overscroll-behavior: contain }
    .code-suggest [role=option] {
      display: flex; align-items: center; gap: 7px; height: 26px; padding: 0 9px;
      font: 13px/1.3 Consolas, monospace; cursor: pointer;
    }
    .code-suggest [role=option]:hover { background: #33374a }
    .code-suggest [role=option][aria-selected=true] { background: #46396a; color: white }
    .code-suggest [role=option] > svg { color: #b6a4ff }
    .code-suggest [role=option] b { color: #91d6ff; font-weight: 600 }
    .code-suggest [role=option] span span { color: #c6c7d7 }
    .code-suggest .hint {
      flex: none; line-height: 16px; padding: 6px 9px; border-top: 1px solid var(--line);
      background: #1c1e2a; color: #d3d5e7;
    }
    .code-suggest-ruler { visibility: hidden; position: fixed; top: 0; left: 0; white-space: pre }
  `);
  const list = h('div', {id: 'code-options', role: 'listbox', 'aria-label': tr('Kodförslag')});
  const hint = h('div', {class: 'hint'});
  const popup = h('div', {class: 'code-suggest', hidden: true}, list, hint);
  const ruler = h('span', {class: 'code-suggest-ruler', 'aria-hidden': 'true'});
  layer.append(style, popup, ruler);
  editor.setAttribute('aria-autocomplete', 'list');
  editor.setAttribute('aria-controls', list.id);

  let current;
  function close() {
    current = null;
    popup.hidden = true;
    editor.removeAttribute('aria-activedescendant');
  }
  function place() {
    if (!current) return;
    const {row, column} = current;
    const css = getComputedStyle(editor);
    const line = parseFloat(css.lineHeight);
    const y = parseFloat(css.paddingTop) + row * line - editor.scrollTop;
    const x = parseFloat(css.paddingLeft) + column - editor.scrollLeft;
    const width = editor.clientWidth, height = editor.clientHeight;
    if (y + line < 0 || y > height || width < 40) return close();
    const below = height - y - line - 6, above = y - 6;
    const rows = Math.min(6, current.options.length) * 26;
    const up = below < rows + 47 && above > below;
    const room = Math.max(0, up ? above : below);
    if (room < 28) return close();
    hint.hidden = false;
    if (room < 28 + hint.offsetHeight) hint.hidden = true;
    popup.style.maxHeight = Math.min(room, rows + hint.offsetHeight + 2) + 'px';
    popup.style.top = (up ? y - popup.offsetHeight - 2 : y + line + 2) + 'px';
    popup.style.left = Math.max(4, Math.min(x - 9, width - popup.offsetWidth - 4)) + 'px';
    const rowNode = list.children[current.active];
    const top = current.active * rowNode.offsetHeight;
    if (top < list.scrollTop) list.scrollTop = top;
    if (top + rowNode.offsetHeight > list.scrollTop + list.clientHeight) {
      list.scrollTop = top + rowNode.offsetHeight - list.clientHeight;
    }
  }
  function choose(index) {
    const {options, active} = current;
    const i = current.active = (index + options.length) % options.length;
    list.children[active].setAttribute('aria-selected', false);
    list.children[i].setAttribute('aria-selected', true);
    editor.setAttribute('aria-activedescendant', list.children[i].id);
    hint.textContent = tr(options[i][3]);
    place();
  }
  function suggest(manual) {
    close();
    const pos = editor.selectionStart;
    if (editor.readOnly || editor.disabled || editor.selectionEnd !== pos || document.activeElement !== editor) return;
    const before = editor.value.slice(0, pos);
    const match = /(?:^|[^\p{ID_Continue}$.#])((?:(page|file|gui|ai)\.)?([a-zA-Z]*))$/u.exec(before);
    if (!match) return;
    const [, token, scope, prefix] = match;
    if (!manual && !scope && prefix.length < 2) return;
    const options = api[scope || 'global'].filter(([key]) => key.toLowerCase().startsWith(prefix.toLowerCase()));
    if (!options.length) return;
    const left = before.slice(0, pos - token.length);
    if (/(?:\b(?:const|let|var|function|class)|[.])\s*$/.test(left)) return;
    // Ignore tokens that are part of comments or string literals.
    const literals = /\/\/[^\n]*|\/\*[\s\S]*?(?:\*\/|$)|"(?:\\[\s\S]|[^"\n\\])*"?|'(?:\\[\s\S]|[^'\n\\])*'?|\x60(?:\\[\s\S]|[^\x60\\])*\x60?/g;
    for (const part of before.matchAll(literals)) {
      if (part.index + part[0].length === pos) return;
    }

    const css = getComputedStyle(editor);
    // The font shorthand can be empty when ligatures are disabled.
    ruler.style.fontFamily = css.fontFamily;
    ruler.style.fontSize = css.fontSize;
    ruler.style.fontVariantLigatures = css.fontVariantLigatures;
    ruler.style.tabSize = css.tabSize;
    ruler.textContent = before.slice(before.lastIndexOf('\n') + 1, pos - prefix.length);
    const column = ruler.getBoundingClientRect().width;
    ruler.textContent = '';
    current = {scope, pos, left, options, active: 0, row: before.split('\n').length - 1, column};
    const base = scope ? scope + '.' : '';
    list.replaceChildren(...options.map(([key, signature, , description], i) =>
      h('div', {id: 'code-option-' + i, role: 'option', title: tr(description)},
        icon(signature === '.' ? 'folder' : 'code', 14),
        h('span', {class: 'truncate'}, base, h('b', {}, key.slice(0, prefix.length)),
          key.slice(prefix.length), h('span', {}, signature)))));
    popup.hidden = false;
    choose(0);
  }
  function accept(index) {
    const {pos, left, scope, options} = current;
    close();
    if (editor.readOnly || editor.selectionStart !== pos || editor.selectionEnd !== pos) return;
    const [key, , template] = options[index];
    const end = pos + editor.value.slice(pos).match(/^[\p{ID_Continue}$]*/u)[0].length;
    const after = editor.value.slice(end);
    const asyncCall = template !== '.' && key !== 'log';
    const autoWait = asyncCall && !/\bawait\s*$/.test(left) &&
      /(?:^|\n|[=([{,;!?:]|\b(?:return|of))\s*$/.test(left);
    const name = (autoWait ? 'await ' : '') + (scope ? scope + '.' : '') + key;
    const existing = template === '.' ? after.startsWith('.') : /^\s*\(/.test(after);
    const [first, argument = '', last = ''] = (existing ? '' : template).split('|');
    const text = name + first + argument + last;
    if (editor.maxLength >= 0 && editor.value.length - end + left.length + text.length > editor.maxLength) return;
    editor.setRangeText(text, left.length, end, 'end');
    const selectAt = left.length + name.length + first.length;
    editor.setSelectionRange(selectAt, selectAt + argument.length);
    editor.dispatchEvent(new Event('input'));
  }
  function keys(event) {
    if (event.target !== editor || event.defaultPrevented || event.isComposing || editor.readOnly) return;
    if (event.ctrlKey && !event.altKey && !event.shiftKey && (event.code === 'Space' || event.key === ' ')) {
      event.preventDefault();
      return suggest(true);
    }
    if (!current) return;
    if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return close();
    if (!['ArrowDown', 'ArrowUp', 'Enter', 'Tab', 'Escape'].includes(event.key)) return close();
    event.preventDefault();
    if (event.key === 'Escape') close();
    else if (event.key === 'ArrowDown') choose(current.active + 1);
    else if (event.key === 'ArrowUp') choose(current.active - 1);
    else accept(current.active);
  }
  const events = new AbortController();
  const {signal} = events;
  document.addEventListener('keydown', keys, {capture: true, signal});
  editor.addEventListener('input', event => event.isComposing ? close() : suggest(false), {signal});
  editor.addEventListener('blur', close, {signal});
  editor.addEventListener('pointerdown', close, {signal});
  editor.addEventListener('scroll', place, {signal});
  popup.addEventListener('mousedown', event => event.preventDefault(), {signal});
  list.addEventListener('click', event => {
    const item = event.target.closest('[role=option]');
    if (current && item) accept([...list.children].indexOf(item));
  }, {signal});
  const resize = new ResizeObserver(place);
  resize.observe(layer);
  return () => {
    events.abort();
    resize.disconnect();
    close();
    editor.removeAttribute('aria-autocomplete');
    editor.removeAttribute('aria-controls');
    popup.remove();
    style.remove();
    ruler.remove();
  };
}
