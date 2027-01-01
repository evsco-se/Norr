// Windows services for the Cast worker. Only Blood selects a receiver, checks
// its LAN address, speaks the Cast protocol and decides how long to search.
#define SECURITY_WIN32
#define SCHANNEL_USE_BLACKLISTS
#include "shim.h"
#include <winsock2.h>
#include <ws2tcpip.h>
#include <winternl.h>
#include <security.h>
#include <schannel.h>
#include <windns.h>
#include <atomic>
#include <deque>
#include <mutex>

namespace {
struct Signal {
    HANDLE value;
    explicit Signal(bool manual) : value(CreateEventW(nullptr, manual, FALSE, nullptr)) {}
    ~Signal() { if (value) CloseHandle(value); }
    Signal(const Signal &) = delete;
    Signal &operator=(const Signal &) = delete;
};

struct Notice {
    uintptr_t token;
    int status;
    std::wstring name;
    uint32_t ip{}, port{};
    std::string fields;
};

struct Channel {
    uint32_t id, frame, ip, port;
    HWND owner;
    Signal cancel{true}, wake{false};
    bool ready{}, awaiting{}; // UI only
    std::atomic<bool> paused{};
    std::unique_ptr<PrivateText> chunk;
    std::mutex lock;
    std::deque<std::unique_ptr<PrivateText>> writes;
    std::deque<Notice> notices;
    bool dnsFailed{};

    bool stopped() const { return WaitForSingleObject(cancel.value, 0) != WAIT_TIMEOUT; }
    bool wait() const {
        HANDLE signals[]{cancel.value, wake.value};
        return WaitForMultipleObjects(2, signals, FALSE, INFINITE) == WAIT_OBJECT_0 + 1;
    }
};
using Stream = std::shared_ptr<Channel>;
static std::map<uint32_t, Stream> streams; // accessed only on the UI thread
static SRWLOCK dispatch = SRWLOCK_INIT;
static bool stopping;

static void post(const Stream &s, int status, std::string text = {}, std::string more = {}, uint32_t ip = 0, uint32_t port = 0) {
    AcquireSRWLockShared(&dispatch);
    if (!stopping && !s->stopped()) {
        on_loop([s, status, ip, port, text = std::move(text), more = std::move(more)]() mutable {
            auto at = streams.find(s->id);
            if (at == streams.end() || at->second != s) return;
            if (frame_for(s->frame) != s->owner) {
                SetEvent(s->cancel.value);
                streams.erase(at);
                return;
            }
            if (status < 0) streams.erase(at);
            if (status == 1) s->ready = true;
            Event event{.kind = ON_CAST, .a = s->id, .b = status, .c = ip, .d = port, .frame = s->frame};
            if (status == 2) {
                s->awaiting = true;
                ask_web(event, std::move(s->chunk), {});
            } else ask(event, std::move(text), std::move(more));
        });
    }
    ReleaseSRWLockShared(&dispatch);
}

// DNS-SD. Windows owns the network protocol. Pass only bounded, valid UTF-8
// to Blood. No fallback address resolution through a public DNS server.
static constexpr wchar_t service[] = L"_googlecast._tcp.local.";
static constexpr size_t dnsLimit = 512;
static bool utf8(const wchar_t *src, std::string &out) {
    if (!src) return false;
    size_t units = wcsnlen(src, 256);
    if (units > 255) return false;
    if (!units) { out.clear(); return true; }
    char data[255];
    int n = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, src, (int)units, data, sizeof data, nullptr, nullptr);
    if (!n) return false;
    out.assign(data, n);
    return true;
}

