// AI replies are untrusted text. Render a small Markdown subset using text nodes
// only. The caller owns all editor and clipboard operations.
function chatMessage(text, actions = {}) {
  if (!document.getElementById('chat-message-style')) {
    document.head.append(h('style', {id: 'chat-message-style'}, `
      .chat-markdown {
        color: var(--text); font-size: 13px; line-height: 1.55; user-select: text;
        overflow-wrap: anywhere; min-width: 0; max-width: 100%;
      }
      .chat-markdown > * { margin: 0 }
      .chat-markdown > * + * { margin-top: 9px }
      .chat-markdown > :is(h2,h3,h4,h5,h6) {
        font-size: 14px; font-weight: 650; line-height: 1.4; letter-spacing: -.01em;
      }
      .chat-markdown > h2 { font-size: 15px }
      .chat-markdown > :is(h2,h3,h4,h5,h6) + * { margin-top: 4px }
      .chat-markdown :is(ul,ol) { padding-inline-start: 1.65em }
      .chat-markdown li::marker { color: var(--accent) }
      .chat-markdown li + li { margin-top: 3px }
      .chat-markdown :is(p,li) { white-space: pre-line }
      .chat-markdown code {
        font: 12.5px/1.5 "Cascadia Mono", Consolas, monospace;
        border-radius: 4px; background: #30313f; color: #e2d6ff; padding: 1px 4px;
      }
      .chat-markdown .chat-fence {
        max-width: 100%; background: #12131c; border-radius: 7px;
        overflow: hidden; border: 1px solid var(--line); container-type: inline-size;
      }
      .chat-markdown .chat-fence-tools {
        display: flex; gap: 2px; padding: 3px 4px 3px 10px; align-items: center;
        background: #20212d; border-bottom: 1px solid #30313e; user-select: none;
      }
      .chat-markdown .chat-language {
        flex: 1; font-size: 11.5px; font-weight: 550; color: var(--muted);
      }
      .chat-markdown .chat-fence-tools button {
        min-height: 26px; height: 26px; font-size: 12px; font-weight: 500;
        background: transparent; padding: 0 7px; color: var(--text); gap: 4px;
        border-radius: 5px; white-space: nowrap;
      }
      .chat-markdown .chat-fence-tools button:hover { background: var(--hover) }
      .chat-markdown .chat-fence-tools [data-chat=insert] { color: var(--accent) }
      .chat-markdown .chat-fence-tools .icon-btn { width: 27px; color: var(--muted) }
      .chat-markdown .chat-fence-tools .icon-btn svg { width: 15px; height: 15px }
      .chat-markdown .chat-short-label { display: none }
      @container (max-width: 330px) {
        .chat-markdown .chat-short-label { display: inline }
        .chat-markdown .chat-long-label { display: none }
      }
      .chat-markdown .chat-source {
        color: #e2e8ff; font: 12.5px/1.55 "Cascadia Mono", Consolas, monospace;
        font-variant-ligatures: none; tab-size: 2; padding: 10px 11px; margin: 0;
        white-space: pre; overflow-x: auto; overflow-wrap: normal; user-select: text;
      }
      .chat-markdown .chat-source .comment { color: #939ab4 }
      .chat-markdown .chat-source .string { color: #a4e7c6 }
      .chat-markdown .chat-source .key { color: #d3b0ff }
      .chat-markdown .chat-source .number { color: #ffc98f }
      .chat-markdown .chat-source .fn { color: #8ed3ff }
    `));
  }
  const content = h('div', {class: 'chat-markdown'});

  function inline(node, value, inBold = false) {
    const pattern = inBold ? /\x60([^\x60\n]+)\x60/g :
      /\x60([^\x60\n]+)\x60|\*\*([^*\n]+)\*\*|(?<![\p{L}\d_])__([^_\n]+)__(?![\p{L}\d_])/gu;
    let offset = 0;
    for (const token of value.matchAll(pattern)) {
      if (token.index > offset) node.append(value.slice(offset, token.index));
      if (token[1]) node.append(h('code', {}, token[1]));
      else node.append(inline(h('strong'), token[2] || token[3], true));
      offset = token.index + token[0].length;
    }
    node.append(value.slice(offset));
    return node;
  }

  function fence(source, info) {
    const language = info.trim().split(/\s+/, 1)[0];
    const js = /^(js|javascript|mjs|ecmascript)$/i.test(language);
    const label = js ? 'JavaScript' : language || tr('Kod');
    const tools = h('div', {class: 'chat-fence-tools'},
      h('span', {class: 'truncate chat-language'}, label));
    const pre = h('pre', {class: 'chat-source', tabindex: 0, dir: 'ltr', 'aria-label': label});
    if (js || !language) {
      paintCode(pre, source);
      if (actions.insert) {
        const insert = btn([icon('plus', 13), tr('Infoga')], () => actions.insert(source));
        insert.dataset.chat = 'insert';
        insert.title = tr('Infoga koden vid markören');
        tools.append(insert);
      }
      if (actions.replace) {
        const replace = btn([h('span', {class: 'chat-short-label'}, tr('Ersätt')),
          h('span', {class: 'chat-long-label'}, tr('Ersätt markering'))],
          () => actions.replace(source));
        replace.dataset.chat = 'replace';
        replace.title = tr('Ersätt markering');
        replace.setAttribute('aria-label', replace.title);
        tools.append(replace);
      }
    } else pre.textContent = source;
    if (actions.copy) {
      const copy = iconBtn('copy', tr('Kopiera kod'), () => actions.copy(source));
      copy.dataset.chat = 'copy';
      tools.append(copy);
    }
    content.append(h('div', {class: 'chat-fence'}, tools, pre));
  }

  const lines = String(text).replace(/\r\n?/g, '\n').split('\n');
  let paragraph, list;
  for (let i = 0; i < lines.length; i++) {
    // Limit DOM growth for pathological answers while preserving all text.
    if (content.childElementCount >= 512 || i >= 4096) {
      content.append(h('p', {}, lines.slice(i).join('\n')));
      break;
    }
    const line = lines[i];
    const open = /^ {0,3}(\x60{3,}|~{3,})(.*)$/.exec(line);
    const heading = /^ {0,3}(#{1,6})\s+(.+)$/.exec(line);
    const item = /^\s*(?:[-*+]|(\d{1,9})[.)])\s+(.+)$/.exec(line);
    if (!item) list = null;
    if (open || heading || item || !line.trim()) paragraph = null;
    if (open) {
      const start = ++i;
      for (; i < lines.length; i++) {
        const close = /^ {0,3}(\x60{3,}|~{3,})\s*$/.exec(lines[i]);
        if (close?.[1].startsWith(open[1])) break;
      }
      const source = lines.slice(start, i).join('\n');
      if (source.trim()) fence(source, open[2]);
    } else if (heading) {
      const level = Math.min(6, heading[1].length + 1);
      content.append(inline(h('h' + level), heading[2]));
    } else if (item) {
      const tag = item[1] ? 'ol' : 'ul';
      if (list?.localName !== tag) {
        list = h(tag, {start: item[1]});
        content.append(list);
      }
      list.append(inline(h('li'), item[2]));
    } else if (line.trim()) {
      if (!paragraph) {
        paragraph = h('p');
        content.append(paragraph);
      } else paragraph.append('\n');
      inline(paragraph, line.trim());
    }
  }
  return content;
}
