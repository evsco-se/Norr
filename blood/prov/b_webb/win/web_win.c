// The thinnest possible layer between Blood and WebView2: it turns COM calls and UTF-16 into
// plain functions and UTF-8. It takes no decisions. Whether a request is stopped, and what a
// message means, is decided in web.blood.
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <windows.h>
#include <objbase.h>
#include "WebView2.h"

// Chromium itself refuses longer addresses. Messages have the limit Norr needs, not more.
#define MAX_URL_BYTES (2u * 1024u * 1024u)
#define MAX_MESSAGE_BYTES (1024u * 1024u)
#define OPEN_TIMEOUT_MS 30000u

// Implemented in web.blood. All of them run on the thread that owns the window.
extern uint32_t norr_web_on_request(uint64_t app, const uint8_t *url, size_t len, uint32_t kind);
extern void norr_web_on_message(uint64_t app, uint64_t view, const uint8_t *json, size_t len);
extern void norr_web_on_loaded(uint64_t app, uint64_t view, bool ok, uint32_t status);

typedef struct View {
    LONG refs; // one for the owner, one for each live COM handler
    HWND window;
    uint64_t app;
    ICoreWebView2Environment *env;
    ICoreWebView2Controller *controller;
    ICoreWebView2 *web;
    HRESULT error;
    bool ready;
    bool closed;
} View;

static HRESULT last_error;

static void view_release(View *view) {
    if (InterlockedDecrement(&view->refs) == 0) free(view);
}

// ── Text ────────────────────────────────────────────────────────────────────────────────────

static wchar_t *to_wide(const uint8_t *text, size_t len, size_t max) {
    if (len > max) return nullptr;
    for (size_t i = 0; i < len; i++) if (text[i] == 0) return nullptr;
    int units = len ? MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, (const char *)text, (int)len, nullptr, 0) : 0;
    if (len && units <= 0) return nullptr;
    wchar_t *out = malloc(((size_t)units + 1) * sizeof(wchar_t));
    if (!out) return nullptr;
    if (len) MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, (const char *)text, (int)len, out, units);
    out[units] = 0;
    return out;
}

// Lone surrogates become U+FFFD, so Blood always receives valid UTF-8.
static uint8_t *to_utf8(const wchar_t *text, size_t max, size_t *len) {
    *len = 0;
    size_t units = wcsnlen(text, max + 1);
    if (units == 0 || units > max) return nullptr;
    int bytes = WideCharToMultiByte(CP_UTF8, 0, text, (int)units, nullptr, 0, nullptr, nullptr);
    if (bytes <= 0 || (size_t)bytes > max) return nullptr;
    uint8_t *out = malloc((size_t)bytes);
    if (!out) return nullptr;
    WideCharToMultiByte(CP_UTF8, 0, text, (int)units, (char *)out, bytes, nullptr, nullptr);
    *len = (size_t)bytes;
    return out;
}

// ── COM handlers ────────────────────────────────────────────────────────────────────────────
// Every WebView2 handler has the same shape: IUnknown plus Invoke.

typedef struct Handler {
    const void *vtable;
    const IID *iid;
    LONG refs;
    View *view;
} Handler;

static HRESULT STDMETHODCALLTYPE handler_query(void *self, REFIID iid, void **out) {
    Handler *handler = self;
    if (!out) return E_POINTER;
    if (IsEqualIID(iid, &IID_IUnknown) || IsEqualIID(iid, handler->iid)) {
        InterlockedIncrement(&handler->refs);
        *out = self;
        return S_OK;
    }
    *out = nullptr;
    return E_NOINTERFACE;
}

static ULONG STDMETHODCALLTYPE handler_add_ref(void *self) {
    return (ULONG)InterlockedIncrement(&((Handler *)self)->refs);
}

static ULONG STDMETHODCALLTYPE handler_release(void *self) {
    Handler *handler = self;
    LONG refs = InterlockedDecrement(&handler->refs);
    if (refs == 0) {
        view_release(handler->view);
        free(handler);
    }
    return (ULONG)refs;
}

static void *handler_new(View *view, const void *vtable, const IID *iid) {
    Handler *handler = malloc(sizeof *handler);
    if (!handler) return nullptr;
    InterlockedIncrement(&view->refs);
    *handler = (Handler){ .vtable = vtable, .iid = iid, .refs = 1, .view = view };
    return handler;
}

