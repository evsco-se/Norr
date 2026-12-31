// Norr's own pages. They reuse the panel's building blocks from menus.js.
// Functions declared here with the same name replace the panel's versions,
// because a page has a sidebar instead of a close button and a fixed size.
const pageList = [
  ['installningar', 'Inställningar', 'gear', 'settings'],
  ['skydd', 'Annonsblockering', 'shield', 'protection'],
  null,
  ['bokmarken', 'Bokmärken', 'bookmark', 'bookmarks'],
  ['historik', 'Historik', 'history', 'history'],
  ['hamtat', 'Hämtade filer', 'download', 'downloads'],
  null,
  ['losenord', 'Lösenord', 'key', 'vault'],
  ['inkognito', 'Alltid inkognito', 'eyeOff', 'privacy'],
  ['skript', 'Skript', 'code', 'library'],
  null,
  ['om', 'Om Norr', 'info', 'about']
];
Object.assign(paths, {
  gear: 'M12 15.2a3.2 3.2 0 1 0 0-6.4 3.2 3.2 0 0 0 0 6.4ZM10.3 3h3.4l.5 2.6 2 1.1 2.5-.9 1.7 3-2 1.7v2.9l2 1.7-1.7 3-2.5-.9-2 1.2-.5 2.6h-3.4l-.5-2.6-2-1.2-2.5.9-1.7-3 2-1.7v-2.9l-2-1.7 1.7-3 2.5.9 2-1.1Z',
  file: 'M13 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V10L13 3Zm0 0v7h7',
  stop: 'M6 6h12v12H6Z'
});
const pageName = location.pathname.slice(1);
const pageInfo = pageList.find(item => item?.[0] === pageName) || pageList[0];
let config;
let onSettings;

function drawSide() {
  const side = document.getElementById('side');
  side.replaceChildren(h('div', {class: 'brand'}, icon('logo', 27), h('span', {}, 'Norr')),
    ...pageList.map(item => item ? h('a', {href: '/' + item[0], title: tr(item[1]),
      'aria-current': item === pageInfo ? 'page' : null}, icon(item[2]), h('span', {}, tr(item[1]))) : h('hr')));
}
function closePanel() {}
function fitPanel() {}
function header(title, onBack, ...actions) {
  backAction = onBack || null;
  const heading = h('h1', {id: 'heading', class: 'truncate grow'}, title);
  bar.replaceChildren();
  if (backAction) bar.append(iconBtn('back', tr('Tillbaka'), backAction));
  bar.append(heading, ...actions.filter(Boolean));
  return heading;
}
function show(name) {
  leaveScreen();
  currentScreen = name;
  renderScreen();
  window.scrollTo(0, 0);
}
function renderScreen() {
  root.className = currentScreen;
  switch (currentScreen) {
    case 'settings': return renderSettings();
    case 'protection': return renderProtection();
    case 'bookmarks': return renderBookmarkPage();
    case 'star': return renderBookmarkEditor();
    case 'history': return renderHistory();
    case 'downloads': return renderDownloads();
    case 'vault': return renderVault();
    case 'privacy': return renderPrivacy();
    case 'library': return renderLibrary();
  }
}

// --- Settings ----------------------------------------------------------

