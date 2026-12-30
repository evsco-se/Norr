// This document is a separate, local WebView. Keep site-supplied strings in
// text nodes and control values, and send only explicit commands to the host.
const bar = document.getElementById('bar');
const root = document.getElementById('root');
const scroller = document.getElementById('scroll');
const statusBar = document.getElementById('status');
let state = {};
let currentScreen = 'menu';
let backAction;
let previousScreen;
let toastTimer;
let onListMessage;

const paths = {
  plus: 'M12 5v14M5 12h14',
  minus: 'M5 12h14',
  close: 'M6 6l12 12M18 6 6 18',
  back: 'M19 12H5m7-7-7 7 7 7',
  next: 'm9 6 6 6-6 6',
  up: 'M12 20V4m-7 7 7-7 7 7',
  down: 'M12 4v16m7-7-7 7-7-7',
  chevronUp: 'm6 15 6-6 6 6',
  chevronDown: 'm6 9 6 6 6-6',
  external: 'M14 4h6v6m0-6L10 14m0-9H6a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-4',
  search: 'M17.5 10.5a7 7 0 1 1-14 0 7 7 0 1 1 14 0ZM16 16l5 5',
  star: 'm12 2.5 3 6.1 6.7 1-4.9 4.7 1.2 6.6-6-3.1-6 3.1 1.2-6.6-4.9-4.7 6.7-1Z',
  bookmark: 'M5.5 20.5V5a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v15.5L12 16Z',
  key: 'M10 11a6 6 0 1 1 3 3l-2 2H9v3H6v2H3v-3ZM16.5 7.5h.2',
  lock: 'M6 10h12q2 0 2 2v7q0 2-2 2H6q-2 0-2-2v-7q0-2 2-2Zm1 0V7a5 5 0 0 1 10 0v3m-5 5v2',
  code: 'm7 7-5 5 5 5m10-10 5 5-5 5M14 4l-4 16',
  source: 'M13 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V10L13 3Zm0 0v7h7m-10 2-2.5 2.5L10 17m4-5 2.5 2.5L14 17',
  pip: 'M4 4h16q2 0 2 2v12q0 2-2 2H4q-2 0-2-2V6q0-2 2-2Zm8 7h7v6h-7ZM5.5 7.5 9 11m-3 0h3V8',
  cast: 'M2.5 8V6q0-2 2-2h15q2 0 2 2v12q0 2-2 2h-5m-12-9a9 9 0 0 1 9 9m-9-5a5 5 0 0 1 5 5m-5-1a1 1 0 0 1 1 1',
  play: 'M6 4.5a1 1 0 0 1 1.5-.9l13 7.5a1 1 0 0 1 0 1.8l-13 7.5a1 1 0 0 1-1.5-.9Z',
  target: 'M20 12a8 8 0 1 1-16 0 8 8 0 1 1 16 0ZM12 2v5m0 10v5M2 12h5m10 0h5m-10 0h.1',
  eye: 'M2 12q4-7 10-7t10 7q-4 7-10 7T2 12Zm13 0a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z',
  eyeOff: 'M3 3l18 18M6 7q-2 1-4 5 6 10 15 6M10 5q7-1 12 7l-2.5 3.5M10 10a3 3 0 0 0 4 4',
  tabs: 'M10 3h9q2 0 2 2v9q0 2-2 2h-9q-2 0-2-2V5q0-2 2-2ZM3 8v11q0 2 2 2h11',
  restore: 'M3 4v6h6m-6 0a9 9 0 1 1 1 7m8-10v5l3 2',
  history: 'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM12 6.5V12l4 2.5',
  refresh: 'M3 4v6h6m-6 0a9 9 0 0 1 16-4M21 20v-6h-6m6 0a9 9 0 0 1-16 4',
  download: 'M12 3v12m-5-5 5 5 5-5M4 15v3q0 2 2 2h12q2 0 2-2v-3',
  zoom: 'M17.5 10.5a7 7 0 1 1-14 0 7 7 0 1 1 14 0ZM16 16l5 5M7.5 10.5h6m-3-3v6',
  shield: 'M12 2.5q4 2.5 8 3v5q0 7-8 11-8-4-8-11v-5q4-.5 8-3ZM8.5 12l2.5 2.5 5-5',
  cookie: 'M12.5 2.5A9.5 9.5 0 1 0 21.5 12 5 5 0 0 1 17 7.5a5 5 0 0 1-4.5-5ZM8 9h.1M7.5 14.5h.1M12 12h.1M14 17h.1',
  moon: 'M20.5 14a9 9 0 1 1-10-11A8 8 0 0 0 20.5 14Z',
  power: 'M12 2v9M6 5.5a9 9 0 1 0 12 0',
  audio: 'M3 9h4l5-4v14l-5-4H3ZM16 8a6 6 0 0 1 0 8m3-11a10 10 0 0 1 0 14',
  globe: 'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM3 12h18M12 3q-8 9 0 18 8-9 0-18Z',
  folder: 'M3 6q0-2 2-2h5l2 3h7q2 0 2 2v9q0 2-2 2H5q-2 0-2-2Z',
  edit: 'M4 16 16.5 3.5q1.5-1.5 3 0l1 1q1.5 1.5 0 3L8 20l-5 1ZM14 6l4 4',
  trash: 'M3 6h18M9 6V3h6v3M5 6l1 13q.2 2 2 2h8q1.8 0 2-2l1-13M10 10v7m4-7v7',
  check: 'm4 12 5 5L20 6',
  info: 'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM12 11v5m0-9v.3',
  copy: 'M10 8h9q2 0 2 2v9q0 2-2 2h-9q-2 0-2-2v-9q0-2 2-2ZM3 16V5q0-2 2-2h11',
  save: 'M4 3h12l5 5v11q0 2-2 2H5q-2 0-2-2V4q0-1 1-1ZM8 3v6h7V3M7 21v-7h10v7',
  bolt: 'M14 2 4 14h7l-1 8 10-12h-7Z',
  sparkles: 'M10 4q0 9-8 9 8 0 8 9 0-9 8-9-8 0-8-9ZM19 2v6m-3-3h6',
  logo: 'M0 44 22 5 31 21 24 33 22 29 13.5 44ZM19 44 42 3 65 44 50 44 42 29 33.5 44Z'
};

