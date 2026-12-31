// A proposal can refer only to targets from the attachment the user reviewed.
// Never interpret model text as a command, selector, script id or origin.
function assistantPlan(answer, attachment) {
  const clean = answer.trim().replace(/^\x60{3}(?:json)?\s*\n([\s\S]*?)\n\x60{3}$/i, '$1');
  let plan;
  try { plan = JSON.parse(clean); } catch { return null; }
  const fields = (obj, names) => obj && typeof obj === 'object' && !Array.isArray(obj) &&
    Object.keys(obj).every(k => names.includes(k));
  if (!fields(plan, ['name', 'steps']) || typeof plan.name !== 'string' ||
      !plan.name.trim() || plan.name.length > 80 || /\p{Cc}/u.test(plan.name) ||
      !Array.isArray(plan.steps) || !plan.steps.length || plan.steps.length > 30) return null;
  const steps = [];
  for (const step of plan.steps) {
    if (!fields(step, ['target', 'kind', 'value']) || !Number.isInteger(step.target)) return null;
    const target = attachment.targets[step.target - 1];
    const {kind, value = ''} = step;
    if (!target || (!['highlight', 'scroll', 'wait'].includes(kind) &&
        !(kind === target.kind && ['click', 'fill', 'select'].includes(kind)))) return null;
    if (typeof value !== 'string' || value.includes('\0') ||
        (kind === 'fill' ? value.length > 2000 : kind === 'select' ?
          value.length > 256 || /\p{Cc}/u.test(value) : 'value' in step)) return null;
    // A site label or a previous chat message is not authorization to
    // type that text. Missing values must be completed in the step editor.
    const supplied = attachment.instruction?.includes(value) ? value : '';
    steps.push({kind, by: target.by, selector: target.selector, value: supplied});
  }
  return {name: plan.name.trim(), steps, origin: attachment.origin, document: attachment.document};
}

function renderAssistant() {
  if (!state.browserAi) return closePanel();
  const assistant = pageAssistant();
  const chat = aiTools({assistant});
  header(tr('AI-assistent'), null);
  root.replaceChildren(chat.node);
  function receive({data}) {
    if (data.event === 'aiPageResult') return assistant.receive(data);
    if (data.event === 'pageChanged') assistant.reset();
    chat.receive(data);
  }
  window.onPanelUpdate = () => {
    if (!state.browserAi) closePanel();
  };
  window.onPanelLeave = () => {
    window.chrome.webview.removeEventListener('message', receive);
    assistant.reset();
    chat.dispose();
  };
  window.chrome.webview.addEventListener('message', receive);
  fitPanel(); // Dock before loading the private/regular workspace.
  chat.open();
}

