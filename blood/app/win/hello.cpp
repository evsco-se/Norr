// Windows Hello and two operations on caller-owned buffers. The worker keeps
// all WinRT objects in its own apartment. Blood binds the result to one action.
#include "shim.h"
#include <bcrypt.h>
#include <roapi.h>
#include <windows.security.credentials.ui.h>
#include <UserConsentVerifierInterop.h>

extern "C" bool nw_random(uint8_t *out, size_t len) {
    if (!out || !len || len > ULONG_MAX) return false;
    if (BCryptGenRandom(nullptr, out, (ULONG)len, BCRYPT_USE_SYSTEM_PREFERRED_RNG) == 0) return true;
    SecureZeroMemory(out, len);
    return false;
}

extern "C" void nw_wipe(uint8_t *out, size_t len) {
    if (out && len) SecureZeroMemory(out, len);
}

namespace {
using namespace ABI::Windows::Security::Credentials::UI;
using ABI::Windows::Foundation::IAsyncOperation;
using ABI::Windows::Foundation::IAsyncOperationCompletedHandler;

bool hello_prompt(const uint8_t *text, size_t len, std::wstring &out) {
    if (!text || !len || len > 4096 || memchr(text, 0, len)) return false;
    int units = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, (const char *)text, (int)len, nullptr, 0);
    if (!units) return false;
    out.resize(units);
    return MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, (const char *)text, (int)len, out.data(), units) == units;
}

struct Signal {
    HANDLE handle = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    ~Signal() { if (handle) CloseHandle(handle); }
    Signal() = default;
    Signal(const Signal &) = delete;
    Signal &operator=(const Signal &) = delete;
};

struct HelloRequest {
    HWND owner;
    uint32_t frame;
    uint64_t number;
    std::wstring prompt;
    Signal cancel;

    HelloRequest(HWND owner, uint32_t frame, uint64_t number) : owner(owner), frame(frame), number(number) {}
    bool canceled() const { return WaitForSingleObject(cancel.handle, 0) != WAIT_TIMEOUT; }
};

using Request = std::shared_ptr<HelloRequest>;
SRWLOCK pending_lock = SRWLOCK_INIT;
std::vector<Request> pending;
bool stopping;

bool keep_request(const Request &request) {
    AcquireSRWLockExclusive(&pending_lock);
    bool keep = !stopping && request->cancel.handle;
    if (keep) pending.push_back(request);
    ReleaseSRWLockExclusive(&pending_lock);
    return keep;
}

bool retire(const Request &request) {
    AcquireSRWLockExclusive(&pending_lock);
    auto at = std::find(pending.begin(), pending.end(), request);
    bool found = at != pending.end();
    if (found) pending.erase(at);
    ReleaseSRWLockExclusive(&pending_lock);
    return found;
}

// The posted Windows message only wakes the queue. Neither the request number
// nor the verification result is accepted from a window message.
void finish_hello(const Request &request, bool verified) {
    AcquireSRWLockShared(&pending_lock);
    if (!stopping && !request->canceled()) {
        on_loop([request, verified] {
            if (!retire(request) || frame_for(request->frame) != request->owner) return;
            ask({.kind = 62, .a = (int64_t)request->number, .b = verified, .frame = request->frame});
        });
    }
    ReleaseSRWLockShared(&pending_lock);
}

// Wait for either completion or cancellation. The handler retains its event
// even if the operation completes after the owner has gone away.
template <class T>
HRESULT completed(const ComPtr<IAsyncOperation<T>> &operation, const HelloRequest &request, T &value) {
    ComPtr<IAsyncInfo> info;
    if (!operation || FAILED(operation.As(&info))) return E_FAIL;
    auto ready = std::make_shared<Signal>();
    if (!ready->handle) return E_FAIL;
    auto handler = Callback<IAsyncOperationCompletedHandler<T>>([ready](IAsyncOperation<T> *, AsyncStatus) {
        SetEvent(ready->handle);
        return S_OK;
    });
    if (!handler || FAILED(operation->put_Completed(handler.Get()))) return E_FAIL;
    HANDLE events[]{request.cancel.handle, ready->handle};
    if (WaitForMultipleObjects(ARRAYSIZE(events), events, FALSE, INFINITE) != WAIT_OBJECT_0 + 1) {
        info->Cancel();
        return E_ABORT;
    }
    AsyncStatus status = AsyncStatus::Error;
    if (info->get_Status(&status) != S_OK || status != AsyncStatus::Completed) return E_ABORT;
    return operation->GetResults(&value);
}