function icon(name, size = 18) {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  const mark = document.createElementNS(ns, 'path');
  const logo = name === 'logo';
  svg.setAttribute('viewBox', logo ? '0 0 65 48' : '0 0 24 24');
  svg.setAttribute('width', size);
  svg.setAttribute('height', size);
  svg.setAttribute('aria-hidden', 'true');
  mark.setAttribute('d', paths[name === 'x' ? 'close' : name] || paths.info);
  mark.setAttribute('fill', logo ? 'currentColor' : 'none');
  if (!logo) {
    mark.setAttribute('stroke', 'currentColor');
    mark.setAttribute('stroke-width', '1.8');
    mark.setAttribute('stroke-linecap', 'round');
    mark.setAttribute('stroke-linejoin', 'round');
  }
  svg.append(mark);
  return svg;
}

function h(tag, props, ...children) {
  const node = document.createElement(tag);
  if (tag === 'button') node.type = 'button';
  for (const [key, value] of Object.entries(props || {})) {
    if (value == null || key === 'value') continue;
    if (key.startsWith('on') && typeof value === 'function') {
      node.addEventListener(key.slice(2).toLowerCase(), value);
    } else if (key.startsWith('aria-') || key.startsWith('data-')) {
      node.setAttribute(key, value);
    } else if (typeof value === 'boolean') {
      node.toggleAttribute(key, value);
    } else {
      node.setAttribute(key === 'className' ? 'class' : key, value);
    }
  }
  node.append(...children.flat().filter(child => child != null && child !== false));
  if (props?.value != null) node.value = props.value;
  return node;
}

