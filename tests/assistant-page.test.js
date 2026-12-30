// node --test tests/assistant-page.test.js
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const asset = name => fs.readFileSync(path.join(__dirname, "../assets", name + ".js"), "utf8");
const source = asset("assistant-page").replace("/*ELEMENTS*/", asset("script-elements"));
const origin = "https://fixture.test";

// Model only the simple tags and unique IDs used below. The same document
// survives repeated injections, as in WebView2. No browser or network needed.
function fixture() {
  const elements = [];
  class Element {
    constructor(tag, id, text = "", type = "") {
      Object.assign(this, {localName: tag, id, type, innerText: text, autocomplete: "", isConnected: true});
      elements.push(this);
    }
    get value() { throw Error("The assistant must never read a field value"); }
    getAttribute(key) { return this[key] ?? null; }
    matches(query) {
      return query.split(/,\s*/).some(part => part === this.localName ||
        part === this.localName + "[type=" + this.type + "]" || part === '[id="' + this.id + '"]');
    }
    closest(query) { return this.matches(query) ? this : null; }
    querySelector() { return null; }
    checkVisibility() { return !this.hidden; }
    getClientRects() { return [{}]; }
  }
  class Input extends Element {}
  class Select extends Element {}
  const document = {
    body: {},
    querySelectorAll: query => elements.filter(el => el.matches(query)),
    createTreeWalker(root) {
      const nodes = root === this.body ? elements.slice() : [root];
      return {nextNode() {
        const el = nodes.shift();
        return el && (this.currentNode = {parentElement: el, data: el.innerText});
      }};
    }
  };
  const events = new Map(), timers = new Map();
  const window = {addEventListener(type, cb, {signal}) {
    events.set(type, cb);
    signal.addEventListener("abort", () => events.delete(type));
  }};
  const context = vm.createContext({
    window, top: window, document, location: {origin}, AbortController,
    Element, HTMLElement: Element, HTMLInputElement: Input, HTMLSelectElement: Select,
    HTMLButtonElement: class extends Element {}, CSS: {escape: s => s}, NodeFilter: {},
    setTimeout(cb, ms) { timers.set(ms, cb); return ms; },
    clearTimeout: id => timers.delete(id)
  });
  function call(op, token = "a", site = origin) {
    const run = vm.runInContext("(" + source + ")", context);
    return JSON.parse(JSON.stringify(run(site, op, token)));
  }
  function fire(type, target, isTrusted = true) { events.get(type)?.({type, target, isTrusted}); }
  return {Element, Input, Select, context, events, timers, call, fire};
}

test("summary excludes hidden text, form data and URLs, and bounds Unicode text", () => {
  const {Element, call} = fixture();
  new Element("p", "intro", "Report https://fixture.test/private");
  new Element("p", "hidden", "hidden").hidden = true;
  for (const tag of ["textarea", "option", "input", "form", "script", "iframe"]) new Element(tag, tag, "secret");
  assert.deepEqual(call("summary"), {text: "Report", truncated: false});
  new Element("p", "rest", "x".repeat(11992) + "😀");
  assert.deepEqual(call("summary"), {text: "Report\n" + "x".repeat(11992), truncated: true});
});

test("visible targets use structural locators and omit sensitive or unsafe controls", () => {
  const {Element, Input, call} = fixture();
  new Element("button", "show", "Show");
  new Element("button", "unsafe", "Delete item");
  new Input("input", "password", "", "text");
  new Input("input", "q", "", "search").placeholder = "Find";
  assert.deepEqual(call("targets").targets, [
    {kind: "click", by: "id", selector: "show", label: "Show"},
    {kind: "fill", by: "id", selector: "q", label: "Find"}
  ]);
  for (let i = 0; i < 60; i++) new Element("h2", "heading" + i, "Heading");
  assert.equal(call("targets").targets.length, 50);
});

test("recording accepts only trusted controls, collapses typing and forgets state on stop", () => {
  const {Element, Input, Select, call, fire, events, timers} = fixture();
  const button = new Element("button", "show", "Show");
  const input = new Input("input", "q", "", "search");
  assert.deepEqual(call("start"), {steps: [], active: true});
  fire("click", button, false);
  fire("input", new Input("input", "secret", "", "password"));
  fire("input", new Input("input", "email", "", "text"));
  fire("click", new Element("button", "unsafe", "Delete"));
  fire("input", input);
  fire("input", input);
  fire("change", new Select("select", "size"));
  fire("click", button);
  const steps = [
    {kind: "fill", by: "id", selector: "q"},
    {kind: "select", by: "id", selector: "size"},
    {kind: "click", by: "id", selector: "show"}
  ];
  assert.deepEqual(call("cancel", "different"), {steps: [], active: false});
  assert.deepEqual(call("poll"), {steps, active: true});
  assert.deepEqual(call("stop"), {steps, active: false});
  assert.deepEqual(call("poll"), {steps: [], active: false});
  assert.equal(events.size + timers.size, 0);
});

test("recording is bounded and confined to a top-level document and origin", () => {
  const {Element, call, fire, timers, events, context} = fixture();
  const button = new Element("button", "show", "Show");
  assert.equal(call("start", "a", "https://other.test"), null);
  assert.equal(call("start", ""), null);
  call("start");
  for (let i = 0; i < 31; i++) fire("click", button);
  const result = call("poll");
  assert.equal(result.steps.length, 30);
  assert.equal(result.active, false);
  call("start");
  fire("click", button);
  timers.get(180000)();
  assert.equal(events.size, 0);
  assert.equal(call("poll").steps.length, 1);
  call("start");
  fire("pagehide");
  assert.equal(events.size + timers.size, 0);
  context.top = {};
  assert.equal(call("summary"), null);
  assert.equal(call("start"), null);
});
