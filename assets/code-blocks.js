// Building blocks for scripts. Every block is a small form that writes
// ordinary JavaScript into the editor. To add a block, add an entry below:
//   group, name, hint   where and how it is listed
//   fields              form controls; see `controls` for the types
//   build(v)            the code, with v holding the field values
//   wraps               the block can go around the selected code
// Text from fields always enters the code as JSON strings, never as code.
const blockGroups = [
  ['target', 'Mål', 'target'], ['loop', 'Loop', 'refresh'], ['logic', 'Villkor', 'code'],
  ['gui', 'GUI', 'tabs'], ['file', 'Filer', 'folder'], ['time', 'Tid', 'history']
];
const BODY = '  // Din kod här';
const str = value => JSON.stringify(value);
const word = (value, fallback) => {
  const name = String(value).trim().replace(/[^\p{L}\d_$]+/gu, '_').replace(/^(\d)/, '_$1');
  return name && !/^_+$/.test(name) && !blockReserved.has(name) ? name : fallback;
};
const blockReserved = new Set(('await async break case catch class const continue default delete do else export extends false finally for ' +
  'function if import in instanceof let new null return static super switch this throw true try typeof undefined var void while with yield ' +
  'page gui file ai log sleep').split(' '));
const whole = (value, low, high, fallback) => {
  const n = Math.round(Number(value));
  return value !== '' && Number.isFinite(n) ? Math.min(high, Math.max(low, n)) : fallback;
};
const targetField = {id: 'css', type: 'target', label: 'Mål på sidan', required: true};
const nameField = (value, label = 'Spara som') => ({id: 'name', type: 'name', label, value});