bool hello_verified(HRESULT result, UserConsentVerificationResult value) {
    return result == S_OK && value == UserConsentVerificationResult_Verified;
}

bool verify(const HelloRequest &request) {
    HSTRING_HEADER name_header{}, prompt_header{};
    HSTRING name{}, prompt{};
    const auto &runtime = RuntimeClass_Windows_Security_Credentials_UI_UserConsentVerifier;
    if (request.canceled() || FAILED(WindowsCreateStringReference(runtime, ARRAYSIZE(runtime) - 1, &name_header, &name)) ||
        FAILED(WindowsCreateStringReference(request.prompt.c_str(), (UINT32)request.prompt.size(), &prompt_header, &prompt))) return false;
    ComPtr<IUserConsentVerifierStatics> api;
    ComPtr<IAsyncOperation<UserConsentVerifierAvailability>> check;
    UserConsentVerifierAvailability available = UserConsentVerifierAvailability_DeviceNotPresent;
    if (FAILED(RoGetActivationFactory(name, IID_PPV_ARGS(&api))) || !api ||
        FAILED(api->CheckAvailabilityAsync(&check)) || completed(check, request, available) != S_OK ||
        available != UserConsentVerifierAvailability_Available) return false;

    ComPtr<IUserConsentVerifierInterop> interop;
    ComPtr<IAsyncOperation<UserConsentVerificationResult>> operation;
    DWORD process = 0;
    if (FAILED(api.As(&interop)) || !GetWindowThreadProcessId(request.owner, &process) ||
        process != GetCurrentProcessId() || request.canceled() ||
        FAILED(interop->RequestVerificationForWindowAsync(request.owner, prompt, IID_PPV_ARGS(&operation)))) return false;
    UserConsentVerificationResult value = UserConsentVerificationResult_Canceled;
    HRESULT result = completed(operation, request, value);
    return hello_verified(result, value);
}

DWORD WINAPI hello_worker(void *arg) {
    std::unique_ptr<Request> owned(static_cast<Request *>(arg));
    bool verified = false;
    if (SUCCEEDED(RoInitialize(RO_INIT_MULTITHREADED))) {
        verified = verify(**owned);
        RoUninitialize();
    }
    finish_hello(*owned, verified);
    return 0;
}
} // namespace

// Called before the owner HWND is destroyed. Zero shuts the queue down for
// the whole process before the UI thread releases its dispatch window.
extern "C" void nw_hello_cancel(uint32_t frame) {
    AcquireSRWLockExclusive(&pending_lock);
    if (!frame) stopping = true;
    std::erase_if(pending, [frame](const Request &request) {
        if (frame && request->frame != frame) return false;
        SetEvent(request->cancel.handle);
        return true;
    });
    ReleaseSRWLockExclusive(&pending_lock);
}

extern "C" bool nw_hello(uint64_t request, const uint8_t *message, size_t len) {
    HWND owner = frame_hwnd();
    uint32_t frame = frame_id();
    if (!owner || !frame || !request || request > INT64_MAX || frame_for(frame) != owner) return false;
    auto state = std::make_shared<HelloRequest>(owner, frame, request);
    if (!hello_prompt(message, len, state->prompt) || !keep_request(state)) return false;
    auto *context = new (std::nothrow) Request(state);
    HANDLE worker = context ? CreateThread(nullptr, 0, hello_worker, context, 0, nullptr) : nullptr;
    if (!worker) {
        delete context;
        retire(state);
        return false;
    }
    CloseHandle(worker);
    return true;
}