static bool cast_properties(const DNS_SERVICE_INSTANCE &item, std::string &out) {
    if (item.dwPropertyCount > 128 || (item.dwPropertyCount && (!item.keys || !item.values))) return false;
    std::string field[3];
    for (DWORD i = 0; i < item.dwPropertyCount; ++i) {
        auto key = item.keys[i];
        if (!key || wcsnlen(key, 3) != 2) continue;
        int n = !_wcsicmp(key, L"fn") ? 0 : !_wcsicmp(key, L"md") ? 1 : !_wcsicmp(key, L"ca") ? 2 : -1;
        if (n >= 0 && item.values[i] && !utf8(item.values[i], field[n])) return false;
    }
    out = field[0] + '\0' + field[1] + '\0' + field[2];
    return true;
}

// The opaque query context is never dereferenced. A late DNS callback after
// cancellation or reuse of a Blood request number cannot reach a new search.
static std::map<uintptr_t, std::weak_ptr<Channel>> callbacks;
static uintptr_t last_token;

static uintptr_t subscribe(const Stream &s) {
    AcquireSRWLockExclusive(&dispatch);
    uintptr_t token = 0;
    if (!stopping && last_token != UINTPTR_MAX) {
        token = ++last_token;
        callbacks[token] = s;
    }
    ReleaseSRWLockExclusive(&dispatch);
    return token;
}

static void unsubscribe(uintptr_t token) {
    AcquireSRWLockExclusive(&dispatch);
    if (!stopping) callbacks.erase(token);
    ReleaseSRWLockExclusive(&dispatch);
}

static void notify(Notice item) {
    Stream s;
    AcquireSRWLockShared(&dispatch);
    if (!stopping) {
        auto i = callbacks.find(item.token);
        if (i != callbacks.end()) s = i->second.lock();
    }
    ReleaseSRWLockShared(&dispatch);
    if (!s || s->stopped()) return;
    std::lock_guard g(s->lock);
    if (s->dnsFailed) return;
    // Dropping a withdrawal would preserve an obsolete receiver address.
    if (item.status < 0 || s->notices.size() >= dnsLimit) s->dnsFailed = true;
    else s->notices.push_back(std::move(item));
    SetEvent(s->wake.value);
}

static void WINAPI browse_result(DWORD status, void *token, PDNS_RECORD records) {
    size_t count = 0;
    for (auto r = records; !status && r; r = r->pNext)
        if (++count > dnsLimit) status = ERROR_MORE_DATA;
    if (status) notify({(uintptr_t)token, -4});
    for (auto record = records; !status && record; record = record->pNext) {
        if (record->wType != DNS_TYPE_PTR || record->wDataLength < sizeof(record->Data.PTR)) continue;
        auto name = record->Data.PTR.pNameHost;
        if (!name || wcsnlen(name, 256) > 255) continue;
        std::wstring query(name);
        if (!query.ends_with(L'.')) query.push_back(L'.');
        constexpr size_t suffix = ARRAYSIZE(service) - 1;
        if (query.size() > 255 || query.size() <= suffix + 1 || query[query.size() - suffix - 1] != L'.' ||
            _wcsicmp(query.c_str() + query.size() - suffix, service)) continue;
        notify({(uintptr_t)token, record->dwTtl ? 0 : 4, std::move(query)});
    }
    if (records) DnsRecordListFree(records, DnsFreeRecordList);
}

static void WINAPI resolved(DWORD status, void *token, PDNS_SERVICE_INSTANCE item) {
    Notice n{(uintptr_t)token, 0};
    if (!status && item && item->ip4Address && cast_properties(*item, n.fields)) {
        n.status = 3;
        n.ip = ntohl(*item->ip4Address);
        n.port = item->wPort;
    }
    if (item) DnsServiceFreeInstance(item);
    notify(std::move(n));
}

struct Lookup {
    std::wstring name;
    DNS_SERVICE_RESOLVE_REQUEST request{};
    DNS_SERVICE_CANCEL cancel{};
};