#define HANDLER(name, type, ...)                                                                  \
    static HRESULT STDMETHODCALLTYPE name##_invoke(type *self, __VA_ARGS__);                      \
    static const type##Vtbl name##_vtable = {                                                     \
        .QueryInterface = (HRESULT(STDMETHODCALLTYPE *)(type *, REFIID, void **))handler_query,   \
        .AddRef = (ULONG(STDMETHODCALLTYPE *)(type *))handler_add_ref,                            \
        .Release = (ULONG(STDMETHODCALLTYPE *)(type *))handler_release,                           \
        .Invoke = name##_invoke,                                                                  \
    };                                                                                            \
    static HRESULT STDMETHODCALLTYPE name##_invoke(type *self, __VA_ARGS__)

#define VIEW(self) (((Handler *)(self))->view)

HANDLER(on_request, ICoreWebView2WebResourceRequestedEventHandler,
        ICoreWebView2 *, ICoreWebView2WebResourceRequestedEventArgs *args) {
    View *view = VIEW(self);
    ICoreWebView2WebResourceRequest *request = nullptr;
    LPWSTR url = nullptr;
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT kind = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_OTHER;
    HRESULT hr = ICoreWebView2WebResourceRequestedEventArgs_get_Request(args, &request);
    if (FAILED(hr)) return hr;
    ICoreWebView2WebResourceRequestedEventArgs_get_ResourceContext(args, &kind);
    hr = ICoreWebView2WebResourceRequest_get_Uri(request, &url);
    ICoreWebView2WebResourceRequest_Release(request);
    if (FAILED(hr)) return hr;

    // An address that cannot be read arrives empty, and Blood decides what that means.
    size_t len = 0;
    uint8_t *text = to_utf8(url, MAX_URL_BYTES, &len);
    CoTaskMemFree(url);
    uint32_t stop = norr_web_on_request(view->app, text, len, (uint32_t)kind);
    free(text);
    if (!stop) return S_OK;

    ICoreWebView2WebResourceResponse *response = nullptr;
    hr = ICoreWebView2Environment_CreateWebResourceResponse(view->env, nullptr, 403, L"Blocked by Norr",
        L"Cache-Control: no-store\r\nContent-Length: 0", &response);
    if (FAILED(hr)) return hr;
    hr = ICoreWebView2WebResourceRequestedEventArgs_put_Response(args, response);
    ICoreWebView2WebResourceResponse_Release(response);
    return hr;
}

HANDLER(on_message, ICoreWebView2WebMessageReceivedEventHandler,
        ICoreWebView2 *, ICoreWebView2WebMessageReceivedEventArgs *args) {
    View *view = VIEW(self);
    LPWSTR json = nullptr;
    HRESULT hr = ICoreWebView2WebMessageReceivedEventArgs_get_WebMessageAsJson(args, &json);
    if (FAILED(hr)) return hr;
    size_t len = 0;
    uint8_t *text = to_utf8(json, MAX_MESSAGE_BYTES, &len);
    CoTaskMemFree(json);
    if (text) norr_web_on_message(view->app, (uint64_t)(uintptr_t)view, text, len);
    free(text);
    return S_OK;
}

HANDLER(on_loaded, ICoreWebView2NavigationCompletedEventHandler,
        ICoreWebView2 *, ICoreWebView2NavigationCompletedEventArgs *args) {
    View *view = VIEW(self);
    BOOL ok = FALSE;
    COREWEBVIEW2_WEB_ERROR_STATUS status = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
    ICoreWebView2NavigationCompletedEventArgs_get_IsSuccess(args, &ok);
    ICoreWebView2NavigationCompletedEventArgs_get_WebErrorStatus(args, &status);
    norr_web_on_loaded(view->app, (uint64_t)(uintptr_t)view, ok != FALSE, (uint32_t)status);
    return S_OK;
}