const codeBlockList = [
  {group: 'target', id: 'read', name: 'Läs ett element', hint: 'Hämta text, länk eller ID från första träffen.',
    fields: [targetField, {id: 'what', type: 'choice', label: 'Läs', options: [['text', 'Text'], ['href', 'Länk'], ['id', 'ID']]}, nameField('text')],
    build: v => `const ${v.name} = (await page.one(${str(v.css)}))?.${v.what} ?? "";\nlog(${v.name});`},
  {group: 'target', id: 'readAll', name: 'Läs alla träffar', hint: 'Hämta upp till 100 element som en lista.',
    fields: [targetField, nameField('lista')],
    build: v => `const ${v.name} = await page.all(${str(v.css)});\nlog(${v.name}.length + " träffar");`},
  {group: 'target', id: 'table', name: 'Läs en tabell', hint: 'Varje rad blir ett objekt med kolumnrubrikerna som namn.',
    fields: [{...targetField, label: 'Tabell på sidan', value: 'table'}, nameField('rader')],
    build: v => `const ${v.name} = await page.table(${str(v.css)});\nlog(${v.name});`},
  {group: 'target', id: 'click', name: 'Klicka', hint: 'Väntar tills knappen syns och klickar sedan.',
    fields: [targetField], build: v => `await page.wait(${str(v.css)});\nawait page.click(${str(v.css)});`},
  {group: 'target', id: 'fill', name: 'Fyll i text', hint: 'Skriver i ett vanligt text- eller sökfält.',
    fields: [targetField, {id: 'text', type: 'text', label: 'Text'}], build: v => `await page.fill(${str(v.css)}, ${str(v.text)});`},
  {group: 'target', id: 'select', name: 'Välj i en lista', hint: 'Välj ett alternativ med dess text eller värde.',
    fields: [targetField, {id: 'text', type: 'text', label: 'Alternativ', required: true}], build: v => `await page.select(${str(v.css)}, ${str(v.text)});`},
  {group: 'target', id: 'show', name: 'Rulla till och markera', hint: 'Bra för att kontrollera att målet stämmer.',
    fields: [targetField], build: v => `await page.scroll(${str(v.css)});\nawait page.highlight(${str(v.css)});`},

  {group: 'loop', id: 'repeat', name: 'Upprepa ett antal gånger', wraps: true, hint: 'Räknaren börjar på 1.',
    fields: [{id: 'count', type: 'number', label: 'Antal varv', value: 10, min: 1, max: 100000}, {id: 'pause', type: 'number', label: 'Paus mellan varven (ms)', value: 500, min: 0, max: 600000}, nameField('varv', 'Räknaren heter')],
    build: v => `for (let ${v.name} = 1; ${v.name} <= ${v.count}; ${v.name}++) {\n${BODY}\n${v.pause ? `  await sleep(${v.pause});\n` : ''}}`},
  {group: 'loop', id: 'each', name: 'För varje element på sidan', wraps: true, hint: 'Gå igenom alla träffar, en i taget.',
    fields: [targetField, nameField('element', 'Varje träff heter')],
    build: v => `for (const ${v.name} of await page.all(${str(v.css)})) {\n  log(${v.name}.text);\n${BODY}\n}`},
  {group: 'loop', id: 'rows', name: 'För varje rad i en lista', wraps: true, hint: 'Till exempel rader från en CSV-fil eller en tabell.',
    fields: [{id: 'list', type: 'name', label: 'Listan heter', value: 'rader'}, nameField('rad', 'Varje rad heter')],
    build: v => `for (const ${v.name} of ${v.list}) {\n  log(${v.name});\n${BODY}\n}`},
  {group: 'loop', id: 'until', name: 'Tills något syns på sidan', wraps: true, hint: 'Slutar när målet syns eller när varven är slut.',
    fields: [targetField, {id: 'count', type: 'number', label: 'Högst antal varv', value: 20, min: 1, max: 100000}, {id: 'pause', type: 'number', label: 'Paus mellan varven (ms)', value: 1000, min: 100, max: 600000}],
    build: v => `for (let i = 1; i <= ${v.count} && !(await page.exists(${str(v.css)})); i++) {\n${BODY}\n  await sleep(${v.pause});\n}`},
  {group: 'loop', id: 'while', name: 'Så länge något finns kvar', wraps: true, hint: 'Till exempel: klicka på ”Visa fler” tills knappen försvinner.',
    fields: [targetField, {id: 'count', type: 'number', label: 'Högst antal varv', value: 50, min: 1, max: 100000}, {id: 'pause', type: 'number', label: 'Paus mellan varven (ms)', value: 1000, min: 100, max: 600000}, {id: 'click', type: 'check', label: 'Klicka på målet varje varv', value: true}],
    build: v => `for (let i = 1; i <= ${v.count} && await page.exists(${str(v.css)}); i++) {\n${v.click ? `  await page.click(${str(v.css)});\n` : ''}${BODY}\n  await sleep(${v.pause});\n}`},

  {group: 'logic', id: 'if', name: 'Om något finns på sidan', wraps: true, hint: 'Kör koden bara när målet syns.',
    fields: [targetField, {id: 'other', type: 'check', label: 'Lägg till annars', value: false}],
    build: v => `if (await page.exists(${str(v.css)})) {\n${BODY}\n}${v.other ? ' else {\n  log("Hittades inte");\n}' : ''}`},
  {group: 'logic', id: 'contains', name: 'Om en text innehåller ett ord', wraps: true, hint: 'Stora och små bokstäver räknas lika.',
    fields: [{id: 'list', type: 'name', label: 'Texten heter', value: 'text'}, {id: 'text', type: 'text', label: 'Innehåller', required: true}],
    build: v => `if (String(${v.list}).toLowerCase().includes(${str(v.text.toLowerCase())})) {\n${BODY}\n}`},
  {group: 'logic', id: 'try', name: 'Fortsätt även om det blir fel', wraps: true, hint: 'Felet skrivs i konsolen och skriptet går vidare.',
    fields: [], build: () => `try {\n${BODY}\n} catch (fel) {\n  log("Fel:", fel.message);\n}`},
  {group: 'logic', id: 'function', name: 'Egen funktion', wraps: true, hint: 'Samla kod som du vill köra flera gånger.',
    fields: [nameField('minFunktion', 'Funktionen heter')], build: v => `async function ${v.name}() {\n${BODY}\n}\nawait ${v.name}();`},

  {group: 'gui', id: 'form', name: 'Formulär', hint: 'En ruta på sidan med egna fält och knappar. Skriptet väntar på svaret.',
    fields: [{id: 'title', type: 'text', label: 'Rubrik', value: 'Mitt skript'}, {id: 'fields', type: 'fields', label: 'Fält'},
      {id: 'ok', type: 'text', label: 'Knapp', value: 'Starta'}, nameField('svar')],
    build: v => `const ${v.name} = await gui.form({\n  title: ${str(v.title)},\n  fields: [\n${v.fields.map(f => '    ' + fieldCode(f)).join(',\n')}\n  ],\n  buttons: [${str(v.ok || 'OK')}, "Avbryt"]\n});\nif (${v.name}.button !== ${str(v.ok || 'OK')}) return;\nlog(${v.name}.values);`},
  {group: 'gui', id: 'message', name: 'Meddelande', hint: 'Visa en text. Med knappar väntar skriptet på svar.',
    fields: [{id: 'title', type: 'text', label: 'Rubrik', value: 'Klart'}, {id: 'text', type: 'text', label: 'Text', value: 'Skriptet är färdigt.'}, {id: 'ask', type: 'check', label: 'Fråga Ja eller Nej', value: false}],
    build: v => v.ask ? `const val = await gui.show({title: ${str(v.title)}, text: ${str(v.text)}, buttons: ["Ja", "Nej"]});\nif (val.button !== "Ja") return;`
      : `await gui.show({title: ${str(v.title)}, text: ${str(v.text)}});`},
  {group: 'gui', id: 'progress', name: 'Förlopp', hint: 'En stapel som uppdateras. Lägg blocket i en loop.',
    fields: [{id: 'text', type: 'text', label: 'Text', value: 'Arbetar…'}, {id: 'value', type: 'name', label: 'Nuvarande värde', value: 'varv'}, {id: 'max', type: 'number', label: 'Av totalt', value: 10, min: 1, max: 1000000}],
    build: v => `await gui.progress(${str(v.text)}, ${v.value}, ${v.max});`},

  {group: 'file', id: 'csv', name: 'Läs CSV från Excel', wraps: true, hint: 'Första raden blir kolumnnamn. Semikolon, komma och tabb känns igen.',
    fields: [nameField('rader'), {id: 'loop', type: 'check', label: 'Gå igenom raderna', value: true}],
    build: v => `const ${v.name} = await file.readCSV();\nlog(${v.name}.length + " rader");${v.loop ? `\nfor (const rad of ${v.name}) {\n  log(rad);\n${BODY}\n}` : ''}`},
  {group: 'file', id: 'json', name: 'Läs JSON', hint: 'Du väljer filen när skriptet körs.', fields: [nameField('data')],
    build: v => `const ${v.name} = await file.readJSON();\nlog(${v.name});`},
  {group: 'file', id: 'text', name: 'Läs textfil rad för rad', wraps: true, hint: 'Tomma rader hoppas över.', fields: [nameField('rad', 'Varje rad heter')],
    build: v => `for (const ${v.name} of (await file.readText()).split(/\\r?\\n/).filter(Boolean)) {\n  log(${v.name});\n${BODY}\n}`},
  {group: 'file', id: 'save', name: 'Spara till fil', hint: 'Du väljer var filen sparas. CSV öppnas direkt i Excel.',
    fields: [{id: 'list', type: 'name', label: 'Spara innehållet i', value: 'rader'}, {id: 'file', type: 'text', label: 'Filnamn', value: 'resultat'}, {id: 'type', type: 'choice', label: 'Format', options: [['csv', 'CSV'], ['json', 'JSON'], ['txt', 'Text']]}],
    build: v => `await file.save(${str((v.file.trim() || 'resultat') + '.' + v.type)}, ${v.list});`},

  {group: 'time', id: 'sleep', name: 'Paus', hint: '1 000 millisekunder är en sekund.', fields: [{id: 'ms', type: 'number', label: 'Millisekunder', value: 1000, min: 0, max: 3600000}],
    build: v => `await sleep(${v.ms});`},
  {group: 'time', id: 'wait', name: 'Vänta på ett element', hint: 'Skriptet stannar med ett fel om tiden går ut.',
    fields: [targetField, {id: 'ms', type: 'number', label: 'Högst (ms)', value: 5000, min: 0, max: 120000}], build: v => `await page.wait(${str(v.css)}, ${v.ms});`},
  {group: 'time', id: 'every', name: 'Gör något med jämna mellanrum', wraps: true, hint: 'Till exempel: titta efter en ändring varje minut.',
    fields: [{id: 'seconds', type: 'number', label: 'Sekunder mellan', value: 60, min: 1, max: 3600}, {id: 'minutes', type: 'number', label: 'Sluta efter (minuter)', value: 30, min: 1, max: 59}],
    build: v => `const slut = Date.now() + ${v.minutes} * 60000;\nwhile (Date.now() < slut) {\n${BODY}\n  await sleep(${v.seconds * 1000});\n}`}
];