static void search(const Stream &s) {
    uintptr_t token = subscribe(s);
    if (!token) return;
    DNS_SERVICE_BROWSE_REQUEST request{};
    request.Version = DNS_QUERY_REQUEST_VERSION1;
    request.QueryName = service;
    request.pBrowseCallback = browse_result;
    request.pQueryContext = (void *)token;
    DNS_SERVICE_CANCEL cancel{};
    DNS_STATUS started = DnsServiceBrowse(&request, &cancel);
    if (started != DNS_REQUEST_PENDING && started != ERROR_SUCCESS) {
        unsubscribe(token);
        return;
    }
    std::map<uintptr_t, Lookup> pending;
    std::vector<std::wstring> published;
    size_t budget = dnsLimit;
    while (!s->stopped()) {
        Notice n{};
        {
            std::lock_guard g(s->lock);
            if (s->dnsFailed) break;
            if (!s->notices.empty()) {
                n = std::move(s->notices.front());
                s->notices.pop_front();
            }
        }
        if (!n.token) { if (!s->wait()) break; continue; }
        if (n.token != token) {
            auto at = pending.find(n.token);
            if (at == pending.end()) continue;
            std::string name;
            if (n.status == 3 && utf8(at->second.name.c_str(), name)) {
                published.push_back(std::move(at->second.name));
                post(s, 3, std::move(name), std::move(n.fields), n.ip, n.port);
            }
            unsubscribe(n.token);
            pending.erase(at);
            continue;
        }
        if (!budget) break;
        --budget;
        auto old = std::find_if(pending.begin(), pending.end(), [&](const auto &p) {
            return !_wcsicmp(p.second.name.c_str(), n.name.c_str());
        });
        if (old != pending.end()) {
            if (n.status != 4) continue;
            unsubscribe(old->first);
            DnsServiceResolveCancel(&old->second.cancel);
            pending.erase(old);
        }
        // Revoke before refreshing. A failed or still outstanding lookup at
        // the search deadline must not leave the previous address selectable.
        auto prior = std::find_if(published.begin(), published.end(), [&](const auto &name) {
            return !_wcsicmp(name.c_str(), n.name.c_str());
        });
        if (n.status == 4 || prior != published.end()) {
            std::string name;
            if (utf8((prior == published.end() ? n.name : *prior).c_str(), name)) post(s, 4, std::move(name));
            if (prior != published.end()) published.erase(prior);
        }
        if (n.status != 4) {
            if (pending.size() >= 128) break;
            uintptr_t key = subscribe(s);
            if (!key) break;
            auto &q = pending[key];
            q.name = std::move(n.name);
            q.request = {DNS_QUERY_REQUEST_VERSION1, 0, q.name.data(), resolved, (void *)key};
            auto status = DnsServiceResolve(&q.request, &q.cancel);
            if (status != DNS_REQUEST_PENDING && status != ERROR_SUCCESS) {
                unsubscribe(key);
                pending.erase(key);
            }
        }
    }
    unsubscribe(token);
    DnsServiceBrowseCancel(&cancel);
    for (auto &[key, q] : pending) {
        unsubscribe(key);
        DnsServiceResolveCancel(&q.cancel);
    }
}

// One nonblocking socket and Schannel context per selected receiver. The
// worker alone owns them. Every wait can be interrupted without closing a
// socket or releasing an SSPI buffer underneath another thread.
struct Transport {
    Stream s;
    SOCKET fd = INVALID_SOCKET;
    Signal socket_event{true};
    CredHandle credentials;
    CtxtHandle context;
    SecPkgContext_StreamSizes sizes{};
    uint8_t input[65536], output[32768];
    ULONG used{};

    explicit Transport(Stream channel) : s(std::move(channel)) {
        SecInvalidateHandle(&credentials);
        SecInvalidateHandle(&context);
    }
    ~Transport() {
        if (SecIsValidHandle(&context)) DeleteSecurityContext(&context);
        if (SecIsValidHandle(&credentials)) FreeCredentialsHandle(&credentials);
        if (fd != INVALID_SOCKET) closesocket(fd);
        SecureZeroMemory(input, sizeof input);
        SecureZeroMemory(output, sizeof output);
    }

