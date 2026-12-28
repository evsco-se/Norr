// The private page keeps its own appearance and never requests profile data.
if (!document.body.classList.contains('private')) {
  const get = id => document.getElementById(id);
  const post = data => window.chrome.webview.postMessage(data);
  const editor = get('editor');
  const nav = document.querySelector('nav');
  const list = get('link-list');
  const form = get('link-editor');
  const themes = [...get('themes').querySelectorAll('button')];
  const switches = {show_logo: get('show-logo'), show_search: get('show-search'), show_links: get('show-links')};
  const defaults = {background: 'sunset', show_logo: true, show_search: true, show_links: true, shortcuts: null};
  const original = [...nav.children].map(a => ({url: a.href, title: a.textContent.trim()}));
  const logos = new Map([...nav.children].map(a => [a.href, a.querySelector('svg')]));
  const labels = [...document.querySelectorAll('[data-label]')].map(el => [el, el.textContent]);
  let current = defaults;
  let draft;
  let editing;
  let saveAfterLink = false;
  const links = prefs => prefs.shortcuts ?? original;

  // Use only embedded icons or a local initial. Loading the start page makes
  // no network requests to the user's websites.
  function logo(link) {
    if (logos.has(link.url)) return logos.get(link.url).cloneNode(true);
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.setAttribute('viewBox', '0 0 32 32');
    svg.setAttribute('aria-hidden', 'true');
    const text = document.createElementNS(svg.namespaceURI, 'text');
    text.setAttribute('x', '16');
    text.setAttribute('y', '25');
    text.setAttribute('text-anchor', 'middle');
    text.setAttribute('font-size', '26');
    text.setAttribute('font-weight', '600');
    text.setAttribute('fill', '#ede6ff');
    text.textContent = Array.from(link.title)[0].toUpperCase();
    svg.append(text);
    return svg;
  }

  function paint(prefs) {
    const bg = prefs.background;
    const solid = bg.startsWith('#');
    document.body.dataset.sky = solid ? 'solid' : bg;
    if (solid) {
      document.body.style.setProperty('--solid', bg);
      const [r, g, b] = bg.slice(1).match(/../g).map(c => parseInt(c, 16));
      document.body.classList.toggle('bright', .299*r + .587*g + .114*b > 145);
    }
    document.querySelector('main h1').hidden = !prefs.show_logo;
    field.form.hidden = !prefs.show_search;
    nav.hidden = !prefs.show_links || !links(prefs).length;
    nav.replaceChildren(...links(prefs).map(link => {
      const a = document.createElement('a');
      a.href = link.url;
      a.title = link.title + '\n' + link.url;
      const name = document.createElement('span');
      name.textContent = link.title;
      a.append(logo(link), name);
      return a;
    }));
  }

  function problem(key) {
    get('problem').hidden = !key;
    get('problem').textContent = key ? tr(key) : '';
  }
  function edit(index) {
    editing = index;
    const item = links(draft)[index];
    get('link-title').value = item?.title || '';
    get('link-url').value = item?.url || '';
    form.hidden = false;
    list.hidden = true;
    get('add-link').hidden = true;
    switches.show_links.disabled = true;
    problem();
    get('link-title').focus();
    form.scrollIntoView({block: 'nearest'});
  }
  function finishEdit() {
    editing = undefined;
    saveAfterLink = false;
    form.hidden = true;
    list.hidden = false;
    get('add-link').hidden = false;
    switches.show_links.disabled = false;
    get('apply-link').disabled = false;
    problem();
  }

  const paths = {
    up: 'm6 15 6-6 6 6', down: 'm6 9 6 6 6-6',
    edit: 'M3 21l5-1 12-12a2.8 2.8 0 0 0-4-4L4 16zM14 6l4 4',
    remove: 'M4 6h16M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7'
  };
  function action(kind, label, name, click) {
    const button = document.createElement('button');
    button.className = 'icon ' + kind;
    button.title = tr(label);
    button.setAttribute('aria-label', tr(label) + ' ' + name);
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('aria-hidden', 'true');
    const path = document.createElementNS(svg.namespaceURI, 'path');
    path.setAttribute('d', paths[kind]);
    svg.append(path);
    button.append(svg);
    button.onclick = click;
    return button;
  }
  function showLinks() {
    const items = links(draft);
    get('count').textContent = items.length + ' / 10';
    get('add-link').disabled = items.length >= 10;
    list.replaceChildren(...items.map((item, index) => {
      const row = document.createElement('li');
      const move = to => {
        const updated = items.slice();
        [updated[index], updated[to]] = [updated[to], updated[index]];
        draft.shortcuts = updated;
        render();
        list.children[to].querySelector('.link-name').focus();
      };
      const up = action('up', 'Flytta upp', item.title, () => move(index - 1));
      const down = action('down', 'Flytta ned', item.title, () => move(index + 1));
      up.disabled = index === 0;
      down.disabled = index === items.length - 1;
      const remove = action('remove', 'Ta bort', item.title, () => {
        draft.shortcuts = items.filter((_, n) => n !== index);
        render();
      });
      const name = document.createElement('span');
      name.textContent = item.title;
      const title = document.createElement('button');
      title.className = 'link-name';
      title.title = item.url;
      title.onclick = () => edit(index);
      title.append(logo(item), name);
      row.append(title, up, down, action('edit', 'Redigera', item.title, title.onclick), remove);
      return row;
    }));
    if (!items.length) {
      const empty = document.createElement('li');
      empty.textContent = tr('Inga snabblänkar än.');
      list.append(empty);
    }
  }

  function render() {
    paint(draft);
    for (const button of themes) button.setAttribute('aria-pressed', button.dataset.theme === draft.background);
    const solid = draft.background.startsWith('#');
    get('solid').classList.toggle('active', solid);
    if (solid) get('color').value = draft.background;
    for (const [key, input] of Object.entries(switches)) input.checked = draft[key];
    get('links').hidden = !draft.show_links;
    showLinks();
  }
  const relabel = window.norrRelabelPage;
  window.norrRelabelPage = () => {
    relabel();
    for (const [element, key] of labels) element.textContent = tr(key);
    get('close-editor').setAttribute('aria-label', tr('Stäng'));
    if (editor.open) showLinks();
  };
  window.norrRelabelPage();

  get('customize').onclick = () => {
    draft = structuredClone(current);
    finishEdit();
    render();
    editor.showModal();
    editor.querySelector('.contents').scrollTop = 0;
  };
  editor.onclose = () => paint(current);
  editor.oncancel = event => {
    if (!form.hidden) {
      event.preventDefault();
      finishEdit();
    }
  };
  get('cancel-start').onclick = get('close-editor').onclick = () => editor.close();
  get('reset-start').onclick = () => {
    finishEdit();
    draft = structuredClone(defaults);
    render();
  };
  for (const button of themes) button.onclick = () => {
    draft.background = button.dataset.theme;
    render();
  };
  get('color').oninput = event => {
    draft.background = event.target.value;
    render();
  };
  for (const [key, input] of Object.entries(switches)) input.onchange = () => {
    draft[key] = input.checked;
    render();
  };

  get('add-link').onclick = () => edit(links(draft).length);
  get('cancel-link').onclick = finishEdit;
  form.onsubmit = event => {
    event.preventDefault();
    const title = get('link-title').value.trim();
    if (!title) {
      saveAfterLink = false;
      get('link-title').focus();
      return problem('Ange ett namn.');
    }
    get('apply-link').disabled = true;
    post({cmd: 'startValidate', url: get('link-url').value});
  };
  function save() {
    get('save-start').disabled = true;
    get('save-start').textContent = tr('Sparar…');
    post({cmd: 'startSave', value: draft});
  }
  get('save-start').onclick = () => {
    if (form.hidden) return save();
    if (form.reportValidity()) {
      saveAfterLink = true;
      form.requestSubmit();
    }
  };
  window.chrome.webview.addEventListener('message', ({data}) => {
    if (data.event === 'startUpdated') {
      current = data.value;
      if (!editor.open) paint(current);
      get('customize').disabled = false;
    } else if (data.event === 'startValidated' && editor.open && !form.hidden) {
      get('apply-link').disabled = false;
      const items = links(draft).slice();
      if (items.some((item, index) => index !== editing && item.url === data.url)) {
        saveAfterLink = false;
        return problem('Adressen finns redan bland snabblänkarna.');
      }
      items[editing] = {title: get('link-title').value.trim(), url: data.url};
      draft.shortcuts = items;
      const done = saveAfterLink;
      finishEdit();
      render();
      if (done) save();
    } else if (data.event === 'startError' || data.event === 'startSaved') {
      saveAfterLink = false;
      get('apply-link').disabled = false;
      get('save-start').disabled = false;
      get('save-start').textContent = tr('Spara');
      if (data.event === 'startError') problem(data.text);
      else editor.close();
    }
  });
  get('customize').disabled = true;
  post({cmd: 'startReady'});
}