function btn(label, onClick, className = 'btn') {
  return h('button', {class: className, onClick}, label);
}
function iconBtn(name, title, onClick) {
  return h('button', {class: 'icon-btn', title, 'aria-label': title, onClick}, icon(name));
}
function field(label, control, hint) {
  return h('label', {class: 'field'}, h('span', {class: 'label'}, label), control,
    hint && h('span', {class: 'hint'}, hint));
}
function toggle(label, checked, onChange, hint) {
  return h('button', {class: 'toggle', role: 'switch', 'aria-checked': !!checked, onClick: event => {
    const control = event.currentTarget;
    const enabled = control.getAttribute('aria-checked') !== 'true';
    control.setAttribute('aria-checked', enabled);
    onChange(enabled);
  }}, h('span', {class: 'grow'}, label, hint && h('span', {class: 'hint'}, hint)),
  h('span', {class: 'switch', 'aria-hidden': true}));
}
function send(message) {
  window.chrome.webview.postMessage(message);
}
function toast(message, label, onClick) {
  clearTimeout(toastTimer);
  statusBar.hidden = !message;
  statusBar.replaceChildren();
  if (!message) return;
  statusBar.append(h('span', {}, message));
  if (onClick) statusBar.append(btn(label, () => { toast(); onClick(); }));
  statusBar.append(iconBtn('close', tr('Stäng meddelandet'), () => toast()));
  toastTimer = setTimeout(() => toast(), onClick ? 10000 : 4500);
}
function closePanel() {
  leaveScreen();
  send({cmd: 'close'});
}
function header(title, onBack, ...actions) {
  backAction = onBack || (previousScreen ? () => show(previousScreen) : null);
  const heading = h('h1', {id: 'heading', class: 'truncate'}, title);
  bar.replaceChildren();
  if (backAction) bar.append(iconBtn('back', tr('Tillbaka'), backAction));
  bar.append(heading, ...actions.filter(Boolean), iconBtn('close', tr('Stäng'), closePanel));
  return heading;
}
function leaveScreen() {
  window.onPanelLeave?.();
  window.onPanelLeave = window.onPanelError = window.onPanelUpdate = null;
  onListMessage = null;
  pendingBookmark = null;
  toast();
  root.replaceChildren();
  bar.replaceChildren();
  scroller.scrollTop = 0;
  backAction = null;
}
function show(name, proposal) {
  previousScreen = name === 'menu' ? null : 'menu';
  leaveScreen();
  currentScreen = name;
  renderScreen(proposal);
}
function renderScreen(proposal) {
  root.className = currentScreen;
  document.body.classList.toggle('docked', currentScreen === 'scripts' || currentScreen === 'assistant');
  switch (currentScreen) {
    case 'shield': return renderShield();
    case 'tabs': return renderTabs();
    case 'history': return renderHistory();
    case 'privacy': return renderPrivacy();
    case 'bookmarks': return renderBookmarks();
    case 'star': return renderBookmarkEditor();
    case 'vault': return renderVault();
    case 'scripts': return renderScripts(proposal);
    case 'assistant': return renderAssistant();
    case 'cast': return renderCast();
    default: return renderMenu();
  }
}
function action(action, index) {
  send(index == null ? {cmd: 'action', action} : {cmd: 'action', action, index});
}
function siteName(url) {
  try { return new URL(url).host || tr('Ny flik'); }
  catch { return tr('Ny flik'); }
}
function siteOrigin(url) {
  try {
    const page = new URL(url);
    if (page.protocol === 'https:' || page.protocol === 'http:') return page.origin;
  } catch {}
  return '';
}
function siteIcon(url, fallbackName, size = 18, tabIndex) {
  const origin = siteOrigin(url);
  const fallback = icon(fallbackName, size);
  if (!origin || origin === 'https://norr.invalid') return fallback;
  const node = h('span', {class: 'site-icon', 'aria-hidden': 'true',
    'data-origin': origin, 'data-tab': tabIndex}, fallback);
  paintSiteIcon(node);
  return node;
}
function paintSiteIcon(node) {
  const {origin, tab} = node.dataset;
  const encoded = state.tabs[tab]?.icon ?? state.icons?.[origin];
  node.querySelector('canvas')?.remove();
  // Only accept the host's fixed 32 × 32 RGBA bitmap. Never load a site URL here.
  if (typeof encoded !== 'string' || encoded.length !== 5464) return;
  try {
    const bytes = atob(encoded);
    if (bytes.length !== 4096) return;
    const canvas = h('canvas', {width: 32, height: 32});
    const pixels = new ImageData(32, 32);
    for (let i = 0; i < bytes.length; i++) pixels.data[i] = bytes.charCodeAt(i);
    canvas.getContext('2d').putImageData(pixels, 0, 0);
    node.append(canvas);
  } catch {
    // Keep the SVG fallback for invalid input or an unavailable canvas.
  }
}
function updateFavicon({origin, icon, index}) {
  if (!state.tabs || !origin || siteOrigin(origin) !== origin) return;
  state.icons ??= {};
  if (icon) state.icons[origin] = icon;
  const tab = state.tabs[index];
  if (tab && siteOrigin(tab.url) === origin) tab.icon = icon;
  // Refresh only icons so an arriving image cannot reset search, focus or edits.
  for (const node of root.querySelectorAll('.site-icon')) {
    if (node.dataset.origin === origin) paintSiteIcon(node);
  }
}
function menuItem(name, text, shortcut, onClick, subpage = false) {
  return h('button', {class: 'menu-item', onClick, 'data-screen': subpage || null},
    icon(name), h('span', {class: 'grow'}, text), shortcut && h('kbd', {}, shortcut),
    subpage && icon('next', 16));
}
function menuLink(name, text, shortcut, target) {
  return menuItem(name, text, shortcut, () => show(target), target);
}
function setting(name, text, key, hint) {
  const control = toggle(text, state[key], () => action(key), hint);
  control.prepend(icon(name));
  return control;
}
function renderMenu() {
  const count = state.tabs.length;
  const tabs = h('button', {class: 'btn tab-count', onClick: () => show('tabs')},
    icon('tabs', 15), count.toLocaleString(document.documentElement.lang) + ' ' + (count === 1 ? tr('flik') : tr('flikar')));
  const heading = header('Norr', null, tabs);
  heading.className = 'brand';
  heading.prepend(icon('logo', 25));
  if (state.private) heading.append(h('span', {class: 'private-label'}, tr('Inkognito')));
  const restore = menuItem('restore', tr('Öppna stängd flik'), tr('Ctrl+Skift+T'), () => action('restore'));
  restore.disabled = !state.canRestore;
  const saved = currentBookmark() >= 0;
  const star = menuItem('star', saved ? tr('Redigera sidans bokmärke') : tr('Spara sidan som bokmärke'), tr('Ctrl+D'), quickBookmark);
  star.classList.toggle('saved', saved);
  const cookies = setting('cookie', tr('Godkänn alla cookies automatiskt'), 'cookies');
  cookies.title = tr('Kan tillåta cookies för statistik och marknadsföring.');
  const sleep = setting('moon', tr('Låt inaktiva flikar vila'), 'sleep');
  sleep.title = tr('Efter 30 sekunder kan en flik vila om den inte laddar, spelar ljud, castar eller visar bild-i-bild.');
  const pip = menuItem('pip', state.pip ? tr('Stäng bild-i-bild') : tr('Bild-i-bild'), 'Alt+P', () => action('pip'));
  pip.disabled = !state.url;
  pip.title = tr('Öppna eller stäng bild-i-bild. Peka på en video och tryck Alt+P för att välja den.');
  const source = menuItem('source', tr('Visa sidans källkod'), tr('Ctrl+U'), () => action('source'));
  source.disabled = state.source;
  const zoom = h('div', {class: 'row zoom'}, icon('zoom'), h('span', {class: 'grow'}, tr('Zoom')),
    h('div', {class: 'row segments'},
      iconBtn('minus', tr('Zooma ut (Ctrl+−)'), () => action('zoomOut')),
      h('button', {class: 'percent', title: tr('Återställ zoom (Ctrl+0)'),
        onClick: () => action('zoomReset')}, state.zoom + ' %'),
      iconBtn('plus', tr('Zooma in (Ctrl++)'), () => action('zoomIn'))));
  root.replaceChildren(
    h('div', {}, menuItem('plus', tr('Ny flik'), tr('Ctrl+T'), () => action('new')),
      menuItem('eyeOff', tr('Ny inkognitoflik'), tr('Ctrl+Skift+N'), () => action('private')),
      restore, menuItem('close', tr('Stäng flik'), tr('Ctrl+W'), () => action('closeTab', state.active))),
    h('div', {class: 'tools'}, state.url && !state.private ? star : null,
      menuLink('bookmark', tr('Bokmärken'), tr('Ctrl+Skift+B'), 'bookmarks'),
      menuLink('history', tr('Historik'), tr('Ctrl+H'), 'history'),
      menuLink('key', tr('Lösenord'), tr('Ctrl+Skift+P'), 'vault'),
      menuLink('code', tr('Webbskript'), tr('Ctrl+Skift+K'), 'scripts'),
      state.browserAi && menuItem('sparkles', tr('AI-assistent'), tr('Ctrl+Skift+A'), () => action('assistant')),
      source,
      menuItem('download', tr('Hämtade filer'), tr('Ctrl+J'), () => action('downloads'))),
    h('div', {class: 'row media'}, pip, menuLink('cast', tr('Casta'), null, 'cast')),
    h('div', {}, zoom),
    h('div', {}, menuLink('lock', tr('Alltid inkognito'), null, 'privacy'),
      menuLink('shield', tr('Annonsblockering'), tr('Ctrl+Skift+S'), 'shield'), cookies, sleep),
    h('div', {}, menuItem('power', tr('Avsluta Norr'), 'Alt+F4', () => action('quit')))
  );
}

