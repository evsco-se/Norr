// Secrets stay in the native host. This view only receives the names of
// connections and clears unsaved credentials when the destination changes.
const chatProviders = {
  ollama: {name: 'Ollama', local: true, url: 'http://127.0.0.1:11434/v1/chat/completions'},
  lmstudio: {name: 'LM Studio', local: true, url: 'http://127.0.0.1:1234/v1/chat/completions'},
  openai: {name: 'OpenAI', url: 'https://api.openai.com/v1/chat/completions'},
  anthropic: {name: 'Anthropic · Claude', url: 'https://api.anthropic.com/v1/messages'},
  gemini: {name: 'Google · Gemini', url: 'https://generativelanguage.googleapis.com/v1beta/openai/chat/completions'},
  openrouter: {name: 'OpenRouter', url: 'https://openrouter.ai/api/v1/chat/completions'},
  custom: {get name() { return tr('Eget API'); }, url: ''}
};
function connectionId({provider, endpoint}) { return provider + '|' + endpoint; }
function chatProfile(provider = 'ollama') {
  return {provider, endpoint: chatProviders[provider].url, model: ''};
}
// The picker only reads cached IDs. Looking up more models is an explicit
// action in the settings view, even when a provider key is already available.
function chatModelChooser({current, profiles, cache, threads, apply, configure, openLocal}) {
  const search = h('input', {type: 'search', placeholder: tr('Sök modell eller leverantör'),
    'aria-label': tr('Sök modell eller leverantör')});
  const list = h('div', {class: 'chat-choices'});
  const note = current.messages.length ? tr('En ny anslutning öppnar en ny chatt. Ett modellbyte hos samma anslutning behåller historiken.') :
    tr('Välj en leverantör för att hämta modeller eller ange en nyckel.');
  const panel = h('div', {class: 'chat-search stack'}, search,
    btn([icon('download', 15), tr('Installera lokal modell')], () => openLocal(), 'btn local-open'), list, h('p', {class: 'hint'}, note));
  const rows = Object.entries(chatProviders).map(([id, provider]) => {
    const cfg = id === current.provider ? current : profiles[id] || chatProfile(id);
    const key = connectionId(cfg);
    const recent = threads.filter(t => connectionId(t) === key).map(t => t.model);
    const ids = [...new Set([cfg.model, ...recent, ...(cache.get(key) || [])])].filter(Boolean);
    return {id, provider, cfg, ids};
  }).sort((a, b) => Number(b.id === current.provider) - Number(a.id === current.provider));
  function draw() {
    const q = search.value.toLowerCase().trim();
    list.replaceChildren();
    for (const {id, provider, cfg, ids} of rows) {
      const byName = provider.name.toLowerCase().includes(q);
      const matches = byName ? ids : ids.filter(model => model.toLowerCase().includes(q));
      if (!byName && !matches.length) continue;
      const manage = h('button', {class: 'chat-provider row', 'data-provider': id,
        onClick: () => configure(id)}, icon(provider.local ? 'power' : 'globe', 15),
        h('strong', {class: 'grow'}, provider.name),
        h('span', {class: 'hint'}, provider.local ? tr('Lokalt') : 'API'), icon('next', 14));
      const section = h('div', {class: 'chat-provider-group'}, manage);
      for (const model of matches.slice(0, 30)) {
        const selected = id === current.provider && current.model === model;
        const fresh = current.messages.length > 0 && current.provider !== id;
        const cfgModel = {provider: id, endpoint: cfg.endpoint, model};
        section.append(h('button', {class: 'chat-model-choice row', title: model, 'aria-pressed': selected,
          onClick: () => apply(cfgModel)}, h('span', {class: 'grow truncate'}, model),
          selected && icon('check', 14), fresh && h('span', {class: 'hint'}, tr('Ny chatt'))));
      }
      if (matches.length > 30) section.append(h('p', {class: 'hint'}, tr('Visar 30 modeller. Sök för att begränsa listan.')));
      list.append(section);
    }
    if (!list.childElementCount) list.append(h('p', {class: 'empty'}, tr('Ingen träff. Hämta modeller från leverantören eller skriv ett eget ID i inställningarna.')));
  }
  search.oninput = () => { draw(); panel.scrollTop = 0; };
  panel.onkeydown = e => {
    if (e.key === 'Enter' && e.target === search) {
      (list.querySelector('.chat-model-choice') || list.querySelector('button'))?.click();
    }
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const controls = [search, ...list.querySelectorAll('button')];
      controls[controls.indexOf(e.target) + (e.key === 'ArrowDown' ? 1 : -1)]?.focus();
    }
  };
  draw();
  return panel;
}

