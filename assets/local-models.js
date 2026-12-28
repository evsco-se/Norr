// The native host owns the transfer, independently of page scripts and the
// current editor. Only request a status snapshot while the AI tab is visible.
const localCatalog = {
  ollama: [
    ['qwen2.5-coder:1.5b', 'Qwen 2.5 Coder', '1.5B', '986 MB', 'Lätt kodhjälp för mindre skript'],
    ['gemma3:1b', 'Gemma 3', '1B', '806 MB', 'Enkla frågor och korta svar'],
    ['qwen3:4b', 'Qwen 3', '4B', '2,5 GB', 'Chatt på flera språk och kod'],
    ['qwen2.5-coder:7b', 'Qwen 2.5 Coder', '7B', '4,7 GB', 'Större kodmodell för mer krävande uppgifter']
  ],
  lmstudio: [
    ['qwen/qwen3-0.6b', 'Qwen 3', '0.6B', '484 MB', 'Liten modell för att komma igång'],
    ['qwen/qwen3-4b', 'Qwen 3', '4B', '2,5 GB', 'Chatt på flera språk och kod'],
    ['qwen/qwen2.5-coder-7b', 'Qwen 2.5 Coder', '7B', '4,7 GB', 'Större kodmodell för mer krävande uppgifter']
  ]
};

