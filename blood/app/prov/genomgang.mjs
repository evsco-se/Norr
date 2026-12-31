// Startar Norr-Blood med en egen testprofil, använder det som en människa skulle göra och
// kontrollerar resultatet. Allt sker mot en server på den här datorn. Körs av Genomgang.ps1:
//   node genomgang.mjs PROGRAM FÖNSTERHJÄLP ARBETSMAPP [del 1-8, 10 eller en del av ett provs namn]
// Delarna har var sin profil och var sin port. Fönsterproven körs sist för att få fri sikt.
import { execFileSync, spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { createInterface } from 'node:readline';
import { createReadStream, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import { join, resolve } from 'node:path';

const [, , program, helper, folder, only = '', permission] = process.argv;
const chosen = /^(?:[1-9]|10|11)$/.test(only) ? Number(only) : 0, work = chosen ? join(folder, 'del' + chosen) : folder;
const manualHello = chosen === 9 && permission === '-WindowsHello' && process.argv.length === 7;
const castTest = chosen === 11 && permission === '-ProvCast' && process.argv.length === 7;
if (chosen === 11 || permission === '-ProvCast') {
    // Innan programmet ens startas. Exporten finns bara i det separat länkade
    // provbygget, där både sökning, TCP och Lounge är låsta till provet.
    if (!castTest || !readFileSync(program).includes(Buffer.from('Norr_Cast_Prov_127_0_0_1_8009_8010\0'))) {
        console.error('TV-provet kräver både -Del 11 -ProvCast och det särskilda provbygget.');
        process.exit(2);
    }
} else if ((chosen === 9 || permission !== undefined) && !manualHello) {
    console.error('Manuellt prov av Windows Hello kräver både -Del 9 och -WindowsHello.');
    process.exit(2);
}
const PORT = 8127 + chosen, DEBUG = 9447 + chosen, SITE = `http://127.0.0.1:${PORT}`;
const pause = ms => new Promise(r => setTimeout(r, ms));

// ── Sidorna ──
const log = [];
const page = (title, body, head = '') => `<!doctype html><html lang="sv"><meta charset="utf-8"><title>${title}</title>${head}<style>body{background:#fff;font:16px sans-serif}</style>${body}</html>`;
const PAGES = {
    '/en.html': page('Testsida ett', `<h1>Testsida ett</h1><a id=l href="/tva.html">Till sida två</a> <a id=n href="/tva.html" target=_blank>Ny flik</a> <a id=d href="/fil.txt" download>Hämta</a>
        <button id=k onclick="this.dataset.n=1+Number(this.dataset.n||0)">Klicka</button><input id=q>
        <div class=rad data-pris=10>Ett 10 kr</div><div class=rad data-pris=20>Två 20 kr</div><div class=rad data-pris=30>Tre 30 kr</div>`,
        `<link rel=icon type=image/png href=/ikon.png>`),
    '/tva.html': page('Sida två', '<h1>Sida två</h1>'),
    '/tre.html': page('Sida tre', '<h1>Sida tre</h1>'),
    '/ai.html': page('Provartikel', `<main><p>Synlig testartikel</p><p hidden>Osynlig testtext</p>
        <form id=private>Hemlig testtext <button type=button id=private-button>Info</button><input type=password></form></main>
        <label for=city>Din ort</label> <input id=city> <button type=button id=more>Visa fler</button>
        <button type=button id=delete>Ta bort</button>`),
    '/hemlig.html': page('Hemlig sida', '<h1>Hemlig</h1>'),
    '/flytt.html': page('Anteckningar', '<main style="position:fixed;left:40px;top:15px"><h1>Reseanteckningar</h1><label for="ort">Resmål</label></main><input id="ort" style="position:fixed;left:40px;top:130px;width:300px;height:36px;font:20px sans-serif"><div style="height:3000px"></div>'),
    '/annonser.html': page('Annonssida', `<script src="http://acdn.adnxs.com/ast/ast.js"></script><script src="${SITE}/legitim.js"></script><img src="http://ib.adnxs.com/ttj?id=1&size=300x250">
        <div id=reklam class="adsbygoogle-box">Annons</div><div id=innehall>Riktigt innehåll</div>`),
    '/kontroll.html': page('Kontroll', `<h1>Rubrik</h1><label for=city>Din ort</label><input id=city placeholder="Sök ort" name=place>
        <select data-testid=choices><option>Välj</option><option>Örebro</option></select>
        <button onclick="bad()">Open</button> <button onclick="bad()">Open</button>
        <button type=button style="position:fixed;left:45px;top:230px;width:120px;height:40px" id="7:menu.more" onclick="document.title='ID klickat'"><span>Visa fler</span></button>
        <button onclick="bad()" hidden>Visa nästa</button>
        <form id=private><button type=button id=private-button onclick="bad()">Info</button></form><input type=password form=private>
        <button type=button id=delete onclick="bad()">Ta bort</button>
        <div class=rad data-pris=10>Ett 10 kr</div><div class=rad data-pris=20>Två 20 kr</div><div class=rad data-pris=30>Tre 30 kr</div>
        <script>const bad=()=>document.title='Fel knapp';const city=document.querySelector('#city');
        document.querySelector('select').onchange=()=>{if(document.activeElement!==city||city.value!=='Västerås'||document.querySelector('select').selectedIndex!==1)return bad();
          const b=document.createElement('button');b.disabled=true;b.innerHTML='<span>Visa</span>   nästa';b.onclick=()=>document.title='Alla steg klara';
          setTimeout(()=>document.body.appendChild(b),125);setTimeout(()=>b.disabled=false,325)};</script>`),
    '/elak.html': page('Elak sida', '<h1>Elak</h1>'),
    '/kakor.html': page('Kakor', `<div role=dialog aria-label="Cookies" style="position:fixed;inset:auto 0 0 0;padding:20px;background:#eee"><p>Vi använder cookies.</p><button onclick="document.title='Godkända'">Godkänn alla</button> <button onclick="document.title='Nekade'">Neka</button></div>`),
    '/spela.html': page('Spelar', `<button id=ljud onclick="const c=new AudioContext(),o=c.createOscillator(),g=c.createGain();g.gain.value=.0008;o.frequency.value=30;o.connect(g).connect(c.destination);o.start()">Ljud</button>
        <button id=hel onclick="document.documentElement.requestFullscreen()">Helskärm</button><button id=fonster onclick="window.open('/tre.html','x','width=300,height=200')">Fönster</button>`),
};
const ICON = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAABAAAAAQAgMAAABinRfyAAAADFBMVEUAAAAYR7T/yTzuNyhpYeSjAAAAAXRSTlMAQObYZgAAAFtJREFUeAEBUACv/wAFVVVQABVVVVQAVVaVVQBVWqVVAFVqqVUAVaqqVQBWq+qVAFqv+qUAWq/6pQBWq+qVAFWqqlUAVWqpVQBVWqVVAFVWlVUAFVVVVAAFVVVQa+0cZw3JmSAAAAAASUVORK5CYII=', 'base64');
const server = createServer((q, s) => {
    const url = new URL(q.url, `http://${q.headers.host}`);
    log.push(url.href);
    const type = t => ({ 'content-type': t, 'cache-control': 'no-store' });
    if (PAGES[url.pathname]) return s.writeHead(200, type('text/html; charset=utf-8')).end(PAGES[url.pathname]);
    if (url.pathname === '/ikon.png') return s.writeHead(200, type('image/png')).end(ICON);
    if (url.pathname === '/fil.txt') return s.writeHead(200, { ...type('text/plain'), 'content-disposition': 'attachment; filename="fil.txt"' }).end('En liten testfil\n');
    if (url.pathname === '/sakta.bin') { s.writeHead(200, { ...type('application/octet-stream'), 'content-length': 50_000_000, 'content-disposition': 'attachment' }); const t = setInterval(() => s.write(Buffer.alloc(20_000)), 50); s.on('close', () => clearInterval(t)); return; }
    if (url.pathname.endsWith('.js')) return s.writeHead(200, type('text/javascript')).end(`window.${url.pathname === '/legitim.js' ? 'legitim' : 'annons'}=1`);
    s.writeHead(404, type('text/html')).end('Finns inte');
});

// ── Programmet ──
const hand = spawn(helper), answers = [];
createInterface({ input: hand.stdout }).on('line', l => answers.shift()?.(l));
const does = (...a) => new Promise(r => { answers.push(r); hand.stdin.write(a.join('\t') + '\n'); });
let app, profile, vaultStep;

function testEnvironment() {
    return { ...process.env, NORR_PROFILE: profile, LOCALAPPDATA: join(work, 'appdata'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${DEBUG} --host-resolver-rules="MAP * 127.0.0.1:${PORT}, EXCLUDE 127.0.0.1"` };
}
function start(...args) {
    app = spawn(program, args, { env: testEnvironment() });
    app.done = new Promise(r => app.on('exit', code => { app.code = code; r(code); }));
    if (vaultStep) {
        app.stdout.on('data', collectVaultOutput);
        app.stderr.on('data', collectVaultOutput);
    } else app.stderr.on('data', d => process.stderr.write(d));
    return app;
}

/** Väntar tills något stämmer. Frågar ofta, i högst åtta sekunder. */
async function until(what, ask, wait = 8000) {
    let last;
    for (const end = Date.now() + wait; Date.now() < end;) {
        try { last = await ask(); if (last) return last; } catch (e) { last = e.message; }
        await pause(60);
    }
    throw Error(`${what}: ${JSON.stringify(last)}`);
}
const same = (what, got, want) => { if (JSON.stringify(got) !== JSON.stringify(want)) throw Error(`${what}: fick ${JSON.stringify(got)}, väntade ${JSON.stringify(want)}`); };
const holds = (what, ok) => { if (!ok) throw Error(what); };

const targets = async () => (await (await fetch(`http://127.0.0.1:${DEBUG}/json`)).json()).filter(t => t.type === 'page');
/** Kopplar upp mot den sida vars adress eller titel innehåller texten. */
async function connect(where, onEvent) {
    const t = await until(`sidan ${where}`, async () => (await targets()).find(t => (where === 'panel' ? t.url.startsWith('data:') : t.url.includes(where) || t.title.includes(where))));
    const ws = new WebSocket(t.webSocketDebuggerUrl), waiting = new Map();
    await new Promise((r, no) => { ws.onopen = r; ws.onerror = no; });
    ws.onmessage = m => {
        const { id, result, error, method, params } = JSON.parse(m.data);
        if (id) waiting.get(id)?.(result ?? { error });
        else onEvent?.(method, params);
    };
    let last = 0;
    return {
        ask: (method, params = {}) => new Promise((r, no) => { waiting.set(++last, r); setTimeout(() => no(Error('sidan svarade inte på ' + method)), 7000); ws.send(JSON.stringify({ id: last, method, params })); }),
        close: () => ws.close(),
    };
}
/** Kör JavaScript i en sida. */
async function run(where, js) {
    const c = await connect(where);
    try {
        const reply = await c.ask('Runtime.evaluate', { expression: js, awaitPromise: true, returnByValue: true, userGesture: true });
        const bad = reply.exceptionDetails;
        if (bad) throw Error(bad.exception?.description ?? bad.text);
        return reply.result?.value;
    } finally { c.close(); }
}
/** Ett riktigt musklick i en sida. */
async function mouse(where, x, y) {
    const c = await connect(where);
    for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) {
        await c.ask('Input.dispatchMouseEvent', { type, x, y, button: type === 'mouseMoved' ? 'none' : 'left', clickCount: type === 'mouseMoved' ? 0 : 1 });
        await pause(40);
    }
    c.close();
}
/** Klickar på en knapp i rutan som ett skript visar. Den är dold för sidans egna skript. */
async function answer(where, text) {
    const spot = await until(`rutans knapp ${text}`, async () => {
        const c = await connect(where);
        try {
            const { root } = await c.ask('DOM.getDocument', { depth: -1, pierce: true });
            const all = n => [n, ...[...(n.children ?? []), ...(n.shadowRoots ?? [])].flatMap(all)];
            const button = all(root).find(n => n.nodeName === 'BUTTON' && JSON.stringify(n).includes(`"nodeValue":"${text}"`));
            if (!button) return false;
            const [x, y, , , u, v] = (await c.ask('DOM.getBoxModel', { nodeId: button.nodeId })).model.border;
            return [(x + u) / 2, (y + v) / 2];
        } finally { c.close(); }
    });
    await mouse(where, ...spot);
}
const count = async part => (await targets()).filter(t => t.url.includes(part)).length;
const title = text => until(`fönstret heter ”${text}”`, async () => (await does('titel')).startsWith(text) || (await does('titel'), false));
const go = async text => { await does('tangent', '4C', 1); await does('skriv', text); await pause(150); await does('falttangent', '0D', 0); };
const press = (where, text) => run(where, `(() => { const b = [...document.querySelectorAll('button,a,label,summary')].find(b => (b.textContent.trim() || b.title || b.ariaLabel) === ${JSON.stringify(text)}); if (!b) throw Error('ingen knapp ${text}: ' + [...document.querySelectorAll('button')].map(b => b.textContent.trim() || b.title).join('|')); b.click(); })()`);
const picture = name => {
    holds('bilder är spärrade vid lösenordsprov', !vaultStep);
    return does('bild', resolve(work, name + '.png'));
};
/** Läser testprofilens databas. Den är låst medan programmet är igång. */
function saved(sql) { const db = new DatabaseSync(join(profile, 'norr.sqlite3'), { readOnly: true }); try { return db.prepare(sql).all(); } finally { db.close(); } }
async function quit() {
    await does('stang');
    await Promise.race([app.done, pause(6000)]);
    holds('programmet avslutades inte', app.exitCode !== null);
    same('avslutningskod', app.exitCode, 0);
    await portFree();
}
async function portFree() {
    // WebView2 kan äga porten en stund efter att fönsterprocessen har slutat.
    // Nästa start behöver kunna öppna den, även när profilen återanvänds.
    await until('WebView2 släpper testporten', () => new Promise((ok, no) => {
        const probe = createServer();
        probe.once('error', e => e.code === 'EADDRINUSE' ? ok(false) : no(e));
        probe.listen(DEBUG, '127.0.0.1', () => probe.close(() => ok(true)));
    }));
}

async function fresh(name, settings = {}) {
    profile = join(work, 'profiler', name);
    rmSync(profile, { recursive: true, force: true });
    mkdirSync(profile, { recursive: true });
    // Programmet gör databasen själv. Sedan läggs inställningarna in, och hämtning av nya listor stängs av.
    start(`${SITE}/en.html`); await does('process', app.pid); await until('fönstret', async () => await does('finns') === 'ja'); await quit();
    const db = new DatabaseSync(join(profile, 'norr.sqlite3'));
    const put = db.prepare('INSERT INTO preferences(key,value) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value');
    for (const [k, v] of Object.entries({ filter_updates: false, download_dir: join(work, 'hamtat'), ...settings })) put.run(k, JSON.stringify(v));
    db.exec('DELETE FROM history; DELETE FROM session'); db.close();
}
async function open(...args) { start(...args); await does('process', app.pid); await until('fönstret', async () => await does('finns') === 'ja'); }

// ── Proven ──
const tests = [];
let part = 1;
const test = (name, body) => tests.push([name, body, part]);

test('start, titel och ikon', async () => {
    await fresh('start');
    await open(`${SITE}/en.html`);
    await title('Testsida ett – Norr');
    same('adressfältet', await does('falt'), `${SITE}/en.html`);
    await until('ikonen hämtas', () => log.some(u => u.endsWith('/ikon.png')));
    await picture('start');
});

test('adressfält, bakåt, framåt, läs om och hem', async () => {
    await go(`127.0.0.1:${PORT}/tva.html`); await title('Sida två');
    await does('klick', 25, 68); await title('Testsida ett');
    await does('klick', 60, 68); await title('Sida två');
    const before = log.length; await does('klick', 95, 68); await until('sidan läses om', () => log.slice(before).some(u => u.endsWith('/tva.html')));
    await does('klick', 130, 68); await title('Ny flik');
    await does('tangent', '25', 4); await title('Sida två');
});

test('flikar: ny, länk i ny flik, stäng, öppna igen, byt', async () => {
    await does('tangent', '54', 1); await title('Ny flik');
    await go(`${SITE}/en.html`); await title('Testsida ett');
    await run('en.html', `document.querySelector('#n').click()`);
    await until('tre flikar', async () => await count(SITE) === 3); await title('Sida två');
    await does('tangent', '57', 1); await title('Testsida ett'); await until('två flikar', async () => await count(SITE) === 2);
    await does('tangent', '54', 3); await title('Sida två');
    await does('tangent', '31', 1); await title('Sida två'); await does('tangent', '32', 1); await title('Testsida ett');
    await does('tangent', '09', 1); await title('Sida två');
    await does('tangent', '57', 1); await until('två flikar kvar', async () => await count(SITE) === 2);
});

test('sökning och förslag', async () => {
    await does('tangent', '54', 1); await title('Ny flik');
    await does('skriv', 'testsida'); await until('förslagen visas', async () => await does('meny') === 'öppen'); await picture('forslag');
    await does('falttangent', '1B', 0); await until('förslagen stängs', async () => await does('meny') === 'stängd');
    await go('två ord'); await until('sökadressen', async () => (await does('falt')).startsWith('https://duckduckgo.com/?q=tv%C3%A5'));
    await does('tangent', '57', 1);
});

test('bokmärken: stjärna, fältet, egen sida, dra och släpp', async () => {
    await go(`${SITE}/en.html`); await title('Testsida ett');
    await does('klick', 1069, 68); await until('panelen', () => run('panel', `!!document.querySelector('form')`)); await picture('stjarna');
    await run('panel', `document.querySelector('form').requestSubmit()`);
    await pause(500);
    await does('klick', 80, 110); await until('samma sida öppnas från fältet', async () => (await does('titel')).startsWith('Testsida ett'));
    // Drar adressens symbol till bokmärkesfältet från en annan sida.
    await go(`${SITE}/tre.html`); await title('Sida tre'); await pause(300);
    await does('dra', 172, 68, 500, 110); await pause(500); await picture('bokmarken');
    await does('tangent', '4F', 3); await title('Bokmärken');
    const names = await until('bokmärkena på sidan', () => run('bokmarken', `(() => { const t = document.body.innerText; return t.includes('Testsida ett') && t.includes('Sida tre') && t.length })()`));
    holds('sidan har innehåll', names > 50); await picture('bokmarkssida');
    await does('tangent', '57', 1);
});

test('historik', async () => {
    await does('tangent', '48', 1); await title('Historik');
    await until('besöken', () => run('historik', `document.body.innerText.includes('Sida tre') && document.body.innerText.includes('Testsida ett')`)); await picture('historik');
    await does('tangent', '57', 1);
});

test('inställningar: tema och språk', async () => {
    await does('tangent', 'BC', 1); await title('Inställningar');
    await until('sidan', () => run('installningar', `document.querySelectorAll('input,select').length > 5`)); await picture('installningar');
    await run('installningar', `chrome.webview.postMessage({cmd:'settingsSet', key:'ui_theme', value:'light'})`);
    await until('ljust tema', () => run('installningar', `document.documentElement.dataset.theme === 'light'`)); await picture('ljust');
    await run('installningar', `chrome.webview.postMessage({cmd:'settingsSet', key:'language', value:'en'})`);
    await until('engelska', () => run('installningar', `document.documentElement.lang === 'en' && document.body.innerText.includes('Settings')`)); await title('Settings');
    await run('installningar', `chrome.webview.postMessage({cmd:'settingsSet', key:'language', value:'sv'})`);
    await until('svenska', () => run('installningar', `document.documentElement.lang === 'sv' && document.body.innerText.includes('Inställningar')`));
    await run('installningar', `chrome.webview.postMessage({cmd:'settingsSet', key:'ui_theme', value:'dark'})`);
    await until('mörkt tema', () => run('installningar', `document.documentElement.dataset.theme === 'dark'`));
    await does('tangent', '57', 1);
});

// Sidan kan läsa av resultatet direkt, innan någon händelse hunnit gå till Norr.
const changedStyle = () => run('annonser.html', `(() => {
    const box = document.createElement('div'), answers = [];
    const read = () => answers.push(getComputedStyle(box).display);
    box.id = 'crt-prov';
    document.body.append(box);
    read();
    box.style.paddingLeft = '2px';
    read();
    box.id = 'innehall-prov';
    read();
    box.id = 'crt-prov';
    read();
    box.removeAttribute('style');
    read();
    box.remove();
    return answers;
})()`);

test('annonsblockering på och av', async () => {
    log.length = 0;
    await go(`http://sajt.test/annonser.html`) /* Reglerna för annonsrutor gäller inte rena IP-adresser. */; await title('Annonssida'); await pause(700);
    holds('annonsen stoppades inte', !log.some(u => u.includes('adnxs')));
    same('skript från sidan', await run('annonser.html', `[!!window.legitim, !!window.annons]`), [true, false]);
    same('dolt och synligt', await run('annonser.html', `[getComputedStyle(reklam).display, getComputedStyle(innehall).display]`), ['none', 'block']);
    same('regel med id och stil', await changedStyle(), ['block', 'none', 'block', 'none', 'block']);
    await does('klick', 1128, 68); await until('panelen', () => run('panel', `document.body.innerText.includes('Blockerade på sidan')`));
    await until('räknaren', () => run('panel', `/\\b2\\b/.test(document.body.innerText)`)); await picture('skold');
    await run('panel', `document.querySelector('input[type=checkbox],[role=switch]').click()`);
    await until('annonserna kommer fram', () => log.some(u => u.includes('ast.js')) && log.some(u => u.includes('ttj')));
    await until('annonsen syns', () => run('annonser.html', `getComputedStyle(reklam).display === 'block' && !!window.annons`));
    same('undantag med id och stil', await changedStyle(), Array(5).fill('block'));
    await run('panel', `document.querySelector('input[type=checkbox],[role=switch]').click()`);
    await until('skyddet är på igen', () => run('annonser.html', `!window.annons && getComputedStyle(reklam).display === 'none'`));
    await does('klick', 1128, 68); await pause(300); await does('klick', 1128, 68);
    await until('räknaren börjar om', () => run('panel', `/\\b2\\b[^]*sidan[^]*\\b4\\b/.test(document.body.innerText)`));
});

test('hämtade filer', async () => {
    rmSync(join(work, 'hamtat'), { recursive: true, force: true }); mkdirSync(join(work, 'hamtat'));
    await go(`${SITE}/en.html`); await title('Testsida ett');
    await run('en.html', `document.querySelector('#d').click()`);
    await until('filen', () => existsSync(join(work, 'hamtat', 'fil.txt')) && readFileSync(join(work, 'hamtat', 'fil.txt'), 'utf8') === 'En liten testfil\n');
    await does('tangent', '4A', 1); await title('Hämtade filer');
    await until('filen i listan', () => run('hamtat', `document.body.innerText.includes('fil.txt')`)); await picture('hamtade');
    await does('tangent', '57', 1);
});

test('inkognito sparas inte', async () => {
    await does('tangent', '4E', 3); await title('Inkognito');
    await go(`${SITE}/hemlig.html`); await until('hemliga sidan', () => run('hemlig.html', 'document.title')); await picture('inkognito');
    await does('tangent', '57', 1); await pause(300);
    await does('tangent', '48', 1); await title('Historik'); await pause(500);
    same('hemlig sida i historiken', await run('historik', `document.body.innerText.includes('Hemlig')`), false);
    await does('tangent', '57', 1);
});

test('zoom, sök på sidan och källkod', async () => {
    await go(`${SITE}/en.html`); await title('Testsida ett');
    const normal = await run('en.html', 'devicePixelRatio');
    await does('tangent', 'BB', 1); await until('större', async () => await run('en.html', 'devicePixelRatio') > normal);
    await does('tangent', '30', 1); await until('vanlig storlek', async () => await run('en.html', 'devicePixelRatio') === normal);
    await does('tangent', '55', 1); await until('källkoden', async () => (await does('falt')).startsWith('view-source:')); await picture('kallkod');
    await does('tangent', '57', 1); await until('sidan igen', async () => (await does('falt')) === `${SITE}/en.html`);
});

test('ljud, helskärm och fönster från en sida', async () => {
    await go(`${SITE}/spela.html`); await title('Spelar');
    await run('spela.html', `document.querySelector('#hel').click()`); await until('helskärm', () => run('spela.html', `!!document.fullscreenElement && innerHeight === screen.height`));
    await run('spela.html', `document.exitFullscreen()`); await until('vanligt läge', () => run('spela.html', `innerHeight < screen.height - 100`));
    const before = await count(SITE);
    await run('spela.html', `document.querySelector('#fonster').click()`); await until('fönstret blir en flik', async () => await count(SITE) === before + 1); await title('Sida tre');
    await does('tangent', '57', 1); await title('Spelar');
});

test('andra starten lämnar adressen till fönstret', async () => {
    const second = spawn(program, [`${SITE}/tva.html`], { env: { ...process.env, NORR_PROFILE: profile } });
    same('kod', await new Promise(r => second.on('exit', r)), 0);
    await title('Sida två');
});

test('session, historik och bokmärken finns kvar efter omstart', async () => {
    await quit();
    same('bokmärken', saved('SELECT title FROM bookmarks ORDER BY position').map(r => r.title), ['Testsida ett', 'Sida tre']);
    holds('historiken är krypterad', saved('SELECT payload FROM history').every(r => !Buffer.from(r.payload).toString('latin1').includes('127.0.0.1')));
    const db = new DatabaseSync(join(profile, 'norr.sqlite3')); db.prepare(`UPDATE preferences SET value='"restore"' WHERE key='startup'`).run(); db.close();
    await open(); await title('Sida två'); await until('flikarna', async () => (await count(SITE)) >= 1);
    await does('klick', 330, 24); await title('Spelar'); await until('sidan läses in', () => run('spela.html', `!!document.querySelector('#hel')`)); await picture('session');
});

// Kör steg som om skriptpanelen hade skickat dem, och ger svaret.
const steps = list => run('panel', `new Promise(r => { const hear = ({data}) => { if (data.event !== 'scriptResult') return; chrome.webview.removeEventListener('message', hear); r(data); }; chrome.webview.addEventListener('message', hear);
    chrome.webview.postMessage({cmd:'scriptRun', recipe:{id:'prov', name:'prov', origin:'http://sajt.test', steps:${JSON.stringify(list)}}}); })`);

test('stegskript: välj mål, prova, kör, spara', async () => {
    await go('http://sajt.test/kontroll.html'); await title('Kontroll');
    await does('tangent', '4B', 3); await until('panelen', () => run('panel', `!!document.querySelector('.open-library')`)); await picture('skript');
    await run('panel', `document.querySelector('.open-library').click(); document.querySelector('[data-template=click]').click()`);
    await run('panel', `document.querySelector('#script-steps button[title^=Välj]').click()`); await pause(700);
    await mouse('kontroll.html', 100, 250);
    await until('målet kom tillbaka', () => run('panel', `document.querySelector('[data-target=by]')?.value === 'id' && document.querySelector('[data-target=selector]').value === '7:menu.more'`)); await title('Kontroll');
    await run('panel', `document.querySelector('.step-options').click(); document.querySelector('[data-action=preview]').click()`);
    await until('målet lyser upp', () => run('kontroll.html', `document.getElementById('7:menu.more').getAnimations().length > 0`)); await title('Kontroll'); await picture('steg');
    await until('förhandsvisningen är klar', () => run('panel', `!document.querySelector('#bar .btn:not(.primary)').disabled`));
    await run('panel', `document.querySelector('#bar .btn:not(.primary)').click()`); await title('ID klickat');
    await until('kan spara', () => run('panel', `!!document.querySelector('#bar .primary')`)); await run('panel', `document.querySelector('#bar .primary').click()`);
    await until('sparat', () => existsSync(join(profile, 'scripts.json')) && readFileSync(join(profile, 'scripts.json'), 'utf8').includes('7:menu.more'));
});

test('stegskript: fylla i, välja, vänta och skydd', async () => {
    const all = await steps([{ kind: 'click', by: 'id', selector: 'finns-inte', optional: true, timeout: 0 }, { kind: 'focus', by: 'label', selector: 'Din ort' }, { kind: 'wait', by: 'name', selector: 'place' },
        { kind: 'fill', by: 'placeholder', selector: 'Sök ort', value: 'Västerås' }, { kind: 'select', by: 'testid', selector: 'choices', value: 'Örebro' }, { kind: 'click', by: 'button', selector: 'VISA nästa', timeout: 3000 }]);
    holds(`stegen: ${all.text}`, all.ok); await title('Alla steg klara');
    holds('flera likadana', (await steps([{ kind: 'click', by: 'button', selector: 'Open', optional: true }])).text.includes('Flera synliga'));
    holds('skyddat formulär', (await steps([{ kind: 'click', by: 'id', selector: 'private-button' }])).text.includes('Skyddat'));
    holds('spärrad knapp', (await steps([{ kind: 'click', by: 'id', selector: '#delete' }])).text.includes('spärrat')); await title('Alla steg klara');
});

const code = async text => { await run('panel', `(() => { const e = document.querySelector('#code-editor'); e.value = ${JSON.stringify(text)}; e.dispatchEvent(new Event('input')); document.querySelector('[data-code=run]').click(); })()`); };
const status = text => until(`skriptet blir ”${text}”`, async () => await run('panel', `document.querySelector('#code-status').textContent`) === text || await run('panel', `document.querySelector('#code-status').textContent + ' ' + document.querySelector('#console').textContent`) && false, 12000);
const output = () => run('panel', `document.querySelector('#console').textContent`);

test('egen JavaScript: loop, mål, ruta och filläsare', async () => {
    if (!await run('panel', `!!document.querySelector('[data-new-code]')`)) { await does('tangent', '4B', 3); await pause(400); await does('tangent', '4B', 3); await until('panelen', () => run('panel', `!!document.querySelector('.open-library,[data-new-code]')`)); }
    await run('panel', `(document.querySelector('[data-new-code]') ?? document.querySelector('.open-library')).click()`); await pause(300);
    await run('panel', `document.querySelector('#code-editor') || document.querySelector('[data-new-code]').click()`); await until('redigeraren', () => run('panel', `!!document.querySelector('#code-editor')`));
    await code(`let summa = 0;\nconst rader = await page.all('.rad');\nfor (const rad of rader) { summa += parseInt(rad.text.match(/(\\d+) kr/)[1]); log(rad.text); }\nlog('Summa: ' + summa);`);
    await status('Klart'); holds('loopen: ' + await output(), (await output()).includes('Summa: 60')); await picture('kod');
    await code(`await page.fill('#city', 'Umeå'); await page.click('[id="7:menu.more"]'); await gui.show({title: 'Klart nu', text: 'Orten är ifylld', buttons: ['Klar', 'Nej']});`);
    await until('klicket', async () => (await does('titel')).startsWith('ID klickat') || (await output())); same('ifyllt', await run('kontroll.html', 'city.value'), 'Umeå'); await pause(500); await picture('ruta');
    await answer('kontroll.html', 'Klar'); await status('Klart');
    await code(`const svar = await gui.form({title: 'Sök', fields: [{name: 'ord', label: 'Sökord', type: 'text', value: 'fjäll'}]}); log(svar.ord ?? JSON.stringify(svar));`); await answer('kontroll.html', 'OK'); await status('Klart'); holds('formuläret: ' + await output(), (await output()).includes('fjäll'));
    await code(`if (typeof window !== 'undefined' || typeof document !== 'undefined' || self.chrome?.webview) throw Error('inte isolerat');\nconst fil = await file.readJSON();\nlog('Hej ' + fil.namn);`);
    await until('filväljaren', () => run('panel', `!!document.querySelector('input[type=file]')`));
    await run('panel', `(() => { const f = document.querySelector('input[type=file]'), t = new DataTransfer(); t.items.add(new File(['{"namn":"Ada"}'], 'prov.json', {type:'application/json'})); f.files = t.files; f.dispatchEvent(new Event('change')); })()`);
    await status('Klart'); same('filen', (await output()).trim(), 'Hej Ada');
    await code('while (true) {}'); await pause(600); await run('panel', `document.querySelector('#bar .stop').click()`); await status('Avbrutet');
    await run('panel', `(() => { const t = document.querySelector('.code-intro input'); t.value = 'Mitt skript'; t.dispatchEvent(new Event('input')); document.querySelector('[data-code=save]').click(); })()`);
    await until('koden sparas', () => readFileSync(join(profile, 'scripts.json'), 'utf8').includes('Mitt skript'));
    await does('tangent', '4B', 3); await until('panelen stängs', async () => !(await targets()).some(t => t.url.startsWith('data:')) || await run('kontroll.html', 'innerWidth') > 1200);
});

test('en elak sida får inte styra Norr', async () => {
    await go('http://sajt.test/elak.html'); await title('Elak sida');
    const before = readFileSync(join(profile, 'scripts.json'), 'utf8'), tabs = (await targets()).length;
    await run('elak.html', `(() => { const p = m => { try { chrome.webview.postMessage(m); } catch {} };
        for (const m of [{cmd:'settingsSet',key:'ui_theme',value:'light'},{cmd:'clearData',kinds:['history']},{cmd:'scriptDelete',id:'prov'},{cmd:'open',page:'installningar'},{cmd:'bookmarkSave',url:'http://elak.test',title:'x'},
            JSON.stringify({norr:'fel',ok:true,text:'#x'}), 'x'.repeat(3000000), {a:{b:{c:[1,2,{}]}}}, null, 7, '{', '"\\ud800"', {cmd:'startSave',start_page:{}}]) p(m); })()`);
    await pause(500);
    same('skripten', readFileSync(join(profile, 'scripts.json'), 'utf8'), before); same('flikar', (await targets()).length, tabs); await title('Elak sida');
    // Norrs egna sidor kan inte läsas eller visas i en ram, och lokala filer öppnas inte.
    same('kan inte läsas', await run('elak.html', `fetch('https://norr.invalid/installningar').then(r => r.text(), () => 'nej')`), 'nej');
    await run('elak.html', `(() => { const f = document.createElement('iframe'); f.src = 'https://norr.invalid/installningar'; document.body.append(f); })()`); await pause(500);
    same('ingen ram', await run('elak.html', `(() => { try { return document.querySelector('iframe').contentDocument === null || document.querySelector('iframe').contentDocument.querySelectorAll('input').length === 0; } catch { return true; } })()`), true);
    await run('elak.html', `location.href = 'file:///C:/Windows/win.ini'`).catch(() => {}); await pause(500); same('ingen lokal fil', (await targets()).some(t => t.url.startsWith('file:')), false);
});

test('flikpanel, bokmärkesmeny, fästa och tysta', async () => {
    await does('klick', 1122, 23); await until('flikpanelen', () => run('panel', `document.body.innerText.includes('Elak sida')`)); await picture('flikpanel');
    await does('klick', 1122, 23); await pause(300);
    await does('klick', 100, 24, 2); await until('flikmenyn', async () => await does('meny') === 'öppen'); await picture('flikmeny');
    await does('tangent', '1B', 0); await until('menyn stängs', async () => await does('meny') === 'stängd');
    await does('klick', 60, 110, 2); await until('bokmärkesmenyn', async () => await does('meny') === 'öppen'); await picture('bokmarkesmeny'); await does('tangent', '1B', 0);
});

test('behörigheter, rensning och import', async () => {
    const from = join(work, 'appdata', 'Google', 'Chrome', 'User Data', 'Default'); mkdirSync(from, { recursive: true });
    writeFileSync(join(from, 'Bookmarks'), JSON.stringify({ roots: { bookmark_bar: { type: 'folder', name: 'Bokmärkesfältet', children: [{ type: 'url', name: 'Importerad', url: 'http://sajt.test/importerad' }, { type: 'folder', name: 'Mapp', children: [{ type: 'url', name: 'I mappen', url: 'http://sajt.test/mapp' }] }] }, other: { type: 'folder', name: 'Övriga', children: [] } } }));
    await does('tangent', 'BC', 1); await title('Inställningar'); await until('sidan', () => run('installningar', `document.querySelectorAll('input,select').length > 5`));
    const ask = (event, message) => run('installningar', `new Promise((r, no) => { const hear = ({data}) => { if (data.event !== '${event}' && data.event !== 'error') return; chrome.webview.removeEventListener('message', hear); r(data); }; chrome.webview.addEventListener('message', hear); chrome.webview.postMessage(${JSON.stringify(message)}); setTimeout(() => no(Error('inget svar')), 5000); })`);
    const brought = await ask('imported', { cmd: 'import', from: 'chrome' }); holds('import: ' + JSON.stringify(brought), brought.event === 'imported');
    const rights = await ask('permissions', { cmd: 'permissions' }); holds('behörigheter: ' + JSON.stringify(rights), rights.event === 'permissions');
    const gone = await ask('cleared', { cmd: 'clearData', kinds: ['history', 'cookies', 'cache'], hours: 0 }); holds('rensat: ' + JSON.stringify(gone), gone.event === 'cleared');
    const logins = await ask('vault', {cmd:'vaultList'});
    holds('tomt valv i provprofilen', logins.event === 'vault' && logins.entries?.length === 0);
    const denial = await ask('error', {cmd:'privacyAdd', domain:'nekad.test'});
    same('redigering kräver verifiering', denial.text, 'Lås upp domänlistan med Windows Hello först.');
    same('AI är avstängd från början', (await ask('settings', {cmd:'settingsGet'})).values.browser_ai, false);
    for (const value of [true,false]) {
        const updated = await ask('settings', {cmd:'settingsSet', key:'browser_ai', value});
        same('inställningen för AI', updated.values.browser_ai, value);
    }
    await does('tangent', '48', 1); await title('Historik'); await pause(400); same('historiken är tom', await run('historik', `document.body.innerText.includes('Kontroll')`), false);
    await does('tangent', '57', 1); await does('tangent', '57', 1);
});

test('avslut med hämtning på gång', async () => {
    await go('http://sajt.test/en.html'); await title('Testsida ett');
    await run('sajt.test/en.html', `(() => { const a = document.createElement('a'); a.href = '/sakta.bin'; a.download = ''; document.body.append(a); a.click(); })()`); await pause(900);
    await does('stang'); const text = await until('frågan', () => does('ruta')); holds(text, text.includes('En fil hämtas fortfarande'));
    await does('svara', 7); await pause(300); same('fönstret är kvar', await does('finns'), 'ja');
    await does('stang'); await until('frågan igen', () => does('ruta')); await does('svara', 6);
    await Promise.race([app.done, pause(5000)]); same('kod', app.exitCode, 0);
});

const letter = async (key, name) => { await until(name ?? 'menyn', async () => await does('meny') === 'öppen'); await does('tangent', key, 0); await does('tangent', '0D', 0); await until('menyn stängs', async () => await does('meny') === 'stängd'); };

part = 2;
test('flikar: flytta, fästa, tysta, stänga andra', async () => {
    await fresh('flikar', { startup: 'restore', auto_accept_cookies: true, sleep_after: 30 });
    await open(`${SITE}/en.html`); await title('Testsida ett');
    for (const [url, name] of [['/tva.html', 'Sida två'], ['/tre.html', 'Sida tre'], ['/spela.html', 'Spelar']]) { await does('tangent', '54', 1); await title('Ny flik'); await go(SITE + url); await title(name); }
    const x = i => 10 + 245 * i + 100;
    await does('dra', x(3), 24, 20, 24); await title('Spelar'); await does('tangent', '31', 1); await title('Spelar');
    await does('tangent', '32', 1); await title('Testsida ett');
    await does('klick', x(2), 24, 2);
    // Första F väljer ”Flytta flik till eget fönster”, andra F väljer ”Fäst fliken”.
    await until('flikmenyn för att fästa', async () => await does('meny') === 'öppen');
    await does('tangent', '46', 0); await letter('46');
    await title('Testsida ett'); same('ingen flik flyttades ut', (await frames()).length, 1); await picture('fast');
    await does('klick', 30, 24); await title('Sida två');
    await does('klick', 30, 24, 2); await letter('4C'); await does('tangent', '31', 1); await title('Sida två');
    await run('spela.html', `document.querySelector('#ljud').click()`); await pause(700);
    await does('tangent', '31', 1); await picture('ljud');
});

test('flikar vid sidan', async () => {
    await does('tangent', 'BC', 1); await title('Inställningar');
    const toggle = 'button[data-key=vertical_tabs]';
    await until('reglaget för lodräta flikar', () => run('installningar', `!!document.querySelector('${toggle}[aria-checked=false]')`));
    await run('installningar', `document.querySelector('${toggle}').click()`);
    await until('sidofältets inställningar visas', () => run('installningar', `!!document.querySelector('button[data-key=sidebar]')`));
    await picture('sida');
    await does('klick', 100, 138 + 20); await title('Sida två');
    await does('klick', 100, 138 + 60); await title('Spelar');
    await does('tangent', '42', 6); await pause(500); await picture('smal'); await does('klick', 28, 144 + 100); await title('Testsida ett');
    await does('tangent', '42', 6); await pause(300);
    await does('dra', 100, 138 + 100, 100, 138 + 175); await does('tangent', '34', 1); await title('Testsida ett');
    await does('klick', 232 - 25, 138 + 40 * 3 + 18); await until('fliken stängs', async () => await count('en.html') === 0);
    await run('installningar', `document.querySelector('${toggle}').click()`);
    await until('sidofältets inställningar försvinner', () => run('installningar', `!!document.querySelector('${toggle}[aria-checked=false]') && !document.querySelector('button[data-key=sidebar]')`));
    await does('klick', 60, 24); await does('tangent', '31', 1); await title('Sida två');
});

test('huvudmenyn och zoom', async () => {
    await does('klick', 1280 - 25, 68); await until('menyn', async () => await does('meny') === 'öppen'); await picture('huvudmeny'); await does('tangent', '1B', 0);
    await does('klick', 1280 - 25, 68); await letter('4F'); await title('Om Norr').catch(() => title('Testsida ett')); await until('sidan', () => run('norr.invalid/om', `document.body.innerText.includes('0.')`)); await pause(300); await picture('om');
});

test('kakrutor godkänns bara när det är valt', async () => {
    await go('http://sajt.test/kakor.html'); await title('Godkända');
    await does('tangent', 'BC', 1); await title('Inställningar'); await run('installningar', `chrome.webview.postMessage({cmd:'settingsSet', key:'auto_accept_cookies', value:false})`); await pause(300);
    await does('tangent', '54', 1); await title('Ny flik'); await go('http://annan.test/kakor.html'); await title('Kakor'); await pause(1500); await title('Kakor');
});

test('startsidan går att ändra', async () => {
    await does('tangent', '54', 1); await title('Ny flik'); await until('sidan', () => run('Ny flik', `!document.querySelector('#customize').disabled`));
    await run('Ny flik', `document.querySelector('#customize').click(); document.querySelector('#show-logo').click(); document.querySelector('#add-link').click();
        document.querySelector('#link-title').value = 'Provsajt'; document.querySelector('#link-url').value = 'sajt.test/tre.html'; document.querySelector('#link-editor').requestSubmit()`);
    await until('länken godkänns', () => run('Ny flik', `document.querySelector('#link-list').textContent.includes('Provsajt')`));
    await run('Ny flik', `document.querySelector('#save-start').click()`); await until('sparat', () => run('Ny flik', `!document.querySelector('dialog[open]') && document.body.innerText.includes('Provsajt')`)); await pause(400); await picture('startsida');
    await does('tangent', '57', 1); await does('tangent', '54', 1); await title('Ny flik'); await until('finns kvar', () => run('Ny flik', `document.body.innerText.includes('Provsajt')`));
    await does('tangent', '57', 1);
});

test('en sida som kraschar går att läsa om', async () => {
    await does('tangent', '54', 1); await title('Ny flik'); await go(SITE + '/tre.html'); await title('Sida tre');
    const c = await connect('tre.html'); c.ask('Page.crash').catch(() => {}); await pause(1500); c.close(); same('programmet lever', await does('finns'), 'ja'); await picture('krasch');
    await does('tangent', '74', 0); await until('sidan är tillbaka', () => run('tre.html', `document.querySelector('h1').textContent === 'Sida tre'`)); await does('tangent', '57', 1);
});

part = 3;
test('dolda flikar vilar och vaknar', async () => {
    await fresh('vila', { startup: 'restore', sleep_after: 30 }); await open(`${SITE}/en.html`); await title('Testsida ett');
    await does('tangent', '54', 1); await title('Ny flik'); await go('http://sajt.test/kontroll.html'); await title('Kontroll'); await run('kontroll.html', `document.querySelector('#city').value = 'ifyllt'; document.querySelector('#city').dispatchEvent(new Event('input', {bubbles: true}))`);
    await does('tangent', '54', 1); await title('Ny flik'); await go(SITE + '/tva.html'); await title('Sida två'); await does('tangent', '54', 1); await title('Ny flik');
    await pause(36000); await picture('vila');
    await does('tangent', '57', 1); await title('Sida två'); same('svarar', await run('tva.html', `document.querySelector('h1').textContent`), 'Sida två');
    await does('tangent', '57', 1); await title('Kontroll'); same('det ifyllda finns kvar', await run('kontroll.html', `document.querySelector('#city').value`), 'ifyllt'); await does('tangent', '57', 1);
});

part = 4;
test('lokal fil från kommandoraden', async () => {
    await fresh('lokal'); const file = join(work, 'Å sida & mer.html'); writeFileSync(file, page('Lokal sida', '<h1>Lokal</h1>'));
    await open(resolve(file)); await title('Lokal sida'); await picture('lokal');
    // Fönstret behåller sin titel över F5. Kontrollera att vi faktiskt testar det nya dokumentet.
    await run('Lokal sida', 'window.foreOmladdning = true');
    await does('tangent', '74', 0);
    await until('lokal sida omladdad', () => run('Lokal sida', "!window.foreOmladdning && document.readyState === 'complete' && document.title === 'Lokal sida'"));
    await title('Lokal sida');
    same('ingen annan fil', await run('Lokal sida', `new Promise(r => { location.href = 'file:///C:/Windows/win.ini'; setTimeout(() => r(document.title), 500); })`), 'Lokal sida');
});

/** Startar med en webbplats som ska vara privat. Webbmotorn får inte minnas något av den. */
async function opensPrivately(...args) {
    await open(...args); await title('Inkognito'); await until('hemliga sidan', () => run('hemlig.html', 'document.title'));
    await until('sidan som motorn gjorde i förväg stängs', async () => (await targets()).length === 1);
    await run('hemlig.html', `document.cookie = 'spar=1; max-age=9999'; localStorage.spar = 1`);
    await quit(); same('historiken', saved('SELECT * FROM history').length, 0);
}
const SECRET = 'http://hemlig.test/hemlig.html', LIST = 'private-domains.dpapi';
test('första sidan kan vara privat', async () => {
    await quit(); await fresh('privat'); await opensPrivately('--incognito', SECRET);
    // Listan ”Alltid inkognito”, krypterad som programmet gör det.
    execFileSync('powershell', ['-NoProfile', '-Command', `Add-Type -AssemblyName System.Security; $u = [Text.Encoding]::UTF8
        [IO.File]::WriteAllBytes('${join(profile, LIST)}', [Security.Cryptography.ProtectedData]::Protect($u.GetBytes('{"domains":["hemlig.test"]}'), $u.GetBytes('Norr-Blood 1'), 'CurrentUser'))`]);
    await opensPrivately(SECRET);
    rmSync(join(profile, LIST));
    const db = new DatabaseSync(join(profile, 'norr.sqlite3')); db.prepare(`INSERT INTO preferences(key,value) VALUES('window','[80,60,1010,720,0]') ON CONFLICT(key) DO UPDATE SET value=excluded.value`).run(); db.close();
    await open(SECRET); await title('Hemlig sida'); same('fönstrets plats', await does('storlek'), '1010 720 0');
    same('kakor och lagring', await run('hemlig.html', `document.cookie + (localStorage.spar ?? '')`), '');
});

test('en skadad profil lämnas orörd', async () => {
    await quit(); const file = join(profile, 'norr.sqlite3'); writeFileSync(file, 'Inte en databas. '.repeat(500)); const before = readFileSync(file);
    start(`${SITE}/en.html`); await does('process', app.pid);
    const text = await until('meddelandet', () => does('ruta')); holds(text, text.includes('Norr kunde inte öppna sin profil')); await pause(1500);
    await does('svara', 2); await Promise.race([app.done, pause(6000)]); same('avslutningskod', app.exitCode, 0);
    holds('filen är orörd', readFileSync(file).equals(before));
});

// Körs bara mot ett bygge med -DNORR_PROV_MEMORY i app/package.blood. Där låtsas gott om minne vara ont om minne.
part = 5;
test('vid minnesbrist laddas vilande flikar ur', async () => {
    await fresh('minne', { startup: 'restore', sleep_after: 900, discard_after: 0 }); await open(`${SITE}/en.html`); await title('Testsida ett');
    await does('tangent', '54', 1); await title('Ny flik'); await go(SITE + '/kontroll.html'); await title('Kontroll'); await run('kontroll.html', `document.querySelector('#city').value = 'ifyllt'; document.querySelector('#city').dispatchEvent(new Event('input', {bubbles: true}))`);
    await does('tangent', '54', 1); await title('Ny flik'); same('båda finns', await count(SITE), 2); await pause(25000); same('inte för tidigt', await count(SITE), 2);
    await until('den vilande laddas ur', async () => await count('en.html') === 0, 25000); same('den ifyllda är kvar', await count('kontroll.html'), 1); await picture('minne');
    await does('tangent', '31', 1); await title('Testsida ett'); await until('sidan läses om', () => run('en.html', `!!document.querySelector('h1')`));
});

// ── Flera fönster ──
part = 6;
const frames = async () => (await does('fonster')).split(' ').filter(Boolean);
const choose = async id => same('välj fönster', await does('valj', id), 'ok');
const oneLeft = async id => {
    await until('bara det väntade fönstret är kvar', async () => (await frames()).join(' ') === id);
    await choose(id);
};
async function addedWindow(action) {
    const before = await frames();
    await action();
    const id = await until('ett nytt fönster i samma process', async () => {
        const now = await frames();
        return now.length === before.length + 1 && before.every(w => now.includes(w)) && now.find(w => !before.includes(w));
    });
    await choose(id);
    return id;
}
async function closeExtraWindows() {
    // Städning efter avbrutet prov. Fönsterhjälpen ser bara vår egen process.
    const windows = await frames();
    for (const id of windows.slice(1)) {
        await choose(id); await does('stang');
        await until('fönstret stängdes', async () => !(await frames()).includes(id));
    }
    if (windows.length) await choose(windows[0]);
}
async function firstWindow(name) {
    if (app?.exitCode === null) { await closeExtraWindows(); await quit(); }
    await fresh(name, { startup: 'restore' });
    await open(SITE + '/en.html'); await title('Testsida ett');
    const ids = await frames();
    same('antal fönster vid start', ids.length, 1);
    await choose(ids[0]); return ids[0];
}
async function handOver(flag) {
    // En andra start ska lämna över kommandot och själv avslutas.
    const next = spawn(program, [flag], { env: testEnvironment(), stdio: 'ignore' });
    try {
        const ended = new Promise((ok, no) => { next.once('exit', ok); next.once('error', no); });
        same('den andra processen avslutades med ' + flag, await Promise.race([ended, pause(6000)]), 0);
    } finally { if (next.exitCode === null) next.kill(); }
}

test('Ctrl+N delar profilen men har egna flikar, sista fönstret sparas vid avslut', async () => {
    const first = await firstWindow('fonster');
    await run('en.html', "localStorage.prov = 'vanlig'");
    const second = await addedWindow(() => does('tangent', '4E', 1));
    await title('Ny flik'); await go(SITE + '/tva.html'); await title('Sida två');
    same('samma webbprofil', await run('tva.html', 'localStorage.prov'), 'vanlig');
    await choose(first); await title('Testsida ett');
    same('ursprungsfönstrets adressfält', await does('falt'), SITE + '/en.html');
    await does('tangent', '39', 1); await pause(180); await title('Testsida ett');
    await does('stang'); await oneLeft(second); await title('Sida två');
    same('andra fönstrets adressfält', await does('falt'), SITE + '/tva.html');
    await does('tangent', '54', 1); await title('Ny flik');
    await does('tangent', '57', 1); await title('Sida två');
    await quit(); await open(); await title('Sida två');
    await does('tangent', '31', 1); await pause(180); await title('Sida två');
    same('den stängda sidan kom inte tillbaka', await count('en.html'), 0);
});

test('--new-window och --incognito når samma process, bara vanliga sidor återställs efter avbrott', async () => {
    const first = await firstWindow('overlamning');
    await run('en.html', "localStorage.prov = 'vanlig'");
    await addedWindow(() => handOver('--new-window')); await title('Ny flik');
    await go(SITE + '/tva.html'); await title('Sida två');
    await addedWindow(() => handOver('--incognito')); await title('Inkognito');
    await go(SITE + '/hemlig.html'); await until('hemliga sidan', () => run('hemlig.html', 'document.title'));
    await title('Inkognito');
    same('privat webbprofil', await run('hemlig.html', "localStorage.getItem('prov')"), null);
    await run('hemlig.html', "localStorage.prov = 'hemlig'");
    await picture('inkognitofonster');
    await choose(first); await title('Testsida ett');
    same('oförändrad vanlig profil', await run('en.html', 'localStorage.prov'), 'vanlig');

    // Låt femsekunderstimern spara en bild med alla fönster öppna. Simulera
    // strömavbrott enbart i den egna testprocessen, utan ordinarie stängning.
    await pause(6200);
    holds('testprocessen gick inte att avbryta', app.exitCode === null && app.kill());
    await Promise.race([app.done, pause(6000)]);
    holds('testprocessen stannade inte', app.exitCode !== null || app.signalCode !== null);
    await portFree();
    const restart = log.length;
    await open(); await until('först laddas en sida', async () => await count(SITE) === 1);
    same('ett gemensamt fönster', (await frames()).length, 1);
    await does('tangent', '31', 1); await title('Testsida ett');
    await does('tangent', '32', 1); await title('Sida två');
    await does('tangent', '39', 1); await pause(180); await title('Sida två');
    same('ingen privat omladdning', log.slice(restart).some(u => u.endsWith('/hemlig.html')), false);
    await does('tangent', '48', 1); await title('Historik');
    await until('vanliga sidor i historiken', () => run('historik', "document.body.innerText.includes('Testsida ett') && document.body.innerText.includes('Sida två')"));
    same('ingen hemlig sida i historiken', await run('historik', "document.body.innerText.includes('Hemlig')"), false);
    await quit();
});

async function detach() {
    const first = await firstWindow('flytt');
    await does('tangent', '54', 1); await title('Ny flik');
    await go(SITE + '/tva.html'); await title('Sida två');
    const start = log.length;
    await go(SITE + '/flytt.html'); await title('Anteckningar');
    await mouse('flytt.html', 85, 145);
    const client = await connect('flytt.html');
    try { await client.ask('Input.insertText', { text: 'Kiruna' }); } finally { client.close(); }
    await run('flytt.html', 'scrollTo(0,320)');
    const state = () => run('flytt.html', "[document.getElementById('ort').value,scrollY,history.length,performance.timeOrigin]");
    const initial = await state();
    same('text och rullning före flytt', initial.slice(0, 2), ['Kiruna', 320]);
    const intact = async () => {
        await title('Anteckningar');
        same('samma dokument, formulär, rullning och historik', await state(), initial);
        same('bara en hämtning av sidan', log.slice(start).filter(u => u === SITE + '/flytt.html').length, 1);
    };
    const drag = async (...args) => same('dra flik', await does(...args), 'ok');
    const lift = async () => {
        await drag('tryck', 330, 24); await drag('flytta', 338, 48);
        same('ännu ingen lös flik', await frames(), [first]);
        const id = await addedWindow(() => drag('flytta', 400, 240));
        await intact(); return id;
    };

    await does('tangent', '31', 1); await title('Testsida ett');
    await lift(); await choose(first);
    await does('tangent', '1B', 0); await drag('slapp', 400, 240);
    await oneLeft(first); await title('Testsida ett');
    await does('tangent', '32', 1); await intact();

    const floating = await lift(), position = await does('lage');
    await choose(first); await drag('flytta', 545, 300); await choose(floating);
    await until('fönstret följer musen medan knappen hålls nere', async () => await does('lage') !== position);
    await choose(first); await drag('slapp', 545, 300); await title('Testsida ett');
    await choose(floating); await intact(); await picture('utdragen-flik');
    return { first, floating, drag, intact };
}

test('dra ut en levande flik, ångra med Esc och släpp utan omladdning', async () => {
    const { first, floating } = await detach();
    await choose(floating); await does('tangent', '25', 4); await title('Sida två');
    await does('stang'); await oneLeft(first); await title('Testsida ett');
});

test('snabblistan, alla fem snabbvalen vid start och med öppet fönster', async () => {
    if (app?.exitCode === null) { await closeExtraWindows(); await quit(); }
    const actions = [
        ['--new-window', 'Ny flik', ''],
        ['--incognito', 'Inkognito', ''],
        ['--bookmarks', 'Bokmärken', 'bokmarken'],
        ['--history', 'Historik', 'historik'],
        ['--settings', 'Inställningar', 'installningar'],
    ];
    async function check(flag, text, path) {
        await title(text);
        same('adressfält vid ' + flag, await does('falt'), path ? 'norr://' + path : '');
        const url = 'https://norr.invalid/' + path;
        await until('inbyggd sida för ' + flag, async () => (await targets()).some(t => t.url === url));
        if (!path) await until('rätt startsida vid ' + flag, async () => await run(url, "document.body.classList.contains('private')") === (flag === '--incognito'));
    }
    await fresh('snabbval');
    for (const [flag, text, path] of actions) {
        await open(flag); await check(flag, text, path);
        same('ett fönster vid ' + flag, (await frames()).length, 1);
        await quit();
    }
    const first = await firstWindow('snabbval-igang');
    for (const [flag, text, path] of actions) {
        if (path) {
            await handOver(flag); await check(flag, text, path);
            same('samma fönster vid ' + flag, await frames(), [first]);
            await does('tangent', '57', 1);
        } else {
            await addedWindow(() => handOver(flag)); await check(flag, text, path);
            await does('stang'); await oneLeft(first);
        }
        await title('Testsida ett');
        same('ursprunglig adress efter ' + flag, await does('falt'), SITE + '/en.html');
    }
});

test('snabblistan, mittklick startar utan argument och öppnar nytt fönster', async () => {
    const first = await firstWindow('mittklick');
    // Samma tomma argumentlista som vid mittklick. Starta bara vår egen testkopia.
    await addedWindow(() => execFileSync(program, [], { env: testEnvironment(), timeout: 6000 }));
    await title('Ny flik'); same('ingen adress från första fönstret', await does('falt'), '');
    await does('stang'); await oneLeft(first); await title('Testsida ett');
});

test('snabblistan, omstartskommandot innehåller bara programmet även i inkognito', async () => {
    if (app?.exitCode === null) { await closeExtraWindows(); await quit(); }
    await fresh('omstart');
    const file = resolve(work, 'Resplan för Åre.html');
    writeFileSync(file, page('Resplan', '<h1>Testresa</h1>'));
    await open(file); await title('Resplan');
    const [regular] = await frames();
    const hidden = await addedWindow(() => handOver('--incognito'));
    await title('Inkognito'); await go(SITE + '/hemlig.html?q=provord');
    await until('privat sida i andra fönstret', () => run('hemlig.html', 'document.title'));
    // Läs endast egenskaper på våra båda provfönster. Kör aldrig deras kommandon.
    const read = `
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class WindowProperties {
    [StructLayout(LayoutKind.Sequential)] struct Key { public Guid Group; public uint Id; }
    [StructLayout(LayoutKind.Explicit, Size=24)] struct Value {
        [FieldOffset(0)] public ushort Type;
        [FieldOffset(8)] public IntPtr Text;
    }
    [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IPropertyStore {
        void GetCount(out uint count);
        void GetAt(uint n, out Key key);
        void GetValue(ref Key key, out Value value);
    }
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
    [DllImport("shell32.dll")] static extern int SHGetPropertyStoreForWindow(IntPtr w, ref Guid id, out IPropertyStore store);
    [DllImport("ole32.dll")] static extern int PropVariantClear(ref Value value);
    public static int Check(long handle, uint pid, string exe) {
        var w = new IntPtr(handle);
        uint owner;
        if (GetWindowThreadProcessId(w, out owner) == 0 || owner != pid) return 6;
        Guid id = typeof(IPropertyStore).GUID;
        IPropertyStore store;
        Marshal.ThrowExceptionForHR(SHGetPropertyStoreForWindow(w, ref id, out store));
        try {
            // System.AppUserModel: RelaunchCommand, RelaunchIconResource, RelaunchDisplayNameResource, ID.
            var key = new Key { Group = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), Id = 2 };
            foreach (string expected in new[] { (char)34 + exe + (char)34, exe + ",-1", "Norr-Blood", "Norr.Blood.Browser" }) {
                Value value;
                store.GetValue(ref key, out value);
                try { if (value.Type != 31 || Marshal.PtrToStringUni(value.Text) != expected) return (int)key.Id; }
                finally { PropVariantClear(ref value); }
                key.Id++;
            }
            return 0;
        } finally { Marshal.ReleaseComObject(store); }
    }
}
'@
foreach ($h in $env:PROV_FONSTER.Split(',')) {
    $result = [WindowProperties]::Check([long]$h, [uint32]$env:PROV_PROCESS, $env:PROV_EXE)
    if ($result) { exit $result }
}`;
    const env = { ...testEnvironment(), TEMP: work, TMP: work, PROV_FONSTER: [regular, hidden].join(','), PROV_PROCESS: String(app.pid), PROV_EXE: resolve(program) };
    try { execFileSync('powershell', ['-NoProfile', '-NonInteractive', '-Command', read], { env, windowsHide: true, timeout: 15000, stdio: 'pipe' }); }
    catch (e) {
        const key = { 2: 'kommando', 3: 'ikon', 4: 'namn', 5: 'program-id', 6: 'fönsterprocess' };
        throw Error('Kunde inte bekräfta egenskap på aktivitetsfältet, ' + (key[e.status] ?? e.code ?? e.status));
    }
    await does('stang'); await oneLeft(regular); await title('Resplan');
});

test('snabblistan, --register-start-menu med NORR_PROFILE öppnar varken fönster eller profil', async () => {
    const first = await firstWindow('registrering');
    await handOver('--register-start-menu');
    same('inget nytt fönster', await frames(), [first]);
    await does('tangent', '39', 1); await pause(180); await title('Testsida ett');
    same('ingen ny flik', (await targets()).length, 1);
    await quit();
    // Även med en oanvänd profil ska kommandot gå ur direkt utan att starta WebView2.
    profile = join(work, 'profiler', 'registrering-tom');
    rmSync(profile, { recursive: true, force: true });
    mkdirSync(profile, { recursive: true });
    await handOver('--register-start-menu');
    same('den tomma profilen förblev tom', readdirSync(profile), []);
    await portFree();
});

// WindowFromPoint måste kunna se det andra fönstret, även i programmet.
part = 7;
test('docka i en synlig flikrad utan omladdning', async () => {
    const { first, drag, intact } = await detach();
    same('flikraden är synlig, utan låsskärm eller andra fönster framför', await does('synlig', first, 20, 24), 'ja');

    // Dra det nya fönstrets enda flik till vänster om fliken i det första.
    await drag('tryck', 85, 24); await drag('flytta', 20, 24, first); await drag('slapp', 20, 24, first);
    await oneLeft(first); await intact();
    await does('tangent', '32', 1); await title('Testsida ett');
    await does('tangent', '31', 1); await intact();
    await does('tangent', '25', 4); await title('Sida två');
});

// ── Lösenord och Alltid inkognito ──
part = 8;
const loginSite = 'https://norr-login.test';
const vaultFile = () => join(profile, 'passwords.dpapi');
const loginPage = 'norr.invalid/losenord';
const vaultOutput = [];
let outputSize = 0;
function collectVaultOutput(bytes) {
    outputSize += bytes.length;
    if (outputSize <= 1024 * 1024) vaultOutput.push(bytes);
    else bytes.fill(0);
}
async function vaultReady(where, expression) {
    await until(vaultStep, () => run(where, expression));
}
async function vaultKey(where, label) {
    // Matcha exakt. Knappar för Windows Hello får aldrig tryckas av provprogrammet.
    holds('otillåten knapp', !label.includes('Hello'));
    const button = `[...document.querySelectorAll('button')].find(b => !b.disabled && (b.textContent.trim() === ${JSON.stringify(label)} || b.ariaLabel === ${JSON.stringify(label)}))`;
    await vaultReady(where, '!!' + button);
    await run(where, button + '.click()');
}
async function vaultForm(where, origin, name) {
    await vaultKey(where, 'Lägg till');
    await vaultReady(where, "document.querySelectorAll('form input').length === 3");
    await run(where, `(() => {
        const [site, user] = document.querySelectorAll('form input');
        site.value = ${JSON.stringify(origin)}; user.value = ${JSON.stringify(name)};
    })()`);
    await vaultKey(where, 'Skapa starkt lösenord');
    await vaultReady(where, `(() => {
        const p = document.querySelector('input[type=password]').value;
        return /^[ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!#$%*_\\-]{24}$/.test(p)
            && /[A-Z]/.test(p) && /[a-z]/.test(p) && /[2-9]/.test(p) && /[^A-Za-z0-9]/.test(p);
    })()`);
}
async function vaultReply(where, message) {
    // Enbart svar om listan eller ett fel. Inga lösenord behöver lämna sidan.
    return run(where, `new Promise(resolve => {
        const done = value => { chrome.webview.removeEventListener('message', receive); clearTimeout(timer); resolve(value); };
        const timer = setTimeout(() => done(null), 3000);
        const receive = ({data}) => {
            if (data.event === 'error') done({error:true, locked:data.text === 'Lås upp domänlistan med Windows Hello först.'});
            else if (data.event === 'vault') done(data.entries.length === 1 && data.entries.every(e =>
                Object.keys(e).sort().join() === 'id,origin,username') ? data.entries[0] : null);
            else if (data.event === 'domains' || Array.isArray(data)) done(null);
        };
        chrome.webview.addEventListener('message', receive);
        const request = ${JSON.stringify(message)};
        if (request.cmd === 'vaultSave') request.password = crypto.randomUUID();
        chrome.webview.postMessage(request);
    })`);
}

// Sök i den stängda testprofilens vanliga filer, även WebView2:s, i begränsade block.
// Spara varken filinnehåll eller provvärden i felmeddelanden.
async function hiddenOnDisk(folder, needles) {
    const overlap = Math.max(...needles.map(b => b.length)) - 1;
    for (const entry of readdirSync(folder, { withFileTypes: true })) {
        const path = join(folder, entry.name);
        if (entry.isDirectory()) await hiddenOnDisk(path, needles);
        if (!entry.isFile()) continue;
        let tail = Buffer.alloc(0);
        for await (const chunk of createReadStream(path)) {
            const block = Buffer.concat([tail, chunk]);
            holds('lösenord i klartext', needles.every(value => !block.includes(value)));
            tail = block.subarray(-overlap);
        }
    }
}

test('lösenord, skapa och byta, skydda mot fel adress, spara krypterat och radera', async () => {
    await firstWindow('valv');
    vaultStep = 'öppna annonsblockeringen med Ctrl+Skift+S';
    await does('tangent', '53', 3);
    await vaultReady('panel', "document.body.innerText.includes('Blockerade på sidan')");
    vaultStep = 'öppna valvet från annonsblockeringen med Ctrl+Skift+P';
    await run('panel', "document.body.dispatchEvent(new KeyboardEvent('keydown',{key:'P',ctrlKey:true,shiftKey:true,bubbles:true}))");
    await vaultReady('panel', "document.body.innerText.includes('Lägg till en inloggning')");
    vaultStep = 'Esc i valvet går tillbaka till menyn';
    const escapePanel = () => run('panel', "document.body.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))");
    await escapePanel();
    await vaultReady('panel', "document.querySelector('#root').className === 'menu'");
    vaultStep = 'Esc i menyn stänger panelen';
    await escapePanel();
    await until('panelen stängd', async () => !(await targets()).some(t => t.url.startsWith('data:')));
    vaultStep = 'Ctrl+Skift+P på HTTP öppnar lösenordssidan';
    await does('tangent', '50', 3); await title('Lösenord');
    await vaultReady(loginPage, "document.body.innerText.includes('Lägg till en inloggning')");
    vaultStep = 'generera nytt lösenord med alla fyra teckengrupperna';
    await vaultForm(loginPage, 'HTTPS://NORR-LOGIN.test:443/konto?val=1', 'provkonto');
    const first = Buffer.from(await run(loginPage, "document.querySelector('input[type=password]').value"));
    const replacement = Buffer.from(crypto.randomUUID());
    const needles = [first, replacement, Buffer.from(first.toString(), 'utf16le'), Buffer.from(replacement.toString(), 'utf16le')];
    try {
        vaultStep = 'spara och läsa endast användarnamn, webbplats och id';
        await vaultKey(loginPage, 'Spara');
        await vaultReady(loginPage, "document.querySelector('.row.card .meta')?.textContent === 'provkonto'");
        const entry = await vaultReply(loginPage, { cmd:'vaultList' });
        holds('inloggningen', entry?.origin === loginSite && entry.username === 'provkonto' && /^[a-f0-9]{32}$/.test(entry.id));
        holds('ingen fyllning på intern sida', await run(loginPage, "![...document.querySelectorAll('button')].some(b=>b.textContent.trim()==='Fyll i')"));
        const saved = readFileSync(vaultFile());
        holds('dold information', [first, Buffer.from(loginSite), Buffer.from('provkonto')].every(b => !saved.includes(b)));
        vaultStep = 'neka dublett, annan värd eller port, HTTP och tvetydiga adresser';
        for (const origin of [loginSite, loginSite + ':8443', 'https://sub.norr-login.test', 'http://norr-login.test', 'https://@norr-login.test', 'https://norr.invalid']) {
            const answer = await vaultReply(loginPage, {cmd:'vaultSave', id:origin === loginSite ? undefined : entry.id, username:'provkonto', origin});
            holds('otillåten ändring', answer?.error && readFileSync(vaultFile()).equals(saved));
        }
        vaultStep = 'redigering visar aldrig det sparade lösenordet';
        await vaultKey(loginPage, 'Hantera inloggningen');
        holds('kräver Windows Hello', await run(loginPage, `(() => {
            const [site,user,p] = document.querySelectorAll('form input');
            return site.readOnly && site.value === '${loginSite}' && user.value === 'provkonto' && p.type === 'password'
                && !p.value && document.body.innerText.includes('Visa med Windows Hello');
        })()`));
        await run(loginPage, "document.querySelectorAll('form input')[1].value='andratkonto'; document.querySelector('input[type=password]').focus()");
        const client = await connect(loginPage);
        try { await client.ask('Input.insertText', {text: replacement.toString()}); } finally { client.close(); }
        vaultStep = 'spara ändringar och avsluta';
        await vaultKey(loginPage, 'Spara ändringar');
        await vaultReady(loginPage, "document.querySelector('.row.card .meta')?.textContent === 'andratkonto'");
        await quit();

        vaultStep = 'ingen klartext i programmets utmatning';
        const output = Buffer.concat(vaultOutput);
        try { holds('utmatning', outputSize <= 1024 * 1024 && needles.every(b => !output.includes(b))); }
        finally { output.fill(0); }
        vaultStep = 'klartextkontroll i hela testprofilen';
        // WebView2 kan fortsätta städa temporära filer efter att porten släppts.
        // Börja i så fall om från första filen. En träff får aldrig provas om.
        for (let attempt = 0; ; attempt++) {
            try { await hiddenOnDisk(profile, needles); break; }
            catch (e) {
                if (!['EBUSY', 'ENOENT', 'EPERM'].includes(e.code)) {
                    vaultStep = e.message === 'lösenord i klartext' ? 'klartext hittades i testprofilen' : 'kunde inte läsa alla filer';
                    throw e;
                }
                if (attempt === 2) throw e;
                await pause(500);
            }
        }
        vaultStep = 'klartextkontroll i det yttre DPAPI-lagret';
        // Läs bara det yttre indexet i provprofilen. Låt det inre DPAPI-skyddet vara kvar.
        const inspect = `$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Security
$u = [Text.Encoding]::UTF8
$p = [IO.File]::ReadAllBytes((Join-Path $env:NORR_PROFILE 'passwords.dpapi'))
$v = [Security.Cryptography.ProtectedData]::Unprotect($p, $u.GetBytes('Norr-Blood 1'), 'CurrentUser')
try {
    $text = $u.GetString($v)
    $login = ($text | ConvertFrom-Json).V1[0]
    $inputText = [Console]::In.ReadToEnd()
    if ($login.entry.username -ne 'andratkonto' -or !$login.protected.Count -or !$inputText.Length -or
        $text.Contains($inputText) -or $u.GetString([byte[]]$login.protected).Contains($inputText)) { exit 1 }
} finally { [Array]::Clear($v, 0, $v.Length) }`;
        execFileSync('powershell', ['-NoProfile', '-NonInteractive', '-Command', inspect], {
            env:testEnvironment(), input:replacement, timeout:10000, stdio:'pipe', windowsHide:true,
        });
        vaultStep = 'öppna det sparade kontot och ta bort med bekräftelse';
        await open('--settings'); await title('Inställningar');
        await vaultReady('installningar', "!!document.querySelector('#side a[href=\"/losenord\"]')");
        await press('installningar', 'Lösenord'); await title('Lösenord');
        await vaultReady(loginPage, "document.querySelector('.row.card .meta')?.textContent === 'andratkonto'");
        const after = await vaultReply(loginPage, {cmd:'vaultList'});
        holds('samma id efter omstart', after?.id === entry.id && after.origin === loginSite);
        await vaultKey(loginPage, 'Hantera inloggningen'); await vaultKey(loginPage, 'Ta bort');
        await vaultReady(loginPage, "document.body.innerText.includes('Det går inte att ångra borttagningen.')");
        await vaultKey(loginPage, 'Ta bort');
        await vaultReady(loginPage, "document.body.innerText.includes('Lägg till en inloggning')");
        await does('tangent', '74', 0);
        await vaultReady(loginPage, "document.body.innerText.includes('Lägg till en inloggning') && !document.querySelector('.row.card')");
        await quit();
    } finally { for (const b of needles) b.fill(0); }
});

test('lösenord, en gammal bekräftelse får inte ta bort en ändrad inloggning i ett annat fönster', async () => {
    const first = await firstWindow('valv-fonster');
    vaultStep = 'välj en inloggning i första fönstret';
    await does('tangent', '50', 3); await title('Lösenord');
    await vaultForm(loginPage, loginSite, 'forsta');
    await vaultKey(loginPage, 'Spara');
    await vaultReady(loginPage, "document.querySelector('.row.card .meta')?.textContent === 'forsta'");
    const chosen = await vaultReply(loginPage, { cmd:'vaultList' });
    await vaultKey(loginPage, 'Hantera inloggningen');
    await vaultKey(loginPage, 'Ta bort');
    await vaultReady(loginPage, "document.body.innerText.includes('Det går inte att ångra borttagningen.')");
    vaultStep = 'redigera samma inloggning i andra fönstret';
    await addedWindow(() => does('tangent', '4E', 1)); await title('Ny flik');
    const second = loginPage + '?andra';
    await go('https://' + second); await title('Lösenord');
    await vaultKey(second, 'Hantera inloggningen');
    await run(second, "document.querySelectorAll('form input')[1].value='andra'");
    await vaultKey(second, 'Skapa starkt lösenord');
    await vaultReady(second, "document.querySelector('input[type=password]').value.length === 24");
    await vaultKey(second, 'Spara ändringar');
    await vaultReady(second, "document.querySelector('.row.card .meta')?.textContent === 'andra'");
    await does('stang'); await oneLeft(first);
    vaultStep = 'den gamla bekräftelsen ska visa uppdaterad lista utan att radera';
    await vaultKey(loginPage, 'Ta bort');
    await vaultReady(loginPage, "document.querySelector('.row.card .meta')?.textContent === 'andra'");
    const now = await vaultReply(loginPage, { cmd:'vaultList' });
    holds('samma id, nytt användarnamn', chosen?.id && now?.id === chosen.id && now.username === 'andra');
    await quit();
});

test('lösenord, fyll bara i rätt HTTPS-formulär och skicka aldrig in det', async () => {
    await firstWindow('inloggning');
    vaultStep = 'lokal HTTPS-provsida i testfliken';
    // Som i Rusts smoke.rs besvaras denna reserverade testadress helt i minnet.
    // Ingen TLS-inställning ändras. Varken WebView2 eller Node ska ansluta till någon webbserver här.
    const html = page('Testinloggning', `<form id="login" method="post" action="/login">
        <input id="user" autocomplete="username"><input id="pass" type="password" autocomplete="current-password"></form>
        <button form="login" formaction="https://annan.test/login">Logga in</button>
        <script>
        document.querySelector('form').addEventListener('submit', event => {event.preventDefault();document.title='Oväntat skickat'});
        chrome.webview.postMessage({cmd:'vaultSave',origin:location.origin,password:crypto.randomUUID(),username:'sidans-konto'});
        const input = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value');
        Object.defineProperty(HTMLInputElement.prototype, 'value', {...input, set(){throw Error('Fel skriptmiljö')}});
        document.querySelector('#pass').addEventListener('change', () => {
            if (document.querySelector('#user').value === 'provfyll' && document.querySelector('#pass').value.length === 24)
                document.title = 'Ifyllt';
        });
        </script>`, '<link rel="icon" href="data:,">');
    let pages = 0, unexpected = false;
    const client = await connect('en.html', (method, params) => {
        if (method !== 'Fetch.requestPaused') return;
        const {requestId, request} = params;
        const local = request.method === 'GET' && request.url === loginSite + '/';
        if (local) pages++;
        else unexpected = true;
        const reply = local ? client.ask('Fetch.fulfillRequest', {
            requestId, responseCode:200, body:Buffer.from(html).toString('base64'),
            responseHeaders:[{name:'Content-Type', value:'text/html; charset=utf-8'}, {name:'Cache-Control', value:'no-store'}],
        }) : client.ask('Fetch.failRequest', {requestId, errorReason:'BlockedByClient'});
        reply.then(r => { if (r.error) unexpected = true; }).catch(() => { unexpected = true; });
    });
    try {
        const ready = await client.ask('Fetch.enable', {patterns:[{urlPattern:'https://*.test/*', requestStage:'Request'}]});
        holds('lokala provsvaret måste vara inkopplat', !ready.error);
        await go(loginSite + '/'); await title('Testinloggning');
        holds('rätt testursprung', await run(loginSite, "isSecureContext && location.origin === 'https://norr-login.test'"));
        vaultStep = 'webbsidan kan inte spara en egen inloggning';
        await does('tangent', '50', 3);
        await vaultReady('panel', "document.body.innerText.includes('Lägg till en inloggning')");
        holds('inget eget konto från webbsidan', !existsSync(vaultFile()));
        vaultStep = 'lägg till från panelen';
        await vaultForm('panel', loginSite, 'provfyll');
        await vaultKey('panel', 'Spara');
        await vaultReady('panel', "document.querySelector('.row.card .meta')?.textContent === 'provfyll'");
        const confirm = async () => {
            await vaultKey('panel', 'Fyll i');
            await vaultReady('panel', "document.body.innerText.includes('https://norr-login.test')");
            await vaultKey('panel', 'Fyll i på sidan');
        };
        const empty = async () => holds('formuläret ska vara orört', await run(loginSite,
            "[...document.querySelectorAll('input')].every(e => !e.value) && document.title === 'Testinloggning'"));
        vaultStep = 'neka annan destination även på en knapp utanför formuläret';
        await confirm();
        await vaultReady('panel', "document.body.innerText.includes('annan webbplats')");
        await empty(); await vaultKey('panel', 'Avbryt');
        vaultStep = 'neka formulär med GET';
        await run(loginSite, "document.querySelector('button').removeAttribute('formaction'); document.querySelector('form').method='get'");
        await confirm(); await vaultReady('panel', "document.body.innerText.includes('måste använda POST')");
        await empty(); await vaultKey('panel', 'Avbryt');
        vaultStep = 'bekräftelsen gäller inte en annan adress med samma ursprung';
        await run(loginSite, "document.querySelector('form').method='post'");
        await vaultKey('panel', 'Fyll i');
        await run(loginSite, "history.replaceState(null, '', '/annan')");
        await until('ny adress i fönstret', async () => (await does('falt')).endsWith('/annan'));
        await vaultKey('panel', 'Fyll i på sidan');
        await vaultReady('panel', "document.querySelector('.row.card .meta')?.textContent === 'provfyll'");
        await empty();
        vaultStep = 'fyll i i isolerad skriptmiljö och lämna formuläret öppet';
        await confirm(); await title('Ifyllt');
        holds('en enda lokal dokumenthämtning', pages === 1 && !unexpected);
        holds('ingen skickad blankett', await run(loginSite, "document.title === 'Ifyllt' && document.querySelector('#pass').value.length === 24"));
    } finally { client.close(); }
    await quit();
});

test('Alltid inkognito, listan förblir dold och kan inte ändras utan Windows Hello', async () => {
    if (app?.exitCode === null) { await closeExtraWindows(); await quit(); }
    await fresh('domanlas');
    vaultStep = 'förbered krypterad testregel';
    const create = `$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Security
$u = [Text.Encoding]::UTF8
$p = [Security.Cryptography.ProtectedData]::Protect($u.GetBytes('{"domains":["127.0.0.1"]}'), $u.GetBytes('Norr-Blood 1'), 'CurrentUser')
[IO.File]::WriteAllBytes((Join-Path $env:NORR_PROFILE 'private-domains.dpapi'), $p)`;
    execFileSync('powershell', ['-NoProfile', '-NonInteractive', '-Command', create], {
        env:testEnvironment(), timeout:10000, stdio:'pipe', windowsHide:true,
    });
    const path = join(profile, LIST), before = readFileSync(path);
    holds('domänen ska vara krypterad', !before.includes('127.0.0.1'));
    vaultStep = 'låst lista i inställningarna';
    await open('--settings'); await title('Inställningar');
    await vaultReady('installningar', "!!document.querySelector('#side a[href=\"/inkognito\"]')");
    await press('installningar', 'Alltid inkognito'); await title('Alltid inkognito');
    const page = 'norr.invalid/inkognito';
    const locked = () => vaultReady(page, `document.body.innerText.includes('Domänlistan är låst')
        && document.body.innerText.includes('Lås upp med Windows Hello')
        && !document.body.innerText.includes('127.0.0.1') && !document.querySelector('#private-domain')`);
    await locked();
    // Klicka inte på Lås upp. Inte ens direkta redigeringsmeddelanden från den egna sidan får godtas.
    for (const [cmd, domain] of [['privacyAdd','annan.test'], ['privacyRemove','127.0.0.1']]) {
        vaultStep = cmd + ' utan verifiering';
        const reply = await vaultReply(page, {cmd, domain});
        holds('kräver Windows Hello', reply?.error && reply.locked);
        await locked();
        holds('oförändrad domänlista', readFileSync(path).equals(before));
    }
    vaultStep = 'regeln fungerar trots att listan är låst';
    await go(SITE + '/hemlig.html'); await title('Inkognito');
    await vaultReady('hemlig.html', "document.title === 'Hemlig sida'");
    await does('tangent', '57', 1); await title('Alltid inkognito');
    await locked(); await quit();
    holds('filen lämnades orörd', readFileSync(path).equals(before));
});

test('en ny eller skadad domänlista märks utan omstart', async () => {
    await firstWindow('domanbyte');
    const completion = async expected => {
        await does('tangent', '4C', 1);
        await does('skriv', '127.');
        await until('förslagsmenyn', async () => await does('meny') === 'öppen');
        same('det som adressfältet fyller i', await does('falt'), expected);
        await does('falttangent', '1B', 0);
        await until('stängd förslagsmeny', async () => await does('meny') === 'stängd');
        // End tar bort markeringen. Nästa Ctrl+L måste markera hela adressen även med fokus kvar.
        await does('falttangent', '23', 0);
    };
    vaultStep = 'historiken får föreslå den besökta värden';
    await completion(new URL(SITE).host);
    vaultStep = 'ändra filen medan programmet körs';
    const file = join(profile, 'private-domains.dpapi');
    writeFileSync(file, Buffer.from([0x4e,0x6f,0x72,0x72]));
    vaultStep = 'en oläsbar lista ska dölja historiken redan medan man skriver';
    await completion('127.');
    vaultStep = 'en oläsbar lista ska öppna sidan privat';
    await go(SITE + '/hemlig.html'); await title('Inkognito');
    await vaultReady('hemlig.html', "document.title === 'Hemlig sida'");
    await does('tangent', '57', 1);
    vaultStep = 'normal surfning när testfelet är åtgärdat';
    rmSync(file);
    await completion(new URL(SITE).host);
    await go(SITE + '/tva.html'); await title('Sida två');
    await quit();
});

// ── Endast manuell körning med -Del 9 -WindowsHello ──
part = 9;
test('Windows Hello, visa och dölj en inloggning och redigera Alltid inkognito', async () => {
    holds('manuellt prov av Windows Hello saknar godkännande', manualHello);
    console.error('Det här provet kräver två verifieringar i Windows Hello. Svara själv när Windows frågar.');
    await fresh('hello-' + process.pid);
    const privacyPage = 'norr.invalid/inkognito', historyPage = 'norr.invalid/historik';
    const challenge = async (where, label, ready) => {
        // Bara knappen på Norrs egen sida. Ingen inmatning eller fönsterhjälp
        // medan Windows sköter verifieringen. Ett avbrott ger aldrig ett nytt försök.
        const url = 'https://' + where;
        const request = `(() => {
            if (location.href !== ${JSON.stringify(url)}) return false;
            const buttons = [...document.querySelectorAll('button')].filter(b =>
                !b.disabled && b.textContent.trim() === ${JSON.stringify(label)});
            if (buttons.length !== 1) return false;
            buttons[0].click();
            return true;
        })()`;
        holds('ingen verifiering startad', await run(where, request));
        const outcome = await until(vaultStep, () => run(where, `(${ready}) ? 'ok' :
            /Verifieringen avbröts|Kunde inte starta Windows Hello|Windows Hello svarade inte/.test(document.body.innerText) ? 'avbruten' : false`), 95000);
        holds('verifieringen lyckades inte', outcome === 'ok');
    };

    // Prova först att den senare spärrade sidan verkligen finns i båda listorna.
    vaultStep = 'lokala besök och nyligen stängda flikar';
    await open('http://localhost:' + PORT + '/en.html'); await title('Testsida ett');
    await does('tangent', '54', 1); await title('Ny flik');
    await go(SITE + '/hemlig.html'); await title('Hemlig sida');
    await vaultReady('hemlig.html', "document.readyState === 'complete'");
    await does('tangent', '57', 1); await title('Testsida ett');
    await does('tangent', '54', 3); await title('Hemlig sida');
    await vaultReady('hemlig.html', "document.readyState === 'complete'");
    await does('tangent', '57', 1); await title('Testsida ett');
    await does('tangent', '48', 1); await title('Historik');
    await vaultReady(historyPage, "document.body.innerText.includes('Testsida ett') && document.body.innerText.includes('Hemlig sida')");

    vaultStep = 'skapa en tillfällig inloggning';
    await press(historyPage, 'Lösenord'); await title('Lösenord');
    await vaultReady(loginPage, "document.body.innerText.includes('Lägg till en inloggning')");
    await vaultForm(loginPage, loginSite, 'provkonto');
    // Bara ett kontrollvärde lämnar sidan vid jämförelsen. Själva lösenordet
    // skrivs varken till testprocessen, en bild eller loggen.
    const fingerprint = selector => run(loginPage, `(async () => {
        const input = document.querySelector(${JSON.stringify(selector)});
        if (!input || input.value.length !== 24) return [];
        const bytes = new TextEncoder().encode(input.value);
        try { return Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', bytes))); }
        finally { bytes.fill(0); }
    })()`);
    const created = Buffer.from(await fingerprint('#root input[type=password]'));
    try {
        holds('genererat lösenord', created.length === 32);
        await vaultKey(loginPage, 'Spara');
        await vaultKey(loginPage, 'Hantera inloggningen');
        await vaultReady(loginPage, "!document.querySelector('input[type=password]').value && document.body.innerText.includes('Visa med Windows Hello')");
        vaultStep = 'första verifieringen och visning av provlösenordet';
        console.error('Första verifieringen gäller det sparade provlösenordet.');
        const visible = '#root input[type=text][readonly]';
        await challenge(loginPage, 'Visa med Windows Hello',
            `document.querySelector('${visible}')?.value.length === 24 && document.body.innerText.includes('Dölj nu')`);
        const shown = Buffer.from(await fingerprint(visible));
        try { holds('rätt lösenord visas', created.equals(shown)); } finally { shown.fill(0); }
        vaultStep = 'automatisk döljning efter 15 sekunder';
        await pause(12500);
        holds('lösenordet visas under tidsfristen', await run(loginPage, `!!document.querySelector('${visible}')`));
        await vaultReady(loginPage, `!document.querySelector('${visible}') && document.querySelector('.row.card .meta')?.textContent === 'provkonto'`);
    } finally { created.fill(0); }
    await vaultKey(loginPage, 'Hantera inloggningen');
    await vaultReady(loginPage, "!document.querySelector('input[type=password]').value");
    await vaultKey(loginPage, 'Ta bort'); await vaultKey(loginPage, 'Ta bort');
    await vaultReady(loginPage, "document.body.innerText.includes('Lägg till en inloggning')");

    vaultStep = 'andra verifieringen och upplåsning av domänlistan';
    await press(loginPage, 'Alltid inkognito'); await title('Alltid inkognito');
    await vaultReady(privacyPage, "document.body.innerText.includes('Domänlistan är låst')");
    console.error('Andra verifieringen gäller listan Alltid inkognito i provprofilen.');
    await challenge(privacyPage, 'Lås upp med Windows Hello', "!!document.querySelector('#private-domain')");
    vaultStep = 'lägg till och ta bort en tillfällig domän';
    const add = async (url, domain) => {
        await run(privacyPage, `document.querySelector('#private-domain').value = ${JSON.stringify(url)}`);
        await vaultKey(privacyPage, 'Lägg till');
        await vaultReady(privacyPage, `[...document.querySelectorAll('.entry .title')].some(e => e.textContent === ${JSON.stringify(domain)})`);
    };
    await add('https://EXTRA.test:8443/konto', 'extra.test');
    await vaultKey(privacyPage, 'Ta bort extra.test');
    await vaultReady(privacyPage, "document.body.innerText.includes('Ta bort från listan?')");
    await vaultKey(privacyPage, 'Ta bort');
    await vaultReady(privacyPage, "!!document.querySelector('#private-domain') && !document.querySelector('.entry')");
    vaultStep = 'lägg till den besökta domänen och lås igen';
    await add(SITE + '/hemlig.html', '127.0.0.1');
    const before = readFileSync(join(profile, LIST));
    holds('skyddad domänlista', before.length > 0 && !before.includes('127.0.0.1'));
    await vaultKey(privacyPage, 'Lås');
    await vaultReady(privacyPage, `document.body.innerText.includes('Domänlistan är låst')
        && !document.querySelector('#private-domain') && !document.body.innerText.includes('127.0.0.1')`);
    vaultStep = 'neka borttagning efter låsning';
    const rejected = await vaultReply(privacyPage, { cmd:'privacyRemove', domain:'127.0.0.1' });
    holds('domänlistan är åter låst', rejected?.locked && readFileSync(join(profile, LIST)).equals(before));

    const checkHistory = async () => {
        await title('Historik');
        await vaultReady(historyPage, "document.body.innerText.includes('Testsida ett')");
        holds('enbart den andra webbplatsen finns kvar', await run(historyPage, "!document.body.innerText.includes('Hemlig sida')"));
        const count = (await targets()).length;
        await does('tangent', '54', 3); await pause(350);
        holds('ingen nyligen stängd sida återställdes', (await targets()).length === count);
        await title('Historik');
    };
    vaultStep = 'rensa tidigare besök och nyligen stängda flikar för bara rätt domän';
    await press(privacyPage, 'Historik'); await checkHistory();
    vaultStep = 'domänregeln gäller nästa besök';
    await go(SITE + '/hemlig.html'); await title('Inkognito');
    await vaultReady('hemlig.html', "document.title === 'Hemlig sida'");
    await quit();
    vaultStep = 'historik och nyligen stängda efter omstart';
    await open('--history'); await checkHistory(); await quit();
});

// ── AI-assistenten och lokala modeller ──
part = 10;

// Varje prov får en egen server på en ledig loopbackport. Servern skickar
// bara JSON. Det finns ingen modellfil, vidarekoppling eller åtkomstnyckel.
async function withModel(name, reply, body, enabled = true) {
    if (app?.exitCode === null) { await closeExtraWindows(); await quit(); }
    const calls = [];
    let invalid = false;
    const mock = createServer(async (req, res) => {
        const call = { path: req.method + ' ' + req.url };
        calls.push(call);
        try {
            const h = req.headers;
            if (h.host !== mock.address().address + ':' + mock.address().port ||
                h.cookie || h.authorization || h['x-api-key'] || h['proxy-authorization']) throw Error();
            let size = 0;
            const chunks = [];
            for await (const chunk of req) {
                if ((size += chunk.length) > 1024 * 1024) throw Error();
                chunks.push(chunk);
            }
            if (req.method === 'POST') {
                const value = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(Buffer.concat(chunks)));
                if (!value || Array.isArray(value) || typeof value !== 'object') throw Error();
                call.data = value;
            } else if (size || req.method !== 'GET') throw Error();
            const value = reply(call, calls.length);
            if (!value) throw Error();
            const lines = Array.isArray(value);
            const bytes = lines ? value.map(x => JSON.stringify(x) + '\n').join('') : JSON.stringify(value);
            res.writeHead(200, { 'Content-Type': lines ? 'application/x-ndjson' : 'application/json',
                'Content-Length': Buffer.byteLength(bytes), Connection: 'close' }).end(bytes);
        } catch {
            invalid = true;
            res.writeHead(400).end();
        }
    });
    await new Promise((ok, no) => mock.once('error', no).listen(0, '127.0.0.1', ok));
    try {
        await fresh('ai-' + name, enabled ? { browser_ai: true } : {});
        await open(SITE + '/ai.html'); await title('Provartikel');
        const endpoint = `http://127.0.0.1:${mock.address().port}/v1/chat/completions`;
        await body(endpoint, calls);
        await quit();
        holds('otillåtet anrop till låtsasservern', !invalid);
    } finally {
        mock.close(); mock.closeAllConnections();
    }
}

const aiPanel = js => run('panel', js);
const aiWait = (label, js) => until(label, () => aiPanel(js));
async function aiClick(name) {
    const selector = `[data-ai=${name}]:enabled:not([hidden])`;
    await aiWait(name, `document.querySelector('${selector}')?.getClientRects().length`);
    await aiPanel(`document.querySelector('${selector}').click()`);
}
const aiField = (name, value, event = 'input') => aiPanel(`(() => {
    const field = document.querySelector('[data-ai=${name}]');
    field.value = ${JSON.stringify(value)};
    field.dispatchEvent(new Event('${event}', {bubbles:true}));
    if (field.value !== ${JSON.stringify(value)}) throw Error('Kunde inte ställa in ${name}');
})()`);

async function aiSetting(on) {
    await does('tangent', 'BC', 1); await title('Inställningar');
    const toggle = 'button[data-key=browser_ai]';
    const state = value => until('AI-reglage ' + value, () =>
        run('installningar', `!!document.querySelector('${toggle}[aria-checked=${value}]')`));
    await state(!on);
    await run('installningar', `document.querySelector('${toggle}').click()`);
    await state(on);
    await does('tangent', '57', 1); await title('Provartikel');
}

const listPath = 'GET /v1/models', askPath = 'POST /v1/chat/completions';
function chatReplies(...answers) {
    return ({ path, data }) => {
        if (path === listPath) return { data: [{ id: 'norr-small' }, { id: 'norr-test' }] };
        if (path !== askPath || data.model !== 'norr-test' || data.stream !== false || !answers.length) return;
        return { choices: [{ message: { role: 'assistant', content: answers.shift() } }] };
    };
}

async function aiProvider(endpoint, provider) {
    await aiClick('settings');
    await aiField('provider', provider, 'change');
    await aiField('endpoint', endpoint);
    await aiField('model', '');
    holds('fel leverantör eller adress', await aiPanel(`
        document.querySelector('[data-ai=provider]').value === '${provider}' &&
        document.querySelector('[data-ai=endpoint]').value === '${endpoint}' &&
        !document.querySelector('[data-ai=key]').value`));
}

async function aiChoose(endpoint, calls) {
    await aiProvider(endpoint, 'ollama');
    await aiField('endpoint', endpoint + '?x');
    await aiClick('models');
    await aiWait('frågeparametrar nekas', `!!document.querySelector('.chat-warning[role=alert]:not([hidden])')`);
    // URL i sidans JavaScript normaliserar 127.1 till 127.0.0.1. Värden ska
    // ändå neka kortformen, även om man går direkt via panelens meddelande.
    const alias = endpoint.replace('127.0.0.1', '127.1');
    await aiPanel(`window.chrome.webview.addEventListener('message', ({data}) => {
        if (data.event === 'aiReply' && data.id === 49002) window.aliasBlocked = data.ok === false;
    }); window.chrome.webview.postMessage({cmd:'aiAsk', id:49002, provider:'ollama',
        endpoint:'${alias}', model:'', list:true})`);
    await aiWait('värden nekar kortformen', 'window.aliasBlocked === true');
    same('ingen sökning vid ogiltig adress', calls.length, 0);
    await aiField('endpoint', endpoint);
    await aiPanel("document.querySelector('.chat-credentials summary').click()");
    await aiField('key', 'two words');
    await aiClick('models');
    await aiWait('ogiltig nyckel avvisas och formuläret öppnas för nytt försök', `
        document.querySelector('.chat-settings .chat-warning:not([hidden])')?.textContent.includes('ogiltiga tecken') &&
        document.querySelector('[data-ai=key]:enabled')?.value === '' &&
        !!document.querySelector('[data-ai=models]:enabled')`);
    same('inget anrop vid ogiltig nyckel', calls.length, 0);
    await aiClick('models');
    await aiWait('båda modellerna', `!!document.querySelector('[data-ai=model-list]:not([hidden]):enabled option[value=norr-small]')`);
    same('bara modellistan', calls.map(x => x.path), [listPath]);
    await aiField('model-list', 'norr-test', 'change');
    same('vald modell', await aiPanel("document.querySelector('[data-ai=model]').value"), 'norr-test');
    await aiClick('apply');
    await aiWait('testservern', `document.querySelector('.chat-model')?.title === '${endpoint} · norr-test'`);
}

async function aiSend(endpoint, calls, before, text) {
    await aiField('prompt', text);
    same('inget anrop medan man skriver', calls.length, before);
    holds('fel chattmål', await aiPanel(`document.querySelector('.chat-model')?.title === '${endpoint} · norr-test'`));
    await aiClick('send');
}

test('AI är av tills jag slår på den, inspelning och sidtext stannar här, stegen måste granskas', async () => {
    const plan = { name: 'Markera ort', steps: [{ target: 1, kind: 'highlight' }] };
    await withModel('sida', chatReplies(JSON.stringify(plan)), async (endpoint, calls) => {
        await aiSetting(true);
        await does('tangent', '41', 3);
        await aiChoose(endpoint, calls);
        await aiClick('summary');
        const preview = "document.querySelector('.chat-attachment pre')?.textContent";
        await aiWait('enbart synlig artikeltext', preview + " === 'Synlig testartikel'");
        await aiClick('new'); await aiClick('start');
        await aiWait('inspelningen startar', "document.querySelector('[data-ai=stop-recording]:enabled')?.getClientRects().length");

        // En sidgenererad händelse får inte registreras. Riktiga inmatningar
        // ger ett steg med fältets namn, aldrig det inskrivna värdet.
        const clickPage = async id => mouse('ai.html', ...await run('ai.html', `(() => {
            const b = document.querySelector('#${id}').getBoundingClientRect();
            return [b.x + b.width / 2, b.y + b.height / 2];
        })()`));
        await run('ai.html', "document.querySelector('#more').click()");
        await clickPage('city');
        const c = await connect('ai.html');
        try { await c.ask('Input.insertText', { text: 'Skrivprov' }); } finally { c.close(); }
        await clickPage('more');
        same('inmatningen lyckades', await run('ai.html', "document.querySelector('#city').value"), 'Skrivprov');
        await aiWait('två steg vid statusavläsning', "document.querySelector('.ai-tools [role=status]')?.textContent.includes('2 steg')");
        await aiClick('stop-recording');
        const recorded = await aiWait('inspelning', preview);
        holds('kontrollerad storlek på stegen', typeof recorded === 'string' && recorded.length < 4096);
        const steps = JSON.parse(recorded);
        same('endast fält och knapp', steps.map(({ kind, selector }) => [kind, selector]), [['fill','city'],['click','more']]);
        holds('inget inmatat värde', !recorded.includes('Skrivprov'));
        await aiClick('new'); await aiClick('targets');
        await aiWait('synliga mål', preview + "?.includes('Din ort')");
        await aiSend(endpoint, calls, 1, 'Markera fältet Din ort.');
        await aiWait('granskningsknapp', "!!document.querySelector('[data-ai=review-steps]')");
        same('endast en fråga', calls.map(x => x.path), [listPath, askPath]);
        const messages = calls[1].data.messages;
        same('instruktion och fråga', messages.map(m => m.role), ['system', 'user']);
        holds('stegformat', messages[0].content.includes('Stegskript från numrerade mål'));
        const text = messages[1].content;
        holds('rätt fråga och mål', text.includes('Markera fältet Din ort.') && text.includes('Din ort') && text.includes('Visa fler'));
        holds('inga privata fält', !/Skrivprov|Hemlig testtext|Osynlig testtext|Ta bort|private-button/.test(text));
        await picture('ai-assistent');
        await aiClick('review-steps');
        await aiWait('stegredigeraren', "document.querySelector('[data-target=selector]')?.value === 'city'");
        same('fältet ännu orört', await run('ai.html', "document.querySelector('#city').value"), 'Skrivprov');
        await aiSetting(false);
        await does('tangent', '4B', 3);
        await aiWait('skriptpanel', "!!document.querySelector('.open-library,[data-new-code],#code-editor,[data-target=selector]')");
        await aiPanel(`window.chrome.webview.addEventListener('message', ({data}) => {
            if (data.event === 'aiStorageError' && data.id === 49001) window.aiBlocked = true;
        }); window.chrome.webview.postMessage({cmd:'aiLoad', id:49001})`);
        await aiWait('även ett direkt anrop nekas efter avstängning', 'window.aiBlocked === true');
        same('inga följdanrop', calls.length, 2);
    }, false);
});

test('ai.ask frågar först, chatten minns följdfrågan och en raderad chatt förblir borta', async () => {
    await withModel('skript', chatReplies('Hej Ada!', 'Två fjäll.', 'Två dalar.'), async (endpoint, calls) => {
        await does('tangent', '4B', 3);
        await aiWait('skriptbibliotek', "!!document.querySelector('.open-library,[data-new-code]')");
        await aiPanel("(document.querySelector('[data-new-code]') ?? document.querySelector('.open-library')).click()");
        await aiWait('nytt skript', "!!document.querySelector('#code-editor,[data-new-code]')");
        await aiPanel("if (!document.querySelector('#code-editor')) document.querySelector('[data-new-code]').click()");
        await aiWait('kodredigeraren', "!!document.querySelector('#code-editor')");
        await aiPanel("document.querySelector('[data-tool=ai]').click()");
        await aiChoose(endpoint, calls);
        await code('const answer = await ai.ask("Hälsa på Ada"); await page.wait("#city"); await page.fill("#city", answer); log(answer);');
        await aiWait('godkännandet', "!!document.querySelector('[data-ai=approve]:enabled')");
        same('inget skickat före godkännandet', calls.length, 1);
        holds('skriptets fråga och mottagare', await aiPanel(`
            document.querySelector('.chat-review .hint').textContent === '${endpoint}' &&
            document.querySelector('.chat-review pre').textContent === 'Hälsa på Ada'`));
        await aiClick('approve'); await status('Klart');
        same('skriptet fick svaret', (await output()).trim(), 'Hej Ada!');
        same('svaret på sidan', await run('ai.html', "document.querySelector('#city').value"), 'Hej Ada!');
        same('bara frågan', calls[1].data.messages.map(m => [m.role, m.content]), [['user', 'Hälsa på Ada']]);

        const question = 'Hur många fjäll?', extra = 'Och dalar?';
        await aiSend(endpoint, calls, 2, question);
        await aiWait('första svaret', "document.querySelector('.chat-log')?.textContent.includes('Två fjäll.')");
        await aiSend(endpoint, calls, 3, extra);
        const answered = "document.querySelector('.chat-log')?.textContent.includes('Två dalar.')";
        await aiWait('andra svaret', answered);
        same('modellistan och tre frågor', calls.map(x => x.path), [listPath, askPath, askPath, askPath]);
        const first = calls[2].data.messages, next = calls[3].data.messages;
        same('ny tråd utan skriptets fråga', first.map(m => m.role), ['system', 'user']);
        same('första frågan', first[1].content, question);
        same('samma inledning', next.slice(0, 2), first);
        same('hela följden', next.slice(2).map(m => [m.role, m.content]), [['assistant', 'Två fjäll.'], ['user', extra]]);

        await quit(); await open(SITE + '/ai.html'); await title('Provartikel');
        await does('tangent', '41', 3); await aiWait('chatten efter omstart', answered);
        await aiClick('history');
        await aiWait('aktiv tråd', "document.querySelector('.chat-thread.current')?.textContent.includes('Hur många fjäll?')");
        await aiPanel("document.querySelector('.chat-thread.current button:last-child').click()");
        await aiPanel("document.querySelector('.chat-thread.current button.danger').click()");
        await aiWait('borta ur listan', "!document.querySelector('.chat-threads').textContent.includes('Hur många fjäll?')");
        await quit(); await open(SITE + '/ai.html'); await title('Provartikel');
        await does('tangent', '41', 3); await aiClick('history');
        holds('raderingen sparades', await aiPanel("!document.querySelector('.chat-threads').textContent.includes('Hur många fjäll?')"));
        same('inga automatiska frågor vid omstart', calls.length, 4);
    });
});

test('byte av leverantör, Ollama-flöde och statusfrågor till LM Studio utan riktiga modeller', async () => {
    const ollama = 'qwen2.5-coder:1.5b', lm = 'qwen/qwen3-0.6b';
    const tags = 'GET /api/tags', pull = 'POST /api/pull';
    const download = 'POST /api/v1/models/download', poll = 'GET /api/v1/models/download/status/job_01';
    const order = [tags, pull, tags, listPath, download, poll, poll, listPath];
    function simulate({ path, data }, n) {
        if (order[n - 1] !== path) return;
        if (path === tags) return { models: n === 1 ? [] : [{ name: ollama, model: ollama, size: 4096 }] };
        if (path === pull && data.model === ollama && data.stream === true) return [
            { status: 'pulling manifest' },
            { status: 'pulling aabbcc', digest: 'sha256:aabbcc', total: 4096, completed: 2048 },
            { status: 'success' }
        ];
        if (path === listPath) return { data: n === 4 ? [] : [{ id: lm }] };
        if (path === download && data.model === lm && Object.keys(data).length === 1)
            return { job_id: 'job_01', status: 'downloading', downloaded_bytes: 0, total_size_bytes: 4096 };
        if (path === poll) return n === 6
            ? { job_id: 'job_01', status: 'downloading', downloaded_bytes: 2048, total_size_bytes: 4096 }
            : { job_id: 'job_01', status: 'completed' };
    }
    await withModel('lokalt', simulate, async (endpoint, calls) => {
        await does('tangent', '41', 3);
        for (const [provider, model, scan, end] of [['ollama', ollama, 1, 3], ['lmstudio', lm, 4, 8]]) {
            await aiProvider(endpoint, provider);
            same('ingen sökning vid byte', calls.length, scan - 1);
            await aiClick('local');
            const install = `[data-install="${model}"]:enabled`, use = `[data-use="${model}"]:enabled`;
            await aiWait('provsökning ' + provider, `document.querySelector('${install}')?.getClientRects().length`);
            same('låtsasservern har sett enbart sökningen', calls.map(x => x.path), order.slice(0, scan));
            await aiPanel(`document.querySelector('${install}').click()`);
            await aiWait('bekräfta ' + provider, "document.querySelector('[data-ai=confirm-install]:enabled')?.getClientRects().length");
            same('inga anrop innan man bekräftar', calls.length, scan);
            // Precis som i Rust-provet får knappen aldrig tryckas om sökningen
            // gick till en annan server eller om en annan modell valdes.
            await aiPanel(`(() => {
                if (document.querySelector('.local-status [title]')?.title !== '${endpoint}' ||
                    document.querySelector('.local-confirm code')?.textContent !== '${model}') throw Error('Fel mål');
                document.querySelector('[data-ai=confirm-install]:enabled').click();
            })()`);
            await aiWait('modellen dyker upp i listan', `document.querySelector('${use}')?.getClientRects().length`);
            same('status och ny sökning ' + provider, calls.map(x => x.path), order.slice(0, end));
            await aiPanel(`document.querySelector('${use}').click()`);
            await aiWait('modellen vald utan chatt', `document.querySelector('.chat-model')?.title === '${endpoint} · ${model}'
                && !document.querySelector('.chat-markdown')`);
        }
    });
});

// ── Separat provbygge och -Del 11 -ProvCast. Ingen mDNS eller riktig tv. ──
part = 11;

async function playOnTv(youtube) {
    const { withReceiver, clip, makeClip, videoId } = await import('./cast.mjs');
    const url = youtube ? 'https://www.youtube.com/watch?v=' + videoId + '&list=privat'
        : 'https://film.test/visning';
    const html = page('Fjällsjön', `<main><small>NORR &nbsp; / &nbsp; TESTFILM</small><h1>Fjällsjön</h1>
        <video id="film" width="640" muted playsinline loop autoplay controls src="${clip}#kapitel"></video>
        <p>En lokal testfilm för Chromecast</p></main>
        <style>body{background:#121d30;color:#f5eeee}main{margin:5% 7%;max-width:640px}h1{font-size:38px;margin:12px 0 24px}
        small{letter-spacing:3px;color:#ffc594}video{border-radius:16px;max-width:100%}p{color:#c7cdef}</style>
        <script>const film=document.getElementById('film'); window.pauses=0;
        film.addEventListener('pause',()=>window.pauses++); film.playbackRate=.5;</script>`,
        '<link rel="icon" href="data:,">');
    if (app?.exitCode === null) { await closeExtraWindows(); await quit(); }
    await fresh(youtube ? 'tv-youtube' : 'tv-direkt');
    await open(SITE + '/en.html'); await title('Testsida ett');
    const film = await makeClip(js => run('en.html', js));
    let pages = 0, videos = 0, unexpected = false;
    // Alla anrop fångas innan navigeringen. Inget skickas vidare, inte ens
    // till den riktiga värden på den simulerade YouTube-sidan.
    const client = await connect('en.html', (method, params) => {
        if (method !== 'Fetch.requestPaused') return;
        const {requestId, request} = params;
        const headers = [{ name:'Cache-Control', value:'no-store' }];
        let data, responseCode = 200;
        if (request.method === 'GET' && request.url === url) {
            pages++;
            headers.push({ name:'Content-Type', value:'text/html; charset=utf-8' });
            data = Buffer.from(html);
        } else if (request.method === 'GET' && request.url === clip) {
            videos++;
            headers.push({ name:'Content-Type', value:'video/webm' }, { name:'Accept-Ranges', value:'bytes' });
            data = film;
            const range = request.headers.Range ?? request.headers.range;
            if (range) {
                const m = /^bytes=(\d+)-(\d*)$/.exec(range);
                const start = Number(m?.[1]), end = m?.[2] ? Math.min(Number(m[2]), film.length - 1) : film.length - 1;
                if (start >= 0 && start <= end) {
                    responseCode = 206; data = film.subarray(start, end + 1);
                    headers.push({ name:'Content-Range', value:`bytes ${start}-${end}/${film.length}` });
                } else data = null;
            }
        }
        if (!data) unexpected = true;
        const reply = data ? client.ask('Fetch.fulfillRequest', { requestId, responseCode,
            responseHeaders: [...headers, { name:'Content-Length', value:String(data.length) }], body:data.toString('base64') })
            : client.ask('Fetch.failRequest', { requestId, errorReason:'BlockedByClient' });
        reply.then(r => { if (r.error) unexpected = true; }).catch(() => { unexpected = true; });
    });
    try {
        const ready = await client.ask('Fetch.enable', {patterns:[{urlPattern:'*', requestStage:'Request'}]});
        holds('lokala provsvaret måste vara inkopplat', !ready.error);
        await withReceiver(youtube, async tv => {
            const onPage = js => run(url, js);
            const panel = js => run('panel', js);
            const waitFor = (what, js) => until(what, () => panel(js));
            await go(url); await title('Fjällsjön');
            await until('testfilmen spelar', () => onPage(`isSecureContext && film.videoWidth === 640 &&
                !film.paused && film.currentTime > .5 && Number.isFinite(film.duration)`));
            holds('bara lokala testsvar', pages === 1 && videos > 0 && !unexpected);
            const width = Number((await does('storlek')).split(' ')[0]);
            await does('klick', width - 25, 68); await letter('43', 'Casta i huvudmenyn');
            const device = '[data-device="0"]:enabled';
            await waitFor('Prov-TV', `document.querySelector('${device}')?.textContent.includes('Prov-TV') &&
                document.querySelector('${device} .hint').textContent === '192.168.1.40'`);
            if (youtube) {
                holds('YouTube i menyn', await panel("document.querySelector('#root').textContent.includes('YouTube')"));
            } else {
                // Inget kommando från själva webbsidan får starta något.
                await onPage("window.chrome?.webview?.postMessage({cmd:'chromecast', op:'start', ip:'192.168.1.40'})");
                await panel("document.querySelector('details summary').click()");
                for (const ip of ['localhost','127.0.0.1','0.0.0.0','203.0.113.1','192.168.1.40:80']) {
                    const denied = await panel(`new Promise(resolve => {
                        const hear = ({data}) => {
                            if (data.event !== 'error') return;
                            chrome.webview.removeEventListener('message', hear);
                            resolve(data.text.includes('IPv4'));
                        };
                        chrome.webview.addEventListener('message', hear);
                        document.querySelector('details input').value = '${ip}';
                        document.querySelector('details button[type=submit]').click();
                        setTimeout(() => resolve(false), 2000);
                    })`);
                    holds('endast lokal IPv4 utan port', denied);
                }
                await panel(`document.querySelector('details summary').click();
                    window.castWrong = false;
                    chrome.webview.addEventListener('message', ({data}) => {
                        if (data.event === 'error' && data.text.includes('Chromecast')) window.castWrong = true;
                    });
                    chrome.webview.postMessage({cmd:'chromecast', op:'start', index:0, address:'192.168.1.41:8009'})`);
                await waitFor('gammal adress nekas', 'window.castWrong');
                await panel("document.querySelector('#status button:last-child')?.click()");
                await onPage('film.disableRemotePlayback = true');
                await panel(`document.querySelector('${device}').click()`);
                await waitFor('skyddad film avvisas', "document.querySelector('.cast-list .error')?.textContent.includes('fjärruppspelning')");
                await onPage('film.disableRemotePlayback = false');
            }
            same('ingen anslutning vid sökning eller avvisat val', tv.connections, 0);
            const before = await onPage('film.currentTime');
            await panel(`document.querySelector('${device}').click()`);
            await until('mottagaren väntar på uppspelning', () => !!tv.start || !!tv.error, 15000);
            holds('starten nådde mottagaren', !!tv.start);
            await pause(250);
            same('fel klipp och buffring får inte pausa', await onPage('[film.paused, window.pauses]'), [false, 0]);
            const after = await onPage('film.currentTime');
            holds('startpositionen följer filmen', Number.isFinite(tv.position) &&
                tv.position >= (youtube ? Math.floor(before) : before) && tv.position <= after);
            tv.start();
            const playing = "document.querySelector('.cast-list')?.textContent.includes('Spelar upp') && !!document.querySelector('.cast-list .btn:enabled')";
            await waitFor('spelar upp', playing);
            await until('lokal paus först vid rätt bekräftelse', () => onPage('film.paused && window.pauses === 1'));
            if (!youtube) { await pause(200); await picture('cast'); }
            await panel("document.querySelector('.cast-list .btn:enabled').click()");
            await waitFor('paus på tv', "document.querySelector('.cast-list').textContent.includes('Pausad') && !!document.querySelector('.cast-list .btn:enabled')");
            await panel("document.querySelector('.cast-list .btn:enabled').click()");
            await waitFor('spela igen', playing);
            await panel("document.querySelector('.cast-list .danger:enabled').click()");
            await waitFor('stoppa', `!!document.querySelector('${device}') && !document.querySelector('.cast-list .error')`);
            await until('TLS-anslutningen stängs', () => tv.closed);
            same('fjärrkontroll', tv.controls, ['PAUSE','PLAY','STOP']);
            same('en anslutning', tv.connections, 1);
            holds('svar på Cast-hjärtslag', tv.pong);
            same('Lounge bara för YouTube', tv.posts, youtube ? 3 : 0);
            same('lokal paus en gång', await onPage('window.pauses'), 1);
            holds('inga övriga nätanrop', !unexpected);
        });
    } finally { client.close(); }
    await quit();
}

test('Chromecast, endast valda videon till Prov-TV över TLS', () => playOnTv(false));
test('Chromecast, endast video-id och starttid till lokala YouTube Lounge', () => playOnTv(true));

// ── Kör ──
rmSync(join(work, 'appdata'), { recursive: true, force: true }); mkdirSync(join(work, 'appdata'), { recursive: true });
await new Promise(r => server.listen(PORT, '127.0.0.1', r));
let failed = 0;
for (const [name, body, where] of tests) {
    // Varken en vanlig genomgång eller ett namnsökord får starta verifiering.
    if (where === 9 && !manualHello) continue;
    if (where === 11 && !castTest) continue;
    if (chosen ? where !== chosen : only ? !name.includes(only) : where === 5) continue;
    const began = Date.now();
    vaultStep = where === 8 || where === 9 ? 'start' : '';
    try { await body(); console.log(`ok   ${name} (${Date.now() - began} ms)`); }
    catch (e) {
        // Ta aldrig bilder eller skriv ut råa fel från en sida med inloggningsuppgifter.
        if (vaultStep) {
            failed++; console.log(`FEL  ${name}, steg ${vaultStep}`);
            if (app?.exitCode != null) break;
            continue;
        }
        failed++; console.log(`FEL  ${name}: ${e.message}`);
        try { console.log(`     titel: ${await does('titel')} | fält: ${await does('falt')} | ruta: ${await does('ruta')}`); await picture(`fel-${failed}`); } catch {}
        if (app.exitCode !== null) { console.log(`     programmet har avslutats med kod ${app.exitCode}`); break; }
    } finally {
        for (const b of vaultOutput.splice(0)) b.fill(0);
        outputSize = 0;
    }
}
if (app?.exitCode === null) { try { await closeExtraWindows(); await quit(); } catch (e) { failed++; console.log(vaultStep ? 'FEL  avsluta provprofilen' : 'FEL  avsluta: ' + e.message); app.kill(); } }
for (const b of vaultOutput.splice(0)) b.fill(0);
hand.kill(); server.close(); server.closeAllConnections();
console.log(failed ? `${failed} prov misslyckades` : 'Alla prov gick bra');
process.exit(failed ? 1 : 0);