const pageLocale = () => document.documentElement.lang || 'sv';
const shortcutText = keys => keys.split('+').map(k => ['Ctrl', 'Skift', 'Delete'].includes(k) ? tr(k) : k).join('+');
const set = (key, value) => send({cmd: 'settingsSet', key, value});
function group(id, title, ...rows) {
  return [h('h2', {class: 'group-title', id}, title), h('section', {class: 'group', 'data-group': title}, rows.filter(Boolean))];
}
function option(title, hint, ...controls) {
  return h('div', {class: 'option'}, h('div', {class: 'grow'}, h('div', {class: 'label'}, title),
    hint && h('div', {class: 'hint'}, hint)), ...controls);
}
function choice(title, hint, key, choices, onChange) {
  const select = h('select', {'aria-label': title, 'data-key': key, onChange: () => {
    const value = choices[select.selectedIndex][0];
    if (onChange) onChange(value);
    else set(key, value);
  }}, choices.map(([value, label]) => h('option', {value}, label)));
  select.selectedIndex = Math.max(0, choices.findIndex(([value]) => value === config.values[key]));
  return option(title, hint, select);
}
function flag(title, hint, key) {
  const control = toggle(title, config.values[key], value => set(key, value), hint);
  control.dataset.key = key;
  return control;
}
function accentOption() {
  const title = tr('Accentfärg');
  const current = config.values.accent.toLowerCase();
  const samples = ['#ad9aff', '#7eb7ff', '#58ccbb', '#f4ad76', '#ee87ad'];
  const palette = h('div', {class:'swatches', role:'group', 'aria-label':title});
  for (const color of samples) {
    const swatch = h('button', {type:'button', 'aria-label':color,
      'aria-pressed':String(color === current), onClick:() => set('accent',color)});
    swatch.style.backgroundColor = color;
    palette.append(swatch);
  }
  const custom = h('input', {type:'color', value:current, title, 'aria-label':title, 'data-key':'accent',
      onChange:() => set('accent',custom.value)});
  palette.append(custom);
  return option(title,tr('Anpassas för kontrast i ljust och mörkt läge.'),palette);
}
function textOption(title, hint, key, placeholder) {
  const input = h('input', {type: 'text', value: config.values[key], placeholder, spellcheck: 'false',
    autocomplete: 'off', 'aria-label': title, onChange: () => set(key, input.value.trim())});
  return option(title, hint, input);
}
function startupPages(pages) {
  const save = next => set('startup_pages', next);
  const useOpen = () => send({cmd: 'startupUseOpen'});
  const useTabs = btn(tr('Använd öppna flikar'), () => {
    if (pages.length) toast(tr('Ersätta listan med öppna flikar i det här fönstret?'), tr('Ersätt'), useOpen);
    else useOpen();
  });
  const list = h('ol', {class: 'items', 'aria-label': tr('Sidor som öppnas vid start')});
  const input = h('input', {type: 'text', inputmode: 'url', dir: 'ltr', placeholder: tr('Till exempel svt.se'),
    autocomplete: 'off', spellcheck: 'false'});
  const submit = h('button', {class: 'btn primary', type: 'submit'}, tr('Lägg till'));
  const editor = h('form', {class: 'row', onSubmit: event => {
    event.preventDefault();
    const url = input.value.trim();
    if (!url) {
      input.focus();
      return toast(tr('Ange en webbadress, till exempel svt.se.'));
    }
    if (pages.some((page, i) => i !== editing && page === url)) {
      input.select();
      return toast(tr('Sidan finns redan i listan.'));
    }
    // Let Norr validate and resolve the address just like the address bar.
    const next = pages.slice();
    next[editing] = url;
    save(next);
  }}, input, submit);
  let editing = pages.length;
  const cancel = iconBtn('close', tr('Avbryt redigeringen'), () => {
    const previous = editing;
    editing = pages.length;
    draw();
    list.children[previous].querySelector('button').focus();
  });
  input.onkeydown = event => {
    if (event.key === 'Escape' && editing < pages.length) {
      event.preventDefault();
      cancel.click();
    }
  };
  function draw() {
    const adding = editing === pages.length;
    input.value = pages[editing] || '';
    input.setAttribute('aria-label', adding ? tr('Ny webbadress') : tr('Ändra webbadress'));
    submit.textContent = adding ? tr('Lägg till') : tr('Spara');
    cancel.hidden = adding;
    list.replaceChildren(...pages.map((url, i) => {
      if (i === editing) return h('li', {class: 'entry'}, editor);
      const edit = () => {
        editing = i;
        draw();
        input.select();
      };
      const move = to => {
        const next = pages.slice();
        [next[i], next[to]] = [next[to], next[i]];
        save(next);
      };
      const up = iconBtn('up', tr('Flytta upp sida {n}').replace('{n}', i + 1), () => move(i - 1));
      const down = iconBtn('down', tr('Flytta ned sida {n}').replace('{n}', i + 1), () => move(i + 1));
      up.disabled = i === 0;
      down.disabled = i === pages.length - 1;
      const remove = iconBtn('trash', tr('Ta bort sida {n}').replace('{n}', i + 1), () => save(pages.filter((_, n) => n !== i)));
      remove.classList.add('remove');
      return h('li', {class: 'entry'}, h('button', {class: 'open row', title: url, onClick: edit,
        'aria-label': tr('Redigera sida {n}').replace('{n}', i + 1)}, h('span', {class: 'subtle'}, String(i + 1)),
        h('span', {class: 'truncate', dir: 'ltr'}, url), icon('edit', 15)), up, down, remove);
    }));
    if (adding && pages.length < 20) tabs.before(editor);
  }
  editor.append(cancel);
  const tabs = h('div', {class: 'row startup-tabs'},
    h('div', {class: 'hint grow'}, tr('Hämta sidor från det här fönstret. Fästa flikar och inkognitoflikar hoppas över.')), useTabs);
  const box = h('div', {class: 'startup-pages stack'},
    h('div', {class: 'hint'}, pages.length
      ? tr('Den första sidan visas direkt. Du kan lägga till upp till 20 sidor.')
      : tr('Norr öppnar en ny flik tills du lägger till en sida.')),
    pages.length ? list : null, tabs);
  draw();
  return box;
}
function ago(ms) {
  if (!ms) return tr('De inbyggda listorna används');
  return tr('Uppdaterades ') + new Intl.DateTimeFormat(pageLocale(), {dateStyle: 'long', timeStyle: 'short'}).format(ms);
}

// Links such as norr://installningar#rensa open the right section.
let jumped = false;
function jump() {
  jumped = true;
  if (location.hash.length < 2) return;
  const search = root.querySelector('input[type=search]');
  if (search?.value) {
    search.value = '';
    search.dispatchEvent(new Event('input'));
  }
  document.getElementById(location.hash.slice(1))?.scrollIntoView();
}
window.addEventListener('hashchange', () => {
  if (currentScreen === 'settings') jump();
  else if (['bookmarks', 'star'].includes(currentScreen)) show('bookmarks');
});

