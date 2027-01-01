// A WinHTTP request runs entirely off the UI thread, including handle cleanup.
// Blood selects and validates the endpoint, builds the headers and body and
// acknowledges each byte block. No profile, cookies, proxy or ambient credentials.
#include "shim.h"
#include <winhttp.h>
#include <atomic>

namespace {
constexpr DWORD BLOCK = 8192;

struct Signal {
    HANDLE value;
    explicit Signal(bool manual) : value(CreateEventW(nullptr, manual, FALSE, nullptr)) {}
    ~Signal() { if (value) CloseHandle(value); }
    Signal(const Signal &) = delete;
    Signal &operator=(const Signal &) = delete;
};

struct Job {
    uint32_t id, frame;
    HWND owner;
    ULONGLONG deadline;
    Signal canceled{true}, next{false};
    std::atomic<bool> done{false};
    bool awaiting{}; // UI thread only
    std::unique_ptr<PrivateText> chunk;

    bool stopped() const { return WaitForSingleObject(canceled.value, 0) != WAIT_TIMEOUT; }

    DWORD wait(HANDLE signal) const {
        ULONGLONG now = GetTickCount64();
        if (now >= deadline) return ERROR_WINHTTP_TIMEOUT;
        HANDLE events[]{canceled.value, signal};
        switch (WaitForMultipleObjects(ARRAYSIZE(events), events, FALSE, (DWORD)(deadline - now))) {
        case WAIT_OBJECT_0: return ERROR_OPERATION_ABORTED;
        case WAIT_OBJECT_0 + 1: return 0;
        case WAIT_TIMEOUT: return ERROR_WINHTTP_TIMEOUT;
        default: return ERROR_GEN_FAILURE;
        }
    }
};

using Ticket = std::shared_ptr<Job>;
static std::map<uint32_t, Ticket> jobs; // UI thread only
static SRWLOCK dispatch_lock = SRWLOCK_INIT;
static bool stopping;

static void collect() {
    std::erase_if(jobs, [](const auto &pair) { return pair.second->done && pair.second->stopped(); });
}

// One outstanding chunk at most. The worker does not touch it again until
// Blood calls nw_http_more. Late callbacks cannot follow a reused number.
static void deliver(const Ticket &job, int64_t status, bool chunk) {
    AcquireSRWLockShared(&dispatch_lock);
    // Retire canceled requests too. The UI can otherwise keep the last block
    // and both handles until somebody starts another request.
    if (!stopping && (!chunk || !job->stopped())) {
        on_loop([job, status, chunk] {
            auto at = jobs.find(job->id);
            if (at == jobs.end() || at->second != job) return;
            if (job->stopped() || frame_for(job->frame) != job->owner) {
                SetEvent(job->canceled.value);
                if (job->done) jobs.erase(at);
                return;
            }
            if (chunk && job->done) return; // expired while waiting for the UI
            if (!chunk) jobs.erase(at);
            job->awaiting = chunk;
            ask_web({.kind = 63, .a = job->id, .b = status, .c = chunk, .frame = job->frame},
                    chunk ? std::move(job->chunk) : nullptr, {});
        });
    }
    ReleaseSRWLockShared(&dispatch_lock);
}

struct Transfer {
    Ticket job;
    std::wstring host, path;
    std::vector<wchar_t> headers;
    std::vector<uint8_t> body;
    INTERNET_PORT port;
    bool secure;
    uint8_t block[BLOCK];

    void clear_request() {
        if (!headers.empty()) SecureZeroMemory(headers.data(), headers.size() * sizeof(wchar_t));
        if (!body.empty()) SecureZeroMemory(body.data(), body.size());
        headers.clear();
        body.clear();
    }
    ~Transfer() {
        clear_request();
        SecureZeroMemory(block, sizeof block);
    }
};

struct InternetHandle {
    HINTERNET value{};
    ~InternetHandle() { if (value) WinHttpCloseHandle(value); }
};

static int64_t failed() { return -(int64_t)std::max<DWORD>(GetLastError(), 1); }

// WinHTTP itself is asynchronous. Cancellation wakes the worker even during a
// stalled read. Only that worker closes the request and waits for WinHTTP's
// last callback before freeing the callback context or request buffers.
struct Operation {
    HINTERNET handle{};
    Signal completed{false}, closed{true};
    std::atomic<DWORD> notification{}, error{}, bytes{};
    bool installed{};

    ~Operation() {
        if (handle && WinHttpCloseHandle(handle) && installed) WaitForSingleObject(closed.value, INFINITE);
    }

