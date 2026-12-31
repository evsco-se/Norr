// Hjälp för del 11. Endast låtsasmottagaren känner till dessa två servrar.
// Den skickar aldrig förfrågningar vidare och öppnar aldrig videoadressen.
import { execFileSync } from 'node:child_process';
import { createServer as http } from 'node:http';
import { createServer as tls } from 'node:tls';

class TestError extends Error {}
function check(value, what) { if (!value) throw new TestError(what); }

// Nytt självsignerat certifikat i minnet. Ingen fil, certifikatbutik, nyckel
// på kommandoraden eller global ändring av certifikatkontrollen.
function receiver(listener) {
    const script = `
        $ErrorActionPreference = 'Stop'
        $rsa = [Security.Cryptography.RSA]::Create(2048)
        try {
            $request = [Security.Cryptography.X509Certificates.CertificateRequest]::new(
                'CN=Prov-TV', $rsa, [Security.Cryptography.HashAlgorithmName]::SHA256,
                [Security.Cryptography.RSASignaturePadding]::Pkcs1)
            $now = [DateTimeOffset]::UtcNow
            $cert = $request.CreateSelfSigned($now.AddMinutes(-1),$now.AddMinutes(15))
            $out = [Console]::OpenStandardOutput()
            $public = [Text.Encoding]::ASCII.GetBytes($cert.ExportCertificatePem())
            $private = [Text.Encoding]::ASCII.GetBytes($rsa.ExportPkcs8PrivateKeyPem())
            $out.Write($public,0,$public.Length)
            $out.WriteByte(0)
            $out.Write($private,0,$private.Length)
        } finally {
            if ($private) { [Array]::Clear($private,0,$private.Length) }
            if ($cert) { $cert.Dispose() }
            $rsa.Dispose()
        }`;
    let pem;
    try {
        pem = execFileSync('pwsh', ['-NoLogo', '-NoProfile', '-NonInteractive', '-Command', script],
            { windowsHide: true, timeout: 15000, maxBuffer: 16384, stdio: ['ignore', 'pipe', 'ignore'],
                env: { ...process.env, POWERSHELL_TELEMETRY_OPTOUT:'1', POWERSHELL_UPDATECHECK:'Off' } });
        const split = pem.indexOf(0);
        check(split > 0, 'provnyckeln');
        return tls({ cert: pem.subarray(0, split), key: pem.subarray(split + 1), minVersion: 'TLSv1.2' }, listener);
    } catch { throw Error('Det tillfälliga provcertifikatet kunde inte skapas med pwsh.'); }
    finally { pem?.fill(0); }
}

const prefix = 'urn:x-cast:com.google.';
const connection = prefix + 'cast.tp.connection', heartbeat = prefix + 'cast.tp.heartbeat';
const platform = prefix + 'cast.receiver', media = prefix + 'cast.media', mdx = prefix + 'youtube.mdx';
const app = 'prov-transport', session = 'prov-session', target = 'receiver-0', sender = 'sender-0';
export const clip = 'https://film.test/fjall.webm?del=1', videoId = 'abcDEF_9-12';

// Protobuf enligt src/chromecast/transport.rs. Både version och nyttolasttyp
// måste finnas trots att båda är noll. Längden i början har nätverksbyteordning.
function frame(source, ns, body) {
    function field(tag, text) {
        const bytes = Buffer.from(text);
        const length = [tag];
        for (let n = bytes.length; ; n >>>= 7) {
            length.push(n < 128 ? n : (n & 127) | 128);
            if (n < 128) break;
        }
        return Buffer.concat([Buffer.from(length), bytes]);
    }
    const parts = [Buffer.from([0,0,0,0,8,0]), field(18, source), field(26, sender),
        field(34, ns), Buffer.from([40,0]), field(50, JSON.stringify(body))];
    const out = Buffer.concat(parts);
    out.writeUInt32BE(out.length - 4);
    return out;
}

