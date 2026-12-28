// Serialized into a blob worker. It has no reference to the trusted panel.
// User code is an async function, with a small message-based automation API.
function norrWorker(main) {
  'use strict';
  const pending = new Map();
  let next = 0;
  self.onmessage = ({data}) => {
    const call = pending.get(data.id);
    if (!call) return;
    pending.delete(data.id);
    if (data.ok) call.resolve(data.value);
    else call.reject(new Error(data.error || 'Åtgärden misslyckades.'));
  };
  function request(op, ...args) {
    return new Promise((resolve, reject) => {
      if (pending.size >= 32) throw Error('För många samtidiga anrop. Använd await.');
      const id = ++next;
      self.postMessage({kind: 'call', id, op, args});
      pending.set(id, {resolve, reject});
    });
  }
  const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
  const page = {};
  for (const op of ['one', 'all', 'table', 'title', 'click', 'fill', 'select', 'highlight', 'scroll']) {
    page[op] = (...args) => request(op, ...args);
  }
  page.wait = async (css, ms = 5000) => {
    const end = Date.now() + Math.min(Math.max(0, ms), 120000);
    do {
      const match = await page.one(css);
      if (match) return match;
      await sleep(150);
    } while (Date.now() < end);
    throw Error('Hittade inte ' + css + ' i tid.');
  };
  page.exists = async css => (await page.one(css)) !== null;
  page.count = async css => (await page.all(css)).length;
  page.texts = async css => (await page.all(css)).map(item => item.text);
  const answer = async () => {
    while (true) {
      await sleep(180);
      const result = await request('poll');
      if (result != null) return result;
    }
  };
  const gui = {
    async show(config) {
      await request('overlay', config);
      if (config.buttons?.length) return answer();
    },
    async form({buttons = ['OK', 'Avbryt'], ...config}) {
      await request('overlay', {...config, buttons});
      const {button, values = {}} = await answer();
      return {button, values};
    },
    progress: (text, value, max = 100) => request('overlay', {progress: {
      text: String(text), value: Number(value) || 0, max: Number(max) || 1}}),
    close: () => request('remove')
  };
  const file = {
    readText: () => request('file'),
    readJSON: async () => JSON.parse(await request('file')),
    readCSV: async options => parseCSV(await request('file'), options),
    parseCSV,
    toCSV,
    save(name, data) {
      const plain = typeof data === 'string';
      const text = plain ? data : /\.csv$/i.test(name) ? '\ufeff' + toCSV(data) :
        /\.json$/i.test(name) || !Array.isArray(data) ? JSON.stringify(data, null, 2) :
        data.map(row => typeof row === 'string' ? row : JSON.stringify(row)).join('\n');
      return request('save', String(name), text);
    }
  };
  // Swedish Excel writes semicolons, most other programs write commas.
  function parseCSV(source, {delimiter, header = true} = {}) {
    const input = source.replace(/^\ufeff/, '');
    const first = input.slice(0, (input.search(/[\r\n]/) + input.length + 1) % (input.length + 1)).replace(/"[^"]*"/g, '');
    const sep = delimiter || [';', '\t', ','].reduce((a, b) => first.split(b).length > first.split(a).length ? b : a);
    const rows = [];
    let row = [], cell = '', quoted = false;
    for (let i = 0; i < input.length; i++) {
      const ch = input[i];
      if (quoted) {
        if (ch !== '"') cell += ch;
        else if (input[i + 1] === '"') { cell += '"'; i++; }
        else quoted = false;
      } else if (ch === '"' && !cell) quoted = true;
      else if (ch === sep) { row.push(cell); cell = ''; }
      else if (ch === '\n' || ch === '\r') {
        if (ch === '\r' && input[i + 1] === '\n') i++;
        row.push(cell); cell = '';
        if (row.some(Boolean)) rows.push(row);
        row = [];
      } else cell += ch;
    }
    row.push(cell);
    if (row.some(Boolean)) rows.push(row);
    if (!header) return rows;
    const names = (rows.shift() || []).map((name, i) => name.trim() || 'Kolumn ' + (i + 1));
    return rows.map(cells => Object.fromEntries(names.map((name, i) => [name, (cells[i] ?? '').trim()])));
  }
  function toCSV(data, delimiter = ';') {
    const rows = Array.isArray(data) ? data : [data];
    const names = [...new Set(rows.flatMap(row => row && typeof row === 'object' && !Array.isArray(row) ? Object.keys(row) : []))];
    const cell = value => {
      let text = value == null ? '' : typeof value === 'object' ? JSON.stringify(value) : String(value);
      // Keep Excel from running text from a website as a formula.
      if (/^[=+@\t]|^-(?![\d.,\s]*$)/.test(text)) text = "'" + text;
      return text.includes(delimiter) || /["\r\n]/.test(text) ? '"' + text.replaceAll('"', '""') + '"' : text;
    };
    const lines = rows.map(row => (names.length && row && !Array.isArray(row) ? names.map(name => row[name]) : [row].flat()).map(cell).join(delimiter));
    if (names.length) lines.unshift(names.map(cell).join(delimiter));
    return lines.join('\r\n');
  }
  const ai = {ask: prompt => request('ai', String(prompt))};
  const text = value => {
    try { return typeof value === 'string' ? value : JSON.stringify(value) ?? String(value); }
    catch { return String(value); }
  };
  let lines = 0;
  function log(...values) {
    if (++lines <= 500) self.postMessage({
      kind: 'log', text: values.map(text).join(' ').slice(0, 8192)
    });
    if (lines === 501) self.postMessage({kind: 'log', text: 'Visar de första 500 loggmeddelandena.'});
  }
  console.log = log;
  main(page, gui, file, ai, log, sleep).then(value => {
    if (value !== undefined) log(value);
    if (pending.size) throw Error('Skriptet avslutades med väntande anrop. Lägg till await.');
    self.postMessage({kind: 'done'});
  }).catch(error => {
    self.postMessage({kind: 'error', text: String(error), stack: String(error?.stack || '')});
  });
}