    bool wait(long events, ULONGLONG deadline, bool wake = false) {
        HANDLE signals[]{s->cancel.value, socket_event.value, s->wake.value};
        for (;;) {
            auto now = GetTickCount64();
            if (deadline && now >= deadline) return false;
            DWORD ms = deadline ? (DWORD)(deadline - now) : INFINITE;
            DWORD result = WaitForMultipleObjects(wake ? 3 : 2, signals, FALSE, ms);
            if (result == WAIT_OBJECT_0 + 2) return true;
            if (result != WAIT_OBJECT_0 + 1) return false;
            WSANETWORKEVENTS changes{};
            if (WSAEnumNetworkEvents(fd, socket_event.value, &changes)) return false;
            if ((events & FD_CONNECT) && changes.iErrorCode[FD_CONNECT_BIT]) return false;
            if (changes.lNetworkEvents & events) return true;
            if (changes.lNetworkEvents & FD_CLOSE) return false;
        }
    }

    bool open() {
        fd = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
        if (fd == INVALID_SOCKET || !socket_event.value ||
            WSAEventSelect(fd, socket_event.value, FD_READ | FD_WRITE | FD_CLOSE | FD_CONNECT)) return false;
        sockaddr_in address{};
        address.sin_family = AF_INET;
        address.sin_addr.s_addr = htonl(s->ip);
        address.sin_port = htons((u_short)s->port);
        return connect(fd, (const sockaddr *)&address, sizeof address) == 0 ||
               (WSAGetLastError() == WSAEWOULDBLOCK && wait(FD_CONNECT, GetTickCount64() + 4000));
    }

    bool write(const uint8_t *data, size_t count, ULONGLONG deadline) {
        while (count) {
            if (s->stopped() || GetTickCount64() >= deadline || count > INT_MAX) return false;
            int n = send(fd, (const char *)data, (int)count, 0);
            if (n > 0) { count -= n; data += n; }
            else if (!n || WSAGetLastError() != WSAEWOULDBLOCK || !wait(FD_WRITE, deadline)) return false;
        }
        return true;
    }

    // 1 = received bytes, 0 = wakeup, -1 = closed/error.
    int read(ULONGLONG deadline) {
        if (used == sizeof input) return -1;
        int n = recv(fd, (char *)input + used, sizeof input - used, 0);
        if (n > 0) { used += n; return 1; }
        if (!n || WSAGetLastError() != WSAEWOULDBLOCK || !wait(FD_READ, deadline, !deadline)) return -1;
        return 0;
    }

    bool consume(ULONG extra) {
        if (extra > used) return false;
        if (extra) memmove(input, input + used - extra, extra);
        SecureZeroMemory(input + extra, used - extra);
        used = extra;
        return true;
    }