function fieldCode({name, label, type, options}) {
  const extra = type === 'select' ? `, options: ${str(options)}` : '';
  return `{name: ${str(name)}, label: ${str(label)}, type: ${str(type)}${extra}}`;
}

// insert(code, wrap) places the code; pick() lets the user point at the page.
function codeBlocks(insert, pick, selection) {
  let group = 'target';
  let block;
  let values = {};
  let waiting;
  // Remember what the user wrote, so switching blocks keeps the target.
  const shared = {css: ''};
  const groups = h('div', {class: 'block-groups', role: 'tablist', 'aria-label': tr('Typ av block')}, blockGroups.map(([id, label, symbol]) =>
    h('button', {role: 'tab', 'data-group': id, onClick: () => open(id)}, icon(symbol, 14), tr(label))));
  const list = h('div', {class: 'block-list', role: 'listbox', 'aria-label': tr('Block')});
  const form = h('div', {class: 'block-form'});
  const code = h('pre', {class: 'block-code', 'aria-label': tr('Koden som infogas')});
  const add = btn([icon('plus', 14), tr('Infoga')], () => finish(false), 'btn primary');
  add.dataset.block = 'insert';
  const wrap = btn(tr('Lägg runt markerad kod'), () => finish(true));
  wrap.dataset.block = 'wrap';
  const problem = h('span', {class: 'hint grow'});

  const controls = {
    target(field, set) {
      const input = h('input', {type: 'text', value: values.css, maxlength: 512, spellcheck: 'false', autocomplete: 'off',
        placeholder: tr('#visa-mer, h1 eller .pris'), 'aria-label': tr(field.label), onInput: () => { shared.css = input.value; set(input.value); }});
      const choose = btn([icon('target', 15), tr('Välj på sidan')], () => { waiting = block; pick(); });
      choose.dataset.block = 'pick';
      return h('div', {class: 'row'}, input, choose);
    },
    text: (field, set) => h('input', {type: 'text', value: values[field.id], maxlength: 1000, autocomplete: 'off', 'aria-label': tr(field.label),
      onInput: event => set(event.target.value)}),
    name: (field, set) => h('input', {type: 'text', class: 'mono', value: values[field.id], maxlength: 40, spellcheck: 'false', autocomplete: 'off',
      'aria-label': tr(field.label), onInput: event => set(event.target.value)}),
    number: (field, set) => h('input', {type: 'number', value: values[field.id], min: field.min, max: field.max, 'aria-label': tr(field.label),
      onInput: event => set(event.target.value)}),
    check: (field, set) => h('input', {type: 'checkbox', checked: values[field.id], 'aria-label': tr(field.label), onChange: event => set(event.target.checked)}),
    choice(field, set) {
      const select = h('select', {'aria-label': tr(field.label), onChange: () => set(field.options[select.selectedIndex][0])},
        field.options.map(([, label]) => h('option', {value: label}, tr(label))));
      select.selectedIndex = field.options.findIndex(([value]) => value === values[field.id]);
      return select;
    },
    // Rows of form fields for the GUI builder.
    fields(field, set) {
      const kinds = [['text', 'Text'], ['number', 'Tal'], ['checkbox', 'Kryssruta'], ['select', 'Lista'], ['textarea', 'Lång text']];
      const box = h('div', {class: 'field-rows'});
      const draw = () => {
        box.replaceChildren(...values.fields.map((item, i) => {
          const label = h('input', {type: 'text', value: item.label, placeholder: tr('Ledtext'), maxlength: 80, 'aria-label': tr('Ledtext för fält {}').replace('{}', i + 1),
            onInput: () => { item.label = label.value; set(values.fields); }});
          const kind = h('select', {'aria-label': tr('Typ för fält {}').replace('{}', i + 1), onChange: () => {
            item.type = kinds[kind.selectedIndex][0];
            set(values.fields);
            draw();
          }}, kinds.map(([, name]) => h('option', {value: name}, tr(name))));
          kind.selectedIndex = kinds.findIndex(([id]) => id === item.type);
          const options = item.type === 'select' && h('input', {type: 'text', value: item.options, placeholder: tr('Ett, Två, Tre'), 'aria-label': tr('Alternativ för fält {}').replace('{}', i + 1),
            onInput: () => { item.options = options.value; set(values.fields); }});
          const remove = iconBtn('close', tr('Ta bort fältet'), () => { values.fields.splice(i, 1); set(values.fields); draw(); });
          remove.disabled = values.fields.length === 1;
          return h('div', {class: 'row'}, label, kind, options, remove);
        }));
        const more = btn([icon('plus', 13), tr('Lägg till fält')], () => {
          values.fields.push({label: 'Fält ' + (values.fields.length + 1), type: 'text', options: 'Ett, Två'});
          set(values.fields);
          draw();
          box.querySelectorAll('input')[box.querySelectorAll('input').length - 1]?.focus();
        });
        more.disabled = values.fields.length >= 12;
        box.append(more);
      };
      draw();
      return box;
    }
  };

  // Turn what was typed into values that are safe to build code from.
  function ready() {
    const v = {};
    for (const field of block.fields) {
      const raw = values[field.id];
      if (field.type === 'number') v[field.id] = whole(raw, field.min, field.max, field.value);
      else if (field.type === 'name') v[field.id] = word(raw, field.value);
      else if (field.type === 'target' || field.type === 'text') {
        v[field.id] = String(raw).trim();
        if (field.required && !v[field.id]) {
          if (field.type === 'target') return {error: tr('Välj ett mål på sidan eller skriv en CSS-väljare.')};
          const label = document.documentElement.lang === 'sv' ? field.label.toLowerCase() : tr(field.label);
          return {error: tr('Fyll i {}.').replace('{}', () => label)};
        }
        if (field.type === 'target') {
          try { document.createDocumentFragment().querySelector(v[field.id]); }
          catch { return {error: tr('Kontrollera CSS-väljaren.')}; }
        }
      } else if (field.type === 'fields') {
        const used = new Set();
        v.fields = raw.map((item, i) => {
          let name = word(item.label.toLowerCase(), 'falt' + (i + 1));
          while (used.has(name)) name += '_' + (i + 1);
          used.add(name);
          return {name, label: item.label.trim() || 'Fält ' + (i + 1), type: item.type,
            options: item.options.split(',').map(s => s.trim()).filter(Boolean).slice(0, 50)};
        });
        if (v.fields.some(f => f.type === 'select' && !f.options.length)) return {error: tr('Skriv alternativen med komma emellan.')};
      } else v[field.id] = raw;
    }
    return {code: block.build(v)};
  }
  function preview() {
    const {code: text, error} = ready();
    add.disabled = !text;
    wrap.hidden = !block.wraps;
    wrap.disabled = !text || !selection();
    problem.textContent = error || tr(block.hint);
    problem.classList.toggle('warn', !!error);
    code.hidden = !text;
    if (text) paintCode(code, text);
  }
  function choose(next) {
    block = next;
    values = {};
    for (const field of block.fields) {
      values[field.id] = field.type === 'target' ? shared.css || field.value || '' : field.type === 'choice' ? field.options[0][0]
        : field.type === 'fields' ? [{label: 'Sökord', type: 'text', options: 'Ett, Två'}, {label: 'Antal', type: 'number', options: 'Ett, Två'}] : field.value ?? '';
    }
    for (const node of list.children) node.setAttribute('aria-selected', String(node.dataset.id === block.id));
    form.replaceChildren(...block.fields.map(field => {
      const control = controls[field.type](field, value => { values[field.id] = value; preview(); });
      return h(field.type === 'fields' ? 'div' : 'label', {class: 'block-field ' + field.type}, h('span', {class: 'label'}, tr(field.label)), control);
    }));
    preview();
  }
  function open(id) {
    group = id;
    for (const node of groups.children) node.setAttribute('aria-selected', String(node.dataset.group === id));
    const items = codeBlockList.filter(item => item.group === id);
    list.replaceChildren(...items.map(item => h('button', {role: 'option', 'data-id': item.id, title: tr(item.hint), onClick: () => choose(item)}, tr(item.name))));
    choose(items[0]);
  }
  function finish(around) {
    const {code: text} = ready();
    if (text) insert(text, around);
  }
  // Called with the element the user pointed at. True if a block asked for it.
  function picked(css) {
    if (!waiting) return false;
    const target = waiting;
    waiting = null;
    shared.css = css;
    if (target !== block) open(target.group);
    choose(target);
    return true;
  }
  const node = h('div', {class: 'code-blocks'}, groups, h('div', {class: 'block-main'}, list,
    h('div', {class: 'block-edit'}, form, code, h('div', {class: 'row'}, problem, wrap, add))));
  node.addEventListener('keydown', event => {
    if (event.key === 'Enter' && event.target.tagName === 'INPUT' && !event.ctrlKey && !event.isComposing && !add.disabled) {
      event.preventDefault();
      finish(false);
    }
  });
  open(group);
  return {node, picked, refresh: preview, cancel: () => { waiting = null; }};
}
