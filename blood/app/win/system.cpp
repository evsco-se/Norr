// What the rest of the program needs from Windows: encryption, one kind of download, and another
// copy of the program that does slow work in the background.
#include "shim.h"
#include <dpapi.h>
#include <winhttp.h>

static uint64_t give_blob(DATA_BLOB &blob, uint8_t *out, size_t len) {
    uint64_t size = blob.cbData;
    if (size <= len) memcpy(out, blob.pbData, size);
    SecureZeroMemory(blob.pbData, blob.cbData);
    LocalFree(blob.pbData);
    return size;
}

// Encrypts for this Windows user, or decrypts. Gives the size, or minus the error. When there is
// not room for the result, the size tells how much is needed and nothing is written.
extern "C" int64_t nw_seal(bool open, const uint8_t *in, size_t in_len, uint8_t *out, size_t len) {
    static const char salt[] = "Norr-Blood 1";
    if (in_len > 64 << 20) return -(int64_t)ERROR_FILE_TOO_LARGE;
    DATA_BLOB from{(DWORD)in_len, (BYTE *)in}, extra{sizeof salt - 1, (BYTE *)salt}, to{};
    BOOL done = open ? CryptUnprotectData(&from, nullptr, &extra, nullptr, nullptr, CRYPTPROTECT_UI_FORBIDDEN, &to)
                     : CryptProtectData(&from, nullptr, &extra, nullptr, nullptr, CRYPTPROTECT_UI_FORBIDDEN, &to);
    return done ? (int64_t)give_blob(to, out, len) : -(int64_t)GetLastError();
}

struct Internet {
    HINTERNET handle = nullptr;
    ~Internet() { if (handle) WinHttpCloseHandle(handle); }
};

// Reads a file over https, without cookies, sign-in or redirects. WinHTTP checks the certificate.
// Gives the size, or minus the error. Waits for the answer, so the window must not call it.
extern "C" int64_t nw_fetch(const uint8_t *host, size_t host_len, const uint8_t *path, size_t path_len, uint8_t *out, size_t len) {
    Internet session, connection, request;
    auto failed = [] { return -(int64_t)std::max(GetLastError(), 1ul); };
    ULONGLONG end = GetTickCount64() + 120'000;
    session.handle = WinHttpOpen(L"Norr", WINHTTP_ACCESS_TYPE_NO_PROXY, nullptr, nullptr, 0);
    if (!session.handle || !WinHttpSetTimeouts(session.handle, 5'000, 5'000, 15'000, 90'000)) return failed();
    connection.handle = WinHttpConnect(session.handle, wide(host, host_len).c_str(), INTERNET_DEFAULT_HTTPS_PORT, 0);
    if (!connection.handle) return failed();
    request.handle = WinHttpOpenRequest(connection.handle, L"GET", wide(path, path_len).c_str(), nullptr, nullptr, nullptr, WINHTTP_FLAG_SECURE);
    DWORD off = WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS, status = 0, size = sizeof status;
    if (!request.handle || !WinHttpSetOption(request.handle, WINHTTP_OPTION_DISABLE_FEATURE, &off, sizeof off) ||
        !WinHttpSendRequest(request.handle, nullptr, 0, nullptr, 0, 0, 0) || !WinHttpReceiveResponse(request.handle, nullptr) ||
        !WinHttpQueryHeaders(request.handle, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, nullptr, &status, &size, nullptr)) return failed();
    if (status != 200) return -(int64_t)ERROR_WINHTTP_INVALID_SERVER_RESPONSE;
    for (size_t at = 0;;) {
        uint8_t past;
        DWORD got = 0;
        bool full = at == len;
        if (GetTickCount64() >= end) return -(int64_t)ERROR_WINHTTP_TIMEOUT;
        if (!WinHttpReadData(request.handle, full ? &past : out + at, full ? 1 : (DWORD)std::min(len - at, (size_t)65536), &got)) return failed();
        if (got == 0) return (int64_t)at;
        if (full) return -(int64_t)ERROR_FILE_TOO_LARGE;
        at += got;
    }
}

extern "C" uint64_t nw_program(uint8_t *out, size_t len) {
    std::wstring path(32768, L'\0');
    path.resize(GetModuleFileNameW(nullptr, path.data(), (DWORD)path.size()));
    return copy_out(narrow(path.data(), path.size()), out, len);
}