static HRESULT hook_events(View *view) {
    EventRegistrationToken token;
    void *handler = handler_new(view, &on_request_vtable, &IID_ICoreWebView2WebResourceRequestedEventHandler);
    if (!handler) return E_OUTOFMEMORY;
    HRESULT hr = ICoreWebView2_add_WebResourceRequested(view->web, handler, &token);
    handler_release(handler);
    if (FAILED(hr)) return hr;

    if (!(handler = handler_new(view, &on_message_vtable, &IID_ICoreWebView2WebMessageReceivedEventHandler))) return E_OUTOFMEMORY;
    hr = ICoreWebView2_add_WebMessageReceived(view->web, handler, &token);
    handler_release(handler);
    if (FAILED(hr)) return hr;

    if (!(handler = handler_new(view, &on_loaded_vtable, &IID_ICoreWebView2NavigationCompletedEventHandler))) return E_OUTOFMEMORY;
    hr = ICoreWebView2_add_NavigationCompleted(view->web, handler, &token);
    handler_release(handler);
    if (FAILED(hr)) return hr;

    // Same filter as Norr: every request, also those made by workers.
    ICoreWebView2_22 *web22 = nullptr;
    if (SUCCEEDED(ICoreWebView2_QueryInterface(view->web, &IID_ICoreWebView2_22, (void **)&web22))) {
        hr = ICoreWebView2_22_AddWebResourceRequestedFilterWithRequestSourceKinds(web22, L"*",
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL);
        ICoreWebView2_22_Release(web22);
        return hr;
    }
    return ICoreWebView2_AddWebResourceRequestedFilter(view->web, L"*", COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL);
}

static HRESULT view_failed(View *view, HRESULT hr) {
    view->error = FAILED(hr) ? hr : E_FAIL;
    return S_OK;
}

HANDLER(on_controller, ICoreWebView2CreateCoreWebView2ControllerCompletedHandler,
        HRESULT hr, ICoreWebView2Controller *controller) {
    View *view = VIEW(self);
    if (FAILED(hr) || !controller) return view_failed(view, hr);
    if (view->closed) return ICoreWebView2Controller_Close(controller);
    ICoreWebView2Controller_AddRef(controller);
    view->controller = controller;
    if (FAILED(hr = ICoreWebView2Controller_get_CoreWebView2(controller, &view->web))) return view_failed(view, hr);
    if (FAILED(hr = hook_events(view))) return view_failed(view, hr);
    RECT bounds;
    GetClientRect(view->window, &bounds);
    ICoreWebView2Controller_put_Bounds(controller, bounds);
    view->ready = true;
    return S_OK;
}

HANDLER(on_environment, ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler,
        HRESULT hr, ICoreWebView2Environment *env) {
    View *view = VIEW(self);
    if (FAILED(hr) || !env) return view_failed(view, hr);
    if (view->closed) return S_OK;
    ICoreWebView2Environment_AddRef(env);
    view->env = env;
    void *handler = handler_new(view, &on_controller_vtable, &IID_ICoreWebView2CreateCoreWebView2ControllerCompletedHandler);
    if (!handler) return view_failed(view, E_OUTOFMEMORY);
    hr = ICoreWebView2Environment_CreateCoreWebView2Controller(env, view->window, handler);
    handler_release(handler);
    return FAILED(hr) ? view_failed(view, hr) : S_OK;
}

// ── Window ──────────────────────────────────────────────────────────────────────────────────