function renderCast() {
  header(tr('Casta'));
  const cast = (op, args = {}) => send({cmd: 'chromecast', op, ...args});
  const refresh = iconBtn('refresh', tr('Sök igen'), () => cast('search'));
  const list = h('div', {class: 'stack cast-list', 'aria-live': 'polite'});
  const ip = h('input', {type: 'text', inputmode: 'decimal', autocomplete: 'off',
    placeholder: '192.168.1.40', 'aria-label': tr('Chromecasts lokala IP-adress'), maxlength: 15});
  const manual = h('details', {}, h('summary', {}, tr('Ange IP-adress manuellt')),
    h('form', {class:'row', onSubmit: event => {
      event.preventDefault();
      cast('start', {ip: ip.value});
    }}, ip, h('button', {class:'btn', type:'submit', disabled:!state.url}, tr('Casta'))));
  const heading = h('div', {class: 'row'}, icon('cast', 20),
    h('span', {class: 'title grow'}, 'Chromecast'), refresh);
  const info = h('p', {class:'hint'}, !state.url ? tr('Öppna en video för att casta.') :
    state.youtube ? tr('Välj en enhet för att spela upp videon i YouTube på tv:n.') :
    tr('Välj en enhet du litar på. Den får videolänken och hämtar videon själv.'));
  const controls = h('div', {class:'stack'}, heading, info, list, manual);
  const option = (name, title, hint, command) =>
    h('button', {class: 'menu-item', 'data-action': command, onClick: () => action(command)}, icon(name, 20),
      h('span', {class: 'grow'}, h('span', {class: 'title'}, title), h('span', {class: 'hint'}, hint)),
      icon('external', 15));
  const video = option('play', tr('Spelarens enhetslista'), tr('Öppna videospelarens egen väljare om den har stöd för fjärruppspelning.'), 'castVideo');
  video.disabled = !state.url;
  root.replaceChildren(controls, h('h2', {class:'section'}, tr('Andra sätt att dela')), video,
    option('cast', tr('Casta skärmen med Windows'), tr('Win + K öppnar Windows lista för trådlösa skärmar. Hela skärmen kan visas.'), 'castScreen')
  );
  let last;
  onListMessage = data => {
    if (data.event !== 'chromecast' || last === JSON.stringify(data)) return;
    last = JSON.stringify(data);
    const {devices, active, selecting, searching, error, searchError} = data;
    const busy = !!(active || selecting);
    manual.hidden = info.hidden = refresh.hidden = busy;
    refresh.disabled = searching;
    list.replaceChildren();
    if (busy) {
      const stateName = active?.state;
      const label = {playing: tr('Spelar upp'), paused: tr('Pausad'), buffering: tr('Buffrar…'),
        connecting: tr('Ansluter… Bekräfta på tv:n om du blir tillfrågad.')}[stateName] || tr('Hämtar video…');
      list.append(h('div', {class:'card'}, h('strong', {}, active?.name || selecting), h('div', {class:'hint'}, label)));
      if (stateName && stateName !== 'connecting') {
        const paused = stateName === 'paused';
        const toggle = btn(paused ? tr('Spela') : tr('Pausa'), () => cast(paused ? 'play' : 'pause'));
        const stop = btn(tr('Sluta casta'), () => cast('stop'), 'btn danger');
        toggle.disabled = stop.disabled = active.waiting;
        list.append(h('div', {class:'actions'}, toggle, stop));
      }
      return;
    }
    if (error) list.append(h('div', {class:'error'}, error));
    if (searching) list.append(h('p', {class:'hint'}, tr('Söker efter enheter i det lokala nätverket…')));
    else if (!devices.length) list.append(h('p', {class:'notice'}, searchError ||
      tr('Ingen Chromecast hittades. Kontrollera att datorn och tv:n är på samma nätverk och sök igen.')));
    devices.forEach(({name, address, ip}, index) => {
      list.append(h('button', {class:'menu-item', disabled:!state.url, 'data-device':index,
        onClick: () => cast('start', {index, address})}, icon('cast',20),
        h('span', {class:'grow'}, h('span', {class:'title truncate'}, name), h('span', {class:'hint'}, ip)),
        icon('play', 16)));
    });
  };
  window.onPanelLeave = () => cast('leave');
  cast('search');
}

function renderShield() {
  header(tr('Annonsblockering'));
  const active = !state.url || state.protected;
  const site = siteName(state.url);
  const control = toggle(tr('Skydd på den här webbplatsen'), active, () => action('shield'));
  control.prepend(siteIcon(state.url, 'shield', 18, state.active));
  const stat = (number, title) => h('div', {class: 'card'},
    h('span', {class: 'number'}, number.toLocaleString(document.documentElement.lang)),
    h('span', {class: 'meta'}, title));
  root.replaceChildren(
    h('div', {class: 'row'},
      h('div', {class: 'status-icon' + (active ? '' : ' off')}, icon('shield', 28)),
      h('div', {class: 'grow'}, h('div', {class: 'title truncate', title: site}, state.url ? site : 'Norr'),
        h('div', {class: 'meta'}, active ? tr('Skyddet är aktivt') : tr('Skyddet är pausat')))),
    h('div', {class: 'row stats'}, stat(state.blocked, tr('Blockerade på sidan')), stat(state.total, tr('Blockerade totalt'))),
    state.url ? control : h('p', {class: 'hint'}, tr('Öppna en webbplats för att ändra skyddet för den.')),
    h('p', {class: 'hint'}, tr('Norr blockerar annonser och spårning med EasyList och EasyPrivacy.') +
      (state.url ? ' ' + tr('Sidan läses om när du ändrar skyddet.') : ''))
  );
  if (state.youtube) {
    const status = !active ? tr('Avstängt') : state.video ? tr('Aktivt') : tr('Inte tillgängligt');
    root.append(h('div', {class: 'card row'}, icon('play'),
      h('div', {class: 'grow'}, h('div', {class: 'title'}, tr('Videofilter för YouTube')),
        h('div', {class: 'meta'}, status))));
  }
}