function localModelTools({cache, configure, apply, scan, connection, defaultProvider, privateMode, headerChanged}) {
  const node = h('div', {class: 'local-models'});
  const controls = h('div', {class: 'local-controls'});
  const content = h('div', {class: 'local-content'});
  const activity = h('div', {class: 'local-activity', hidden: true});
  node.append(controls, activity, content);
  let cfg, job, timer, visible = false, checking = false, submitting = false;
  let installed = [], problem = '', lastScan = 0, selected;
  const busy = () => submitting || ['running', 'stopping'].includes(job?.phase);
  const title = () => busy() ? tr('Hämtar ') + (job?.model || tr('modell')) : tr('Installera lokal modell');
  const name = () => chatProviders[cfg.provider].name;
  const same = () => job && cfg && connectionId(job) === connectionId(cfg);
  function command(op, fields) { send({cmd: 'aiLocal', op, ...fields}); }
  function resume() {
    visible = true;
    clearTimeout(timer);
    command('status');
  }
  function pause() { visible = false; clearTimeout(timer); }
  function reset() {
    pause();
    lastScan++;
    cfg = job = selected = null;
    checking = submitting = false;
    installed = [];
    problem = '';
    controls.replaceChildren();
    content.replaceChildren();
    activity.replaceChildren();
  }
  function receive(data) {
    if (data.error) {
      submitting = false;
      toast(data.error);
      if (node.isConnected) draw();
      return;
    }
    const before = job;
    job = data.job;
    submitting = false;
    clearTimeout(timer);
    if (busy() && visible) timer = setTimeout(() => command('status'), 450);
    if (before?.id === job?.id && before?.phase === job?.phase) {
      if (node.isConnected && job) showProgress();
      return;
    }
    headerChanged();
    if (job?.phase === 'complete') cache.delete(connectionId(job));
    if (!node.isConnected) {
      if (visible && before?.phase === 'running') {
        if (job?.phase === 'complete') toast(tr('Modellen är hämtad. Välj den under Lokala modeller.'));
        if (job?.phase === 'error') toast(job.message);
      }
      return;
    }
    if (same() && job.phase === 'complete' && !checking) refresh();
    else draw();
  }
  function open(preset) {
    const chosen = (busy() && job) || preset || job || connection(defaultProvider());
    cfg = {provider: chosen.provider, endpoint: chosen.endpoint, model: chosen.model || ''};
    installed = [];
    problem = '';
    selected = null;
    node.scrollTop = 0;
    if (busy()) draw();
    else refresh();
  }
  async function refresh() {
    const seq = ++lastScan;
    const target = cfg;
    checking = true;
    selected = null;
    problem = '';
    draw();
    try {
      const ids = await scan(target);
      if (seq !== lastScan) return;
      installed = ids;
      cache.set(connectionId(target), ids);
    } catch (error) {
      if (seq !== lastScan) return;
      problem = error.message;
      installed = [];
    } finally {
      if (seq === lastScan) {
        checking = false;
        if (node.isConnected) draw();
      }
    }
  }
  function use(id) {
    return h('button', {class: 'btn local-use', 'data-use': id,
      onClick: () => apply({provider: cfg.provider, endpoint: cfg.endpoint, model: id})}, icon('check', 14), tr('Använd'));
  }
  function bytes(n) {
    const unit = n >= 1e9 ? 'GB' : 'MB';
    return (n / (unit === 'GB' ? 1e9 : 1e6)).toLocaleString(document.documentElement.lang || 'sv', {maximumFractionDigits: 2}) + ' ' + unit;
  }
  function showProgress() {
    activity.hidden = (!job || !same() || (problem && job.phase === 'complete')) && !submitting;
    if (activity.hidden) return;
    const children = [];
    if (!job || submitting) {
      activity.replaceChildren(h('strong', {}, tr('Startar hämtning…')));
      return;
    }
    const {id, provider, model, phase, message, done, total} = job;
    const lm = provider === 'lmstudio';
    const close = iconBtn('close', tr('Dölj meddelandet'), () => command('dismiss', {id}));
    const title = h('div', {class: 'row'}, icon(phase === 'complete' ? 'check' : 'download', 16),
      h('strong', {class: 'grow truncate', title: model}, model), !busy() && close);
    children.push(title);
    if (busy()) {
      const progress = h('progress', {max: total || 1, 'aria-label': tr('Hämtning')});
      if (total) progress.value = Math.min(done, total);
      const numbers = total ? (lm ? '' : tr('Del · ')) + bytes(done) + tr(' av ') + bytes(total) +
        ' · ' + Math.min(100, Math.floor(100 * done / total)) + ' %' : '';
      // Preserve keyboard focus and the target of an in-progress click.
      if (activity.dataset.job === id + phase && activity.querySelector('progress')) {
        activity.querySelector('progress').replaceWith(progress);
        activity.querySelector('.local-progress-text').textContent = message || tr('Kontaktar ') + chatProviders[provider].name + '…';
        activity.querySelector('.local-bytes').textContent = numbers;
        return;
      }
      activity.dataset.job = id + phase;
      const stop = btn(lm ? tr('Sluta följa') : tr('Avbryt'), () => command('stop', {id}), 'btn');
      stop.disabled = phase === 'stopping';
      children.push(h('p', {class: 'hint local-progress-text'}, message || tr('Kontaktar ') + chatProviders[provider].name + '…'),
        progress, h('div', {class: 'row'}, h('span', {class: 'hint grow local-bytes'}, numbers), stop));
      if (lm) children.push(h('span', {class: 'hint'}, tr('Stoppa själva hämtningen i LM Studio.')));
    } else {
      const stopped = lm ? tr('Du följer inte längre hämtningen. Kontrollera den i LM Studio.') :
        tr('Norr har avbrutit anropet. Kontrollera status i Ollama.');
      const text = phase === 'stopped' ? stopped : message;
      children.push(h('p', {class: phase === 'error' ? 'danger' : 'hint', role: 'status'}, text));
      if (phase === 'complete' && same() && !checking && !installed.includes(model)) {
        children.push(h('p', {class:'hint'}, lm ?
          tr('Välj modellen i listan. Om den saknas, ladda den i LM Studio eller aktivera Just in Time Model Loading. Uppdatera sedan listan.') :
          tr('Uppdatera listan när modellen är tillgänglig i Ollama.')));
      }
    }
    activity.replaceChildren(...children);
  }
  function top() {
    const provider = h('div', {class: 'row local-switch', role: 'group', 'aria-label': tr('Lokalt program')});
    for (const id of Object.keys(localCatalog)) {
      provider.append(h('button', {'aria-pressed': cfg.provider === id, disabled: busy() || checking,
        onClick: () => { if (cfg.provider !== id) open(connection(id)); }}, chatProviders[id].name));
    }
    const edit = iconBtn('chatSettings', tr('Ändra adress eller API-nyckel'), () => configure(cfg.provider, cfg));
    const retry = iconBtn('refresh', tr('Uppdatera modellistan'), refresh);
    edit.disabled = retry.disabled = checking || busy();
    const status = checking ? tr('Kontrollerar…') : problem ? tr('Ingen anslutning') :
      busy() ? tr('Hämtar modell') : tr('Ansluten');
    controls.replaceChildren(h('div', {class: 'row'}, provider, h('span', {class: 'grow'}), edit, retry),
      h('div', {class: 'row local-status hint'}, h('span', {class: 'local-dot ' +
        (checking ? '' : problem ? 'offline' : 'online')}), h('strong', {}, status),
        h('span', {class: 'truncate', title: cfg.endpoint}, new URL(cfg.endpoint).host)));
  }
  function setup() {
    const link = h('button', {class: 'btn local-open', 'data-ai': 'runtime',
      onClick: () => {
        command('setup', {provider: cfg.provider});
        toast(tr('Installationssidan öppnades i en bakgrundsflik. Spara kod innan du byter flik.'));
      }}, icon('external', 14), tr('Hämta ') + name() + tr(' för Windows'));
    const hint = cfg.provider === 'ollama' ?
      tr('Om Ollama saknas, hämta och kör installationsfilen för Windows. Starta sedan Ollama från Start-menyn och låt det köras i bakgrunden.') :
      tr('Installera LM Studio 0.4.0 eller senare. Öppna Developer i programmet och slå på Start server.');
    return h('div', {class: 'local-guide stack'},
      h('h3', {}, tr('Kom igång med ') + name()), h('p', {}, hint), link,
      h('p', {class: 'hint'}, tr('Gå tillbaka hit när programmet körs och välj Kontrollera igen. Ändra adress eller API-nyckel med inställningsknappen ovan.')),
      h('p', {class: 'local-error'}, problem), btn(tr('Kontrollera igen'), refresh, 'btn primary'));
  }
  function confirm() {
    const [model, label, params, size] = selected;
    const lm = cfg.provider === 'lmstudio';
    const approve = h('button', {class: 'btn primary', 'data-ai': 'confirm-install', onClick: () => {
      if (busy() || checking || !selected) return;
      selected = null;
      submitting = true;
      command('install', {provider: cfg.provider, endpoint: cfg.endpoint, model, confirmed: true});
      draw();
    }}, icon('download', 15), tr('Hämta och installera'));
    const back = btn(tr('Avbryt'), () => { selected = null; draw(); });
    return h('div', {class: 'local-confirm stack'},
      h('h3', {}, tr('Installera {model}?').replace('{model}', () => (label || model) + (params ? ' ' + params : ''))),
      h('code', {}, model), h('strong', {}, size ? tr('Cirka {size} att ladda ned').replace('{size}', () => size) : tr('Okänd storlek. Modellen kan kräva flera GB.')),
      lm && h('p', {class: 'hint'}, tr('LM Studio väljer variant. Storleken kan därför variera.')),
      h('p', {}, tr('{app} på {host} hämtar modellen via internet och sparar den på datorn.').replace('{app}', name).replace('{host}', () => new URL(cfg.endpoint).host)),
      h('p', {class: 'hint'}, tr('Kontrollera att det finns ledigt diskutrymme. Du kan fortsätta surfa i det här fönstret medan modellen hämtas.')),
      h('p', {class: 'hint'}, tr('Hämtningen innehåller inga chattar eller skript.')),
      privateMode() && h('p', {class: 'notice'}, tr('Modellen finns kvar på datorn även efter inkognitoläget.')),
      h('div', {class: 'actions'}, back, approve));
  }
  function choose(entry) {
    selected = entry;
    draw();
    node.scrollTop = 0;
    content.querySelector('.local-confirm button')?.focus();
  }
  function catalog() {
    const lm = cfg.provider === 'lmstudio';
    const section = h('div', {class: 'local-catalog'});
    if (installed.length) {
      const list = h('div', {class:'local-installed'});
      for (const id of installed) {
        list.append(h('div', {class:'row local-row'}, icon('code', 16),
          h('span', {class:'grow truncate', title:id}, id), use(id)));
      }
      section.append(h('h3', {}, tr('Tillgängliga modeller · ') + installed.length), list);
    }
    const cards = h('div', {class:'local-cards'});
    for (const entry of localCatalog[cfg.provider]) {
      const [id, label, params, size, description] = entry;
      if (installed.includes(id)) continue;
      const install = h('button', {class:'btn', 'data-install': id, title:tr('Installera ') + id,
        onClick: () => choose(entry)}, icon('download', 13), tr('Installera'));
      cards.append(h('div', {class:'row local-card'},
        h('div', {class:'grow'}, h('div', {class:'row local-name'}, h('strong', {}, label), h('span', {}, params)),
          h('p', {class:'hint'}, tr(description)), h('code', {}, id)),
        h('div', {class:'local-size'}, h('span', {class:'hint'}, '≈ ' + size), install)));
    }
    if (cards.childElementCount) section.append(h('h3', {}, tr('Modeller att installera')), cards,
      h('p', {class:'hint local-note'}, lm ? tr('Storlekarna är exempel för Q4_K_M. LM Studio väljer variant.') :
        tr('Ungefärliga nedladdningsstorlekar. Större modeller kräver ofta mer arbetsminne.')));
    const model = h('input', {maxlength:128, autocomplete:'off', spellcheck:'false',
      'aria-label':tr('Modell-ID'), placeholder:lm ? tr('utgivare/modell') : tr('modell:tagg')});
    const next = btn(tr('Fortsätt'), () => {
      const id = model.value.trim();
      if (!id) return model.focus();
      const valid = lm ? /^[a-z0-9][a-z0-9_-]*\/[a-z0-9][a-z0-9._-]*$/i.test(id) :
        /^[a-z0-9][a-z0-9._-]*(?::[a-z0-9][a-z0-9._-]*)?$/i.test(id) && !/(?:^|[:-])cloud(?:$|:)/i.test(id);
      if (!valid || id.includes('..')) {
        model.focus();
        return toast(lm ? tr('Ange utgivare/modell från LM Studios katalog.') : tr('Ange en lokal Ollama-modell, exempelvis qwen3:4b.'));
      }
      const entry = localCatalog[cfg.provider].find(([name]) => id === name);
      choose(entry || [id]);
    });
    model.onkeydown = e => { if (e.key === 'Enter') { e.preventDefault(); next.click(); } };
    section.append(h('details', {class:'local-custom'}, h('summary', {}, tr('Ange ett annat modell-ID')),
      h('p', {class:'hint'}, tr('Använd ett modell-ID från {app}s katalog. Webbadresser stöds inte.').replace('{app}', name)),
      h('div', {class:'row'}, model, next)));
    return section;
  }
  function draw() {
    if (!cfg) return;
    top();
    showProgress();
    content.replaceChildren();
    if (checking) content.append(h('p', {class:'hint'}, tr('Letar efter installerade modeller…')));
    else if (!busy()) content.append(problem ? setup() : selected ? confirm() : catalog());
  }
  return {node, open, resume, pause, receive, reset, busy, title};
}