function read(bytes) {
    let pos = 0;
    const fields = new Map(), utf8 = new TextDecoder('utf-8', { fatal: true });
    function number() {
        let n = 0;
        for (let shift = 0; shift <= 14; shift += 7) {
            check(pos < bytes.length, 'avkortat tal');
            const byte = bytes[pos++];
            n += (byte & 127) << shift;
            if (byte < 128) return n;
        }
        throw Error('för långt tal');
    }
    while (pos < bytes.length) {
        const tag = number();
        check(!fields.has(tag), 'dubbelt fält');
        if (tag === 8 || tag === 40) fields.set(tag, number());
        else {
            check([18,26,34,50].includes(tag), 'okänt fält');
            const size = number();
            check(size > 0 && pos + size <= bytes.length, 'fältets längd');
            fields.set(tag, utf8.decode(bytes.subarray(pos, pos + size)));
            pos += size;
        }
    }
    check(fields.size === 6 && fields.get(8) === 0 && fields.get(40) === 0 && fields.get(18) === sender,
        'fel avsändare eller version');
    const body = JSON.parse(fields.get(50));
    check(body && typeof body.type === 'string', 'meddelandetyp');
    return [fields.get(26), fields.get(34), body];
}

function conversation(socket, test) {
    let bytes = Buffer.alloc(0), launched = false, channel = false, player = false;
    let state = 'BUFFERING';
    const send = (to, ns, value) => socket.write(frame(to, ns, value));
    function status(requestId, playerState = state, contentId = test.youtube ? videoId : clip) {
        return { type: 'MEDIA_STATUS', requestId, status: [{
            playerState, mediaSessionId: 37, media: { contentId }
        }] };
    }
    function answer(to, ns, body) {
        const { type, requestId } = body;
        if (ns === heartbeat) {
            check(to === target && (type === 'PING' || type === 'PONG'), 'hjärtslag');
            if (type === 'PING') send(target, ns, { type: 'PONG' });
            else test.pong = true;
            return;
        }
        if (ns === connection) {
            check(type === 'CONNECT', 'anslutning');
            if (to === target) channel = true;
            else { check(to === app && launched, 'mottagarapp'); player = true; }
            return;
        }
        check(channel && Number.isSafeInteger(requestId) && requestId > 0, 'anropsnummer');
        if (ns === platform) {
            check(to === target, 'mottagare');
            if (type === 'GET_STATUS') {
                const ping = frame(target, heartbeat, { type: 'PING' });
                const empty = frame(target, ns, { type: 'RECEIVER_STATUS', requestId, status: { applications: [] } });
                // Delat längdfält och två ramar i följd över samma TLS-ström.
                socket.write(ping.subarray(0, 2));
                socket.write(Buffer.concat([ping.subarray(2), empty]));
                return;
            }
            check(type === 'LAUNCH' && body.appId === (test.youtube ? '233637DE' : 'CC1AD845'), 'app-id');
            launched = true;
            send(target, ns, { type: 'RECEIVER_STATUS', requestId,
                status: { applications: [{ appId: body.appId, transportId: app, sessionId: session }] } });
            return;
        }
        check(player && to === app, 'transport');
        if (ns === mdx) {
            check(test.youtube && type === 'getMdxSessionStatus', 'MDX');
            send(app, ns, { type: 'mdxSessionStatus', requestId, data: { screenId: 'screen=1' } });
            return;
        }
        check(ns === media && body.sessionId === session, 'mediesession');
        if (type === 'GET_STATUS' && test.youtube && test.posts !== 3) {
            test.previous = true;
            send(app, ns, status(requestId, 'PLAYING', 'oldDEF_9-12'));
            return;
        }
        if (type === 'GET_STATUS' && test.start) { send(app, ns, status(requestId)); return; }
        if ((!test.youtube && type === 'LOAD') || (test.youtube && type === 'GET_STATUS')) {
            check(!test.start, 'dubbel laddning');
            if (!test.youtube) {
                check(body.media?.contentId === clip && body.media.contentType === 'video/webm' &&
                    body.media.streamType === 'BUFFERED' && body.autoplay === true, 'videolänk, videoformat eller autostart');
                check(Object.keys(body.media).length === 3 && Object.keys(body).length === 6, 'extra uppgifter om videon');
                test.position = body.currentTime;
            }
            // Spelar fel klipp. Rätt klipp buffrar. Ingendera ska pausa lokalt.
            send(app, ns, status(requestId, 'PLAYING', 'annat-klipp'));
            send(app, ns, status(requestId));
            test.start = () => { state = 'PLAYING'; send(app, ns, status(requestId)); };
            return;
        }
        check(test.start && body.mediaSessionId === 37 && ['PAUSE','PLAY','STOP'].includes(type), 'fjärrkontroll');
        test.controls.push(type);
        state = { PAUSE:'PAUSED', PLAY:'PLAYING', STOP:'IDLE' }[type];
        send(app, ns, status(requestId));
    }
    socket.on('data', chunk => {
        try {
            check(bytes.length + chunk.length <= 131072, 'för mycket data');
            bytes = Buffer.concat([bytes, chunk]);
            while (bytes.length >= 4) {
                const length = bytes.readUInt32BE();
                check(length > 0 && length <= 65536, 'längd');
                if (bytes.length < length + 4) return;
                answer(...read(bytes.subarray(4, length + 4)));
                bytes = bytes.subarray(length + 4);
            }
        } catch (e) {
            test.error = e instanceof TestError ? 'Cast V2, fel vid ' + e.message : 'Ogiltig Cast V2-ram.';
            socket.destroy();
        }
    });
}