    static void CALLBACK notify(HINTERNET, DWORD_PTR context, DWORD status, void *info, DWORD len) {
        auto *op = reinterpret_cast<Operation *>(context);
        if (!op) return;
        if (status == WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING) {
            SetEvent(op->closed.value);
            return;
        }
        if (status == WINHTTP_CALLBACK_STATUS_HANDLE_CREATED) return;
        if (status == WINHTTP_CALLBACK_STATUS_REQUEST_ERROR)
            op->error = info && len >= sizeof(WINHTTP_ASYNC_RESULT) ? ((WINHTTP_ASYNC_RESULT *)info)->dwError : ERROR_GEN_FAILURE;
        if (status == WINHTTP_CALLBACK_STATUS_READ_COMPLETE) op->bytes = len;
        op->notification = status;
        SetEvent(op->completed.value);
    }

    bool configure() {
        DWORD off = WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS;
        DWORD logon = WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH;
        DWORD_PTR context = reinterpret_cast<DWORD_PTR>(this);
        DWORD flags = WINHTTP_CALLBACK_FLAG_SENDREQUEST_COMPLETE | WINHTTP_CALLBACK_FLAG_HEADERS_AVAILABLE |
                      WINHTTP_CALLBACK_FLAG_READ_COMPLETE | WINHTTP_CALLBACK_FLAG_REQUEST_ERROR | WINHTTP_CALLBACK_FLAG_HANDLES;
        if (!completed.value || !closed.value ||
            !WinHttpSetOption(handle, WINHTTP_OPTION_DISABLE_FEATURE, &off, sizeof off) ||
            !WinHttpSetOption(handle, WINHTTP_OPTION_AUTOLOGON_POLICY, &logon, sizeof logon) ||
            !WinHttpSetOption(handle, WINHTTP_OPTION_CONTEXT_VALUE, &context, sizeof context) ||
            WinHttpSetStatusCallback(handle, notify, flags, 0) == WINHTTP_INVALID_STATUS_CALLBACK) return false;
        installed = true;
        return true;
    }

    int64_t wait(const Job &job, DWORD expected) {
        if (DWORD code = job.wait(completed.value)) return -(int64_t)code;
        if (DWORD code = error.load()) return -(int64_t)code;
        return notification == expected ? 0 : -ERROR_GEN_FAILURE;
    }
};

static int64_t receive(Transfer &t) {
    if (t.job->stopped()) return -ERROR_OPERATION_ABORTED;
    InternetHandle session{WinHttpOpen(L"Norr", WINHTTP_ACCESS_TYPE_NO_PROXY, nullptr, nullptr, WINHTTP_FLAG_ASYNC)};
    if (!session.value || !WinHttpSetTimeouts(session.value, 5000, 5000, 15000, 90000)) return failed();
    InternetHandle connection{WinHttpConnect(session.value, t.host.c_str(), t.port, 0)};
    if (!connection.value) return failed();
    Operation op;
    op.handle = WinHttpOpenRequest(connection.value, t.body.empty() ? L"GET" : L"POST", t.path.c_str(),
                                   nullptr, nullptr, nullptr, t.secure ? WINHTTP_FLAG_SECURE : 0);
    if (!op.handle || !op.configure()) return failed();
    if (t.job->stopped()) return -ERROR_OPERATION_ABORTED;
    if (GetTickCount64() >= t.job->deadline) return -ERROR_WINHTTP_TIMEOUT;
    DWORD size = (DWORD)t.body.size();
    DWORD header_units = t.headers.empty() ? 0 : (DWORD)t.headers.size() - 1;
    if (!WinHttpSendRequest(op.handle, header_units ? t.headers.data() : nullptr, header_units,
                            size ? t.body.data() : nullptr, size, size, reinterpret_cast<DWORD_PTR>(&op))) return failed();
    if (auto result = op.wait(*t.job, WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE)) return result;
    if (!WinHttpReceiveResponse(op.handle, nullptr)) return failed();
    if (auto result = op.wait(*t.job, WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE)) return result;
    t.clear_request();
    DWORD status = 0, len = sizeof status;
    if (!WinHttpQueryHeaders(op.handle, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, nullptr, &status, &len, nullptr)) return failed();
    if (status < 100 || status > 999) return -ERROR_WINHTTP_INVALID_SERVER_RESPONSE;
    // An error body could contain the API key. Forward only its status.
    if (status < 200 || status >= 300) return status;
    for (;;) {
        if (t.job->stopped()) return -ERROR_OPERATION_ABORTED;
        if (GetTickCount64() >= t.job->deadline) return -ERROR_WINHTTP_TIMEOUT;
        if (!WinHttpReadData(op.handle, t.block, BLOCK, nullptr)) return failed();
        if (auto result = op.wait(*t.job, WINHTTP_CALLBACK_STATUS_READ_COMPLETE)) return result;
        DWORD n = op.bytes;
        if (!n) return status;
        if (n > BLOCK) return -ERROR_WINHTTP_INVALID_SERVER_RESPONSE;
        t.job->chunk = std::make_unique<PrivateText>(nullptr, 0);
        t.job->chunk->bytes.assign(t.block, t.block + n);
        SecureZeroMemory(t.block, n);
        deliver(t.job, status, true);
        if (DWORD code = t.job->wait(t.job->next.value)) return -(int64_t)code;
    }
}

static DWORD WINAPI run_http(void *context) {
    std::unique_ptr<Transfer> request(static_cast<Transfer *>(context));
    auto job = request->job;
    int64_t status = receive(*request);
    request.reset();
    job->done = true;
    deliver(job, status, false);
    return 0;
}

static bool component(const uint8_t *input, size_t len, std::wstring &value) {
    if (!input || !len || len > 16384 || memchr(input, 0, len)) return false;
    int units = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, (const char *)input, (int)len, nullptr, 0);
    if (!units) return false;
    value.resize(units);
    return MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, (const char *)input, (int)len, value.data(), units) == units &&
           value.find_first_of(L"\r\n") == std::wstring::npos;
}

