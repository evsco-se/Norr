// Loaded exclusively in trusted Norr documents. Only explicitly marked UI
// strings pass through tr(). Site names, form input and saved data stay intact.
(() => {
  'use strict';
  const strings = Object.assign(Object.create(null), /*NORR_STRINGS*/);
  const root = document.documentElement;
  const langs = ['sv', 'en', 'de', 'es', 'fr'];
  let column = langs.indexOf(root.lang) - 1;
  window.tr = key => column < 0 ? key : (strings[key]?.[column] ?? key);
  window.chrome.webview.addEventListener('message', ({data}) => {
    if (data?.event !== 'norrAppearance' || !langs.includes(data.language) ||
        !['dark', 'light'].includes(data.ui_theme)) return;
    const relabel = root.lang !== data.language;
    root.lang = data.language;
    column = langs.indexOf(root.lang) - 1;
    root.dataset.theme = data.ui_theme;
    if (/^#[0-9a-f]{6}$/i.test(data.accent)) root.style.setProperty('--accent', data.accent);
    document.querySelector('meta[name="color-scheme"]')?.setAttribute('content', data.ui_theme);
    if (relabel) window.norrRelabelPage?.();
    for (const key of ['language', 'ui_theme']) {
      const field = document.querySelector('select[data-key="' + key + '"]');
      if (field) field.value = data[key];
    }
  });
})();