// Som Rust-provet, med en konstruerad parning. Kakor från svaret får inte
// följa med anropen. Varken hela videolänken eller spellistan får lämnas ut.
async function lounge(test, request, response) {
    try {
        const h = request.headers, path = request.url, token = h['x-youtube-loungeid-token'];
        check(test.youtube && test.previous && request.method === 'POST' &&
            h.host === '127.0.0.1:8010' && h.origin === 'https://www.youtube.com' &&
            !h.cookie && !h.authorization && !h['proxy-authorization'], 'Lounge-rubriker');
        const chunks = [];
        let size = 0;
        for await (const chunk of request) {
            check((size += chunk.length) <= 8192, 'för stort anrop');
            chunks.push(chunk);
        }
        const body = Buffer.concat(chunks).toString('utf8');
        const params = new URLSearchParams(body);
        const bind = '/api/lounge/bc/bind?CVER=1&VER=8&RID=';
        const part = s => s.length + '\n' + s;
        let reply;
        if (++test.posts === 1) {
            check(path === '/api/lounge/pairing/get_lounge_token_batch' && !token && body === 'screen_ids=screen%3D1', 'parning');
            reply = JSON.stringify({ screens: [{ screenId:'screen=1', loungeToken:'prov-tv' }] });
        } else if (test.posts === 2) {
            check(path === bind + '1' && token === 'prov-tv' && params.get('device') === 'REMOTE_CONTROL' &&
                params.get('pairing_type') === 'cast' && params.get('count') === '0' && params.get('id') &&
                params.get('app') === 'youtube-desktop' && params.get('name') === 'Norr' &&
                params.get('mdx-version') === '3' && params.size === 7, 'bindning');
            reply = part('[[0,["c","session+1","",8]]]') + part('[[1,["S","gs="]],[2,["name","Kök"]]]');
        } else {
            check(test.posts === 3 && path === bind + '2&SID=session%2B1&gsessionid=gs%3D' &&
                token === 'prov-tv' && params.size === 7 && params.get('count') === '1' &&
                params.get('req0__sc') === 'setPlaylist' && params.get('req0_currentIndex') === '0' &&
                params.get('req0_audioOnly') === 'false' && params.get('req0_videoId') === videoId &&
                params.get('req0_videoIds') === videoId && /^\d+$/.test(params.get('req0_currentTime')), 'videoval');
            test.position = Number(params.get('req0_currentTime'));
            reply = part('[0,-1,0]');
        }
        response.writeHead(200, { 'Content-Length': Buffer.byteLength(reply), 'Set-Cookie':'prov=test', Connection:'close' }).end(reply);
    } catch (e) {
        test.error = e instanceof TestError ? 'Lounge, fel vid ' + e.message : 'Fel i de lokala Lounge-anropen.';
        response.writeHead(400).end();
    }
}

export async function withReceiver(youtube, body) {
    const test = { youtube, controls: [], posts: 0, connections: 0 };
    const sockets = new Set();
    const tv = receiver(socket => {
        test.connections++;
        if (socket.servername) test.error = 'Oväntat servernamn i TLS-anropet.';
        socket.on('error', () => { if (!test.controls.includes('STOP')) test.error ??= 'TLS-anslutningen bröts.'; });
        socket.on('close', () => { test.closed = true; });
        conversation(socket, test);
    });
    tv.on('connection', socket => {
        sockets.add(socket);
        socket.on('close', () => sockets.delete(socket));
    });
    tv.on('tlsClientError', () => { test.error = 'TLS-handskakningen misslyckades.'; });
    const youtubeMock = http((q, s) => lounge(test, q, s));
    const listen = (server, port) => new Promise((ok, no) => server.once('error', no).listen(port, '127.0.0.1', ok));
    try {
        await listen(tv, 8009);
        await listen(youtubeMock, 8010);
        await body(test);
    } finally {
        for (const socket of sockets) socket.destroy();
        youtubeMock.closeAllConnections();
        await Promise.all([tv, youtubeMock].map(server => new Promise(done => server.close(done))));
        if (test.error) throw Error(test.error);
    }
}

