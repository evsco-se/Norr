// Trusted panel UI. Targets and values are data, never executable code.
function renderScripts(proposal) {
  let site = state.origin;
  const types = {
    click: tr('Klicka'),
    fill: tr('Fyll i text'),
    select: tr('Välj i rullista'),
    focus: tr('Ge fokus'),
    highlight: tr('Markera'),
    scroll: tr('Rulla till'),
    hide: tr('Dölj'),
    wait: tr('Vänta på element'),
    pause: tr('Pausa')
  };
  const targets = {
    id: ['ID', tr('visa-mer eller #visa-mer')],
    button: [tr('Knapptext'), tr('T.ex. Visa fler')],
    label: [tr('Etikett'), tr('T.ex. Sök på sidan')],
    name: [tr('Namn'), tr('T.ex. search')],
    placeholder: [tr('Platshållare'), tr('T.ex. Sök efter en stad')],
    testid: [tr('Test-ID'), tr('T.ex. menu-toggle')],
    css: ['CSS', tr('T.ex. .meny eller main > h1')]
  };
  const delays = [0, 1000, 3000, 5000, 10000];
  const expanded = new WeakSet();
  const defaultTimeout = kind => ['click', 'fill', 'focus', 'select', 'wait'].includes(kind) ? 5000 : 0;
  const defaultTarget = kind => kind === 'click' ? 'id' :
    ['fill', 'focus', 'select'].includes(kind) ? 'label' : 'css';
  const makeStep = (kind = 'click', selector = '', by = defaultTarget(kind)) =>
    ({kind, selector, by, value: kind === 'pause' ? '500' : '', timeout: defaultTimeout(kind), optional: false});

  function editableStep(step) {
    if (step.kind === 'wait' && !step.selector) return {...makeStep('pause'), value: step.value};
    // Older files stored CSS in 'selector' for every action, including clicks.
    return {...makeStep(step.kind), ...step, by: step.by ?? 'css', timeout: step.timeout ?? defaultTimeout(step.kind)};
  }
  let recipes = [];
  let draft;
  let changed = false;
  let pending;
  let query = '';
  let studio;
  let parked;
  const prefs = {};
  const scriptId = () => 's' + Array.from(crypto.getRandomValues(new Uint32Array(4)),
    n => n.toString(16).padStart(8, '0')).join('');
  function editCode(recipe, run = false) {
    toast();
    studio?.dispose();
    draft = recipe ? {...recipe} : {origin: site, id: scriptId(), code: '', name: '', steps: []};
    const unsaved = parked?.id === draft.id;
    if (unsaved) parked = null;
    studio = codeStudio(draft, prefs, dirty => {
      if (dirty) parked = {...draft};
      library();
    },
      saved => request('scriptSave', {recipe: saved}),
      () => request('scriptPick', {kind: 'inspect'}, {code: true}),
      () => editCode(), unsaved);
    if (run) studio.run();
  }
  function workspace() {
    const saved = recipes.findLast(r => r.origin === site && r.code != null);
    editCode(parked || saved || {origin: site, id: scriptId(), name: tr('Sidans rubriker'), steps: [],
      code: 'const rubriker = await page.all("h1, h2");\n\nfor (const rad of rubriker) {\n  log(rad.text);\n}\n\nawait gui.show({\n  title: await page.title(),\n  text: rubriker.length + " rubriker på sidan"\n});'});
  }

  function updateHeader() {
    root.inert = !!pending;
    if (pending?.cmd === 'scriptRun' || pending?.cmd === 'scriptPick') {
      const title = pending.cmd === 'scriptPick' ? tr('Välj på sidan') : pending.step ? tr('Testar mål…') : tr('Kör skript…');
      header(title, cancel, btn(tr('Avbryt'), cancel));
    } else if (pending) {
      header(tr('Webbskript'));
    } else if (studio) {
      studio.refresh();
    } else if (draft) {
      const run = btn([icon('play', 14), tr('Kör')], () => submit('scriptRun'));
      run.disabled = draft.origin !== site;
      header(tr('Redigera skript'), () => {
        if (changed) toast(tr('Släng osparade ändringar?'), tr('Släng'), library);
        else library();
      }, run, btn(tr('Spara'), () => submit('scriptSave'), 'btn primary'));
    } else {
      header(tr('Skriptbibliotek'), workspace, btn([icon('code', 15), tr('Kod')], workspace));
    }
  }

  function request(cmd, data = {}, step = null) {
    if (pending) return;
    toast();
    const last = data.recipe?.steps.at(-1);
    pending = {cmd, step, endsWithFocus: last?.kind === 'focus' && !last.optional};
    updateHeader();
    send({cmd, ...data});
  }
  function cancel() {
    if (pending?.cmd === 'scriptRun' || pending?.cmd === 'scriptPick') {
      send({cmd: 'scriptCancel'});
      pending = null;
      updateHeader();
    }
  }

  function library() {
    proposal = null;
    studio?.dispose();
    studio = null;
    root.classList.remove('studio');
    draft = null;
    changed = false;
    toast();
    scroller.scrollTop = 0;
    updateHeader();
    const create = h('button', {class: 'row quick', disabled: !site, onClick: () => edit()},
      icon('plus', 22), h('span', {class: 'grow'},
        h('span', {class: 'title truncate'}, tr('Nytt stegskript')),
        h('span', {class: 'meta truncate'}, tr('Bygg med klick, fält och väntetider'))), icon('next'));
    const javascript = h('button', {class: 'row quick new-code', 'data-new-code': '',
      onClick: () => editCode()}, icon('code', 22), h('span', {class: 'grow'},
        h('span', {class: 'title truncate'}, tr('Nytt JavaScript')),
        h('span', {class: 'meta truncate'}, state.browserAi ? tr('Kodredigerare, exempel, filer och AI') :
          tr('Kodredigerare, exempel och filer'))), icon('next'));
    const clickTemplate = h('button', {class: 'row quick', 'data-template': 'click',
      onClick: () => edit(null, tr('Klicka på knapp'), [makeStep('click')])},
      icon('target', 22), h('span', {class: 'grow'},
        h('span', {class: 'title truncate'}, tr('Klicka på knapp')),
        h('span', {class: 'meta truncate'}, tr('Hitta knappen med ID eller knapptext'))), icon('next'));
    const templates = h('div', {class: 'script-templates'}, h('h2', {class: 'section'}, tr('Börja med en mall')),
      clickTemplate,
      h('div', {class: 'items'},
        menuItem('target', tr('Rulla till och markera rubriken'), null, () =>
          edit(null, tr('Hitta rubriken'), [makeStep('scroll', 'h1'), makeStep('highlight', 'h1')])),
        menuItem('eyeOff', tr('Dölj en del av sidan'), null, () =>
          edit(null, tr('Dölj ett element'), [makeStep('hide')])),
        menuItem('edit', tr('Fyll i ett sökfält'), null, () =>
          edit(null, tr('Fyll i sökfält'), [makeStep('fill', '', 'placeholder')])),
        menuItem('bolt', tr('Pausa och klicka'), null, () =>
          edit(null, tr('Pausa och klicka'), [makeStep('pause'), makeStep('click')]))));
    const list = h('div', {class: 'stack'});
    const filter = h('input', {type: 'search', placeholder: tr('Sök namn eller webbplats'),
      'aria-label': tr('Sök bland skript'), value: query, onInput: () => { query = filter.value; refresh(); }});
    function entry(recipe) {
      const title = recipe.name;
      const remove = iconBtn('trash', tr('Ta bort {}').replace('{}', () => title), () =>
        toast(tr('Ta bort ”{}”?').replace('{}', () => title), tr('Ta bort'), () => request('scriptDelete', {id: recipe.id})));
      remove.classList.add('remove');
      const run = h('button', {class: 'btn', disabled: recipe.origin !== site,
        title: recipe.origin === site ? tr('Kör {}').replace('{}', () => title) : tr('Öppna {} först').replace('{}', () => recipe.origin),
        onClick: () => recipe.code != null ? editCode(recipe, true) : request('scriptRun', {recipe})}, icon('play', 14), tr('Kör'));
      return h('div', {class: 'entry'},
        h('button', {class: 'row open', title: tr('Redigera {}').replace('{}', () => title),
          onClick: () => recipe.code != null ? editCode(recipe) : edit(recipe)},
          icon(recipe.code != null ? 'code' : 'edit'), h('span', {class: 'grow'}, h('span', {class: 'title truncate'}, title),
            h('span', {class: 'meta truncate', title: recipe.origin},
              (recipe.code != null ? 'JavaScript' : recipe.steps.length === 1 ? tr('1 steg') : tr('{} steg').replace('{}', recipe.steps.length)) + ' · ' + recipe.origin))), run, remove);
    }
    function refresh() {
      list.replaceChildren();
      const term = query.trim().toLocaleLowerCase('sv');
      const matches = recipes.filter(r => (r.name + ' ' + r.origin).toLocaleLowerCase('sv').includes(term));
      for (const here of [true, false]) {
        const group = matches.filter(r => (r.origin === site) === here);
        if (group.length) list.append(h('div', {},
          h('h2', {class: 'section'}, here ? tr('På den här webbplatsen') : tr('Andra webbplatser')),
          h('div', {class: 'items'}, group.map(entry))));
      }
      if (!matches.length && term) list.append(h('p', {class: 'empty'}, tr('Inga skript matchar sökningen.')));
      templates.hidden = !!term;
    }
    refresh();
    root.replaceChildren(h('div', {class: 'row hint'}, icon('globe', 15),
      h('span', {class: 'truncate', title: site}, site || tr('Öppna en webbplats först'))), create, javascript);
    if (parked) root.prepend(btn(tr('Fortsätt med osparad kod · {}').replace('{}', () => parked.name || 'JavaScript'), workspace));
    if (recipes.length || query) root.append(h('div', {class: 'search'}, icon('search', 16), filter), list);
    if (site) root.append(templates);
    root.append(h('p', {class: 'hint'}, tr('Kör skript manuellt på den webbplats där du skapade dem. Klick och inmatning kan ändra saker på sidan.')));
  }

  function edit(recipe, name = '', steps = [makeStep()]) {
    draft = recipe ? {...recipe, steps: recipe.steps.map(editableStep)} : {id: scriptId(), name, origin: site, steps};
    changed = false;
    toast();
    scroller.scrollTop = 0;
    updateHeader();
    const title = h('input', {value: draft.name, maxlength: 80, autocomplete: 'off',
      placeholder: tr('T.ex. Hitta rubriken'), onInput: () => { draft.name = title.value; changed = true; }});
    root.replaceChildren(
      field(tr('Namn'), title, h('span', {id: 'script-site'}, siteHint())),
      h('p', {class: 'notice row'}, icon('info', 16),
        tr('Skript sparas i klartext. Skriv aldrig lösenord eller koder.')),
      h('div', {id: 'script-steps', class: 'stack'}));
    drawSteps();
    if (!draft.name) title.focus();
    else if (!steps[0].selector && !recipe) root.querySelector('[data-target=selector]')?.focus();
  }

  function siteHint() {
    return draft.origin === site ? draft.origin : tr('Öppna {} för att välja element och köra.').replace('{}', () => draft.origin);
  }

  function targetControls(step, number) {
    const mode = h('select', {'data-target': 'by', 'aria-label': tr('Hitta mål i steg {}').replace('{}', number), value: step.by,
      onChange: () => {
        step.by = mode.value;
        changed = true;
        sync();
        selector.focus();
        selector.select();
      }}, Object.entries(targets).map(([value, [name]]) => h('option', {value}, name)));
    const selector = h('input', {'data-target': 'selector', value: step.selector, spellcheck: 'false',
      autocomplete: 'off', onInput: () => {
        step.selector = selector.value;
        changed = true;
        sync();
      }});
    const pick = btn([icon('target', 16), tr('Välj')], () => request('scriptPick', {kind: step.kind}, step));
    pick.title = tr('Välj ett element på sidan. Esc avbryter.');
    pick.disabled = draft.origin !== site;
    const preview = btn([icon('eye', 16), tr('Testa mål')], () => {
      // Never send the actual action (or any other step) during a preview.
      const target = makeStep('highlight', step.selector.trim(), step.by);
      request('scriptRun', {recipe: {...draft, name: 'Testa mål', steps: [target]}}, step);
    }, 'btn preview');
    preview.dataset.action = 'preview';
    preview.title = tr('Markera målet på sidan utan att utföra steget.');
    function sync() {
      const [name, example] = targets[step.by];
      selector.placeholder = example;
      selector.maxLength = step.by === 'css' ? 512 : 160;
      selector.setAttribute('aria-label', name + ' ' + tr('i steg {}').replace('{}', number));
      preview.disabled = draft.origin !== site || !step.selector.trim();
    }
    sync();

    const timeout = h('select', {value: step.timeout, 'data-step-field': 'timeout',
      'aria-label': tr('Vänta på mål i steg {}').replace('{}', number),
      onChange: () => {
        step.timeout = Number(timeout.value);
        changed = true;
        syncOptions();
      }}, delays.map(ms => h('option', {value: ms}, ms ? ms / 1000 + ' s' : tr('Ingen väntan'))));
    const optional = toggle(tr('Hoppa över om målet saknas'), step.optional, value => {
      step.optional = value;
      changed = true;
      syncOptions();
    });
    optional.dataset.stepField = 'optional';
    const more = btn('', () => {
      if (expanded.has(step)) expanded.delete(step);
      else expanded.add(step);
      syncOptions();
      if (!options.hidden) options.scrollIntoView({block: 'nearest'});
    }, 'btn step-options');
    more.title = tr('Ändra väntetid och vad som händer om målet saknas');
    const options = h('div', {class: 'step-options-body'},
      h('label', {class: 'row'}, h('span', {class: 'label grow'}, tr('Vänta på målet i högst')), timeout),
      optional);
    function syncOptions() {
      const open = expanded.has(step);
      options.hidden = !open;
      more.setAttribute('aria-expanded', String(open));
      const wait = step.timeout ? tr('Vänta {} s').replace('{}', step.timeout / 1000) : tr('Ingen väntan');
      more.replaceChildren(wait + (step.optional ? ' · ' + tr('Valfritt') : ''), icon(open ? 'chevronUp' : 'chevronDown', 15));
    }
    syncOptions();
    return {
      target: h('div', {class: 'row step-target'}, mode, selector, pick),
      footer: h('div', {class: 'row step-footer'}, preview, more),
      options
    };
  }

  function drawSteps(focusIndex) {
    const items = draft.steps;
    const container = document.getElementById('script-steps');
    function redraw(index) {
      changed = true;
      drawSteps(index);
    }
    function card(step, index) {
      const number = index + 1;
      function move(delta) {
        const target = index + delta;
        [items[index], items[target]] = [items[target], items[index]];
        redraw(target);
      }
      const type = h('select', {value: step.kind, class: 'grow', 'data-step-field': 'kind',
        'aria-label': tr('Åtgärd i steg {}').replace('{}', number),
        onChange: () => {
          const next = makeStep(type.value);
          if (next.kind !== 'pause' && step.kind !== 'pause') {
            if (step.selector) {
              next.by = step.by;
              next.selector = step.selector;
            }
            if (step.timeout !== defaultTimeout(step.kind)) next.timeout = step.timeout;
            next.optional = step.optional;
          }
          Object.assign(step, next);
          redraw(index);
        }}, Object.entries(types).map(([key, label]) => h('option', {value: key}, label)));
      const up = iconBtn('chevronUp', tr('Flytta upp steg {}').replace('{}', number), () => move(-1));
      const down = iconBtn('chevronDown', tr('Flytta ner steg {}').replace('{}', number), () => move(1));
      up.disabled = index === 0;
      down.disabled = index === items.length - 1;
      const duplicate = iconBtn('copy', tr('Duplicera steg {}').replace('{}', number), () => {
        items.splice(index + 1, 0, {...step});
        redraw(index + 1);
      });
      duplicate.dataset.action = 'duplicate';
      duplicate.disabled = items.length >= 30;
      const remove = iconBtn('trash', tr('Ta bort steg {}').replace('{}', number), () => {
        items.splice(index, 1);
        redraw(Math.min(index, items.length - 1));
      });
      remove.disabled = items.length === 1;
      remove.classList.add('remove');
      const group = h('div', {class: 'card stack step-card', role: 'group', 'aria-label': tr('Steg {}').replace('{}', number)},
        h('div', {class: 'row step-header'},
          h('span', {class: 'step-index'}, number),
          type, up, down, duplicate, remove));
      if (step.kind === 'pause') {
        group.append(field(tr('Millisekunder'), h('input', {type: 'number', min: 50, max: 5000,
          'data-step-field': 'value', value: step.value,
          onInput: e => { step.value = e.target.value; changed = true; }}), '50–5 000 ms'));
        return group;
      }
      const controls = targetControls(step, number);
      group.append(controls.target);
      if (step.kind === 'fill') {
        group.append(field(tr('Text att fylla i'), h('textarea', {value: step.value, maxlength: 2000, rows: 2,
          'data-step-field': 'value', autocomplete: 'off', onInput: e => { step.value = e.target.value; changed = true; }}),
          proposal ? tr('Fyll i texten som ska användas. Skriv inga hemligheter.') :
            tr('Endast vanliga text- och sökfält. Lämna tomt för att rensa.')));
      } else if (step.kind === 'select') {
        group.append(field(tr('Alternativets text'), h('input', {value: step.value, maxlength: 256,
          placeholder: tr('T.ex. Stockholm'), 'data-step-field': 'value', autocomplete: 'off',
          onInput: e => { step.value = e.target.value; changed = true; }})));
      } else if (step.kind === 'click') {
        group.append(h('p', {class: 'hint'}, tr('Välj en unik knapp. Länkar och skicka-knappar är spärrade.')));
      }
      group.append(controls.footer, controls.options);
      return group;
    }
    const add = btn([icon('plus', 16), tr('Lägg till steg')], () => {
      items.push(makeStep());
      redraw(items.length - 1);
    });
    add.disabled = items.length >= 30;
    container.replaceChildren(...items.map(card),
      h('div', {class: 'row'}, add, h('span', {class: 'hint'}, tr('{} av 30 steg').replace('{}', items.length))));
    if (focusIndex != null) {
      const current = container.children[focusIndex];
      current.querySelector('[data-step-field=kind]').focus({preventScroll: true});
      current.scrollIntoView({block: 'nearest'});
    }
  }

  function submit(cmd) {
    const name = draft.name.trim();
    if (!name && cmd === 'scriptSave') {
      root.querySelector('input').focus();
      return toast(tr('Ange ett namn innan du sparar.'));
    }
    const steps = [];
    for (const [index, step] of draft.steps.entries()) {
      const pause = step.kind === 'pause';
      const selector = step.selector.trim();
      if (pause ? !/^\d+$/.test(step.value) || +step.value < 50 || +step.value > 5000 : !selector) {
        const card = document.getElementById('script-steps').children[index];
        card.querySelector('input').focus();
        return toast(pause ? tr('Ange en paus på 50–5 000 ms.') : tr('Välj ett element i steg {}.').replace('{}', index + 1));
      }
      if (!pause && selector.length > (step.by === 'css' ? 512 : 160)) {
        document.getElementById('script-steps').children[index].querySelector('[data-target=selector]').focus();
        return toast(tr('Ange ett kortare mål i steg {}.').replace('{}', index + 1));
      }
      if (proposal && step.kind === 'fill' && !step.value.trim()) {
        document.getElementById('script-steps').children[index].querySelector('[data-step-field=value]').focus();
        return toast(tr('Fyll i texten i steg {}.').replace('{}', index + 1));
      }
      if (step.kind === 'select' && !step.value.trim()) {
        document.getElementById('script-steps').children[index].querySelector('[data-step-field=value]').focus();
        return toast(tr('Ange vilket alternativ som ska väljas i steg {}.').replace('{}', index + 1));
      }
      const value = step.kind === 'select' ? step.value.trim() : step.value;
      steps.push({...step, kind: pause ? 'wait' : step.kind, selector, value});
    }
    request(cmd, {recipe: {...draft, name: name || 'Nytt skript', steps}});
  }

  function onMessage({data}) {
    studio?.receive(data);
    if (currentScreen !== 'scripts' || !pending) return;
    if (data.event === 'scripts' && ['scriptList', 'scriptSave', 'scriptDelete'].includes(pending.cmd)) {
      const cmd = pending.cmd;
      if (cmd === 'scriptSave') query = '';
      pending = null;
      recipes = data.recipes;
      root.inert = false;
      if (cmd === 'scriptList' && proposal && proposal.origin === site && proposal.document === state.document) {
        edit(null, proposal.name, proposal.steps.map(editableStep));
        changed = true;
      } else if (cmd === 'scriptList') workspace();
      else if (cmd === 'scriptSave' && studio) studio.saved();
      else library();
      if (data.message) toast(data.message);
    } else if (data.event === 'scriptResult' && pending.cmd === (data.pick ? 'scriptPick' : 'scriptRun')) {
      const {step, endsWithFocus} = pending;
      pending = null;
      updateHeader();
      if (data.ok && data.pick && step) {
        if (studio && step.code) return studio.picked(data.by, data.text);
        step.by = ['id', 'testid', 'name', 'css'].includes(data.by) ? data.by : 'css';
        step.selector = data.text;
        changed = true;
        drawSteps(draft.steps.indexOf(step));
        toast(tr('Målet är valt. Använd Testa mål för att markera det.'));
      } else if (data.ok && step) {
        toast(tr('Målet markerades på sidan. Steget kördes inte.'));
      } else if (data.ok && endsWithFocus && !draft) {
        // Return keyboard input to the selected field after a saved script.
        closePanel();
      } else if (data.ok && endsWithFocus) {
        toast(data.text + ' ' + tr('Stäng skriptpanelen för att skriva på sidan.'));
      } else {
        toast(data.text);
      }
    }
  }

  window.chrome.webview.addEventListener('message', onMessage);
  window.onPanelUpdate = () => {
    if (site === state.origin) return;
    site = state.origin;
    if (studio) {
      if (!draft.origin) draft.origin = site;
      return studio.refresh();
    }
    if (!draft) return library();
    document.getElementById('script-site').textContent = siteHint();
    updateHeader();
    drawSteps();
  };
  window.onPanelError = () => {
    studio?.stop(tr('Körningen stoppades.'));
    pending = null;
    if (!draft) library();
    else updateHeader();
  };
  window.onPanelLeave = () => {
    studio?.dispose();
    window.chrome.webview.removeEventListener('message', onMessage);
    cancel();
    root.inert = false;
  };
  root.replaceChildren(h('p', {class: 'empty'}, tr('Hämtar skript…')));
  request('scriptList');
}
