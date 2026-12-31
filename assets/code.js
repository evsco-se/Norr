let codeSerial = 0;

function codeDrawer(tools, clear, prefs, ai) {
  const tabs = h('div', {class: 'tool-tabs row', role: 'tablist', 'aria-label': tr('Verktyg')});
  const panels = h('div', {class: 'tool-content'});
  const split = h('div', {class: 'tool-resize', role: 'separator', 'aria-orientation': 'horizontal',
    title: tr('Dra för att ändra höjden')});
  const node = h('section', {class: 'tool-drawer'}, split, tabs, panels);
  const entries = [];
  for (const [id, label, content] of tools) {
    const tool = h('div', {class: 'tool-panel', role: 'tabpanel', id: 'tool-' + id}, content);
    if (content.tagName === 'DETAILS') content.open = true;
    const tab = h('button', {role: 'tab', 'data-tool': id, 'aria-controls': tool.id, hidden: id === 'ai' && !state.browserAi,
      onClick: () => show(id)}, id === 'ai' && icon('sparkles', 14), label);
    entries.push({id, tool, tab});
    tabs.append(tab);
    panels.append(tool);
  }
  tabs.append(h('span', {class: 'grow'}), clear);
  function show(id) {
    if (id === 'ai' && !state.browserAi) return;
    for (const entry of entries) {
      entry.tool.hidden = entry.id !== id;
      entry.tab.setAttribute('aria-selected', String(entry.id === id));
      if (entry.id === id && entry.tool.firstChild.tagName === 'DETAILS') entry.tool.firstChild.open = true;
    }
    clear.hidden = id !== 'console';
    const wanted = id === 'ai' ? prefs.chatHeight || Math.max(405, Math.round(root.clientHeight * .67)) :
      prefs.drawerHeight || ({examples: 292, blocks: 318}[id] || 240);
    node.style.height = wanted + 'px';
    if (id === 'ai') {
      if (root.clientHeight < 495) root.classList.add('chat-max');
      ai.open();
    } else ai.hide();
  }
  split.onpointerdown = e => {
    if (e.button === 0) split.setPointerCapture(e.pointerId);
  };
  split.onpointermove = e => {
    if (!split.hasPointerCapture(e.pointerId)) return;
    const chat = !panels.querySelector('#tool-ai').hidden;
    const height = Math.round(Math.max(chat ? 302 : 100, Math.min(root.clientHeight - 162,
      node.getBoundingClientRect().bottom - e.clientY)));
    prefs[chat ? 'chatHeight' : 'drawerHeight'] = height;
    node.style.height = height + 'px';
  };
  show('blocks');
  function enableAi(enabled) {
    const entry = entries.find(e => e.id === 'ai');
    entry.tab.hidden = !enabled;
    if (!enabled && !entry.tool.hidden) show('console');
  }
  return {node, show, enableAi};
}

// The only script commands accepted from a worker are these page operations,
// a user-selected file and a prompt which the user must approve in this panel.
const pageOps = new Set(['one', 'all', 'table', 'title', 'click', 'fill', 'select', 'highlight', 'scroll',
  'overlay', 'poll', 'remove']);