function renderSettings() {
  header(tr('Inställningar'));
  if (!config) return root.replaceChildren(emptyList('gear', tr('Hämtar inställningar…')));
  const v = config.values;
  const keep = root.querySelector('input[type=search]')?.value || '';
  const search = searchBox(tr('Sök bland inställningar'), keep, filter);
  const engines = [...config.engines, ['custom', v.search_custom ? tr('Egen: ') + siteName(v.search_custom.replace('%s', '')) : tr('Egen sökmotor…')]];
  let custom;
  const customRow = () => {
    const input = h('input', {type: 'text', value: v.search_custom, placeholder: 'https://exempel.se/?q=%s',
      spellcheck: 'false', 'aria-label': tr('Sökmotorns adress')});
    const save = () => set('search_custom', input.value.trim());
    input.onkeydown = event => { if (event.key === 'Enter') save(); };
    custom = option(tr('Egen sökmotor'), tr('Skriv %s där sökorden ska stå.'), input, btn(tr('Spara'), save));
    custom.hidden = v.search_engine !== 'custom';
    return custom;
  };
  const kinds = {history: tr('Historik och öppna flikar'), cookies: tr('Cookies och webbplatsdata'), cache: tr('Cachade filer')};
  const checks = Object.entries(kinds).map(([kind, label]) =>
    h('label', {}, h('input', {type: 'checkbox', value: kind, checked: kind !== 'cookies'}), label));
  const span = h('select', {'aria-label': tr('Tidsperiod')},
    [[1, tr('Senaste timmen')], [24, tr('Senaste dygnet')], [168, tr('Senaste veckan')], [672, tr('Senaste fyra veckorna')], [0, tr('Allt')]]
      .map(([value, label]) => h('option', {value}, label)));
  const clear = btn(tr('Rensa'), () => {
    const picked = checks.map(c => c.firstChild).filter(c => c.checked).map(c => c.value);
    if (!picked.length) return toast(tr('Välj vad du vill rensa.'));
    const logout = picked.includes('cookies') ? tr(' Du loggas ut från webbplatser.') : '';
    toast(tr('Rensa {period}?').replace('{period}', () => span.selectedOptions[0].textContent.toLocaleLowerCase(pageLocale())) + logout, tr('Rensa'), () => {
      clear.disabled = true;
      send({cmd: 'clearData', kinds: picked, hours: Number(span.value)});
    });
  }, 'btn danger');
  const permissionNames = {microphone: tr('Mikrofon'), camera: tr('Kamera'), location: tr('Plats'), notifications: tr('Aviseringar'),
    sensors: tr('Rörelsesensorer'), clipboard: tr('Läsa urklipp')};
  const permission = ([key, label]) => {
    const blocked = v.blocked_permissions.includes(key);
    const select = h('select', {'aria-label': label, onChange: () => set('permission_' + key, select.selectedIndex === 1)},
      h('option', {}, tr('Fråga varje webbplats')), h('option', {}, tr('Neka alla')));
    select.selectedIndex = blocked ? 1 : 0;
    return option(label, null, select);
  };
  const sites = h('div', {class: 'option wide', id: 'site-permissions'}, h('span', {class: 'hint'}, tr('Hämtar webbplatser…')));
  const importNames = {chrome: 'Chrome', brave: 'Brave', edge: 'Edge'};
  const content = [
    ...group('start', tr('Start och startsida'),
      h('div', {}, choice(tr('När Norr startar'), tr('Fästa flikar öppnas alltid.'), 'startup',
        [['home', tr('Öppna startsidan')], ['restore', tr('Fortsätt där jag slutade')],
         ['start', tr('Öppna en ny flik')], ['pages', tr('Öppna valda sidor')]]),
        v.startup === 'pages' && startupPages(v.startup_pages)),
      textOption(tr('Startsida'), tr('För hemknappen och ”Öppna startsidan”. Lämna tomt för Norrs egen sida.'), 'home_url', tr('Norrs startsida')),
      option(tr('Norrs nya flik'), tr('Välj Anpassa på sidan för att ändra bakgrund och snabblänkar.'),
        btn(tr('Öppna ny flik'), () => send({cmd: 'open', url: location.origin + '/'})))),
    ...group('sok', tr('Sök och adressfält'),
      choice(tr('Sökmotor'), tr('Används i adressfältet och på startsidan.'), 'search_engine', engines, value => {
        if (value === 'custom' && !v.search_custom) { custom.hidden = false; custom.querySelector('input').focus(); }
        else set('search_engine', value);
      }), customRow(),
      flag(tr('Förslag i adressfältet'), tr('Från din historik och dina bokmärken på den här datorn. Inget skickas medan du skriver.'), 'suggestions')),
    ...group('ai', tr('AI i Norr'),
      flag(tr('Aktivera AI-assistenten'),
        tr('Öppna chatten med {keys} och välj en lokal modell eller ett API för att sammanfatta sidor och skapa skript. När du stänger av AI spärras även AI-anrop från skript. Sparade chattar och nycklar finns kvar.')
          .replace('{keys}', shortcutText('Ctrl+Skift+A')), 'browser_ai')),
    ...group('utseende', tr('Utseende'),
      choice(tr('Tema i Norr'), tr('Ändrar färgerna i menyer, verktygsfält och på Norrs egna sidor.'), 'ui_theme',
        [['dark', tr('Mörkt')], ['light', tr('Ljust')]]),
      accentOption(),
      flag(tr('Lodräta flikar'), null, 'vertical_tabs'),
      v.vertical_tabs && flag(tr('Visa fliknamn i sidofältet'), shortcutText('Alt+Skift+B'), 'sidebar'),
      v.vertical_tabs && flag(tr('Genomskinliga ytor i sidofältet'), null, 'translucency'),
      choice(tr('Språk i Norr'), null, 'language',
        [['sv', 'Svenska'], ['en', 'English'], ['de', 'Deutsch'], ['es', 'Español'], ['fr', 'Français']]),
      flag(tr('Visa bokmärkesfältet'), shortcutText('Ctrl+Skift+B'), 'bookmark_bar'),
      choice(tr('Färger på webbplatser'), tr('För webbplatser som har både ljust och mörkt läge.'), 'color_scheme',
        [['auto', tr('Som i Windows')], ['light', tr('Ljust')], ['dark', tr('Mörkt')]]),
      choice(tr('Standardzoom'), tr('Gäller nya flikar.'), 'default_zoom',
        [75, 80, 90, 100, 110, 125, 150, 175, 200].map(n => [n, n + ' %']))),
    ...group('annonser', tr('Annonser och cookies'),
      h('div', {class: 'option'}, h('div', {class: 'grow'}, h('div', {class: 'label'}, tr('Annonsblockering')),
        h('div', {class: 'hint'}, tr('Filterlistor, statistik och webbplatser där skyddet är av.'))),
        btn(tr('Öppna'), () => { location.href = '/skydd'; })),
      flag(tr('Godkänn alla cookies automatiskt'), tr('Klickar på knappen åt dig. Webbplatser kan då använda cookies för statistik och marknadsföring.'), 'auto_accept_cookies')),
    ...group('prestanda', tr('Prestanda'),
      flag(tr('Låt inaktiva flikar vila'), tr('Norr håller flikar vakna när det upptäcker uppspelning, samtal eller ändrade formulär.'), 'sleep_tabs'),
      choice(tr('Vila efter'), null, 'sleep_after', [[30, tr('30 sekunder')], [60, tr('1 minut')], [300, tr('5 minuter')], [900, tr('15 minuter')]]),
      flag(tr('Frigör minne vid minnesbrist'), tr('När Windows har ont om minne kan Norr ladda ur vilande flikar efter 30 sekunders inaktivitet. Inkognitoflikar undantas.'), 'discard_pressure'),
      choice(tr('Ladda ur flikar efter'), tr('Den här timern är separat från minnesbrist. Sidan laddas om när du återvänder.'), 'discard_after',
        [[0, tr('Aldrig')], [15, tr('15 minuter')], [30, tr('30 minuter')], [60, tr('1 timme')], [120, tr('2 timmar')], [240, tr('4 timmar')]])),
    ...group('hamtningar', tr('Hämtningar'),
      option(tr('Mapp'), v.download_dir || tr('Windows vanliga hämtningsmapp'),
        v.download_dir ? btn(tr('Återställ'), () => set('download_dir', '')) : null, btn(tr('Ändra…'), () => send({cmd: 'pickFolder'}))),
      flag(tr('Fråga var varje fil ska sparas'), null, 'download_ask')),
    ...group('rensa', tr('Rensa webbläsardata'),
      h('div', {class: 'option wide'}, h('div', {class: 'checks grow'}, checks)),
      option(tr('Tidsperiod'), tr('Bokmärken, lösenord och hämtade filer finns kvar.'), span, clear)),
    ...group('behorigheter', tr('Behörigheter för webbplatser'), ...Object.entries(permissionNames).map(permission), sites),
    ...group('import', tr('Importera bokmärken'),
      config.browsers.length ? option(tr('Från en annan webbläsare'), tr('Dubbletter hoppas över. Den andra webbläsaren ändras inte.'),
        ...config.browsers.map(name => btn(importNames[name], () => send({cmd: 'import', from: name}))))
        : option(tr('Hittade ingen annan webbläsare'), tr('Norr kan importera från Chrome, Brave och Edge.'))),
    ...group('kortkommandon', tr('Kortkommandon'), h('div', {class: 'keys'}, [
      [tr('Adressfältet'), 'Ctrl+L'], [tr('Ny flik'), 'Ctrl+T'], [tr('Stäng flik'), 'Ctrl+W'], [tr('Öppna stängd flik'), 'Ctrl+Skift+T'],
      [tr('Nästa flik'), 'Ctrl+Tab'], [tr('Gå till flik 1–8'), 'Ctrl+1–8'], [tr('Nytt fönster'), 'Ctrl+N'], [tr('Ny inkognitoflik'), 'Ctrl+Skift+N'],
      [tr('Sök på sidan'), 'Ctrl+F'], [tr('Skriv ut'), 'Ctrl+P'], [tr('Helskärm'), 'F11'], [tr('Zooma'), 'Ctrl+plus / minus / 0'],
      [tr('Spara bokmärke'), 'Ctrl+D'], [tr('Bokmärkesfältet'), 'Ctrl+Skift+B'], [tr('Bokmärken'), 'Ctrl+Skift+O'], [tr('Historik'), 'Ctrl+H'],
      [tr('Hämtade filer'), 'Ctrl+J'], [tr('Lösenord'), 'Ctrl+Skift+P'], [tr('Webbskript'), 'Ctrl+Skift+K'], [tr('Bild-i-bild'), 'Alt+P'],
      [tr('AI-assistent (om aktiverad)'), 'Ctrl+Skift+A'],
      [tr('Källkod'), 'Ctrl+U'], [tr('Granska'), 'F12'], [tr('Inställningar'), 'Ctrl+,'], [tr('Rensa data'), 'Ctrl+Skift+Delete']
    ].map(([name, keys]) => h('div', {}, h('span', {}, name), h('kbd', {}, shortcutText(keys)))))),
    ...group('om', tr('Om Norr'),
      option('Norr ' + config.version, tr('Webbmotor: Microsoft Edge WebView2 ') + (config.engine || tr('okänd version'))),
      option(tr('Licenser'), tr('Alla rättigheter förbehållna för Norrs egen kod. Tredjepartskomponenter har egna villkor.'),
        h('a', {class: 'btn', href: '/om#licenser'}, tr('Visa licenser'), icon('next', 15))),
      option(tr('Profilmapp'), config.profile),
      option(tr('Återställ inställningar'), tr('Bokmärken, historik, lösenord och skript finns kvar.'),
        btn(tr('Återställ'), () => toast(tr('Återställa alla inställningar?'), tr('Återställ'), () => send({cmd: 'settingsReset'})), 'btn danger')))
  ];
  function filter(value) {
    const words = value.trim().toLocaleLowerCase(pageLocale()).split(/\s+/).filter(Boolean);
    let any = false;
    for (const section of root.querySelectorAll('.group')) {
      let visible = false;
      for (const row of section.children) {
        if (row === custom && v.search_engine !== 'custom') continue;
        const text = (section.dataset.group + ' ' + row.textContent).toLocaleLowerCase(pageLocale());
        row.hidden = !words.every(word => text.includes(word));
        visible ||= !row.hidden;
      }
      section.hidden = section.previousElementSibling.hidden = !visible;
      any ||= visible;
    }
    none.hidden = any;
  }
  const none = h('p', {class: 'empty', hidden: true}, tr('Ingen inställning matchar sökningen.'));
  root.replaceChildren(search, ...content, none);
  if (keep) filter(keep);
  onSettings = () => {
    const y = scrollY;
    const focus = document.activeElement?.dataset?.key || document.activeElement?.getAttribute('aria-label');
    renderSettings();
    window.scrollTo(0, y);
    if (focus) root.querySelector('[aria-label="' + CSS.escape(focus) + '"],[data-key="' + CSS.escape(focus) + '"]')?.focus({preventScroll: true});
  };
  onListMessage = data => {
    if (data.event === 'cleared') {
      clear.disabled = false;
      toast(data.ok ? tr('Webbläsardata har rensats.') : tr('All data kunde inte rensas.'));
    }
    if (data.event === 'imported') toast(data.count === 1 ? tr('Ett bokmärke importerades.') : data.count ? data.count + tr(' bokmärken importerades.') : tr('Alla bokmärken fanns redan.'));
    if (data.event === 'permissions') {
      const names = {1: tr('Mikrofon'), 2: tr('Kamera'), 3: tr('Plats'), 4: tr('Aviseringar'), 5: tr('Rörelsesensorer'), 6: tr('Läsa urklipp'),
        7: tr('Flera hämtningar'), 8: tr('Filer'), 9: tr('Autouppspelning'), 10: tr('Typsnitt'), 11: 'MIDI', 12: tr('Fönster')};
      const list = h('div', {class: 'items grow'}, data.entries.map(({origin, kind, allowed}) =>
        h('div', {class: 'entry'}, h('span', {class: 'open row'}, h('span', {class: 'grow truncate', dir: 'ltr'}, siteName(origin)),
          h('span', {}, names[kind] || tr('Annat')), h('span', {class: allowed ? 'tag' : 'tag off'}, allowed ? tr('Tillåts') : tr('Nekas'))),
          iconBtn('trash', tr('Glöm valet för ') + siteName(origin), () => send({cmd: 'permissionReset', origin, kind})))));
      sites.replaceChildren(data.entries.length ? list
        : h('span', {class: 'hint'}, tr('Inga webbplatser har egna behörigheter ännu.')));
    }
  };
  window.onPanelError = () => { clear.disabled = false; };
  send({cmd: 'permissions'});
  if (!jumped) jump();
}