function searchBox(label, value, onInput) {
  const search = h('input', {type: 'search', placeholder: label, 'aria-label': label,
    autocomplete: 'off', spellcheck: 'false', value, onInput: () => onInput(search.value)});
  return h('div', {class: 'search'}, icon('search', 17), search);
}
function matchesSearch(item, value) {
  const source = [item.title, item.url, item.folder].join(' ').toLocaleLowerCase(document.documentElement.lang);
  return value.trim().toLocaleLowerCase(document.documentElement.lang).split(/\s+/).every(word => source.includes(word));
}
function entryTitle(title, meta) {
  return h('span', {class: 'grow'},
    h('span', {class: 'title truncate', dir: 'auto'}, title),
    h('span', {class: 'meta truncate'}, meta));
}
function emptyList(name, message) {
  return h('p', {class: 'empty'}, icon(name, 25), message);
}
function renderTabs() {
  header(tr('Flikar'), null, iconBtn('plus', tr('Ny flik (Ctrl+T)'), () => action('new')));
  const list = h('div', {class: 'items'});
  const search = searchBox(tr('Sök bland öppna flikar'), '', filter);
  function filter(value) {
    list.replaceChildren();
    state.tabs.forEach((tab, index) => {
      if (!matchesSearch(tab, value)) return;
      const current = index === state.active;
      const home = !tab.url || tab.url === 'https://norr.invalid/';
      const info = [tab.private && tr('Inkognito'), current && tr('Aktiv'), tab.sleeping && tr('Vilande'), tab.audio && tr('Spelar ljud'),
        home ? 'Norr' : siteName(tab.url)].filter(Boolean).join(' · ');
      const title = tab.title || siteName(tab.url);
      const open = h('button', {class: 'row open', title: home ? title : title + '\n' + tab.url,
        'aria-current': current, onClick: () => action('tab', index),
        onAuxclick: event => { if (event.button === 1) action('closeTab', index); }},
        siteIcon(tab.url, home ? 'logo' : 'globe', 18, index), entryTitle(title, info),
        tab.private && icon('eyeOff', 16), tab.audio && icon('audio', 16),
        tab.sleeping && icon('moon', 16), current && icon('check', 16));
      const remove = iconBtn('close', tr('Stäng fliken'), () => action('closeTab', index));
      remove.classList.add('remove');
      list.append(h('div', {class: current ? 'entry current' : 'entry'}, open, remove));
    });
    if (!list.childElementCount) list.append(emptyList('search', tr('Inga flikar matchar sökningen.')));
  }
  root.replaceChildren(search, list);
  if (state.canRestore) root.append(menuItem('restore', tr('Öppna stängd flik'), tr('Ctrl+Skift+T'), () => action('restore')));
  filter('');
  search.querySelector('input').focus({preventScroll: true});
}