function pageAssistant() {
  let pending, timer, recording, controls, locked = [], loading = false;
  let proposals = new WeakMap(), sources = new WeakMap();
  const invalid = new WeakSet();
  const current = item => item && state.browserAi && !loading &&
    item.document === state.document && item.origin === state.origin;
  const valid = () => state.browserAi && state.url && !state.source && state.origin && !loading;

  function lock(on) {
    for (const part of locked) part.inert = on;
  }
  function finish() {
    clearTimeout(timer);
    pending = recording = null;
    lock(false);
    controls?.refresh();
  }
  function abort() {
    if (recording || pending) send({cmd: 'aiPage', op: 'cancel'});
    finish();
  }
  function reset() {
    loading = true;
    proposals = new WeakMap();
    sources = new WeakMap();
    abort();
  }
  function read(op, attach) {
    if (op === 'stop' && pending?.op === 'poll') {
      pending.stop = true;
      return;
    }
    if (!valid() || pending) return;
    clearTimeout(timer);
    const id = ++codeSerial;
    pending = {id, op, attach, origin: state.origin, document: state.document};
    lock(true);
    controls.refresh();
    send({cmd: 'aiPage', id, op, origin: state.origin, document: state.document});
    timer = setTimeout(() => {
      abort();
      toast(tr('Kunde inte läsa sidan. Försök igen.'));
    }, 10000);
  }
  function receive(data) {
    if (!pending || data.id !== pending.id) return;
    const {op, attach, origin, document, stop} = pending;
    if (!current(pending)) return abort();
    clearTimeout(timer);
    pending = null;
    if (data.error) { finish(); return toast(data.error); }
    const value = data.value;
    if (value.active) {
      recording = {count: value.steps.length};
      if (stop) return read('stop', attach);
      controls.refresh();
      timer = setTimeout(() => read('poll', attach), 750);
      return;
    }
    finish();
    if (op === 'summary') {
      if (!value.text.trim()) return toast(tr('Hittade ingen läsbar text på sidan.'));
      const name = value.truncated ? tr('Sidtext (avkortad)') : tr('Sidtext');
      return attach({name, text: value.text, origin, document}, tr('Sammanfatta sidans viktigaste punkter.'));
    }
    const recorded = op !== 'targets';
    const targets = (value.targets || value.steps).map((target, i) => ({target: i + 1, ...target}));
    if (!targets.length) return toast(recorded ? tr('Inga steg spelades in.') : tr('Hittade inga tillgängliga mål.'));
    const name = recorded ? tr('Inspelning') : tr('Sidans mål');
    attach({name, text: '[\n' + targets.map(t => JSON.stringify(t)).join(',\n') + '\n]', origin, document, targets, recorded},
      recorded ? tr('Skapa ett återanvändbart skript med dessa steg i samma ordning.') : '');
  }

  function tools(attach, busy, parts) {
    const row = h('div', {class: 'assistant-actions'});
    const hint = h('p', {class: 'hint'});
    const node = h('div', {class: 'assistant-page'}, row, hint);
    const status = h('strong', {class: 'grow', role: 'status'});
    const stop = button('stop-recording', 'chatStop', tr('Stoppa inspelning'), () => read('stop', attach));
    const cancel = btn(tr('Avbryt'), abort, 'chat-shortcut');
    locked = parts;
    function button(op, symbol, label, fn) {
      const control = btn([icon(symbol, 14), label], fn || (() => read(op, attach)), 'chat-shortcut');
      control.dataset.ai = op;
      control.disabled = !valid() || busy;
      return control;
    }
    function refresh() {
      if (pending || recording) {
        // Keep keyboard focus on Stop/Cancel across polls.
        stop.hidden = !recording;
        stop.disabled = pending?.op === 'stop';
        const label = recording ? tr('Spelar in · {} steg').replace('{}', recording.count) : tr('Läser sidan…');
        if (status.textContent !== label) status.textContent = label;
        if (row.firstChild !== status) row.replaceChildren(status, stop, cancel);
        hint.textContent = recording || pending.op === 'start'
          ? tr('Klick och fält på den här sidan i högst tre minuter. Inga inmatade värden.')
          : tr('Sidans mål kan innehålla privat text. Kontrollera bilagan.');
        return;
      }
      row.replaceChildren(button('summary', 'copy', tr('Sammanfatta sidan')),
        button('targets', 'bolt', tr('Utför uppgift')), button('start', 'target', tr('Spela in')));
      hint.textContent = valid() ? tr('Granska bilagan innan du skickar. Även tidigare meddelanden följer med.') :
        tr('Öppna en webbplats först');
    }
    controls = {refresh};
    refresh();
    return node;
  }

  function open(plan) {
    if (!current(plan)) return toast(tr('Sidan ändrades.'));
    show('scripts', plan);
  }
  function recordedPlan(file) {
    open({name: tr('Inspelning'), origin: file.origin, document: file.document,
      steps: file.targets.map(({kind, by, selector}) => ({kind, by, selector, value: ''}))});
  }
  function proposal(message) {
    if (invalid.has(message)) return h('div', {class: 'chat-warning', role: 'alert'},
      tr('Förslaget kunde inte läsas. Prova att beskriva uppgiften igen.'));
    const plan = proposals.get(message);
    if (!current(plan)) return null;
    const review = btn([icon('edit', 14), tr('Granska steg')], () => open(plan), 'btn primary');
    review.dataset.ai = 'review-steps';
    const labels = {click: tr('Klicka'), fill: tr('Fyll i text'), select: tr('Välj i rullista'),
      highlight: tr('Markera'), scroll: tr('Rulla till'), wait: tr('Vänta på element')};
    const list = h('ol', {}, plan.steps.map(step => h('li', {}, labels[step.kind] + ' · ',
      h('bdi', {}, step.selector), step.value && h('bdi', {}, ' → ' + step.value))));
    return h('div', {class: 'card stack assistant-plan'},
      h('strong', {}, plan.name), h('span', {class: 'hint'}, plan.origin + ' · ' +
        tr('{} steg').replace('{}', plan.steps.length)),
      list, h('p', {}, tr('Inga steg har körts.') + ' ' +
        tr('Kontrollera målen och fyll i saknade värden innan du väljer Kör eller Spara.')),
      review);
  }
  return {
    tools, receive, reset, recordedPlan, proposal,
    update() { loading = false; controls?.refresh(); },
    source(prompt, attachment, instruction) {
      if (attachment?.targets) sources.set(prompt, {...attachment, instruction});
      return sources.get(prompt);
    },
    suggest(message, file) {
      if (!current(file)) return;
      const plan = assistantPlan(message.content, file);
      if (plan) proposals.set(message, plan);
      else if (/^\s*(?:[\[{]|\x60{3})/.test(message.content)) invalid.add(message);
    }
  };
}