// --- About -------------------------------------------------------------

let aboutData;
function renderAbout(data) {
  aboutData = data;
  currentScreen = 'about';
  document.title = tr(pageInfo[1]);
  header(tr(pageInfo[1]));
  root.className = 'about';
  const link = (label, href) => h('a', {href, rel: 'noreferrer'}, label, icon('external', 14));
  const text = (label, value) => h('pre', {tabindex: 0, 'aria-label': label}, value);
  const notice = (name, terms, ...body) => h('details', {},
    h('summary', {}, icon('next', 16), h('span', {class: 'grow'}, name), h('span', {class: 'hint'}, terms)),
    h('div', {class: 'stack'}, body));

  // Filter whole notice groups so a matching package keeps its license text.
  const groups = data.notices.split(/(?=^={64}\r?$)/m);
  const notices = text(tr('Tredjepartslicenser'), data.notices);
  const search = searchBox(tr('Sök efter paket eller licens'), '', value => {
    const query = value.trim().toLowerCase();
    notices.textContent = groups.filter(part => part.toLowerCase().includes(query)).join('') || tr('Inga träffar.');
    notices.scrollTop = 0;
  });
  root.replaceChildren(
    h('section', {class: 'about-brand'}, icon('logo', 58),
      h('div', {}, h('div', {class: 'row'}, h('strong', {}, 'Norr ' + data.version), h('span', {class: 'tag'}, 'Windows x64')),
        h('div', {class: 'hint'}, 'Microsoft Edge WebView2 ' + (data.engine || tr('okänd version'))))),
    ...group('licenser', tr('Licenser'),
      notice(tr('Norrs egen kod'), tr('Alla rättigheter förbehållna'), text(tr('Norrs licens'), data.license)),
      notice(tr('EasyList och EasyPrivacy'), 'CC BY-SA 3.0',
        h('p', {}, tr('The EasyList authors har skapat filterlistorna. Norr sammanställer de regler som stöds till ett filterindex. Samma licens gäller för listorna och indexet.')),
        h('div', {class: 'sources'}, link('EasyList', 'https://easylist.to/easylist/easylist.txt'),
          link('EasyPrivacy', 'https://easylist.to/easylist/easyprivacy.txt')),
        text('Creative Commons BY-SA 3.0', data.cc)),
      notice('adblock-rust', 'Mozilla Public License 2.0',
        h('p', {}, tr('Norr använder Braves filtermotor utan ändringar.')),
        link(tr('Källkod för adblock 0.14.0'), 'https://static.crates.io/crates/adblock/adblock-0.14.0.crate'),
        text('Mozilla Public License 2.0', data.mpl)),
      notice(tr('Alla tredjepartskomponenter'), tr('Licenser och källor'), search, notices)),
    h('p', {class: 'hint'}, tr('Licenstexterna är inbyggda och går att läsa utan internetanslutning.')));
  if (location.hash === '#licenser') document.getElementById('licenser').scrollIntoView();
}