// Color common JS tokens without reinterpreting source as HTML. Large files
// retain the plain textarea so editing does not rebuild thousands of nodes.
function paintCode(layer, source) {
  const fragment = document.createDocumentFragment();
  const tokens = /(\/\/[^\n]*|\/\*[\s\S]*?(?:\*\/|$))|("(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|\x60(?:\\[^]|[^\x60\\])*\x60)|\b(const|let|var|function|async|await|class|new|if|else|for|in|of|while|do|break|continue|try|catch|finally|throw|return|switch|case|default|typeof|instanceof)\b|\b(true|false|undefined|null|\d+(?:\.\d+)?)\b|(?<![\p{L}\d_$])([\p{L}_$][\p{L}\d_$]*)(?=\s*\()/gu;
  let end = 0;
  if (source.length < 32768) {
    for (const token of source.matchAll(tokens)) {
      if (token.index > end) fragment.append(source.slice(end, token.index));
      const style = token[1] ? 'comment' : token[2] ? 'string' : token[3] ? 'key' : token[4] ? 'number' : 'fn';
      fragment.append(h('span', {class: style}, token[0]));
      end = token.index + token[0].length;
    }
  }
  fragment.append(source.slice(end));
  layer.replaceChildren(fragment);
}

function codeStudio(draft, prefs, back, save, pick, newFile, unsaved) {
  let session;
  let changed = unsaved;
  let askingFile;
  const title = h('input', {value: draft.name, placeholder: tr('Ge ditt skript ett namn'), maxlength: 80,
    'aria-label': tr('Skriptnamn'), onInput: () => { draft.name = title.value; markChanged(); }});
  const editor = h('textarea', {id: 'code-editor', 'aria-label': 'JavaScript', value: draft.code,
    maxlength: 131072, autocapitalize: 'off', autocomplete: 'off', spellcheck: 'false', wrap: 'off',
    placeholder: 'log(await page.title());'});
  const gutter = h('pre', {class: 'line-numbers', 'aria-hidden': 'true'});
  const colors = h('pre', {class: 'code-colors', 'aria-hidden': 'true'});
  const output = h('pre', {class: 'code-output', id: 'console', 'aria-live': 'polite'});
  const status = h('span', {class: 'hint truncate', id: 'code-status'}, tr('Redo'));
  const permission = h('div', {hidden: true, class: 'card stack'});
  const site = h('span', {class: 'hint grow truncate'});
  const picker = btn([icon('target', 16), h('span', {}, tr('Välj element'))], () => startPicking(), 'btn tool-pick');
  picker.title = tr('Välj element på sidan');
  const inspector = codeInspect(insert, () => startPicking());
  const blocks = codeBlocks(insertBlock, () => startPicking('blocks'), () => editor.selectionStart !== editor.selectionEnd);
  let pickingFor = 'elements';
  const ai = aiTools({insert, editor, output});
  const help = codeHelp(insert);
  const runButton = btn([icon('play', 14), tr('Kör')], run, 'btn primary');
  const saveButton = btn([icon('save', 15), h('span', {}, tr('Spara'))], saveCode);
  saveButton.title = tr('Spara (Ctrl+S)');
  runButton.title = tr('Kör (Ctrl+Enter)');
  const libraryButton = btn([icon('folder', 16), h('span', {}, tr('Bibliotek'))], () => back(changed), 'btn open-library');
  libraryButton.title = tr('Öppna skriptbibliotek och stegskript');
  const add = iconBtn('plus', tr('Nytt JavaScript'), () => {
    if (changed) return toast(tr('Släng osparade ändringar?'), tr('Släng'), newFile);
    newFile();
  });
  const close = iconBtn('close', tr('Stäng'), () => {
    if (changed) return toast(tr('Stäng utan att spara?'), tr('Stäng'), closePanel);
    closePanel();
  });
  runButton.dataset.code = 'run';
  saveButton.dataset.code = 'save';
  const refresh = () => {
    const wrongSite = !draft.origin || draft.origin !== state.origin;
    site.textContent = !draft.origin ? tr('Öppna en webbplats för att köra') :
      wrongSite ? tr('Öppna {} för att köra').replace('{}', () => draft.origin) : draft.origin;
    site.title = site.textContent;
    runButton.disabled = wrongSite;
    saveButton.disabled = !!session || !draft.origin;
    libraryButton.disabled = add.disabled = !!session;
    picker.disabled = !!session || wrongSite;
    editor.readOnly = !!session;
    title.disabled = !!session;
    backAction = () => {
      if (session) stop(tr('Avbrutet'));
      else if (ai.busy()) ai.cancel();
      else close.click();
    };
    bar.replaceChildren(h('h1', {id: 'heading', class: 'row'}, icon('code', 19), tr('Webbskript')),
      libraryButton, picker, saveButton,
      session ? btn(tr('Stoppa'), () => stop(tr('Avbrutet')), 'btn stop') : runButton, close);
    root.classList.toggle('unsaved', changed);
  };
  function markChanged() {
    if (!changed) { changed = true; refresh(); }
  }
  function scrollCode() {
    gutter.scrollTop = editor.scrollTop;
    colors.style.transform = 'translate(' + -editor.scrollLeft + 'px,' + -editor.scrollTop + 'px)';
  }
  function updateLines() {
    const n = editor.value.split('\n').length;
    if (Number(gutter.dataset.lines) !== n) {
      gutter.dataset.lines = n;
      gutter.textContent = Array.from({length: n}, (_, i) => i + 1).join('\n');
    }
    paintCode(colors, editor.value);
    scrollCode();
  }
  editor.onscroll = scrollCode;
  editor.oninput = () => {
    draft.code = editor.value;
    markChanged();
    updateLines();
  };
  function insert(text) {
    if (session) return toast(tr('Stoppa skriptet innan du ändrar koden.'));
    let {selectionStart: start, selectionEnd: end, value} = editor;
    // A selected autocomplete argument is part of an existing call. Insert
    // whole statements after that line instead of breaking the quoted value.
    const lineStart = value.lastIndexOf('\n', start - 1) + 1;
    const next = value.indexOf('\n', end);
    const lineEnd = next < 0 ? value.length : next;
    if (value.slice(lineStart, start).trim() && value.slice(end, lineEnd).trim()) {
      start = end = lineEnd;
    }
    const prefix = start && value[start - 1] !== '\n' ? '\n' : '';
    const suffix = end < value.length && value[end] !== '\n' ? '\n' : '';
    editor.focus();
    editor.setRangeText(prefix + text + suffix, start, end, 'end');
    editor.oninput();
    const cursorY = editor.value.slice(0, editor.selectionEnd).split('\n').length * 21;
    if (cursorY + 24 > editor.scrollTop + editor.clientHeight) editor.scrollTop = cursorY + 24 - editor.clientHeight;
  }
  // Insert a block at the cursor with matching indentation. The next block
  // replaces the "Din kod här" line, so blocks can be nested by clicking.
  function insertBlock(text, around) {
    if (session) return toast(tr('Stoppa skriptet innan du ändrar koden.'));
    const {value} = editor;
    let {selectionStart: start, selectionEnd: end} = editor;
    const mark = '// Din kod här';
    const selected = start !== end;
    let from = value.lastIndexOf('\n', start - 1) + 1;
    const stop = value.indexOf('\n', selected && value[end - 1] === '\n' ? end - 1 : end);
    const to = stop < 0 ? value.length : stop;
    const lines = value.slice(from, to);
    let indent = lines.match(/^[ \t]*/)[0];
    let inner = mark;
    const replace = around && selected || lines.trim() === mark || !lines.trim();
    if (around && selected) {
      inner = lines.split('\n').map(line => line.startsWith(indent) ? line.slice(indent.length) : line.trimStart()).join('\n');
    } else if (!replace) {
      if (/[{[(]\s*$/.test(lines)) indent += '  ';
      from = to;
    }
    let body = text.replace(/^( *)\/\/ Din kod här$/m, (_, pad) => inner.split('\n').map(line => line && pad + line).join('\n'));
    body = body.split('\n').map(line => line && indent + line).join('\n');
    if (!replace) body = '\n' + body;
    editor.focus();
    editor.setSelectionRange(from, to);
    editor.setRangeText(body, from, to, 'end');
    const place = body.indexOf(mark);
    if (place >= 0) editor.setSelectionRange(from + place, from + place + mark.length);
    editor.oninput();
    const y = editor.value.slice(0, editor.selectionStart).split('\n').length * 21;
    if (y < editor.scrollTop + 21 || y + 42 > editor.scrollTop + editor.clientHeight) editor.scrollTop = Math.max(0, y - editor.clientHeight / 2);
  }
  function startPicking(from = 'elements') {
    if (session || picker.disabled) {
      blocks.cancel();
      return toast(tr('Öppna rätt webbplats och stoppa skriptet först.'));
    }
    pickingFor = from === 'blocks' ? from : 'elements';
    drawer.show(pickingFor);
    pick();
  }
  function picked(by, text) {
    const css = pickedCss(by, text);
    if (pickingFor === 'blocks' && blocks.picked(css)) return drawer.show('blocks');
    drawer.show('elements');
    inspector.picked(css);
  }
  function codeKeys(event) {
    if (event.defaultPrevented || event.isComposing || root.inert) return;
    if (ai.node.contains(event.target)) return;
    if (event.ctrlKey && (event.key === 'Enter' || event.key.toLowerCase() === 's')) {
      event.preventDefault();
      if (!session) (event.key === 'Enter' ? run : saveCode)();
    } else if (event.target === editor && !session && !event.shiftKey && !event.ctrlKey &&
               (event.key === 'Tab' || event.key === 'Enter')) {
      event.preventDefault();
      const last = editor.value.slice(0, editor.selectionStart).split('\n').pop();
      const indent = last.match(/^\s*/)[0] + (/[{[(]\s*$/.test(last) ? '  ' : '');
      editor.setRangeText(event.key === 'Tab' ? '  ' : '\n' + indent,
        editor.selectionStart, editor.selectionEnd, 'end');
      const y = editor.value.slice(0, editor.selectionStart).split('\n').length * 21;
      if (y + 24 > editor.scrollTop + editor.clientHeight) editor.scrollTop = y + 24 - editor.clientHeight;
      editor.oninput();
    }
  }
  function write(text) {
    output.append(document.createTextNode(String(text).slice(0, 8192) + '\n'));
    while (output.childNodes.length > 200) output.firstChild.remove();
    output.scrollTop = output.scrollHeight;
  }
  function fileRequest(task, id) {
    if (askingFile || ai.busy()) return reply(task, id, false, 'En annan fråga väntar.');
    const input = h('input', {type: 'file', hidden: true, accept: '.txt,.csv,.tsv,.json,.md,text/*'});
    askingFile = input;
    function finish(ok, text) {
      if (input !== askingFile) return;
      askingFile = null;
      permission.hidden = true;
      permission.replaceChildren();
      reply(task, id, ok, text);
    }
    const cancel = () => finish(false, 'Ingen fil valdes.');
    input.oncancel = cancel;
    input.onchange = async () => {
      const file = input.files[0];
      if (!file) return cancel();
      if (file.size > 1048576) return finish(false, 'Filen får vara högst 1 MB.');
      try {
        const text = new TextDecoder('utf-8', {fatal: true}).decode(await file.arrayBuffer());
        if (text.includes('\0')) throw Error();
        finish(true, text);
      } catch { finish(false, 'Välj en textfil i UTF-8.'); }
    };
    permission.hidden = false;
    drawer.show('console');
    permission.replaceChildren(h('strong', {}, tr('Skriptet vill läsa en fil')),
      h('p', {class: 'hint'}, tr('Välj bara en fil som skriptet får använda. Det kan visa innehållet på sidan. Text eller JSON i UTF-8, högst 1 MB.')),
      h('div', {class: 'actions'}, input, btn(tr('Avbryt'), cancel), btn(tr('Välj fil…'), () => input.click(), 'btn primary')));
    permission.scrollIntoView({block: 'nearest'});
  }
  function reply(task, id, ok, value) {
    if (session !== task) return;
    task.worker.postMessage(ok ? {id, ok, value} : {id, ok, error: value});
  }
  function stop(message, ok = false) {
    const task = session;
    if (!task) return;
    session = null;
    clearTimeout(task.timeout);
    task.worker?.terminate();
    if (task.blob) URL.revokeObjectURL(task.blob);
    ai.cancel();
    askingFile = null;
    permission.hidden = true;
    permission.replaceChildren();
    send({cmd: 'codeEnd', run: task.run, clear: !ok});
    status.textContent = message;
    if (!ok) {
      drawer.show('console');
      write(message);
      output.scrollIntoView({block: 'nearest'});
    }
    refresh();
  }
  function workerMessage(task, data) {
    if (session !== task || !data || typeof data !== 'object') return;
    const {kind, op, args, id} = data;
    if (kind === 'log' && typeof data.text === 'string') return write(data.text);
    if (kind === 'done') return stop(tr('Klart'), true);
    if (kind === 'error') {
      const match = typeof data.stack === 'string' && data.stack.match(/blob:[^\n]*?:(\d+):\d+/);
      const n = match && Number(match[1]) - task.offset;
      return stop((n > 0 ? tr('Rad {}').replace('{}', n) + ' · ' : '') + String(data.text).slice(0, 1024));
    }
    if (kind !== 'call' || !Array.isArray(args) || !Number.isSafeInteger(id)) return;
    if (op === 'file') return fileRequest(task, id);
    if (op === 'save') {
      const [name, content] = args;
      if (typeof name !== 'string' || typeof content !== 'string') return reply(task, id, false, 'Ange filnamn och innehåll.');
      if (new TextEncoder().encode(JSON.stringify(content)).length > 950000) return reply(task, id, false, 'Filen får vara högst cirka 900 kB.');
      return send({cmd: 'fileSave', run: task.run, id, name, text: content});
    }
    if (op === 'ai' && !askingFile) {
      if (!state.browserAi) return reply(task, id, false, tr('AI är avstängt i Inställningar.'));
      drawer.show('ai');
      ai.ask(args[0], task.run).then(value => reply(task, id, true, value),
        error => reply(task, id, false, error.message));
      return;
    }
    if (!pageOps.has(op)) return reply(task, id, false, 'Ogiltigt anrop eller en fråga väntar.');
    try {
      const msg = {cmd: 'codePage', run: task.run, id, op, args};
      if (JSON.stringify(msg).length > 100000) throw Error();
      send(msg);
    } catch { reply(task, id, false, 'Anropet är för stort eller innehåller ogiltiga värden.'); }
  }
  function startWorker(task) {
    const prefix = '(' + norrWorker.toString() + ')(async (page,gui,file,ai,log,sleep) => {\n';
    task.offset = prefix.split('\n').length - 1;
    try {
      const source = new Blob([prefix, draft.code, '\n});'], {type: 'text/javascript'});
      task.blob = URL.createObjectURL(source);
      const worker = task.worker = new Worker(task.blob, {name: 'Webbskript'});
      worker.onmessage = ({data}) => workerMessage(task, data);
      worker.onerror = event => {
        event.preventDefault();
        if (session !== task) return;
        const n = event.lineno - task.offset;
        stop((n > 0 ? tr('Rad {}').replace('{}', n) + ' · ' : '') + (event.message || tr('Kunde inte köra JavaScript.')));
      };
      status.textContent = tr('Kör…');
    } catch (error) { stop(error.message); }
  }
  function saveCode() {
    if (!draft.origin) return toast(tr('Öppna en webbplats innan du sparar.'));
    if (!title.value.trim()) { title.focus(); return toast(tr('Ange ett namn.')); }
    save({...draft, name: title.value.trim()});
  }
  function run() {
    if (session || !draft.origin || draft.origin !== state.origin) return;
    if (ai.busy()) return toast(tr('Avsluta AI-frågan först.'));
    if (!editor.value.trim()) return toast(tr('Skriv kod eller infoga ett exempel.'));
    toast();
    drawer.show('console');
    output.replaceChildren();
    status.textContent = tr('Startar…');
    const run = ++codeSerial;
    session = {run, timeout: setTimeout(() => stop(tr('Tidsgränsen på en timme nåddes.')), 3600000)};
    refresh();
    send({cmd: 'codeStart', run, recipe: {...draft, name: draft.name.trim() || 'JavaScript'}});
  }
  function receive(data) {
    if (data.event === 'state') drawer.enableAi(data.browserAi);
    if (['aiReply','aiState','aiStorageError','aiDownload','state','pageChanged'].includes(data.event)) ai.receive(data);
    if (data.event === 'pageChanged') { stop(tr('Sidan ändrades.')); return; }
    if (!session || data.run !== session.run) return;
    if (data.event === 'codeReady') startWorker(session);
    if (data.event === 'codeReply') reply(session, data.id, data.ok, data.ok ? data.value : data.error);
  }
  function dispose() {
    removeCompletion();
    document.removeEventListener('keydown', codeKeys, true);
    stop(tr('Avbrutet'));
    ai.dispose();
  }
  const clear = iconBtn('trash', tr('Rensa loggen'), () => output.replaceChildren());
  const positionLabel = (line, col) => tr('Rad {line}, kol {col}').replace('{line}', line).replace('{col}', col);
  const cursor = h('span', {}, positionLabel(1, 1));
  const layer = h('div', {class: 'code-layer'}, colors, editor);
  const drawer = codeDrawer([
    ['blocks', tr('Block'), blocks.node],
    ['console', tr('Konsol'), h('div', {class: 'console-wrap'}, permission, output)],
    ['elements', tr('Element'), inspector.node],
    ['functions', tr('Funktioner'), codeFunctions(insert)],
    ['examples', tr('Exempel'), help],
    ['ai', tr('AI-chatt'), ai.node]
  ], clear, prefs, ai);
  const intro = h('div', {class: 'code-intro row'},
    h('span', {class: 'js-label'}, 'JS'), title, h('span', {class: 'dirty-dot'}), add,
    h('div', {class: 'row code-site'}, icon('globe', 13), site));
  root.classList.add('studio');
  root.replaceChildren(intro, h('div', {class: 'code-box'}, gutter, layer),
    drawer.node, h('div', {class: 'code-footer row'}, status, h('span', {class: 'grow'}),
      h('span', {class: 'keys'}, tr('Ctrl+Mellanslag · kodförslag')), cursor, 'JavaScript'));
  const removeCompletion = codeComplete(editor, layer);
  document.addEventListener('keydown', codeKeys, true);
  editor.addEventListener('selectionchange', () => {
    const lines = editor.value.slice(0, editor.selectionStart).split('\n');
    blocks.refresh();
    cursor.textContent = positionLabel(lines.length, lines.at(-1).length + 1);
  });
  function saved() { changed = false; refresh(); }
  refresh();
  updateLines();
  scroller.scrollTop = 0;
  editor.focus();
  return {refresh, receive, dispose, run, picked, stop, saved};
}