function renderHistory() {
  const day = new Intl.DateTimeFormat(document.documentElement.lang, {dateStyle: 'long'});
  const time = new Intl.DateTimeFormat(document.documentElement.lang, {timeStyle: 'short'});
  const batch = 50;
  let limit = batch;
  let entries;
  const clear = btn(tr('Rensa'), confirmClear);
  const list = h('div', {class: 'items'});
  const search = searchBox(tr('Sök i historiken'), '', () => { limit = batch; filter(); });
  const query = search.querySelector('input');

  function filter() {
    const matches = query.value.trim() ? entries.filter(entry => matchesSearch(entry, query.value)) : entries;
    list.replaceChildren();
    let heading;
    for (const {title, url, visited} of matches.slice(0, limit)) {
      const date = day.format(visited);
      if (date !== heading) {
        heading = date;
        list.append(h('h2', {class: 'section'}, date));
      }
      const open = (newTab, background = false) => send({cmd: 'historyOpen', url, newTab, background});
      const link = h('button', {class: 'row open', title: title + '\n' + url,
        onClick: event => open(event.ctrlKey || event.shiftKey),
        onAuxclick: event => { if (event.button === 1) open(true, !event.shiftKey); }},
        h('span', {class: 'meta'}, time.format(visited)),
        entryTitle(title || url, url.replace(/^https?:\/\//, '')));
      const remove = iconBtn('trash', tr('Ta bort ur Norrs historik'), () => send({cmd: 'historyRemove', url}));
      remove.classList.add('remove');
      list.append(h('div', {class: 'entry'}, link, iconBtn('external', tr('Öppna i ny flik'), () => open(true)), remove));
    }
    if (matches.length > limit) {
      list.append(btn(tr('Visa fler ({count} kvar)').replace('{count}', (matches.length - limit).toLocaleString(document.documentElement.lang)), () => {
        const next = limit;
        limit += batch;
        filter();
        list.querySelectorAll('.open')[next].focus();
      }, 'btn more'));
    }
    if (!matches.length) list.append(entries.length
      ? emptyList('search', tr('Inga besök matchar sökningen.'))
      : emptyList('history', tr('Här visas webbplatser du besöker i vanliga flikar.')));
  }
  function showList() {
    header(tr('Historik'), null, clear);
    if (!entries) {
      root.replaceChildren(emptyList('history', tr('Det gick inte att läsa historiken.')),
        btn(tr('Försök igen'), load));
      return;
    }
    root.replaceChildren(search, list);
    filter();
    query.focus({preventScroll: true});
  }
  function confirmClear() {
    header(tr('Rensa historiken?'), showList);
    const cancel = btn(tr('Avbryt'), showList);
    root.replaceChildren(
      h('p', {}, tr('Alla besök raderas från historiken i Norr och WebView2. Listan över nyligen stängda flikar töms också.')),
      h('p', {class: 'hint'}, tr('Cookies, annan webbplatsdata och historiken i öppna flikar finns kvar.')),
      h('div', {class: 'actions'}, cancel, btn(tr('Rensa allt'), () => send({cmd: 'historyClear'}), 'btn danger')));
    cancel.focus();
  }
  onListMessage = data => {
    if (data.event !== 'history') return;
    entries = data.entries;
    state.canRestore = data.canRestore ?? state.canRestore;
    if (!entries.length) query.value = '';
    showList();
  };
  function load() {
    toast();
    header(tr('Historik'));
    root.replaceChildren(emptyList('history', tr('Hämtar historik…')));
    send({cmd: 'historyList'});
  }
  window.onPanelError = () => {
    if (!entries && !root.querySelector('button')) showList();
  };
  load();
}

// Keep the unlocked list out of shared panel state. The host checks Windows
// Hello before sending domains, and revokes access on lock, leave or timeout.
function renderPrivacy() {
  let pending;
  function request(button, cmd, domain) {
    if (pending) return;
    pending = button;
    button.disabled = true;
    send({cmd, domain});
  }
  function locked() {
    pending = null;
    toast();
    header(tr('Alltid inkognito'));
    root.replaceChildren(
      h('div', {class: 'row notice'}, icon('lock', 22),
        h('div', {class: 'grow'}, h('div', {class: 'title'}, tr('Domänlistan är låst')),
          h('p', {class: 'hint'}, tr('Webbplatser på listan öppnas automatiskt i inkognito även när listan är låst.')))),
      btn(tr('Lås upp med Windows Hello'), event => request(event.currentTarget, 'privacyUnlock'), 'btn primary'));
    scroller.scrollTop = 0;
  }
  function unlocked(entries) {
    const lock = btn(tr('Lås'), () => { locked(); send({cmd: 'privacyLock'}); });
    lock.prepend(icon('lock', 15));
    header(tr('Alltid inkognito'), null, lock);
    const input = h('input', {id: 'private-domain', placeholder: tr('exempel.se'),
      autocomplete: 'off', spellcheck: 'false', required: true, maxlength: 16384, dir: 'ltr'});
    const add = h('button', {class: 'btn primary', type: 'submit'}, tr('Lägg till'));
    const form = h('form', {class: 'stack', autocomplete: 'off', onSubmit: event => {
      event.preventDefault();
      request(add, 'privacyAdd', input.value.trim());
    }},
      h('div', {class: 'field'}, h('label', {class: 'label', for: input.id}, tr('Domän eller webbadress')),
        h('div', {class: 'row'}, input, add)),
      h('p', {class: 'hint'}, tr('Från nästa besök öppnas domänen och alla underdomäner i inkognito.') + ' ' +
        tr('När du lägger till domänen tas tidigare besök på dessa webbplatser bort ur Norrs egen historik.')));
    const list = h('div', {class: 'items'});
    for (const domain of entries) {
      const remove = iconBtn('trash', tr('Ta bort') + ' ' + domain, () => {
        if (pending) return;
        const cancel = () => unlocked(entries);
        header(tr('Ta bort från listan?'), cancel);
        root.replaceChildren(h('div', {class: 'card', dir: 'ltr'}, domain),
          h('p', {}, tr('Domänen och dess underdomäner kan då öppnas i vanliga flikar.')),
          h('div', {class: 'actions'}, btn(tr('Avbryt'), cancel),
            btn(tr('Ta bort'), event => request(event.currentTarget, 'privacyRemove', domain), 'btn danger')));
      });
      remove.classList.add('remove');
      list.append(h('div', {class: 'entry'},
        h('span', {class: 'open row'}, icon('eyeOff', 16),
          h('span', {class: 'title truncate', dir: 'ltr', title: domain}, domain)), remove));
    }
    if (!entries.length) list.append(emptyList('eyeOff', tr('Inga domäner har lagts till ännu.')));
    root.replaceChildren(form, h('p', {class: 'notice row'}, icon('lock', 16),
      tr('Listan låses efter en minut utan ändringar.')), list);
    input.focus();
  }
  onListMessage = data => {
    if (data.event === 'privacyLocked') locked();
    if (data.event !== 'domains' || !pending) return;
    pending = null;
    toast();
    state.canRestore = data.canRestore ?? state.canRestore;
    unlocked(data.entries);
  };
  window.onPanelLeave = () => send({cmd: 'privacyLock'});
  window.onPanelError = () => {
    if (pending) pending.disabled = false;
    pending = null;
  };
  locked();
}

let bookmarkSearch = '';
let folderFilter = null;
let editIndex = -1;
let pendingBookmark;
const bookmarkBatch = 50;
let bookmarkLimit = bookmarkBatch;

function bookmarkFolders() {
  return [...new Set(state.bookmarks.map(item => item.folder).filter(Boolean))]
    .sort((a, b) => a.localeCompare(b, document.documentElement.lang));
}
function currentBookmark() {
  return state.bookmarks.findIndex(item => item.url === state.url);
}
function changeBookmark(message, onSaved) {
  if (pendingBookmark) return;
  pendingBookmark = onSaved;
  send(message);
}
function editBookmark(index) {
  editIndex = index;
  show('star');
}
function quickBookmark() {
  if (state.private) return;
  if (!state.url) return editBookmark(-1);
  const existing = currentBookmark();
  if (existing >= 0) return editBookmark(existing);
  const folder = currentScreen === 'bookmarks' ? folderFilter || '' : '';
  changeBookmark({cmd: 'bookmarkSave', index: -1, title: state.title,
    url: state.url, folder}, () => {
    bookmarkSearch = '';
    renderScreen();
    toast(tr('Bokmärke sparat'), tr('Redigera'), () => editBookmark(currentBookmark()));
  });
}
function deleteBookmark(index) {
  const {title, url, folder} = state.bookmarks[index];
  changeBookmark({cmd: 'bookmarkDelete', index}, () => {
    if (currentScreen === 'star') show('bookmarks');
    else renderBookmarks();
    toast(tr('Bokmärke borttaget'), tr('Ångra'), () => {
      changeBookmark({cmd: 'bookmarkSave', index: -1, title, url, folder}, () => {
        // Saving appends a bookmark. Restore its previous position as well.
        const last = state.bookmarks.length - 1;
        if (index < last) {
          changeBookmark({cmd: 'bookmarkMove', index: last, to: index}, renderBookmarks);
        } else renderBookmarks();
      });
    });
  });
}
function renderBookmarks() {
  header(tr('Bokmärken'), null, iconBtn('plus', tr('Lägg till bokmärke'), () => editBookmark(-1)));
  const folders = bookmarkFolders();
  if (folderFilter && !folders.includes(folderFilter)) folderFilter = null;
  const search = searchBox(tr('Sök bokmärken'), bookmarkSearch, value => {
    bookmarkSearch = value;
    bookmarkLimit = bookmarkBatch;
    filter();
  });
  const controls = h('div', {class: 'row'}, search);
  if (folders.length) {
    const choices = [null, '', ...folders];
    const select = h('select', {'aria-label': tr('Filtrera efter mapp'),
      onChange: () => {
        folderFilter = choices[select.selectedIndex];
        bookmarkLimit = bookmarkBatch;
        filter();
      }}, ...[tr('Alla mappar'), tr('Utan mapp'), ...folders].map(label => h('option', {}, label)));
    select.selectedIndex = choices.indexOf(folderFilter);
    controls.append(h('div', {class: 'filter'}, select));
  } else folderFilter = null;

  const list = h('div', {class: 'items'});
  function filter() {
    const visible = [];
    for (let i = state.bookmarks.length - 1; i >= 0; i--) {
      const item = state.bookmarks[i];
      if (folderFilter !== null && (item.folder || '') !== folderFilter) continue;
      if (matchesSearch(item, bookmarkSearch)) visible.push(i);
    }
    list.replaceChildren();
    // Search the full library, but build only the requested rows in the DOM.
    const missing = [];
    state.icons ??= {};
    visible.slice(0, bookmarkLimit).forEach((index, row) => {
      const item = state.bookmarks[index];
      const site = siteOrigin(item.url);
      if (site && !(site in state.icons)) {
        state.icons[site] = '';
        missing.push(site);
      }
      const subtitle = siteName(item.url) + (item.folder ? ' · ' + item.folder : '');
      function open(newTab, background = false) {
        send({cmd: 'bookmarkOpen', index, newTab, background});
      }
      const link = h('button', {class: 'row open', title: item.title + '\n' + item.url,
        onClick: event => open(event.ctrlKey || event.shiftKey),
        onAuxclick: event => { if (event.button === 1) open(true, !event.shiftKey); }},
        siteIcon(item.url, item.folder ? 'folder' : 'bookmark'), entryTitle(item.title || item.url, subtitle));
      function moveButton(direction) {
        const to = visible[row + direction];
        const button = iconBtn(direction < 0 ? 'up' : 'down', direction < 0 ? tr('Flytta upp') : tr('Flytta ned'),
          () => changeBookmark({cmd: 'bookmarkMove', index, to}, () => {
            if (row + direction >= bookmarkLimit) bookmarkLimit += bookmarkBatch;
            renderBookmarks();
            root.querySelector('[data-bookmark="' + to + '"] .open')?.focus();
          }));
        button.disabled = to == null;
        return button;
      }
      const remove = iconBtn('trash', tr('Ta bort bokmärket'), () => deleteBookmark(index));
      remove.classList.add('remove');
      list.append(h('div', {class: 'entry', 'data-bookmark': index}, link, moveButton(-1), moveButton(1),
        iconBtn('external', tr('Öppna i ny flik'), () => open(true)),
        iconBtn('edit', tr('Redigera bokmärket'), () => editBookmark(index)), remove));
    });
    for (let i = 0; i < missing.length; i += bookmarkBatch) {
      send({cmd: 'bookmarkIcons', sites: missing.slice(i, i + bookmarkBatch)});
    }
    if (visible.length > bookmarkLimit) {
      list.append(btn(tr('Visa fler ({count} kvar)').replace('{count}', (visible.length - bookmarkLimit).toLocaleString(document.documentElement.lang)), () => {
        const firstNewRow = bookmarkLimit;
        bookmarkLimit += bookmarkBatch;
        filter();
        list.children[firstNewRow].querySelector('.open').focus();
      }, 'btn more'));
    }
    if (!visible.length) list.append(state.bookmarks.length
      ? emptyList('search', tr('Inga bokmärken matchar sökningen.'))
      : emptyList('bookmark', tr('Spara en sida med stjärnan eller Ctrl+D.')));
  }
  root.replaceChildren();
  if (state.url && !state.private) {
    const saved = currentBookmark() >= 0;
    const text = saved ? tr('Redigera sidans bokmärke') : tr('Spara den här sidan');
    root.append(h('button', {class: 'quick row' + (saved ? ' saved' : ''),
      title: state.url, onClick: quickBookmark}, siteIcon(state.url, 'star', 20, state.active),
      entryTitle(text, siteName(state.url)), h('kbd', {}, tr('Ctrl+D'))));
  }
  root.append(controls, list);
  filter();
  search.querySelector('input').focus({preventScroll: true});
}

function renderBookmarkEditor() {
  const existing = state.bookmarks[editIndex];
  const usePage = !state.private && state.url && currentBookmark() < 0;
  const back = () => show('bookmarks');
  header(existing ? tr('Redigera bokmärke') : tr('Nytt bokmärke'), back);
  const title = h('input', {value: existing?.title ?? (usePage ? state.title : ''), maxlength: 2048,
    placeholder: tr('Sidans namn'), autocomplete: 'off'});
  const url = h('input', {type: 'url', value: existing?.url ?? (usePage ? state.url : ''),
    placeholder: tr('https://exempel.se/'), spellcheck: 'false', autocomplete: 'off',
    maxlength: 16384, required: true});
  const folder = h('input', {value: existing?.folder ?? folderFilter ?? '',
    placeholder: tr('Utan mapp'), list: 'folders', maxlength: 80, autocomplete: 'off'});
  const suggestions = h('datalist', {id: 'folders'},
    ...bookmarkFolders().map(value => h('option', {value})));
  const actions = h('div', {class: 'actions'});
  if (existing) actions.append(btn(tr('Ta bort'), () => deleteBookmark(editIndex), 'btn danger'));
  actions.append(h('div', {class: 'grow'}), btn(tr('Avbryt'), back),
    h('button', {type: 'submit', class: 'btn primary'}, tr('Spara')));
  root.replaceChildren(h('form', {class: 'stack', autocomplete: 'off',
    onSubmit: event => {
      event.preventDefault();
      const destination = folder.value.trim();
      changeBookmark({cmd: 'bookmarkSave', index: editIndex, title: title.value.trim(),
        url: url.value.trim(), folder: destination}, () => {
        if (folderFilter !== null) folderFilter = destination;
        bookmarkSearch = '';
        back();
        toast(tr('Bokmärke sparat'));
      });
    }}, field(tr('Namn'), title), field(tr('Webbadress'), url),
    field(tr('Mapp'), folder, tr('Välj en mapp eller skriv ett nytt mappnamn.')), suggestions, actions));
  title.focus();
  title.select();
}

function panelKeys(event) {
  if (event.defaultPrevented || event.isComposing) return;
  const {key, target, ctrlKey, altKey, shiftKey} = event;
  if (key === 'Escape') {
    event.preventDefault();
    if (target.matches('input[type=search]') && target.value) {
      target.value = '';
      target.dispatchEvent(new Event('input'));
    } else (backAction || closePanel)();
    return;
  }
  if (key === 'Tab') {
    const controls = [...document.querySelectorAll(
      'button:enabled,input:enabled,select:enabled,textarea:enabled,[tabindex="0"]'
    )].filter(element => element.tabIndex >= 0 && !element.closest('[inert]') && element.getClientRects().length);
    if (!controls.length) return;
    const index = controls.indexOf(target);
    if (index < 0 || (shiftKey ? index === 0 : index === controls.length - 1)) {
      event.preventDefault();
      controls.at(shiftKey ? -1 : 0).focus();
    }
    return;
  }
  if (!['menu', 'tabs', 'bookmarks', 'shield', 'history'].includes(currentScreen)) return;
  if (altKey && !ctrlKey && !shiftKey && key.toLowerCase() === 'p') {
    event.preventDefault();
    action('pip');
    return;
  }
  if (ctrlKey && !altKey) {
    const k = key.toLowerCase();
    const page = shiftKey ? {b: 'bookmarks', k: 'scripts', p: 'vault', s: 'shield'}[k] : k === 'h' && 'history';
    const command = shiftKey ? {n: 'private', t: state.canRestore && 'restore'}[k]
      : {t: 'new', w: 'closeTab', j: 'downloads', u: 'source', '+': 'zoomIn', '-': 'zoomOut', '0': 'zoomReset'}[k];
    if (page) show(page);
    else if (command) action(command, command === 'closeTab' ? state.active : undefined);
    else if (!shiftKey && k === 'd') quickBookmark();
    else return;
    event.preventDefault();
    return;
  }
  if (ctrlKey || shiftKey || altKey || target.matches('select,textarea')) return;
  if (target.matches('input[type=search]')) {
    if (key === 'Enter') {
      event.preventDefault();
      root.querySelector('.entry .open')?.click();
      return;
    }
    if (!['ArrowDown', 'ArrowUp'].includes(key)) return;
  }
  if (key === 'ArrowLeft' && backAction) {
    event.preventDefault();
    backAction();
  } else if (key === 'ArrowRight' && target.dataset.screen) {
    event.preventDefault();
    target.click();
  } else if (['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(key)) {
    const list = root.querySelector('.items') || root;
    const controls = [...list.querySelectorAll(list === root ? 'button:enabled' : '.open, .more')];
    if (!controls.length) return;
    const index = controls.indexOf(target.closest('.entry')?.querySelector('.open') || target);
    const start = key === 'Home' || (key === 'ArrowDown' && index < 0);
    const end = key === 'End' || (key === 'ArrowUp' && index < 0);
    const next = index + (key === 'ArrowDown' ? 1 : -1);
    event.preventDefault();
    controls.at(start ? 0 : end ? -1 : next % controls.length).focus();
  }
}

// Measure the unconstrained children, not the height currently allocated by
// the parent. The body then scrolls if the host has less space available.
let lastSize = '';
let scriptWidth = 620;
const grip = document.querySelector('#grip');
let drag;
grip.onpointerdown = e => {
  if (e.button !== 0) return;
  grip.setPointerCapture(e.pointerId);
  drag = innerWidth + e.screenX;
};
grip.onlostpointercapture = () => { drag = null; };
grip.onpointermove = e => {
  if (drag == null) return;
  scriptWidth = Math.max(360, Math.min(860, Math.round(drag - e.screenX)));
  fitPanel();
};
function fitPanel() {
  if (!state.event) return;
  const dock = currentScreen === 'scripts' || currentScreen === 'assistant';
  const width = dock ? scriptWidth : 400;
  const content = [bar, root, statusBar].reduce((height, part) => height + part.getBoundingClientRect().height, 2);
  const height = dock ? 660 : Math.min(660, Math.ceil(content));
  const size = width + 'x' + height;
  if (size === lastSize) return;
  lastSize = size;
  send({cmd: 'resize', width, height, dock});
}
function receivePanelMessage({data}) {
  if (data?.event === 'favicon') return updateFavicon(data);
  if (data?.event === 'chromecast') {
    if (currentScreen === 'cast') onListMessage?.(data);
    return;
  }
  if (['history', 'domains', 'privacyLocked'].includes(data?.event)) return onListMessage?.(data);
  if (data?.event === 'bookmarkIcons') {
    Object.assign(state.icons ??= {}, data.icons);
    for (const node of root.querySelectorAll('[data-bookmark] .site-icon')) {
      if (data.icons[node.dataset.origin]) paintSiteIcon(node);
    }
    return;
  }
  if (data?.event === 'error') {
    pendingBookmark = null;
    window.onPanelError?.(data.text);
    toast(data.text);
    return;
  }
  if (data?.event !== 'state') return;
  if (data.screen !== 'update') {
    leaveScreen();
    state = data;
    lastSize = '';
    currentScreen = data.screen;
    previousScreen = pendingBookmark = folderFilter = null;
    bookmarkSearch = '';
    bookmarkLimit = bookmarkBatch;
    editIndex = currentBookmark();
    renderScreen();
  } else {
    data.icons ??= state.icons;
    state = data;
    if (pendingBookmark) {
      const callback = pendingBookmark;
      pendingBookmark = null;
      callback();
    } else if (['vault', 'scripts', 'assistant', 'star', 'history', 'privacy'].includes(currentScreen)) {
      window.onPanelUpdate?.();
    } else {
      const index = [...root.querySelectorAll('button')].indexOf(document.activeElement);
      renderScreen();
      if (index >= 0) root.querySelectorAll('button')[index]?.focus({preventScroll: true});
    }
  }
  fitPanel();
}
document.addEventListener('DOMContentLoaded', () => {
  window.chrome.webview.addEventListener('message', receivePanelMessage);
  document.addEventListener('keydown', panelKeys);
  const observer = new ResizeObserver(fitPanel);
  for (const part of [bar, root, statusBar]) observer.observe(part);
  send({cmd: 'ready'});
}, {once: true});