static LRESULT CALLBACK window_proc(HWND window, UINT message, WPARAM wparam, LPARAM lparam) {
    View *view = (View *)GetWindowLongPtrW(window, GWLP_USERDATA);
    switch (message) {
    case WM_SIZE:
        if (view && view->controller) {
            RECT bounds;
            GetClientRect(window, &bounds);
            ICoreWebView2Controller_put_Bounds(view->controller, bounds);
        }
        return 0;
    case WM_CLOSE:
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(window, message, wparam, lparam);
}

void norr_web_close(uint64_t handle) {
    View *view = (View *)(uintptr_t)handle;
    if (!view || view->closed) return;
    view->closed = true;
    if (view->controller) {
        ICoreWebView2Controller_Close(view->controller);
        ICoreWebView2Controller_Release(view->controller);
        view->controller = nullptr;
    }
    if (view->web) { ICoreWebView2_Release(view->web); view->web = nullptr; }
    if (view->env) { ICoreWebView2Environment_Release(view->env); view->env = nullptr; }
    if (view->window) {
        SetWindowLongPtrW(view->window, GWLP_USERDATA, 0);
        DestroyWindow(view->window);
        view->window = nullptr;
    }
    view_release(view);
}

// Returns 0 on failure; norr_web_last_error then has the reason.
uint64_t norr_web_open(uint64_t app, const uint8_t *title, size_t title_len,
                       const uint8_t *profile, size_t profile_len, int32_t width, int32_t height) {
    last_error = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    if (FAILED(last_error)) return 0;
    View *view = calloc(1, sizeof *view);
    wchar_t *wide_title = to_wide(title, title_len, 4096);
    wchar_t *wide_profile = to_wide(profile, profile_len, 32767);
    void *handler = nullptr;
    HRESULT hr = E_INVALIDARG;
    if (!view || !wide_title || !wide_profile || !*wide_profile) goto done;
    view->refs = 1;
    view->app = app;

    WNDCLASSEXW class = { .cbSize = sizeof class, .lpfnWndProc = window_proc, .hInstance = GetModuleHandleW(nullptr),
        .hCursor = LoadCursorW(nullptr, IDC_ARROW), .hbrBackground = (HBRUSH)(COLOR_WINDOW + 1), .lpszClassName = L"NorrBloodProof" };
    if (!RegisterClassExW(&class) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) { hr = HRESULT_FROM_WIN32(GetLastError()); goto done; }
    view->window = CreateWindowExW(0, class.lpszClassName, wide_title, WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT, CW_USEDEFAULT, width, height, nullptr, nullptr, class.hInstance, nullptr);
    if (!view->window) { hr = HRESULT_FROM_WIN32(GetLastError()); goto done; }
    SetWindowLongPtrW(view->window, GWLP_USERDATA, (LONG_PTR)view);
    ShowWindow(view->window, SW_SHOWNOACTIVATE);

    handler = handler_new(view, &on_environment_vtable, &IID_ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler);
    if (!handler) { hr = E_OUTOFMEMORY; goto done; }
    hr = CreateCoreWebView2EnvironmentWithOptions(nullptr, wide_profile, nullptr, handler);
    if (FAILED(hr)) goto done;

    // WebView2 answers through this thread's message queue.
    ULONGLONG deadline = GetTickCount64() + OPEN_TIMEOUT_MS;
    while (!view->ready && !view->error) {
        ULONGLONG now = GetTickCount64();
        if (now >= deadline) { view->error = HRESULT_FROM_WIN32(ERROR_TIMEOUT); break; }
        MsgWaitForMultipleObjectsEx(0, nullptr, (DWORD)(deadline - now), QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        for (MSG message; PeekMessageW(&message, nullptr, 0, 0, PM_REMOVE);) {
            if (message.message == WM_QUIT) { view->error = E_ABORT; break; }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    hr = view->error;

done:
    if (handler) handler_release(handler);
    free(wide_title);
    free(wide_profile);
    last_error = hr;
    if (SUCCEEDED(hr)) return (uint64_t)(uintptr_t)view;
    if (view && view->refs) norr_web_close((uint64_t)(uintptr_t)view); else free(view);
    return 0;
}

int32_t norr_web_last_error(void) { return last_error; }

int32_t norr_web_navigate(uint64_t handle, const uint8_t *url, size_t len) {
    View *view = (View *)(uintptr_t)handle;
    if (!view || !view->web) return E_HANDLE;
    wchar_t *wide = to_wide(url, len, MAX_URL_BYTES);
    if (!wide) return E_INVALIDARG;
    HRESULT hr = ICoreWebView2_Navigate(view->web, wide);
    free(wide);
    return hr;
}

int32_t norr_web_post_json(uint64_t handle, const uint8_t *json, size_t len) {
    View *view = (View *)(uintptr_t)handle;
    if (!view || !view->web) return E_HANDLE;
    wchar_t *wide = to_wide(json, len, MAX_MESSAGE_BYTES);
    if (!wide) return E_INVALIDARG;
    HRESULT hr = ICoreWebView2_PostWebMessageAsJson(view->web, wide);
    free(wide);
    return hr;
}

void norr_web_stop(int32_t code) { PostQuitMessage(code); }

// Runs until norr_web_stop, the window is closed, or max_ms has passed (then it returns -1).
int32_t norr_web_run(uint32_t max_ms) {
    UINT_PTR timer = SetTimer(nullptr, 0, max_ms, nullptr);
    int32_t code = -1;
    for (MSG message; GetMessageW(&message, nullptr, 0, 0) > 0;) {
        if (message.message == WM_TIMER && !message.hwnd && message.wParam == timer) goto done;
        TranslateMessage(&message);
        DispatchMessageW(&message);
        if (PeekMessageW(&message, nullptr, WM_QUIT, WM_QUIT, PM_REMOVE)) { code = (int32_t)message.wParam; goto done; }
    }
    code = 0;
done:
    KillTimer(nullptr, timer);
    return code;
}
