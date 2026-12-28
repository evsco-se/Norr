// The help panel only inserts text. Snippets use the same worker API as user scripts.
function codeHelp(insert) {
  const examples = [
    {
      group: 'På sidan', name: 'Visa en flyttbar ruta', tags: 'gui overlay panel dialog fönster',
      hint: 'Dra i rubrikraden för att flytta rutan. Byt hörn med top-left, top-right, bottom-left eller bottom-right. Visa bara sådant som sidan får se.',
      code: `await gui.show({
  title: "Sidans titel",
  text: await page.title(),
  position: "top-right"
});`
    },
    {
      group: 'På sidan', name: 'Knappar och textfält', tags: 'gui overlay panel dialog input buttons',
      hint: 'Med knappar väntar gui.show på ditt svar. Om du stänger rutan blir button null. Skriv aldrig lösenord i rutan.',
      code: `const svar = await gui.show({
  title: "Sök i rubriker",
  text: "Vilket ord vill du hitta?",
  input: "Sökord",
  buttons: ["Sök", "Avbryt"]
});
if (svar.button === "Sök" && svar.input.trim()) {
  const ord = svar.input.trim().toLowerCase();
  for (const rad of await page.all("h1, h2")) {
    if (rad.text.toLowerCase().includes(ord)) {
      log(rad.text);
    }
  }
}`
    },
    {
      group: 'På sidan', name: 'Stäng efter en paus', tags: 'gui overlay tid timer delay timeout vänta',
      hint: 'Utan knappar fortsätter skriptet direkt. sleep mäter tid i millisekunder. Här visas rutan i tre sekunder.',
      code: `await gui.show({
  title: "Klart",
  text: "Skriptet är färdigt."
});
await sleep(3000);
await gui.close();`
    },
    {
      group: 'JavaScript', name: 'Variabler och logg', tags: 'variables start grunder debugger skriv ut',
      hint: 'Välj const för ett fast värde och let om variabeln ska få ett nytt värde. Med await väntar du på svar från sidan. Funktionen log skriver i panelen.',
      code: `const titel = await page.title();
let meddelande = "Sidan heter ";
meddelande += titel;
log(meddelande);`
    },
    {
      group: 'JavaScript', name: 'For-loop med räknare', tags: 'forloop loops loopar upprepa tid timer sleep',
      hint: 'Räknaren börjar på 1. Efter varje varv ökar i++ den med ett. Ändra 3 för att upprepa fler gånger.',
      code: `for (let i = 1; i <= 3; i++) {
  log("Varv", i);
  await sleep(500);
}`
    },
    {
      group: 'JavaScript', name: 'For…of över en lista', tags: 'for loops loopar forloop array upprepa iterera',
      hint: 'Läs varje rubrik i tur och ordning. Byt h2 mot en annan CSS-väljare för att hämta andra element.',
      code: `const rubriker = await page.all("h2");
for (const rubrik of rubriker) {
  log(rubrik.text);
}`
    },
    {
      group: 'JavaScript', name: 'Funktioner och villkor', tags: 'async function if else conditions',
      hint: 'En async-funktion kan använda await. Här bestämmer if och else vad som ska visas beroende på om elementet finns.',
      code: `async function visaText(css) {
  const träff = await page.one(css);
  if (träff) {
    log(träff.text);
  } else {
    log("Hittade inget", css);
  }
}
await visaText("h1");`
    },
    {
      group: 'Element', name: 'Välj ett element med CSS', tags: 'selector selecting elements querySelector hitta id klass text',
      hint: 'Skriptet körs separat från sidan. Med page.one får du den första synliga träffen eller null. Prova h1 för en tagg, .pris för en klass eller #pris för ett ID.',
      code: `const element = await page.one("h1");
if (element) {
  log(element.tag, element.id, element.text);
}`
    },
    {
      group: 'Element', name: 'Klicka på knapp med ID', tags: 'button click by id css selector getElementById',
      hint: 'Ersätt visa-mer med knappens ID. Väljaren ska matcha exakt ett synligt element. Prova med enbart highlight innan du kör klicket.',
      code: `await page.highlight("#visa-mer");
await page.click("#visa-mer");`
    },
    {
      group: 'Element', name: 'Vänta, rulla och markera', tags: 'try catch fel error scroll timeout dynamisk',
      hint: 'Vänta i högst fem sekunder på ett element som laddas senare. catch fångar fel, till exempel om tiden tar slut.',
      code: `try {
  await page.wait("#resultat", 5000);
  await page.scroll("#resultat");
  await page.highlight("#resultat");
} catch (fel) {
  log("Kunde inte visa resultatet", fel.message);
}`
    },
    {
      group: 'Element', name: 'Filtrera länkar', tags: 'links data lista url href filter querySelectorAll',
      hint: 'page.all läser upp till 100 träffar. filter behåller bara de länkar vars text innehåller sökordet.',
      code: `const länkar = await page.all("a[href]");
const träffar = länkar.filter(länk =>
  länk.text.toLowerCase().includes("kontakt")
);
for (const länk of träffar) {
  log(länk.text, länk.href);
}`
    },
    {
      group: 'Element', name: 'Fyll i fält och välj i lista', tags: 'select dropdown input form formulär',
      hint: 'Byt ut båda ID-värdena. Använd ett vanligt textfält och en rullista av typen select. Ange alternativets exakta text eller värde.',
      code: `await page.fill("#sok", "Kaffe");
await page.select("#stad", "Stockholm");`
    },
    {
      group: 'Filer', name: 'Läs en textfil rad för rad', tags: 'files read data txt import läsa in',
      hint: 'Du väljer själv filen vid körning. split delar texten vid radbrytningar och trim tar bort omgivande blanksteg.',
      code: `const textfil = await file.readText();
for (const rad of textfil.split(/\\r?\\n/)) {
  if (rad.trim()) log(rad.trim());
}`
    },
    {
      group: 'Filer', name: 'Läs JSON', tags: 'files read data lista objekt array import läsa in',
      hint: 'Välj en JSON-fil. Här visas de första fem posterna om filen innehåller en lista. För ett objekt visas fältnamnen.',
      code: `const data = await file.readJSON();
if (Array.isArray(data)) {
  log(data.slice(0, 5));
} else if (data && typeof data === "object") {
  log(Object.keys(data));
} else {
  log(data);
}`
    },
    {
      group: 'Filer', name: 'Läs enkla CSV-filer', tags: 'files read data tabell tsv import läsa in',
      hint: 'För enkla rader utan citattecken, kommatecken inuti fält eller inbäddade radbrytningar. Använd "\\t" som avgränsare för en TSV-fil.',
      code: `const csv = await file.readText();
const avgränsare = ",";
for (const rad of csv.split(/\\r?\\n/)) {
  if (!rad.trim()) continue;
  const kolumner = rad.split(avgränsare);
  log(kolumner[0], kolumner[1]);
}`
    },
    {
      group: 'AI', name: 'Fråga en AI-modell', tags: 'lokal local ollama api online prompt llm',
      hint: 'Välj lokal server eller API och modell i panelen. Skriv aldrig API-nyckeln i koden. Granska frågan och mottagaren innan du godkänner varje anrop.',
      code: `const fråga = "Hur fungerar en for-loop?";
const förklaring = await ai.ask(fråga);
log(förklaring);`
    },
    {
      group: 'AI', name: 'Sammanfatta sidtext', tags: 'lokal local ollama api online prompt summary',
      hint: 'Här ingår text från sidan i frågan. Kontrollera förhandsvisningen i panelen. Avbryt om texten innehåller känsliga uppgifter.',
      code: `const stycke = await page.one("article p");
if (stycke?.text) {
  const uppgift = "Sammanfatta på svenska.\\n";
  log(await ai.ask(uppgift + stycke.text));
} else {
  log("Hittade inget stycke i artikeln.");
}`
    }
  ];

  const count = h('span', {class: 'meta', role: 'status'});
  const search = h('input', {type: 'search', placeholder: 'Sök exempel', 'aria-label': 'Sök exempel',
    autocomplete: 'off', onInput: filter});
  const topic = h('select', {'aria-label': 'Välj exempel', onChange: preview});
  const hint = h('p', {class: 'hint'});
  const code = h('pre', {tabindex: 0, 'aria-label': 'Kodexempel'});
  const add = btn([icon('plus', 15), 'Infoga'], () => {
    if (!details.closest('.tool-panel')) details.open = false;
    insert(code.textContent);
  });
  add.title = 'Infoga koden vid markören';

  const details = h('details', {class: 'code-help'},
    h('summary', {class: 'row', tabindex: 0}, icon('info', 16),
      h('span', {class: 'grow label'}, 'Hjälp och exempel'), count, icon('chevronDown', 15)),
    h('style', {}, `
      .code-help { border: 1px solid var(--line); border-radius: 9px; background: var(--surface) }
      .code-help > summary { cursor: pointer; color: var(--accent); padding: 9px 11px; border-radius: 8px }
      .code-help > summary:hover { background: var(--hover) }
      .code-help[open] > summary svg:last-child { transform: rotate(180deg) }
      .code-help .stack { gap: 8px; padding: 0 10px 10px }
      .code-help .search { flex: 0 1 152px }
      .code-help :is(input, select) { font-size: 13px }
      .code-help select { flex: 1 }
      .code-help pre { margin: 0; max-height: 166px; padding: 9px 10px; overflow: auto;
        background: var(--bg); color: #d7ecff; user-select: text; border-radius: 7px;
        font: 12.5px/1.5 "Cascadia Mono", Consolas, monospace; white-space: pre-wrap }
      .code-help .actions .btn { color: var(--accent); min-height: 30px; padding-block: 5px }
      @media (max-width: 410px) {
        .code-help .row:not(summary) { flex-wrap: wrap }
        .code-help .search, .code-help select { flex: 1 1 100% }
      }`),
    h('div', {class: 'stack'},
      h('div', {class: 'row'}, h('div', {class: 'search'}, icon('search', 16), search), topic),
      hint, code, h('div', {class: 'actions'}, add)));

  function preview() {
    const example = topic.disabled ? null : examples[Number(topic.value)];
    hint.textContent = example?.hint ?? 'Inga träffar. Prova ett annat sökord eller rensa sökningen.';
    code.hidden = add.parentElement.hidden = !example;
    code.textContent = example?.code ?? '';
    code.scrollTop = 0;
  }
  // Tokenize both sides so "for-loop", "for loop" and API calls with () work.
  const terms = value => value.toLowerCase().match(/[\p{L}\d]+/gu) ?? [];
  function filter() {
    const words = terms(search.value);
    const previous = topic.value;
    topic.replaceChildren();
    let group;
    examples.forEach(({group: label, name, tags, hint, code}, index) => {
      const text = terms([label, name, tags, hint, code].join(' '));
      if (!words.every(word => text.some(part => part.startsWith(word)))) return;
      if (group?.label !== label) {
        group = h('optgroup', {label});
        topic.append(group);
      }
      group.append(h('option', {value: index}, name));
    });
    const matches = topic.options.length;
    count.textContent = words.length ? matches + ' av ' + examples.length : examples.length + ' exempel';
    topic.disabled = !matches;
    if (!matches) topic.append(h('option', {}, 'Ingen träff'));
    if ([...topic.options].some(option => option.value === previous)) topic.value = previous;
    preview();
  }
  filter();
  return details;
}
