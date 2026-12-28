// Vault data exists only while this panel is open. Stored passwords are
// released to this view solely after native Windows Hello verification.
function renderVault() {
  let entries = [];
  let query = '';
  let clear = () => {};
  let onSecret = null;
  let retry = null;

  function reset() {
    clear();
    clear = () => {};
    retry = onSecret = null;
    scroller.scrollTop = 0;
    toast();
  }
  function list() {
    reset();
    const add = btn(tr('Lägg till'), () => edit(), 'btn primary');
    add.prepend(icon('plus', 16));
    header(tr('Lösenord'), null, add);
    const search = h('input', {type:'search', placeholder:tr('Sök webbplats eller användarnamn'),
      'aria-label':tr('Sök inloggningar'), value:query, onInput:() => { query = search.value; draw(); }});
    const rows = h('div', {class:'stack'});
    const info = h('div', {class:'row notice'}, icon('lock', 20),
      h('div', {class:'grow'}, h('div', {class:'label'}, tr('Krypterat på den här datorn')),
        h('div', {class:'hint'}, tr('Skyddat med ditt Windows-konto. Windows Hello krävs för att visa sparade lösenord.'))));
    function draw() {
      rows.replaceChildren();
      const needle = query.trim().toLocaleLowerCase(document.documentElement.lang);
      const found = entries.filter(e => (e.origin + ' ' + e.username).toLocaleLowerCase(document.documentElement.lang).includes(needle));
      for (const match of [true, false]) {
        const subset = found.filter(e => (e.origin === state.secure) === match);
        if (!subset.length) continue;
        rows.append(h('h2', {class:'section'}, (match ? tr('För den här webbplatsen') :
          state.secure ? tr('Övriga webbplatser') : tr('Sparade inloggningar')) + ' · ' + subset.length));
        for (const entry of subset) {
          const site = h('div', {class:'grow'},
            h('div', {class:'title truncate', dir:'ltr', title:entry.origin}, entry.origin.slice(8)),
            h('div', {class:'meta truncate', dir:'auto', title:entry.username}, entry.username || tr('Utan användarnamn')));
          const open = iconBtn('edit', tr('Hantera inloggningen'), () => edit(entry));
          const use = match ? btn(tr('Fyll i'), () => confirmFill(entry)) : null;
          rows.append(h('div', {class:'row card'}, icon('key'), site, use, open));
        }
      }
      if (!found.length) rows.append(h('div', {class:'empty'}, icon('key', 34),
        entries.length ? tr('Inga träffar.') : tr('Lägg till en inloggning för att fylla i den på en HTTPS-sida.')));
    }
    root.replaceChildren(info);
    if (entries.length) root.append(search);
    root.append(rows);
    if (!state.secure && entries.length) root.append(h('p', {class:'hint'}, tr('Öppna rätt HTTPS-sida för att fylla i en inloggning.')));
    draw();
  }
  function confirmFill(entry) {
    reset();
    header(tr('Fyll i inloggning'), list);
    const go = btn(tr('Fyll i på sidan'), () => {
      go.disabled = true;
      retry = () => { go.disabled = false; };
      send({cmd:'vaultFill', id:entry.id});
    }, 'btn primary');
    root.replaceChildren(
      h('div', {class:'card'}, h('div', {class:'title',dir:'ltr'},entry.origin),h('div',{dir:'auto'},entry.username)),
      h('p',{class:'hint'}, tr('Webbplatsen kan läsa de ifyllda uppgifterna. Kontrollera adressen först. Norr skickar inte formuläret.')),
      h('div',{class:'actions'},btn(tr('Avbryt'),list),go));
  }
  function remove(entry) {
    reset();
    header(tr('Ta bort inloggning'), list);
    root.replaceChildren(h('div',{class:'card'},h('div',{class:'title',dir:'ltr'},entry.origin),
      h('div',{dir:'auto'},entry.username)),h('p',{},tr('Det går inte att ångra borttagningen.')),
      h('div',{class:'actions'},btn(tr('Avbryt'),list),btn(tr('Ta bort'),() => send({cmd:'vaultDelete',id:entry.id}),'btn danger')));
  }
  function reveal(entry) {
    reset();
    header(tr('Visa lösenord'), list);
    const holder = h('div', {class:'notice'},tr('Verifiera din identitet med Windows Hello.'));
    const hide = btn(tr('Tillbaka'),list);
    root.replaceChildren(h('div',{class:'card'},h('div',{class:'title',dir:'ltr'},entry.origin),
      h('div',{dir:'auto'},entry.username)),holder,h('div',{class:'actions'},hide));
    clear = () => send({cmd:'vaultCancel'});
    retry = list;
    onSecret = (kind,secret,id) => {
      if (kind !== 'revealed' || id !== entry.id) return;
      const output=h('input',{type:'text',readonly:true,autocomplete:'off',spellcheck:'false','aria-label':tr('Lösenord för inloggningen'),value:secret});
      holder.replaceChildren(field(tr('Döljs automatiskt efter 15 sekunder'),output));
      hide.textContent=tr('Dölj nu');
      const timer=setTimeout(list,15000);
      clear=()=>{clearTimeout(timer);output.value='';};
    };
    send({cmd:'vaultReveal',id:entry.id});
  }
  function edit(entry) {
    reset();
    header(entry ? tr('Hantera inloggning') : tr('Ny inloggning'),list);
    const site = h('input',{type:'url',value:entry?.origin || state.secure || '',placeholder:tr('https://exempel.se'),
      readonly:!!entry,autocomplete:'off',spellcheck:'false',dir:'ltr',required:true,maxlength:4096});
    const user = h('input',{value:entry?.username || '',autocomplete:'off',spellcheck:'false',maxlength:4096});
    const password = h('input',{type:'password','aria-label':tr('Lösenord för inloggningen'),autocomplete:'new-password',
      placeholder:entry ? tr('Skriv ett nytt lösenord') : tr('Skriv eller skapa ett lösenord'),
      required:true,spellcheck:'false',maxlength:4096});
    let timer;
    function mask() {
      clearTimeout(timer);
      password.type='password';
      eye.title=tr('Visa nytt lösenord');
      eye.setAttribute('aria-label',eye.title);
      eye.replaceChildren(icon('eye'));
    }
    const eye=iconBtn('eye',tr('Visa nytt lösenord'),()=>{
      if (password.type==='text') return mask();
      password.type='text';
      eye.title=tr('Dölj lösenord');
      eye.setAttribute('aria-label',eye.title);
      eye.replaceChildren(icon('eyeOff'));
      timer=setTimeout(mask,15000);
    });
    const create=btn(tr('Skapa starkt lösenord'),()=>send({cmd:'vaultGenerate'}));
    create.prepend(icon('sparkles',16));
    onSecret=(kind,secret)=>{
      if (kind!=='generated') return;
      mask();
      password.value=secret;
      toast(tr('Ett nytt lösenord med 24 tecken har skapats.'));
    };
    clear=()=>{ clearTimeout(timer); password.value=''; };
    const save=h('button',{type:'submit',class:'btn primary'},entry ? tr('Spara ändringar') : tr('Spara'));
    const form=h('form',{class:'stack',autocomplete:'off',onSubmit:e=>{
      e.preventDefault();
      if (save.disabled) return;
      let url;
      try { url=new URL(site.value.trim()); } catch {}
      if (!url || url.protocol!=='https:' || url.username || url.password) return toast(tr('Ange en HTTPS-adress utan inloggningsuppgifter.'));
      const address=site.value.trim();
      mask();
      save.disabled=true;
      retry=()=>{save.disabled=false;};
      send({cmd:'vaultSave',id:entry?.id,origin:address,username:user.value,password:password.value});
    }},
      field(tr('Webbplats'),site,tr('Inloggningen gäller bara denna HTTPS-adress, inklusive eventuell port.')),
      field(tr('Användarnamn eller e-post'),user),
      h('div',{class:'field'},h('span',{class:'label'},entry ? tr('Nytt lösenord') : tr('Lösenord för inloggningen')),
        h('div',{class:'row'},password,eye)),
      h('div',{class:'row'},create),
      entry && h('p',{class:'hint'},tr('För att spara ändringar måste du ange lösenordet igen.')),
      h('div',{class:'actions'},btn(tr('Avbryt'),list),save));
    root.replaceChildren(form);
    if(entry) root.append(h('div',{class:'actions'},btn(tr('Visa med Windows Hello'),()=>reveal(entry)),
      btn(tr('Ta bort'),()=>remove(entry),'btn danger')));
    (site.value ? user : site).focus();
  }
  const receive=({data})=>{
    if(currentScreen!=='vault') return;
    if(data.event==='vault') {
      entries=data.entries.sort((a,b)=>a.origin.localeCompare(b.origin, document.documentElement.lang));
      if(data.message) query='';
      list();
      if(data.message) toast(data.message);
    } else if(Array.isArray(data)) {
      onSecret?.(data[0],data[1],data[2]);
    }
  };
  window.chrome.webview.addEventListener('message',receive);
  window.onPanelLeave=()=>{ reset(); entries=[]; window.chrome.webview.removeEventListener('message',receive); };
  header(tr('Lösenord'));
  root.replaceChildren(h('div',{class:'empty'},tr('Öppnar lösenordsvalvet…')));
  window.onPanelError=(text)=>{
    if (root.querySelector('.empty') && !root.querySelector('button')) root.replaceChildren(h('div',{class:'error'},text));
    retry?.();
  };
  send({cmd:'vaultList'});
}