// --- Ad blocking -------------------------------------------------------

function renderProtection() {
  header(tr('Annonsblockering'));
  if (!config) return root.replaceChildren(emptyList('shield', tr('Hämtar status…')));
  const {values: v, filters} = config;
  const update = btn(filters.busy ? tr('Uppdaterar…') : tr('Uppdatera nu'), () => {
    update.disabled = true;
    send({cmd: 'filtersUpdate'});
  }, 'btn primary');
  update.disabled = filters.busy;
  const names = filters.names.length ? filters.names.join(', ') : 'EasyList, EasyPrivacy';
  root.replaceChildren(
    h('div', {class: 'row stats'},
      h('div', {class: 'card'}, h('span', {class: 'number'}, state.total.toLocaleString(pageLocale())), h('span', {class: 'meta'}, tr('Blockerade anrop totalt'))),
      h('div', {class: 'card'}, h('span', {class: 'number'}, String(filters.names.length || 2)), h('span', {class: 'meta'}, tr('Aktiva filterlistor')))),
    ...group('listor', tr('Filterlistor'),
      option(ago(filters.updated), names, update),
      filters.error && h('div', {class: 'option'}, h('div', {class: 'error grow'}, filters.error)),
      flag(tr('Uppdatera automatiskt'), tr('Norr hämtar nya listor var fjärde dag från listornas egna webbplatser.'), 'filter_updates'),
      flag(tr('Svenska annonser'), tr('Frellwits svenska filter för svenska webbplatser och annonsnätverk.'), 'filter_swedish'),
      flag(tr('uBlocks filter'), tr('Tar fler annonser och rättar sidor som annars går sönder.'), 'filter_ublock')),
    ...group('undantag', tr('Webbplatser där skyddet är av'), ...(v.exceptions.length ? v.exceptions.map(host =>
      option(host, null, btn(tr('Slå på skyddet'), () => send({cmd: 'shieldOff', host})))) :
      [h('div', {class: 'option'}, h('span', {class: 'hint'}, tr('Skyddet är på överallt. Stäng av det för en webbplats med skölden i verktygsfältet.')))])),
    h('p', {class: 'hint'}, tr('Annonser i YouTubes spelare tas bort av ett eget filter. Annonser som är inbakade i själva videon kan inte tas bort.')));
  onSettings = renderProtection;
}