    bool handshake(bool first = true) {
        const auto deadline = GetTickCount64() + 5000;
        if (first) {
            // Cast devices present self-signed certificates. No SNI, no user
            // credentials, no certificate URL retrieval. Web requests, including
            // YouTube, use a separate WinHTTP session with normal validation.
            SCH_CREDENTIALS config{};
            config.dwVersion = SCH_CREDENTIALS_VERSION;
            config.dwFlags = SCH_CRED_MANUAL_CRED_VALIDATION | SCH_CRED_NO_DEFAULT_CREDS |
                             SCH_CRED_CACHE_ONLY_URL_RETRIEVAL | SCH_USE_STRONG_CRYPTO;
            if (AcquireCredentialsHandleW(nullptr, const_cast<wchar_t *>(UNISP_NAME_W), SECPKG_CRED_OUTBOUND,
                    nullptr, &config, nullptr, nullptr, &credentials, nullptr) != SEC_E_OK) return false;
        }
        bool need = !first && !used;
        for (;;) {
            if (s->stopped() || GetTickCount64() >= deadline) return false;
            if (need) {
                int n = read(deadline);
                if (n < 0) return false;
                if (!n) continue;
            }
            SecBuffer in[2]{{used, SECBUFFER_TOKEN, input}, {}}, out{0, SECBUFFER_TOKEN, nullptr};
            SecBufferDesc src{SECBUFFER_VERSION, 2, in}, dst{SECBUFFER_VERSION, 1, &out};
            ULONG flags = ISC_REQ_SEQUENCE_DETECT | ISC_REQ_REPLAY_DETECT | ISC_REQ_CONFIDENTIALITY |
                          ISC_REQ_ALLOCATE_MEMORY | ISC_REQ_STREAM | ISC_REQ_MANUAL_CRED_VALIDATION |
                          ISC_REQ_USE_SUPPLIED_CREDS;
            ULONG actual{};
            SECURITY_STATUS result = InitializeSecurityContextW(&credentials, first ? nullptr : &context, nullptr,
                flags, 0, SECURITY_NATIVE_DREP, first ? nullptr : &src, 0, &context, &dst, &actual, nullptr);
            bool ok = !out.cbBuffer || (out.pvBuffer && write((uint8_t *)out.pvBuffer, out.cbBuffer, deadline));
            if (out.pvBuffer) FreeContextBuffer(out.pvBuffer);
            if (!ok) return false;
            first = false;
            if (result == SEC_E_INCOMPLETE_MESSAGE) { need = true; continue; }
            if (result != SEC_I_CONTINUE_NEEDED && result != SEC_E_OK) return false;
            if (!consume(in[1].BufferType == SECBUFFER_EXTRA ? in[1].cbBuffer : 0)) return false;
            if (result == SEC_E_OK)
                return (actual & ISC_RET_CONFIDENTIALITY) &&
                       QueryContextAttributesW(&context, SECPKG_ATTR_STREAM_SIZES, &sizes) == SEC_E_OK &&
                       sizes.cbMaximumMessage && sizes.cbHeader <= 8192 && sizes.cbTrailer <= 8192;
            need = !used;
        }
    }

    bool encrypted(const std::vector<uint8_t> &data) {
        const auto deadline = GetTickCount64() + 3000;
        size_t offset = 0;
        while (offset < data.size()) {
            ULONG n = std::min<ULONG>({(ULONG)data.size() - (ULONG)offset, sizes.cbMaximumMessage, 16384});
            uint8_t *payload = output + sizes.cbHeader;
            memcpy(payload, data.data() + offset, n);
            SecBuffer buffers[4]{{sizes.cbHeader, SECBUFFER_STREAM_HEADER, output}, {n, SECBUFFER_DATA, payload},
                                 {sizes.cbTrailer, SECBUFFER_STREAM_TRAILER, payload + n}, {}};
            SecBufferDesc msg{SECBUFFER_VERSION, 4, buffers};
            if (EncryptMessage(&context, 0, &msg, 0) != SEC_E_OK) return false;
            size_t bytes = 0;
            for (auto &b : buffers) {
                if (!b.cbBuffer) continue;
                if (b.cbBuffer > sizeof output - bytes || b.pvBuffer != output + bytes) return false;
                bytes += b.cbBuffer;
            }
            if (!bytes || !write(output, bytes, deadline)) return false;
            offset += n;
        }
        return true;
    }