// En liten stum WebM-film byggs i minnet. WebView2 kodar bildrutorna som
// VP8 via canvas. Tidslinjen gör att även startpositionen kan kontrolleras.
export async function makeClip(evaluate) {
    const pictures = await evaluate(`Array.from({length: 8}, (_, frame) => {
        const c = document.createElement('canvas'), g = c.getContext('2d', {alpha:false});
        c.width = 640; c.height = 360;
        const sky = g.createLinearGradient(0,0,0,360);
        sky.addColorStop(0,'#426994'); sky.addColorStop(.51,'#ffc399'); sky.addColorStop(1,'#203c62');
        g.fillStyle = sky; g.fillRect(0,0,640,360);
        g.fillStyle = '#fff4bd'; g.beginPath(); g.arc(287,118+frame,38,0,Math.PI*2); g.fill();
        for (const [color, points] of [['#866d88',[95,78,126,185,158,103,116,75,61]],
                                        ['#4f526e',[99,161,182,214,224,199,147,122,144]],
                                        ['#213853',[131,195,230,257,260,235,214,181,125]]]) {
            g.beginPath(); g.moveTo(0,265);
            points.forEach((y,i) => g.lineTo(i*80,y)); g.lineTo(640,265);
            g.fillStyle = color; g.fill();
        }
        g.fillStyle = '#ffc594';
        for (let i=0; i<20; ++i) g.fillRect(280+14*Math.sin(i+frame),269+i*5,10+i,1);
        return c.toDataURL('image/webp', .82);
    })`);
    const vp8 = pictures.map(data => {
        check(data.startsWith('data:image/webp;base64,') && data.length < 65536, 'bildformat');
        const webp = Buffer.from(data.split(',')[1], 'base64');
        check(webp.length >= 20 && webp.toString('ascii', 0, 4) === 'RIFF' &&
            webp.toString('ascii', 8, 12) === 'WEBP' && webp.readUInt32LE(4) === webp.length - 8, 'WebP');
        // WebView2 kan lägga en färgprofil och en utökad rubrik före VP8.
        // RIFF-delar med udda längd fylls ut till närmaste jämna bytegräns.
        for (let at = 12; at + 8 <= webp.length;) {
            const length = webp.readUInt32LE(at + 4), end = at + 8 + length;
            check(end <= webp.length, 'avkortad bildruta');
            if (webp.toString('ascii', at, at + 4) === 'VP8 ') {
                check(length >= 10 && webp.readUIntBE(at + 11, 3) === 0x9d012a, 'VP8-nyckelbild');
                return webp.subarray(at + 8, end);
            }
            at = end + length % 2;
        }
        throw Error('WebP-bilden saknar VP8');
    });
    function element(hex, ...data) {
        const content = Buffer.concat(data.map(item => Buffer.from(item)));
        check(content.length < 0x1fffff, 'filmstorlek');
        const length = Buffer.alloc(3);
        length.writeUIntBE(content.length | 0x200000, 0, 3);
        return Buffer.concat([Buffer.from(hex, 'hex'), length, content]);
    }
    const header = element('1a45dfa3', element('4282','webm'), element('4287',[2]), element('4285',[2]));
    const duration = Buffer.alloc(8);
    duration.writeDoubleBE(30000);
    const info = element('1549a966', element('2ad7b1',[15,66,64]), element('4489',duration),
        element('4d80','Norr'), element('5741','Norr'));
    const tracks = element('1654ae6b', element('ae', element('d7',[1]), element('73c5',[1]), element('83',[1]),
        element('86','V_VP8'), element('e0',element('b0',[2,128]),element('ba',[1,104]))));
    const frames = Array.from({length: 60}, (_, i) =>
        element('a3', [129,(i*500)>>8,(i*500)&255,128], vp8[i % vp8.length]));
    const cluster = element('1f43b675', element('e7',[0]), ...frames);
    return Buffer.concat([header, element('18538067', info, tracks, cluster)]);
}
