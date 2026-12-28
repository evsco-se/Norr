// Document-start filter. Only the host's YouTube allowlist reaches this code.
// Do not alter request parameters, stream URLs, playback status or media bytes.
() => {
    'use strict';
    const keys = ['adPlacements', 'adSlots', 'playerAds'];
    function filter(data) {
        let changed = false;
        function prune(player) {
            if (!player || typeof player !== 'object') return;
            for (const key of keys) {
                if (Object.hasOwn(player, key) && Reflect.deleteProperty(player, key)) changed = true;
            }
        }
        // Explicit player paths rather than a recursive walk over every video detail.
        for (const item of Array.isArray(data) ? data : [data]) {
            if (!item || typeof item !== 'object') continue;
            prune(item);
            prune(item.playerResponse);
            prune(item.endpoint?.watchEndpoint?.unserializedPrefetchData?.playerResponse);
        }
        return changed;
    }

    // YouTube can hand the initial response directly to a script in the page
    // head. By DOMContentLoaded that script may already have scheduled an ad.
    for (const name of ['ytInitialPlayerResponse', 'playerResponse']) {
        if (Object.hasOwn(window, name)) continue;
        let value;
        Object.defineProperty(window, name, {
            enumerable: true, configurable: true,
            get() { return value; },
            set(next) {
                value = next;
                try { filter(next); } catch { /* Leave unfamiliar values alone. */ }
            }
        });
    }

    // Subsequent navigations, prefetches, playlists and mid-rolls use the
    // same document. Never process unrelated responses or video segments.
    const streamPaths = new Set(['/youtubei/v1/player', '/youtubei/v1/get_watch']);
    const paths = new Set([
        ...streamPaths, '/youtubei/v1/navigation/resolve_url',
        '/youtubei/v1/next', '/watch', '/playlist', '/player'
    ]);
    const origins = new Set([location.origin, 'https://youtubei.googleapis.com', 'https://www.youtube.com']);
    function playerURL(value, accepted = paths) {
        // Response.url and XHR.responseURL are absolute, browser-serialized
        // URLs. Discard CDN requests without parsing long stream signatures.
        if (!value || !value.startsWith('https://')) return false;
        const path = value.indexOf('/', 8);
        if (path < 0 || !origins.has(value.slice(0, path))) return false;
        const query = value.indexOf('?', path);
        const end = query < 0 ? value.indexOf('#', path) : query;
        return accepted.has(value.slice(path, end < 0 ? undefined : end));
    }

    const parse = JSON.parse, stringify = JSON.stringify;
    function filterText(text) {
        if (typeof text !== 'string' || !/"(?:adPlacements|adSlots|playerAds)"\s*:/.test(text)) return text;
        // Some endpoints prefix JSON with an anti-XSSI line. Preserve it.
        const prefix = text.match(/^\)\]\}'(?:\r?\n)?/)?.[0] || '';
        try {
            const obj = parse(text.slice(prefix.length));
            if (filter(obj)) return prefix + stringify(obj);
        } catch { /* Non-JSON, truncated, or an unexpected payload. */ }
        return text;
    }

    function filterBytes(data) {
        try {
            const raw = new TextDecoder('utf-8', {fatal: true}).decode(data);
            const clean = filterText(raw);
            if (clean !== raw) {
                const bytes = new TextEncoder().encode(clean);
                return ArrayBuffer.isView(data) ? bytes : bytes.buffer;
            }
        } catch { /* Leave non-UTF-8 data alone. */ }
        return data;
    }

    // Filter at read time. This keeps the original Response and metadata
    // and avoids allocating a second copy of media.
    for (const method of ['json', 'text', 'arrayBuffer', 'bytes']) {
        const original = Response.prototype[method];
        if (typeof original !== 'function') continue;
        Response.prototype[method] = function (...args) {
            const result = original.apply(this, args);
            const binary = method === 'bytes' || method === 'arrayBuffer';
            if (binary && !this.headers.get('content-type')?.includes('json')) return result;
            if (!this.ok || !playerURL(this.url)) return result;
            if (method === 'text' && this.headers.get('content-type')?.startsWith('text/html')) return result;
            return result.then(data => {
                if (method === 'text') return filterText(data);
                if (binary) return filterBytes(data);
                filter(data);
                return data;
            });
        };
    }

    // Streaming watch responses are arrays of objects. Deliver the opening
    // '[' immediately for the player's clone probe, then each complete object
    // without waiting for the next one. Frame raw bytes so that a split UTF-8
    // character, escaped quote or brace inside a title cannot corrupt the JSON.
    function playerStream() {
        let depth = 0, quoted = false, escaped = false, passthrough = false;
        let parts = [], size = 0;
        function complete(last) {
            if (!size) return last;
            const object = new Uint8Array(size + last.length);
            let offset = 0;
            for (const part of parts) {
                object.set(part, offset);
                offset += part.length;
            }
            object.set(last, offset);
            parts = [];
            size = 0;
            return object;
        }
        function flush(out) {
            for (const part of parts) out.enqueue(part);
            parts = [];
            size = 0;
        }
        return new TransformStream({
            transform(chunk, out) {
                // Bound buffering even for malformed or unterminated responses.
                if (passthrough) return out.enqueue(chunk);
                if (size + chunk.length > 8 * 1024 * 1024 || parts.length >= 4096) {
                    passthrough = true;
                    flush(out);
                    return out.enqueue(chunk);
                }
                let start = 0;
                for (let i = 0; i < chunk.length; i++) {
                    const ch = chunk[i];
                    if (quoted) {
                        if (escaped) escaped = false;
                        else if (ch === 92) escaped = true; // backslash
                        else if (ch === 34) quoted = false;
                    } else if (ch === 123) { // {
                        if (depth++ === 0) {
                            if (start < i) out.enqueue(chunk.subarray(start, i));
                            start = i;
                        }
                    } else if (!depth) {
                        if (![91, 93, 44, 32, 9, 10, 13].includes(ch)) {
                            passthrough = true; // unexpected envelope
                            break;
                        }
                    } else if (ch === 34) {
                        quoted = true;
                    } else if (ch === 125 && --depth === 0) { // }
                        out.enqueue(filterBytes(complete(chunk.subarray(start, i + 1))));
                        start = i + 1;
                    }
                }
                if (start === chunk.length) return;
                const tail = chunk.subarray(start);
                if (!depth) out.enqueue(tail);
                else {
                    parts.push(tail);
                    size += tail.length;
                }
            },
            flush
        });
    }

    // Reading response.body alone must not lock it. The player checks for
    // getReader before cloning, and may fall back to response.text() instead.
    const body = Object.getOwnPropertyDescriptor(Response.prototype, 'body');
    if (body?.configurable && body.get && typeof TransformStream === 'function') {
        Object.defineProperty(Response.prototype, 'body', {
            ...body,
            get() {
                const stream = body.get.call(this);
                if (!stream || !this.ok || !playerURL(this.url, streamPaths)
                    || !this.headers.get('content-type')?.toLowerCase().includes('json')
                    || Object.hasOwn(stream, 'getReader') || !Object.isExtensible(stream)) return stream;
                const original = stream.getReader;
                Object.defineProperty(stream, 'getReader', {
                    configurable: true, writable: true,
                    value(...args) {
                        if (this !== stream || this.locked || args[0]?.mode !== undefined)
                            return original.apply(this, args);
                        return this.pipeThrough(playerStream()).getReader();
                    }
                });
                return stream;
            }
        });
    }

    // The legacy player reads both response and responseText, sometimes more
    // than once. Keep at most one converted payload per live XHR.
    const cache = new WeakMap();
    for (const name of ['response', 'responseText']) {
        const proto = XMLHttpRequest.prototype;
        const desc = Object.getOwnPropertyDescriptor(proto, name);
        if (!desc?.configurable || !desc.get) continue;
        Object.defineProperty(proto, name, {
            ...desc,
            get() {
                const value = desc.get.call(this);
                if (this.readyState !== 4 || this.status !== 200) return value;
                // In particular, leave binary XHR media segments untouched.
                if (typeof value !== 'string' && this.responseType !== 'json') return value;
                if (!playerURL(this.responseURL)) return value;
                if (typeof value !== 'string') {
                    if (this.responseType === 'json') filter(value);
                    return value;
                }
                const entry = cache.get(this);
                if (entry?.raw === value) return entry.filtered;
                const filtered = filterText(value);
                cache.set(this, {raw: value, filtered});
                return filtered;
            }
        });
    }
}