// The headers have already been built by Blood. Widen directly into the
// buffer that will be wiped, without making temporary copies of a key.
static bool header_block(const uint8_t *input, size_t len, std::vector<wchar_t> &out) {
    if (!len) return true;
    if (!input || len > 16384) return false;
    out.resize(len + 1); // The terminator is not part of dwHeadersLength.
    for (size_t i = 0; i < len; ++i) {
        uint8_t c = input[i];
        if (c == '\r' && i + 1 < len && input[i + 1] == '\n') {
            if (!i || input[i - 1] == '\n') return false;
            out[i] = '\r';
            out[++i] = '\n';
        } else if (c >= 32 && c < 127) out[i] = c;
        else return false;
    }
    return true;
}
} // namespace

extern "C" bool nw_http(uint32_t id, const uint8_t *host, size_t host_len, uint32_t port, const uint8_t *path, size_t path_len,
                        bool secure, const uint8_t *headers, size_t header_len, const uint8_t *body, size_t len, uint32_t timeout_ms) {
    collect();
    if (stopping || !id || jobs.count(id) || !port || port > 65535 || !timeout_ms || timeout_ms == INFINITE ||
        !frame_id() || !frame_hwnd() || len > 1024 * 1024 || (len && !body)) return false;
    auto transfer = std::make_unique<Transfer>();
    if (!component(host, host_len, transfer->host) || !component(path, path_len, transfer->path) ||
        !header_block(headers, header_len, transfer->headers)) return false;
    if (len) transfer->body.assign(body, body + len);
    transfer->port = (INTERNET_PORT)port;
    transfer->secure = secure;
    auto job = std::make_shared<Job>();
    if (!job->canceled.value || !job->next.value) return false;
    job->id = id;
    job->owner = frame_hwnd();
    job->frame = frame_id();
    job->deadline = GetTickCount64() + timeout_ms;
    transfer->job = job;
    jobs.emplace(id, job);
    auto *context = transfer.release();
    HANDLE worker = CreateThread(nullptr, 0, run_http, context, 0, nullptr);
    if (!worker) {
        delete context;
        jobs.erase(id);
        return false;
    }
    CloseHandle(worker);
    return true;
}

extern "C" void nw_http_more(uint32_t id) {
    auto at = jobs.find(id);
    if (at == jobs.end() || !at->second->awaiting) return;
    at->second->awaiting = false;
    SetEvent(at->second->next.value);
}

extern "C" bool nw_http_active(uint32_t id) {
    collect();
    auto at = jobs.find(id);
    return at != jobs.end() && !at->second->done;
}

extern "C" void nw_http_cancel(uint32_t id) {
    if (!id) {
        AcquireSRWLockExclusive(&dispatch_lock);
        stopping = true;
        ReleaseSRWLockExclusive(&dispatch_lock);
    }
    for (auto &[number, job] : jobs)
        if (!id || id == number) SetEvent(job->canceled.value);
    collect();
}