// ── Memory ──────────────────────────────────────────────────────────────────────────────────

#ifdef NORR_PROV_MEMORY // lets a test see a warning on a computer that has plenty
constexpr auto SCARCE = HighMemoryResourceNotification, PLENTY = LowMemoryResourceNotification;
#else
constexpr auto SCARCE = LowMemoryResourceNotification, PLENTY = HighMemoryResourceNotification;
#endif

static PTP_WAIT memory_wait;

static void CALLBACK memory_changed(PTP_CALLBACK_INSTANCE, void *, PTP_WAIT, TP_WAIT_RESULT) {
    on_loop([] { ask({.kind = ON_PRESSURE}); });
}

// Whether Windows is short of memory. With `watch`, a PRESSURE event comes once when that changes.
extern "C" bool nw_short_of_memory(bool watch) {
    static HANDLE warning = CreateMemoryResourceNotification(SCARCE), recovered = CreateMemoryResourceNotification(PLENTY);
    BOOL now = FALSE;
    if (!warning || !recovered || !QueryMemoryResourceNotification(warning, &now)) return false;
    if (watch) {
        if (!memory_wait) memory_wait = CreateThreadpoolWait(memory_changed, nullptr, nullptr);
        if (memory_wait) SetThreadpoolWait(memory_wait, now ? recovered : warning, nullptr);
    }
    return now;
}

// ── Another copy of the program ─────────────────────────────────────────────────────────────

struct Child {
    HANDLE process, wait;
};

// Only the UI thread owns and removes registrations. Drain callbacks before
// closing the process queue so a late worker cannot outlive it.
static std::map<Child *, std::unique_ptr<Child>> children;

static void release_child(Child *child) {
    if (child->wait) UnregisterWaitEx(child->wait, INVALID_HANDLE_VALUE);
    CloseHandle(child->process);
    children.erase(child);
}

static void CALLBACK child_done(void *context, BOOLEAN) {
    auto *child = (Child *)context;
    on_loop([child] {
        if (!children.count(child)) return;
        DWORD code = 1;
        GetExitCodeProcess(child->process, &code);
        release_child(child);
        ask({.kind = ON_CHILD, .a = (int64_t)code});
    });
}

// Starts this program again with other arguments, at a low priority. A CHILD event has its exit
// code. It ends with this program, so it never works on after the window has closed.
extern "C" bool nw_helper(const uint8_t *args, size_t len) {
    static HANDLE job;
    if (!job) {
        job = CreateJobObjectW(nullptr, nullptr);
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION limit{};
        limit.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, &limit, sizeof limit);
    }
    std::wstring path(32768, L'\0');
    path.resize(GetModuleFileNameW(nullptr, path.data(), (DWORD)path.size()));
    std::wstring line = L"\"" + path + L"\" " + wide(args, len);
    STARTUPINFOW start{.cb = sizeof start};
    PROCESS_INFORMATION made{};
    if (!CreateProcessW(path.c_str(), line.data(), nullptr, nullptr, FALSE, BELOW_NORMAL_PRIORITY_CLASS | CREATE_NO_WINDOW | CREATE_SUSPENDED, nullptr, nullptr, &start, &made)) return false;
    AssignProcessToJobObject(job, made.hProcess);
    ResumeThread(made.hThread);
    CloseHandle(made.hThread);
    auto *child = new Child{made.hProcess, nullptr};
    children[child].reset(child);
    if (RegisterWaitForSingleObject(&child->wait, child->process, child_done, child, INFINITE, WT_EXECUTEONLYONCE)) return true;
    TerminateProcess(child->process, 1);
    release_child(child);
    return false;
}

// For errors before there is a window.
extern "C" void nw_alert(const uint8_t *text, size_t len) { MessageBoxW(nullptr, wide(text, len).c_str(), L"Norr-Blood", MB_OK | MB_ICONERROR); }

// Closes the pages and lets go of COM, last of all.
extern "C" void nw_end(void) {
    if (memory_wait) {
        SetThreadpoolWait(memory_wait, nullptr, nullptr);
        WaitForThreadpoolWaitCallbacks(memory_wait, TRUE);
        CloseThreadpoolWait(memory_wait);
    }
    while (!children.empty()) release_child(children.begin()->first);
    stop_warming();
    close_everything();
    end_windows();
}
