// Run with node --test tests/assistant*.test.js. No connection or WebView required.
const {test} = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const source = fs.readFileSync(path.join(__dirname, '../assets/assistant.js'), 'utf8');
const site = {origin: 'https://example.test', document: '42'};
const targets = [
  {target: 1, kind: 'fill', by: 'name', selector: 'q', label: 'Sök'},
  {target: 2, kind: 'click', by: 'id', selector: 'more', label: 'Visa fler'},
  {target: 3, kind: 'select', by: 'testid', selector: 'city'}
];
const {assistantPlan} = vm.runInNewContext(source + '\n({assistantPlan})');
const plan = step => assistantPlan(JSON.stringify({name: 'Sök', steps: [step]}), {...site, targets});

test('the example shipped with Norr creates an editable visual recipe for this origin', () => {
  const skill = fs.readFileSync(path.join(__dirname, '../skills/norr-webbskript/references/steg.md'), 'utf8');
  const [list, answer] = skill.split(/\r?\n/).filter(line => /^    [\[{]/.test(line));
  const result = assistantPlan(answer, {...site, instruction: 'Skriv Lund i sökfältet', targets: JSON.parse(list)});
  assert.deepEqual(JSON.parse(JSON.stringify(result)), {...site, name: 'Sökfält och markering', steps: [
    {kind: 'fill', by: 'name', selector: 'q', value: 'Lund'},
    {kind: 'highlight', by: 'id', selector: 'more', value: ''}
  ]});
  assert.equal(plan({target: 3, kind: 'select'}).steps[0].value, '');
  const fill = JSON.stringify({name: 'Sök', steps: [{kind: 'fill', target: 1, value: 'Från en annan chatt'}]});
  assert.equal(assistantPlan(fill, {...site, targets, instruction: 'Fyll i Lund'}).steps[0].value, '');
  assert.equal(plan({target: 3, kind: 'wait'}).steps[0].kind, 'wait');
});

test('untrusted replies cannot add commands, selectors, origins, extra steps or executable code', () => {
  const click = {target: 2, kind: 'click'};
  for (const step of [
    {...click, selector: '#other'}, {...click, target: 3}, {...click, target: 0},
    {...click, target: 4}, {...click, target: '2'}, {...click, target: 1.5},
    {...click, kind: 'eval'}, {...click, kind: 'hide'}, {...click, value: 'submit'},
    {...click, cmd: 'aiAsk'}, {target: 1, kind: 'fill', value: ['x']},
    {target: 1, kind: 'fill', value: 'x'.repeat(2001)},
    {target: 3, kind: 'select', value: 'x'.repeat(257)}, null
  ]) assert.equal(plan(step), null);
  const proposed = {name: 'Test', steps: [click]};
  for (const invalid of [
    {...proposed, code: 'alert(1)'}, {...proposed, origin: 'https://other.test'},
    {...proposed, id: 'existing'}, {...proposed, steps: []}, {...proposed, steps: Array(31).fill(click)},
    {...proposed, name: '   '}, {...proposed, name: 'line\nbreak'}, {...proposed, name: 'x'.repeat(81)}
  ]) assert.equal(assistantPlan(JSON.stringify(invalid), {...site, targets}), null);
  assert.equal(assistantPlan('alert(1)', {...site, targets}), null);
  assert.equal(assistantPlan('Vilken knapp?', {...site, targets}), null);
  const wrapped = '\x60\x60\x60json\n' + JSON.stringify(proposed) + '\n\x60\x60\x60';
  assert.equal(assistantPlan(wrapped, {...site, targets}).steps[0].selector, 'more');
});

function fixture() {
  const messages = [], parts = [{}, {}, {}], attachments = [], buttons = {};
  let next;
  const element = () => ({replaceChildren() {}});
  const env = {
    h: element,
    tr: key => key, toast: () => {}, icon: () => {},
    btn(label, click) {
      const button = {click, dataset: {}};
      Object.defineProperty(button.dataset, 'ai', {set(key) { buttons[key] = button; }});
      return button;
    },
    codeSerial: 0, send: payload => messages.push(payload),
    state: {...site, browserAi: true, url: site.origin + '/'},
    setTimeout(run) { next = run; }, clearTimeout() { next = null; }
  };
  const page = vm.runInNewContext(source + '\npageAssistant()', env);
  page.tools(file => attachments.push(file), false, parts);
  const respond = value => page.receive({id: messages.at(-1).id, value});
  return {page, buttons, parts, messages, attachments, respond, tick: () => next()};
}

test('reads only stage local attachments, and stale responses cannot revive a canceled recording', () => {
  const {page, buttons, parts, messages, attachments, respond} = fixture();
  assert.equal(messages.length, 0);
  buttons.summary.click();
  respond({text: 'Example', truncated: true});
  assert.equal(attachments[0].text, 'Example');
  buttons.start.click();
  respond({active: true, steps: []});
  assert.ok(parts.every(part => part.inert));
  buttons['stop-recording'].click();
  const id = messages.at(-1).id;
  page.reset();
  assert.ok(parts.every(part => !part.inert));
  page.receive({id, value: {active: false, steps: targets}});
  assert.equal(attachments.length, 1);
  assert.deepEqual(messages.map(x => x.op), ['summary', 'start', 'stop', 'cancel']);
  assert.ok(messages.every(x => x.cmd === 'aiPage'));
});

test('proposals are local to the current document and never trigger a script by themselves', () => {
  const {page, buttons, messages, attachments, respond} = fixture();
  buttons.targets.click();
  respond({targets: targets.map(({target, ...entry}) => entry)});
  const prompt = {}, file = attachments[0];
  const answer = {content: '{"name":"Test","steps":[{"kind":"click","target":2}]}'};
  assert.equal(page.source(prompt, file, 'Visa fler').targets, file.targets);
  page.suggest(answer, file);
  assert.ok(page.proposal(answer));
  assert.equal(messages.length, 1);
  page.reset();
  page.update();
  assert.equal(page.source(prompt), undefined);
  assert.equal(page.proposal(answer), null);
});

test('Stop during a pending poll requests the final snapshot exactly once', () => {
  const {buttons, messages, attachments, respond, tick} = fixture();
  buttons.start.click();
  respond({active: true, steps: []});
  tick();
  buttons['stop-recording'].click();
  respond({active: true, steps: []});
  respond({active: false, steps: [{kind: 'click', by: 'id', selector: 'more'}]});
  assert.deepEqual(messages.map(x => x.op), ['start', 'poll', 'stop']);
  assert.equal(attachments.length, 1);
  assert.equal(attachments[0].targets[0].selector, 'more');
});