function providerSettings({current, initial, profiles, keyState, setKey, models, cache, apply, temporary, openLocal, preset}) {
  const panel = h('div', {class: 'chat-settings stack'});
  const provider = h('select', {'data-ai': 'provider', 'aria-label': tr('Leverantör'), value: initial},
    ...Object.entries(chatProviders).map(([id, p]) =>
      h('option', {value: id}, p.name + (p.local ? tr(' · lokalt') : ''))));
  const address = h('input', {type: 'url', maxlength: 2048, autocomplete: 'off', spellcheck: 'false',
    placeholder: 'https://…/v1/chat/completions', 'aria-label': tr('API-adress'), 'data-ai': 'endpoint'});
  const model = h('input', {maxlength: 256, autocomplete: 'off', 'data-ai': 'model',
    spellcheck: 'false', placeholder: tr('Skriv modellens ID eller hämta listan')});
  const key = h('input', {type: 'password', autocomplete: 'off', maxlength: 4096, 'data-ai': 'key',
    'aria-label': tr('API-nyckel')});
  const remember = h('input', {type: 'checkbox'});
  const keyHint = h('span', {class: 'hint'});
  const info = h('p', {class: 'hint'});
  const local = btn([icon('download', 15), tr('Installera lokal modell')], () => perform('local'), 'btn local-open');
  local.dataset.ai = 'local';
  const notice = h('p', {class: 'chat-warning', role: 'alert', hidden: true});
  const save = btn(tr('Använd'), () => perform('save'), 'btn primary');
  save.dataset.ai = 'apply';
  const fetch = btn([icon('refresh', 14), tr('Hämta modeller')], () => perform('models'));
  fetch.dataset.ai = 'models';
  const remove = btn(tr('Glöm nyckel'), () => perform('forget'), 'btn danger');
  const list = h('select', {'aria-label': tr('Hämtade modeller'), 'data-ai': 'model-list', hidden: true});
  const label = h('span', {class: 'hint'});
  const api = h('details', {class: 'chat-address'}, h('summary', {}, tr('API-adress')), address);
  const credentials = h('details', {class: 'chat-credentials'},
    h('summary', {}, tr('API-nyckel'), keyHint),
    h('div', {class: 'stack'}, h('div', {class: 'row'}, key, remove),
      h('label', {class: 'row hint'}, remember, tr('Spara för mitt Windows-konto')),
      h('span', {class: 'hint'}, temporary ? tr('Privat läge. Nya nycklar sparas bara i panelen.') :
        tr('Utan kryss glöms en ny nyckel när du stänger panelen.'))));
  const form = h('fieldset', {class: 'stack'}, field(tr('Leverantör'), provider), info, local, api, credentials,
    h('div', {class: 'stack chat-models'}, field(tr('Modell'), model), list,
      h('div', {class: 'row'}, fetch, label)));
  panel.append(form, notice, h('div', {class: 'actions chat-save'}, save));

  function config() {
    return {provider: provider.value, endpoint: address.value.trim(), model: model.value.trim()};
  }
  function check() {
    const spec = chatProviders[provider.value];
    const cfg = config();
    let dest;
    try { dest = new URL(cfg.endpoint); } catch {}
    if (!dest || dest.username || dest.password || /[\s\\?#]/.test(cfg.endpoint) ||
        (spec.local ? !['http:', 'https:'].includes(dest.protocol) ||
          !['localhost', '127.0.0.1', '[::1]'].includes(dest.hostname) : dest.protocol !== 'https:')) {
      api.open = true;
      address.focus();
      throw Error(spec.local ? tr('Ange en lokal adress med localhost, 127.0.0.1 eller [::1].') :
        tr('Ange en HTTPS-adress utan nycklar eller frågeparametrar.'));
    }
    return cfg;
  }
  function options() {
    const ids = cache.get(connectionId(config())) || [];
    list.replaceChildren(h('option', {value: ''}, tr('Välj bland {count} modeller').replace('{count}', ids.length)),
      ...ids.map(id => h('option', {value: id}, id)));
    list.hidden = !ids.length;
    list.value = ids.includes(model.value) ? model.value : '';
  }
  function refresh() {
    const cfg = config();
    const status = keyState(cfg);
    const optional = chatProviders[cfg.provider].local || cfg.provider === 'custom';
    key.value = '';
    remember.disabled = temporary;
    remember.checked = status === 'saved' && !temporary;
    key.disabled = temporary && status === 'saved';
    remove.hidden = !status || key.disabled;
    key.placeholder = status ? tr('Ange en ny nyckel') : optional ? tr('Valfri nyckel') : tr('Klistra in din API-nyckel');
    keyHint.textContent = status === 'saved' ? tr('Sparad i Windows') : status ? tr('I panelen') : optional ? tr('Valfri') : tr('Behövs');
    credentials.open = !optional && !status;
    const fresh = current.messages.length && connectionId(current) !== connectionId(cfg);
    save.textContent = fresh ? tr('Använd i ny chatt') : tr('Använd');
    notice.hidden = true;
    label.textContent = '';
    options();
  }
  function choose() {
    const id = provider.value;
    const spec = chatProviders[id];
    const cfg = preset?.provider === id ? preset : id === current.provider ? current : profiles[id] || chatProfile(id);
    local.hidden = !spec.local;
    address.readOnly = !spec.local && id !== 'custom';
    address.value = address.readOnly ? spec.url : cfg.endpoint;
    api.open = id === 'custom' || spec.local;
    model.value = cfg.model;
    info.textContent = spec.local ? tr('Välj en installerad modell eller hämta en ny via ') + spec.name + '.' :
      id === 'custom' ? tr('Ange hela HTTPS-adressen för ett API som stöder OpenAI Chat Completions.') :
      tr('Förfrågningar skickas till {host} och kan kosta pengar.').replace('{host}', () => new URL(spec.url).hostname);
    refresh();
  }
  async function perform(action) {
    if (form.disabled) return;
    try {
      const cfg = check();
      if (action === 'save' && !cfg.model) {
        model.focus();
        throw Error(tr('Skriv ett modellnamn eller hämta listan och välj en modell.'));
      }
      notice.hidden = true;
      save.disabled = form.disabled = true;
      if (action === 'forget' || key.value.trim()) {
        const change = setKey(cfg, action === 'forget' ? '' : key.value.trim(), remember.checked);
        key.value = '';
        await change;
        if (!panel.isConnected) return;
        refresh();
      }
      if (action === 'forget') return;
      if (action === 'local') return openLocal(cfg);
      if (action === 'models') {
        label.textContent = tr('Hämtar…');
        const ids = await models(cfg);
        cache.set(connectionId(cfg), ids);
        options();
        label.textContent = tr('Välj en chattmodell i listan.');
        if (ids.length === 1 && !model.value) list.value = model.value = ids[0];
        list.focus();
      } else if (panel.isConnected) apply(cfg);
    } catch (error) {
      label.textContent = '';
      notice.hidden = false;
      notice.textContent = error.message;
      notice.scrollIntoView({block: 'nearest'});
    } finally { save.disabled = form.disabled = false; }
  }
  provider.onchange = choose;
  address.oninput = refresh;
  model.oninput = () => { list.value = model.value; notice.hidden = true; };
  list.onchange = () => { if (list.value) model.value = list.value; };
  panel.onkeydown = e => {
    if (e.key === 'Enter' && e.target === model) { e.preventDefault(); save.click(); }
  };
  choose();
  return panel;
}