    void transfer() {
        bool need = !used;
        while (!s->stopped()) {
            std::unique_ptr<PrivateText> sending;
            {
                std::lock_guard g(s->lock);
                if (!s->writes.empty()) {
                    sending = std::move(s->writes.front());
                    s->writes.pop_front();
                }
            }
            if (sending) { if (!encrypted(sending->bytes)) return; continue; }
            if (s->paused) { if (!s->wait()) return; continue; }
            if (need) {
                int n = read(0);
                if (n < 0) return;
                if (!n) continue;
            }
            SecBuffer buffers[4]{{used, SECBUFFER_DATA, input}, {}, {}, {}};
            SecBufferDesc msg{SECBUFFER_VERSION, 4, buffers};
            SECURITY_STATUS result = DecryptMessage(&context, &msg, 0, nullptr);
            if (result == SEC_E_INCOMPLETE_MESSAGE) { need = true; continue; }
            if (result != SEC_E_OK && result != SEC_I_RENEGOTIATE) return;
            ULONG extra = 0;
            for (auto &b : buffers) {
                if (b.BufferType == SECBUFFER_EXTRA) extra = b.cbBuffer;
                if (b.BufferType != SECBUFFER_DATA || !b.cbBuffer) continue;
                auto *data = (uint8_t *)b.pvBuffer;
                if (s->chunk || b.cbBuffer > 16384 || b.cbBuffer > used || data < input ||
                    data > input + (used - b.cbBuffer)) return;
                s->chunk = std::make_unique<PrivateText>(nullptr, 0);
                s->chunk->bytes.assign(data, data + b.cbBuffer);
            }
            if ((extra == used && result == SEC_E_OK) || !consume(extra)) return;
            if (result == SEC_I_RENEGOTIATE && !handshake(false)) return;
            need = !used;
            if (s->chunk) {
                s->paused = true;
                post(s, 2);
            }
        }
    }
};

static int connect_receiver(const Stream &s) {
    Transport tls(s);
    if (!tls.open()) return -1;
    if (!tls.handshake()) return -2;
    post(s, 1);
    tls.transfer();
    return -3;
}

static DWORD WINAPI run_cast(void *context) {
    std::unique_ptr<Stream> holder(static_cast<Stream *>(context));
    const auto &s = *holder;
    int status = s->port ? -1 : -4;
    WSADATA data{};
    if (!s->stopped() && !WSAStartup(MAKEWORD(2, 2), &data)) {
        if (s->port) status = connect_receiver(s);
        else search(s);
        WSACleanup();
    }
    post(s, status);
    return 0;
}

static bool start_cast(uint32_t id, uint32_t ip, uint32_t port) {
    if (!id || stopping || streams.count(id) || !frame_id() || !frame_hwnd()) return false;
    auto s = std::make_shared<Channel>();
    if (!s->cancel.value || !s->wake.value) return false;
    s->id = id;
    s->ip = ip;
    s->port = port;
    s->frame = frame_id();
    s->owner = frame_hwnd();
    streams.emplace(id, s);
    auto *context = new Stream(s);
    HANDLE thread = CreateThread(nullptr, 0, run_cast, context, 0, nullptr);
    if (!thread) {
        delete context;
        streams.erase(id);
        return false;
    }
    CloseHandle(thread);
    return true;
}
} // namespace

extern "C" bool nw_cast_discover(uint32_t id) { return start_cast(id, 0, 0); }

extern "C" bool nw_cast_open(uint32_t id, uint32_t ip, uint32_t port) {
    return ip && port && port <= 65535 && start_cast(id, ip, port);
}

extern "C" bool nw_cast_send(uint32_t id, const uint8_t *data, size_t len) {
    auto at = streams.find(id);
    if (at == streams.end() || !at->second->ready || !data || !len || len > 65540) return false;
    auto &s = at->second;
    std::lock_guard g(s->lock);
    if (s->writes.size() >= 16) return false;
    auto bytes = std::make_unique<PrivateText>(nullptr, 0);
    bytes->bytes.assign(data, data + len);
    s->writes.push_back(std::move(bytes));
    SetEvent(s->wake.value);
    return true;
}

extern "C" void nw_cast_more(uint32_t id) {
    auto at = streams.find(id);
    if (at == streams.end() || !at->second->awaiting) return;
    auto &s = at->second;
    s->awaiting = false;
    s->paused = false;
    SetEvent(s->wake.value);
}

extern "C" void nw_cast_close(uint32_t id) {
    if (!id) {
        AcquireSRWLockExclusive(&dispatch);
        stopping = true;
        callbacks.clear();
        ReleaseSRWLockExclusive(&dispatch);
    }
    std::erase_if(streams, [id](auto &entry) {
        if (id && entry.first != id) return false;
        SetEvent(entry.second->cancel.value);
        return true;
    });
}
