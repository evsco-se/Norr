// Small, self-contained calls for the editor's Functions tab. Only insert text.
// Each entry has a signature, short description, insertion and search aliases.
function codeFunctions(insert) {
  const calls = [
    ['page.one(css)', 'Första synliga träffen eller null', 'log(await page.one("h1"));', 'hitta element välj selector id text'],
    ['page.all(css)', 'Hämta upp till 100 synliga träffar', 'log(await page.all("h2"));', 'element lista länkar selector querySelectorAll'],
    ['page.exists(css)', 'Finns ett synligt element?', 'log(await page.exists("#resultat"));', 'finns villkor if'],
    ['page.count(css)', 'Räkna synliga träffar', 'log(await page.count("h2"));', 'antal räkna'],
    ['page.texts(css)', 'Texten i alla träffar som en lista', 'log(await page.texts("h2"));', 'lista text'],
    ['page.table(css)', 'Läs en tabell som rader', 'log(await page.table("table"));', 'tabell excel rader kolumner'],
    ['page.title()', 'Läs sidans titel', 'log(await page.title());', 'flik rubrik namn'],
    ['page.wait(css, ms)', 'Vänta på ett synligt element', 'await page.wait("#resultat", 5000);', 'timeout dynamisk ladda'],
    ['page.click(css)', 'Klicka på en unik knapp', 'await page.click("#visa-mer");', 'id button tryck'],
    ['page.fill(css, text)', 'Fyll i ett textfält', 'await page.fill("#sok", "Stockholm");', 'input formulär skriv sökfält'],
    ['page.select(css, text)', 'Välj ett alternativ i en rullista', 'await page.select("#stad", "Göteborg");', 'dropdown meny option formulär'],
    ['page.highlight(css)', 'Markera ett element tillfälligt', 'await page.highlight("h1");', 'visa testa väljare'],
    ['page.scroll(css)', 'Rulla fram ett element', 'await page.scroll("#resultat");', 'skrolla'],
    ['gui.show(config)', 'Visa en flyttbar ruta på sidan', 'await gui.show({title: "Norr", text: "Hej!"});', 'overlay panel dialog fönster knappar input'],
    ['gui.form(config)', 'Visa ett formulär och få svaren', 'const svar = await gui.form({title: "Sök", fields: [{name: "ord", label: "Sökord", type: "text"}]});\nlog(svar.values);', 'formulär fält input kryssruta lista gui'],
    ['gui.progress(text, n, max)', 'Visa hur långt skriptet har kommit', 'await gui.progress("Arbetar", 1, 10);', 'förlopp stapel procent'],
    ['gui.close()', 'Stäng skriptets ruta', 'await gui.close();', 'overlay panel dialog fönster dölj'],
    ['file.readText()', 'Välj och läs en textfil i UTF-8', 'log(await file.readText());', 'fil data öppna txt csv'],
    ['file.readJSON()', 'Välj och tolka en JSON-fil', 'log(await file.readJSON());', 'fil data läsa öppna objekt'],
    ['file.readCSV()', 'Välj en CSV-fil och få rader', 'const rader = await file.readCSV();\nlog(rader);', 'excel tabell fil läsa'],
    ['file.save(namn, data)', 'Spara en lista eller text till en fil', 'await file.save("resultat.csv", rader);', 'excel export skriva csv json'],
    ['ai.ask(prompt)', 'Granska en fråga och be AI svara', 'log(await ai.ask("Vad är en CSS-väljare?"));', 'lokalt ollama modell api chat'],
    ['sleep(ms)', 'Pausa i ett antal millisekunder', 'await sleep(1000);', 'vänta tid timer delay'],
    ['log(...värden)', 'Skriv till konsolen', 'log("Hej från Norr!");', 'console logg felsök skriv ut']
  ];
  const groups = {page: 'Webbsida', gui: 'Gränssnitt', file: 'Filer', ai: 'AI', other: 'Tid och logg'};
  const search = h('input', {type: 'search', placeholder: tr('Sök funktioner'), 'aria-label': tr('Sök funktioner'),
    spellcheck: 'false', autocomplete: 'off', onInput: filter});
  const group = h('select', {'aria-label': tr('Filtrera funktioner'), onChange: filter},
    h('option', {value: ''}, tr('Alla grupper')),
    Object.entries(groups).map(([id, label]) => h('option', {value: id}, tr(label))));
  const count = h('span', {class: 'hint', role: 'status'});
  const list = h('div', {class: 'fn-list'});
  const terms = text => text.toLowerCase().normalize('NFD').replace(/\p{M}/gu, '').match(/[a-z0-9]+/g) || [];
  const entries = calls.map(([signature, description, line, aliases]) => {
    const name = signature.slice(0, signature.indexOf('('));
    const category = name.includes('.') ? name.split('.')[0] : 'other';
    const summary = tr(description);
    const words = terms([tr(groups[category]), summary, groups[category], signature, description, aliases].join(' '));
    const row = h('button', {class: 'fn-call', 'data-function': name, title: line,
      'aria-label': tr('Infoga {signature}').replace('{signature}', signature) + '. ' + summary, onClick: () => insert(line)},
      h('code', {}, h('span', {}, name), signature.slice(name.length)),
      h('span', {class: 'fn-description'}, summary),
      h('span', {class: 'fn-add'}, icon('plus', 14), tr('Infoga')));
    return {category, words, row};
  });

  function filter() {
    const query = terms(search.value);
    const matches = entries.filter(entry => (!group.value || group.value === entry.category) &&
      query.every(term => entry.words.some(word => word.includes(term))));
    count.textContent = matches.length + ' / ' + entries.length;
    list.replaceChildren(...matches.map(entry => entry.row));
    if (!matches.length) list.append(h('p', {class: 'empty'}, tr('Ingen träff. Prova ett annat sökord eller välj Alla grupper.')));
    list.scrollTop = 0;
  }
  function navigate(event) {
    if (event.isComposing || event.altKey || event.ctrlKey || event.shiftKey) return;
    const target = event.target;
    if (target === group) return;
    const first = list.querySelector('button');
    if (!first) return;
    if (event.key === 'Enter' && target === search && list.childElementCount === 1) {
      event.preventDefault();
      first.click();
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      if (event.key === 'ArrowDown') (target === search ? first : target.nextElementSibling || search).focus();
      else (target === search ? list.lastElementChild : target.previousElementSibling || search).focus();
    }
  }

  filter();
  return h('div', {class: 'code-functions', onKeydown: navigate},
    h('style', {}, `
      .code-functions {
        display: flex; flex-direction: column; min-height: 0; height: 100%; container-type: inline-size;
      }
      .code-functions .fn-filter {
        padding: 5px 9px; gap: 9px; border-bottom: 1px solid var(--line); background: var(--bg);
      }
      .code-functions .fn-filter :is(input[type=search], select) {
        height: 27px; padding-block: 3px; border-radius: 5px; font-size: 12px;
      }
      .code-functions .fn-filter select { width: 118px; padding-inline: 7px }
      .code-functions .fn-filter .hint { white-space: nowrap; flex: none }
      .code-functions .fn-list { min-height: 0; overflow-y: auto; overscroll-behavior: contain }
      .code-functions .fn-call {
        display: grid; grid-template-columns: minmax(176px, 40%) 1fr auto;
        align-items: center; gap: 9px; width: 100%; padding: 6px 10px;
        text-align: left; font-size: 12px; color: var(--muted); line-height: 1.4;
        border-radius: 0; border-bottom: 1px solid #ffffff0c;
      }
      .code-functions .fn-call code { font: 12.5px/1.5 "Cascadia Mono", Consolas, monospace; color: #d3b0ff }
      .code-functions .fn-call code span { color: #8ed3ff }
      .code-functions .fn-add { display: flex; gap: 4px; align-items: center; color: var(--accent) }
      .code-functions .fn-call:is(:hover, :focus-visible) .fn-description { color: var(--text) }
      @container (max-width: 470px) {
        .code-functions .fn-call { grid-template-columns: 1fr auto; gap: 1px 5px; padding-block: 4px }
        .code-functions .fn-description { grid-column: 1 }
        .code-functions .fn-add { grid-column: 2; grid-row: 1 / 3 }
      }
      @container (max-width: 330px) {
        .code-functions .fn-filter .hint { display: none }
        .code-functions .fn-filter select { width: 104px }
      }`),
    h('div', {class: 'fn-filter row'}, h('div', {class: 'search'}, icon('search', 15), search), group, count), list);
}