// --- Bookmarks ---------------------------------------------------------

function renderBookmarkPage() {
  const edit = location.hash.match(/^#redigera-(\d+)$/);
  if (edit && state.bookmarks[edit[1]]) {
    history.replaceState(null, '', location.pathname);
    return editBookmark(Number(edit[1]));
  }
  header(tr('Bokmärken'), null, btn([icon('plus', 16), tr('Lägg till')], () => editBookmark(-1), 'btn primary'));
  const folders = bookmarkFolders();
  if (folderFilter && !folders.includes(folderFilter)) folderFilter = null;
  const chips = h('div', {class: 'chips', role: 'group', 'aria-label': tr('Mapp')});
  const list = h('div', {class: 'items'});
  let limit = 200;
  const search = searchBox(tr('Sök på namn, adress eller mapp'), bookmarkSearch, value => { bookmarkSearch = value; draw(); });
  function drawChips() {
    const count = folder => state.bookmarks.filter(b => folder == null || b.folder === folder).length;
    chips.replaceChildren(...[[null, tr('Alla')], ['', tr('Utan mapp')], ...folders.map(f => [f, f])].map(([folder, label]) => {
      const chip = h('button', {class: 'chip', 'aria-pressed': String(folderFilter === folder), onClick: () => { folderFilter = folder; draw(); }},
        folder ? icon('folder', 15) : null, label, h('span', {class: 'meta'}, count(folder)));
      if (folder != null) {
        chip.ondragover = event => { event.preventDefault(); chip.classList.add('drop-line'); };
        chip.ondragleave = () => chip.classList.remove('drop-line');
        chip.ondrop = event => {
          event.preventDefault();
          const item = state.bookmarks[dragged];
          if (item) changeBookmark({cmd: 'bookmarkSave', index: dragged, title: item.title, url: item.url, folder}, renderBookmarkPage);
        };
      }
      return chip;
    }));
  }
  let dragged = -1;
  function draw() {
    drawChips();
    list.replaceChildren();
    const rows = state.bookmarks.map((item, index) => ({item, index})).filter(({item}) =>
      (folderFilter == null || (item.folder || '') === folderFilter) && matchesSearch(item, bookmarkSearch));
    const missing = [];
    state.icons ??= {};
    for (const {item, index} of rows.slice(0, limit)) {
      const site = siteOrigin(item.url);
      if (site && !(site in state.icons)) { state.icons[site] = ''; missing.push(site); }
      const open = (newTab, background = false) => send({cmd: 'bookmarkOpen', index, newTab, background});
      const row = h('div', {class: 'entry', 'data-bookmark': index, draggable: 'true'},
        h('button', {class: 'row open', title: item.url, onClick: event => open(event.ctrlKey || event.shiftKey, event.ctrlKey),
          onAuxclick: event => { if (event.button === 1) open(true, !event.shiftKey); }},
          siteIcon(item.url, 'bookmark'), entryTitle(item.title || item.url, item.url.replace(/^https?:\/\/(www\.)?/, '')),
          item.folder && folderFilter == null && h('span', {class: 'tag'}, item.folder)),
        iconBtn('external', tr('Öppna i ny flik'), () => open(true)),
        iconBtn('edit', tr('Redigera'), () => editBookmark(index)),
        (() => { const b = iconBtn('trash', tr('Ta bort'), () => deleteBookmark(index)); b.classList.add('remove'); return b; })());
      row.ondragstart = event => {
        dragged = index;
        event.dataTransfer.effectAllowed = 'copyMove';
        event.dataTransfer.setData('text/uri-list', item.url);
        event.dataTransfer.setData('text/plain', item.url);
      };
      row.ondragover = event => { if (dragged >= 0) { event.preventDefault(); row.classList.add('drop-line'); } };
      row.ondragleave = () => row.classList.remove('drop-line');
      row.ondrop = event => {
        event.preventDefault();
        const to = dragged < index ? index - 1 : index;
        if (dragged >= 0 && dragged !== to) changeBookmark({cmd: 'bookmarkMove', index: dragged, to}, renderBookmarkPage);
        dragged = -1;
      };
      list.append(row);
    }
    for (let i = 0; i < missing.length; i += 50) send({cmd: 'bookmarkIcons', sites: missing.slice(i, i + 50)});
    if (rows.length > limit) list.append(btn(tr('Visa fler ({count} kvar)').replace('{count}', (rows.length - limit).toLocaleString(pageLocale())), () => { limit += 200; draw(); }, 'btn more'));
    if (!rows.length) list.append(state.bookmarks.length ? emptyList('search', tr('Inga bokmärken matchar.'))
      : emptyList('bookmark', tr('Tryck på stjärnan eller Ctrl+D för att spara en sida. Du kan importera från Chrome, Brave och Edge i inställningarna.')));
  }
  root.replaceChildren(search, chips, list,
    h('p', {class: 'hint'}, tr('Dra en rad för att ändra ordningen, eller släpp den på en mapp. Ordningen är densamma i bokmärkesfältet.')));
  draw();
  search.querySelector('input').focus({preventScroll: true});
}
// The panel's editor and undo return to "its" list. On a page that is this one.
function renderBookmarks() { renderBookmarkPage(); }

// --- Downloads ---------------------------------------------------------

function renderDownloads() {
  header(tr('Hämtade filer'), null, btn(tr('Rensa listan'), () => send({cmd: 'downloads', op: 'clear'})));
  const list = h('div', {class: 'items'});
  const formatSize = [0, 1, 2].map(digits => new Intl.NumberFormat(pageLocale(), {
    minimumFractionDigits: digits, maximumFractionDigits: digits
  }));
  const size = n => n < 1e3 ? n + ' B' : n < 1e6 ? formatSize[0].format(n / 1e3) + ' kB'
    : n < 1e9 ? formatSize[1].format(n / 1e6) + ' MB' : formatSize[2].format(n / 1e9) + ' GB';
  const day = new Intl.DateTimeFormat(pageLocale(), {dateStyle: 'medium', timeStyle: 'short'});
  let timer, query = '', last = [], speed = {};
  const search = searchBox(tr('Sök bland hämtade filer'), '', value => { query = value; draw(); });
  const act = (op, id) => send({cmd: 'downloads', op, id});
  function draw() {
    list.replaceChildren();
    const rows = last.filter(e => matchesSearch({title: e.path, url: e.url}, query));
    for (const e of rows) {
      const name = e.path.split(/[\\/]/).pop() || siteName(e.url);
      const active = e.state === 'active';
      const gone = e.state === 'done' && !e.exists;
      let status = active ? size(e.received) + (e.total > 0 ? tr(' av ') + size(e.total) : '') + (speed[e.id] ? ' · ' + size(speed[e.id]) + '/s' : '')
        : e.state === 'stopped' ? tr('Avbruten') : gone ? tr('Flyttad eller borttagen') : size(e.received);
      status += ' · ' + siteName(e.url) + (active ? '' : ' · ' + day.format(e.started));
      const info = entryTitle(name, status);
      if (active) info.append(h('div', {class: 'progress'}, h('i', {style: 'width:' + (e.total > 0 ? 100 * e.received / e.total : 12) + '%'})));
      const open = h('button', {class: 'row open', disabled: e.state !== 'done' || gone, title: e.path, onClick: () => act('open', e.id)}, icon('file', 21), info);
      const remove = active ? iconBtn('stop', tr('Avbryt'), () => act('cancel', e.id)) : iconBtn('close', tr('Ta bort ur listan. Filen finns kvar.'), () => act('remove', e.id));
      list.append(h('div', {class: 'entry'}, open, e.state === 'done' && !gone ? iconBtn('folder', tr('Visa i mappen'), () => act('show', e.id)) : null, remove));
      if (e.state !== 'done' || gone) open.style.opacity = active ? 1 : .6;
    }
    if (!rows.length) list.append(emptyList('download', last.length ? tr('Inga filer matchar sökningen.') : tr('Filer du hämtar visas här.')));
  }
  onListMessage = data => {
    if (data.event !== 'downloads') return;
    for (const e of data.entries) {
      const old = last.find(o => o.id === e.id);
      speed[e.id] = e.state === 'active' && old ? Math.max(0, e.received - old.received) : 0;
    }
    last = data.entries;
    draw();
    clearTimeout(timer);
    if (data.active || !document.hidden) timer = setTimeout(() => act('list'), data.active ? 1000 : 4000);
  };
  const resume = () => { if (!document.hidden && currentScreen === 'downloads') act('list'); };
  document.addEventListener('visibilitychange', resume);
  window.onPanelLeave = () => {
    clearTimeout(timer);
    document.removeEventListener('visibilitychange', resume);
  };
  root.replaceChildren(search, list);
  act('list');
}

// --- Scripts -----------------------------------------------------------

function renderLibrary() {
  header(tr('Skript'));
  const list = h('div', {class: 'items'});
  const search = searchBox(tr('Sök på namn eller webbplats'), '', draw);
  let recipes = [];
  function draw(value = '') {
    list.replaceChildren();
    const rows = recipes.filter(r => matchesSearch({title: r.name, url: r.origin}, value));
    for (const r of rows) {
      const kind = r.code != null ? 'JavaScript, ' + r.code.split('\n').length + tr(' rader') : r.steps.length + tr(' steg');
      const remove = iconBtn('trash', tr('Ta bort ') + r.name, () =>
        toast(tr('Ta bort ”{name}”?').replace('{name}', () => r.name), tr('Ta bort'), () => send({cmd: 'scriptDelete', id: r.id})));
      remove.classList.add('remove');
      list.append(h('div', {class: 'entry'}, h('button', {class: 'row open', title: tr('Öppna ') + r.origin, onClick: () => send({cmd: 'open', url: r.origin + '/'})},
        icon(r.code != null ? 'code' : 'edit'), entryTitle(r.name, kind + ' · ' + r.origin)), remove));
    }
    if (!rows.length) list.append(emptyList('code', recipes.length ? tr('Inga skript matchar sökningen.') : tr('Du har inga sparade skript ännu.')));
  }
  onListMessage = data => {
    if (data.event !== 'scripts') return;
    recipes = data.recipes;
    draw();
    if (data.message) toast(data.message);
  };
  root.replaceChildren(h('p', {class: 'notice'}, tr('Skript hör till en webbplats. Öppna webbplatsen och tryck Ctrl+Skift+K för att skriva, bygga med block eller köra.')),
    search, list);
  send({cmd: 'scriptList'});
}

// --- Messages ----------------------------------------------------------

// The native host updates tr() and the document language before this hook.
window.norrRelabelPage = () => {
  document.title = tr(pageInfo[1]);
  drawSide();
  if (currentScreen === 'about') return renderAbout(aboutData);
  if (currentScreen === 'settings') {
    // Don't leave the language picker hidden by a query in the old language.
    const search = root.querySelector('input[type=search]');
    if (search) search.value = '';
    if (onSettings) onSettings();
    else renderSettings();
  } else if (currentScreen === 'protection' || currentScreen === 'bookmarks') {
    renderScreen();
  } else if (['history', 'downloads', 'library', 'vault', 'privacy'].includes(currentScreen)) {
    // Do not discard an edit, search or confirmation in another open tab.
    if (backAction || root.querySelector('input:not([type=search]),textarea,form') ||
        root.querySelector('input[type=search]')?.value) return;
    leaveScreen();
    renderScreen();
  }
};

function receivePage(event) {
  const {data} = event;
  if (pageName === 'om') {
    if (data?.event === 'about') renderAbout(data);
    return;
  }
  if (data?.event === 'error' && currentScreen === 'settings') {
    return receivePanelMessage({data: {...data, text: tr(data.text)}});
  }
  if (data?.event === 'browserAiChanged' && config) {
    // Keep an open settings tab in sync without losing edits in other fields.
    config.values.browser_ai = data.browserAi;
    root.querySelector('[data-key=browser_ai]')?.setAttribute('aria-checked', String(data.browserAi));
    return;
  }
  if (data?.event === 'settings') {
    config = data;
    if (/^#[0-9a-f]{6}$/i.test(data.tint)) document.documentElement.style.setProperty('--accent', data.tint);
    if (onSettings && ['settings', 'protection'].includes(currentScreen)) onSettings();
    else if (['settings', 'protection'].includes(currentScreen)) renderScreen();
    return;
  }
  if (['downloads', 'permissions', 'cleared', 'imported', 'scripts'].includes(data?.event)) return onListMessage?.(data);
  if (data?.event === 'state' && data.screen !== 'update') {
    data.screen = pageInfo[3];
    document.title = tr(pageInfo[1]);
  }
  receivePanelMessage(event);
}
document.addEventListener('DOMContentLoaded', () => {
  drawSide();
  window.chrome.webview.removeEventListener('message', receivePanelMessage);
  window.chrome.webview.addEventListener('message', receivePage);
});
// A page keeps the browser's normal Tab order and only adds a few keys.
function panelKeys(event) {
  const {key, target} = event;
  if (key === 'Escape' && !event.defaultPrevented) {
    if (target.matches?.('input[type=search]') && target.value) {
      event.preventDefault();
      target.value = '';
      target.dispatchEvent(new Event('input'));
    } else if (backAction) {
      event.preventDefault();
      backAction();
    }
  } else if ((key === 'ArrowDown' || key === 'ArrowUp') && !target.matches?.('select,textarea')) {
    const rows = [...root.querySelectorAll('.entry .open:enabled')];
    const index = rows.indexOf(target.closest?.('.entry')?.querySelector('.open'));
    if (!rows.length || index < 0 && !target.matches?.('input[type=search]')) return;
    event.preventDefault();
    rows[Math.max(0, Math.min(rows.length - 1, index + (key === 'ArrowDown' ? 1 : -1)))].focus();
  }
}
