// WebView2: the pages, and everything they ask for. Each question goes to Blood as an event.
#include "shim.h"
#include <WebView2.h>
#include <shlwapi.h>

using namespace Microsoft::WRL;

enum ViewKind : uint32_t { NORMAL, PRIVATE, PANEL };

struct View {
    uint32_t id = 0, owner = 0, kind = NORMAL;
    HWND host = nullptr; // the panel has a window of its own
    ComPtr<ICoreWebView2Controller> controller;
    ComPtr<ICoreWebView2> web;
    std::map<uint32_t, ComPtr<ICoreWebView2Frame2>> frames;
    std::wstring start_script;                  // the one that can be replaced
    std::vector<ComPtr<ICoreWebView2Deferral>> held; // documents that wait for it
};

struct NewWindow {
    ComPtr<ICoreWebView2NewWindowRequestedEventArgs> args;
    ComPtr<ICoreWebView2Deferral> deferral;
};

struct Download {
    ComPtr<ICoreWebView2DownloadOperation> operation;
    ComPtr<ICoreWebView2DownloadStartingEventArgs> args;
    ComPtr<ICoreWebView2Deferral> deferral;
};

static ComPtr<ICoreWebView2Environment> engine;
static std::map<uint32_t, std::unique_ptr<View>> views;
static std::map<uint32_t, NewWindow> new_windows;
static std::map<uint32_t, Download> downloads;
static uint32_t last_id; // for frames, new windows and downloads
static std::string own_page; // what the last ASK_LOAD should be answered with

// The page that is made before anybody knows what it is for. It has not been anywhere.
static struct {
    bool wanted, there; // `there` when the engine has answered
    uint32_t owner;     // the frame that asked for the early page
    uint32_t id;        // the tab that has asked for it, or 0
    HRESULT hr;
    ComPtr<ICoreWebView2Controller> controller;
} spare;

constexpr size_t MAX_MESSAGE = 5 << 20;
constexpr uint32_t MAX_FRAMES = 1000;

template <class T, class S> static ComPtr<T> as(const ComPtr<S> &from) {
    ComPtr<T> to;
    if (from) from.As(&to);
    return to;
}

template <class T, class S> static ComPtr<T> as(S *from) {
    ComPtr<T> to;
    if (from) from->QueryInterface(IID_PPV_ARGS(&to));
    return to;
}

// The text that a COM getter gives, or nothing.
template <class T, class M> static std::string text_of(T *from, M get) {
    LPWSTR text = nullptr;
    return from && SUCCEEDED((from->*get)(&text)) ? taken(text) : std::string();
}

template <class T, class M> static bool flag_of(T *from, M get) {
    BOOL value = FALSE;
    return from && SUCCEEDED((from->*get)(&value)) && value;
}

static View *find(uint32_t id) {
    auto at = views.find(id);
    return at == views.end() ? nullptr : at->second.get();
}

uint32_t owner_of_view(uint32_t id) {
    auto *view = find(id);
    return view ? view->owner : 0;
}

static ICoreWebView2 *page_of(uint32_t id) {
    View *view = find(id);
    return view ? view->web.Get() : nullptr;
}

static ComPtr<ICoreWebView2Profile> profile_of(uint32_t id) {
    ComPtr<ICoreWebView2Profile> profile;
    if (auto web = as<ICoreWebView2_13>(page_of(id))) web->get_Profile(&profile);
    return profile;
}

// ── Requests ────────────────────────────────────────────────────────────────────────────────

enum Verdict : int64_t { PASS, BLOCKED, NOT_PRIVATE, OWN_PAGE, HOLD };

static void refuse(ICoreWebView2WebResourceRequestedEventArgs *args, LPCWSTR reason) {
    ComPtr<ICoreWebView2WebResourceResponse> response;
    if (SUCCEEDED(engine->CreateWebResourceResponse(nullptr, 403, reason, L"Cache-Control: no-store\r\nContent-Length: 0", &response))) args->put_Response(response.Get());
}

static void request(uint32_t id, ICoreWebView2WebResourceRequestedEventArgs *args) {
    View *view = find(id);
    ComPtr<ICoreWebView2WebResourceRequest> asked;
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_OTHER;
    if (!view || FAILED(args->get_Request(&asked))) return;
    args->get_ResourceContext(&context);
    bool get = context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT && text_of(asked.Get(), &ICoreWebView2WebResourceRequest::get_Method) == "GET";
    std::string url = text_of(asked.Get(), &ICoreWebView2WebResourceRequest::get_Uri);
    switch (ask({.kind = ON_ASK_LOAD, .view = id, .a = context, .b = get}, url)) {
    case BLOCKED: refuse(args, L"Blocked by Norr"); break;
    case NOT_PRIVATE: refuse(args, L"Private browsing required"); break;
    case OWN_PAGE: {
        ComPtr<IStream> body;
        body.Attach(SHCreateMemStream((const BYTE *)own_page.data(), (UINT)own_page.size()));
        ComPtr<ICoreWebView2WebResourceResponse> response;
        if (SUCCEEDED(engine->CreateWebResourceResponse(body.Get(), 200, L"OK",
                                                        L"Content-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nX-Frame-Options: DENY\r\n"
                                                        L"X-Content-Type-Options: nosniff",
                                                        &response))) args->put_Response(response.Get());
        break;
    }
    case HOLD: {
        ComPtr<ICoreWebView2Deferral> deferral;
        if ((view = find(id)) && SUCCEEDED(args->GetDeferral(&deferral))) view->held.push_back(deferral);
        break;
    }
    }
}

static void release_held(View *view) {
    auto held = std::move(view->held);
    view->held.clear();
    for (auto &deferral : held) deferral->Complete();
}

// ── Messages and frames ─────────────────────────────────────────────────────────────────────

static void message(uint32_t id, uint32_t frame, ICoreWebView2WebMessageReceivedEventArgs *args) {
    std::string source = text_of(args, &ICoreWebView2WebMessageReceivedEventArgs::get_Source);
    LPWSTR raw = nullptr;
    bool plain = SUCCEEDED(args->TryGetWebMessageAsString(&raw));
    if (!plain && FAILED(args->get_WebMessageAsJson(&raw))) return;
    if (!raw) return;
    // A page can send anything, so the size is checked before the text is converted.
    size_t units = wcsnlen(raw, MAX_MESSAGE + 1);
    bool fits = units <= MAX_MESSAGE;
    auto text = fits ? std::make_unique<PrivateText>(raw, units) : nullptr;
    size_t wipe = units * sizeof(wchar_t);
    if (!fits) {
        // Even a refused message may contain a password. Ask the allocator
        // for its full extent without scanning unbounded input.
        ComPtr<IMalloc> allocator;
        if (SUCCEEDED(CoGetMalloc(1, &allocator))) {
            size_t size = allocator->GetSize(raw);
            if (size != SIZE_MAX && size > wipe) wipe = size;
        }
    }
    SecureZeroMemory(raw, wipe);
    CoTaskMemFree(raw);
    ask_web({.kind = ON_MESSAGE, .view = id, .a = !fits ? 2 : plain, .b = frame}, std::move(text), std::move(source));
}

enum FrameNews : int64_t { FRAME_NEW, FRAME_GONE, FRAME_LOADING };

static void watch_frame(uint32_t id, ICoreWebView2Frame *created) {
    View *view = find(id);
    auto frame = as<ICoreWebView2Frame2>(created);
    if (!view || !frame || view->frames.size() >= MAX_FRAMES) {
        // Blood counts the frames before it lets a page sleep, so a missing one must be noticed.
        ask({.kind = ON_FRAME, .view = id, .a = 0, .b = FRAME_NEW});
        return;
    }
    uint32_t number = ++last_id;
    EventRegistrationToken token;
    view->frames[number] = frame;
    frame->add_Destroyed(Callback<ICoreWebView2FrameDestroyedEventHandler>([=](ICoreWebView2Frame *, IUnknown *) {
        if (View *v = find(id)) v->frames.erase(number);
        ask({.kind = ON_FRAME, .view = id, .a = number, .b = FRAME_GONE});
        return S_OK;
    }).Get(), &token);
    frame->add_ContentLoading(Callback<ICoreWebView2FrameContentLoadingEventHandler>([=](ICoreWebView2Frame *, ICoreWebView2ContentLoadingEventArgs *) {
        ask({.kind = ON_FRAME, .view = id, .a = number, .b = FRAME_LOADING});
        return S_OK;
    }).Get(), &token);
    frame->add_WebMessageReceived(Callback<ICoreWebView2FrameWebMessageReceivedEventHandler>([=](ICoreWebView2Frame *, ICoreWebView2WebMessageReceivedEventArgs *args) {
        message(id, number, args);
        return S_OK;
    }).Get(), &token);
    if (auto parent = as<ICoreWebView2Frame7>(frame)) {
        parent->add_FrameCreated(Callback<ICoreWebView2FrameChildFrameCreatedEventHandler>([=](ICoreWebView2Frame *, ICoreWebView2FrameCreatedEventArgs *args) {
            ComPtr<ICoreWebView2Frame> child;
            if (SUCCEEDED(args->get_Frame(&child))) watch_frame(id, child.Get());
            return S_OK;
        }).Get(), &token);
    }
    ask({.kind = ON_FRAME, .view = id, .a = number, .b = FRAME_NEW});
}

// ── Downloads ───────────────────────────────────────────────────────────────────────────────

static void download_news(uint32_t number) {
    auto at = downloads.find(number);
    if (at == downloads.end()) return;
    ComPtr<ICoreWebView2DownloadOperation> op = at->second.operation;
    COREWEBVIEW2_DOWNLOAD_STATE state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
    INT64 received = 0;
    op->get_State(&state);
    op->get_BytesReceived(&received);
    if (state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED) downloads.erase(at);
    ask({.kind = ON_SAVING, .a = number, .b = state, .c = received}, text_of(op.Get(), &ICoreWebView2DownloadOperation::get_ResultFilePath));
}

static HRESULT download(uint32_t id, ICoreWebView2DownloadStartingEventArgs *args) {
    ComPtr<ICoreWebView2DownloadOperation> op;
    HRESULT hr = args->get_DownloadOperation(&op);
    if (FAILED(hr)) return hr;
    uint32_t number = ++last_id;
    EventRegistrationToken token;
    hr = op->add_StateChanged(Callback<ICoreWebView2StateChangedEventHandler>([=](ICoreWebView2DownloadOperation *, IUnknown *) {
        download_news(number);
        return S_OK;
    }).Get(), &token);
    if (FAILED(hr)) return hr;
    downloads[number] = {op, nullptr, nullptr};
    if (ask({.kind = ON_ASK_SAVE, .view = id, .a = number}, text_of(args, &ICoreWebView2DownloadStartingEventArgs::get_ResultFilePath),
            text_of(op.Get(), &ICoreWebView2DownloadOperation::get_Uri))) {
        auto &entry = downloads[number];
        if (SUCCEEDED(args->GetDeferral(&entry.deferral))) entry.args = args;
    }
    return S_OK;
}

enum DownloadAct { REFUSE, SAVE_AT, PAUSE, RESUME, STOP_DOWNLOAD };

extern "C" bool nw_download(uint32_t number, uint32_t act, const uint8_t *path, size_t len) {
    auto at = downloads.find(number);
    if (at == downloads.end()) return false;
    Download entry = at->second;
    at->second.deferral = nullptr;
    at->second.args = nullptr;
    HRESULT hr = E_FAIL;
    switch (act) {
    case REFUSE:
        downloads.erase(at);
        hr = entry.args ? entry.args->put_Cancel(TRUE) : entry.operation->Cancel();
        break;
    case SAVE_AT: hr = entry.args ? entry.args->put_ResultFilePath(wide(path, len).c_str()) : E_FAIL; break;
    case PAUSE: hr = entry.operation->Pause(); break;
    case RESUME: hr = entry.operation->Resume(); break;
    case STOP_DOWNLOAD: hr = entry.operation->Cancel(); break;
    }
    if (entry.deferral) entry.deferral->Complete();
    return SUCCEEDED(hr);
}

extern "C" bool nw_download_size(uint32_t number, int64_t *received, int64_t *total) {
    auto at = downloads.find(number);
    return at != downloads.end() && SUCCEEDED(at->second.operation->get_BytesReceived(received)) &&
           SUCCEEDED(at->second.operation->get_TotalBytesToReceive(total));
}

// ── A new page ──────────────────────────────────────────────────────────────────────────────

static void watch(View *view) {
    uint32_t id = view->id;
    bool panel = view->kind == PANEL;
    auto &web = view->web;
    EventRegistrationToken token;
    web->add_NavigationStarting(Callback<ICoreWebView2NavigationStartingEventHandler>([=](ICoreWebView2 *, ICoreWebView2NavigationStartingEventArgs *args) {
        UINT64 number = 0;
        COREWEBVIEW2_NAVIGATION_KIND kind;
        args->get_NavigationId(&number);
        auto more = as<ICoreWebView2NavigationStartingEventArgs3>(args);
        int64_t how = more && SUCCEEDED(more->get_NavigationKind(&kind)) ? kind : -1;
        if (ask({.kind = ON_ASK_GO, .view = id, .a = (int64_t)number, .b = flag_of(args, &ICoreWebView2NavigationStartingEventArgs::get_IsRedirected), .c = how},
                text_of(args, &ICoreWebView2NavigationStartingEventArgs::get_Uri))) args->put_Cancel(TRUE);
        return S_OK;
    }).Get(), &token);
    web->add_WebMessageReceived(Callback<ICoreWebView2WebMessageReceivedEventHandler>([=](ICoreWebView2 *, ICoreWebView2WebMessageReceivedEventArgs *args) {
        message(id, 0, args);
        return S_OK;
    }).Get(), &token);
    web->add_NewWindowRequested(Callback<ICoreWebView2NewWindowRequestedEventHandler>([=](ICoreWebView2 *, ICoreWebView2NewWindowRequestedEventArgs *args) {
        ComPtr<ICoreWebView2Deferral> deferral;
        std::string url = text_of(args, &ICoreWebView2NewWindowRequestedEventArgs::get_Uri);
        bool user = flag_of(args, &ICoreWebView2NewWindowRequestedEventArgs::get_IsUserInitiated);
        uint32_t number = ++last_id;
        args->put_Handled(TRUE);
        if (panel || !user || FAILED(args->GetDeferral(&deferral))) return S_OK;
        new_windows[number] = {args, deferral};
        if (!ask({.kind = ON_ASK_WINDOW, .view = id, .a = number}, url)) {
            new_windows.erase(number);
            deferral->Complete();
        }
        return S_OK;
    }).Get(), &token);
    if (panel) return;

    web->add_SourceChanged(Callback<ICoreWebView2SourceChangedEventHandler>([=](ICoreWebView2 *from, ICoreWebView2SourceChangedEventArgs *args) {
        ask({.kind = ON_SOURCE, .view = id, .a = flag_of(args, &ICoreWebView2SourceChangedEventArgs::get_IsNewDocument)}, text_of(from, &ICoreWebView2::get_Source));
        return S_OK;
    }).Get(), &token);
    web->add_HistoryChanged(Callback<ICoreWebView2HistoryChangedEventHandler>([=](ICoreWebView2 *from, IUnknown *) {
        ask({.kind = ON_HISTORY, .view = id, .a = flag_of(from, &ICoreWebView2::get_CanGoBack), .b = flag_of(from, &ICoreWebView2::get_CanGoForward)});
        return S_OK;
    }).Get(), &token);
    web->add_DocumentTitleChanged(Callback<ICoreWebView2DocumentTitleChangedEventHandler>([=](ICoreWebView2 *from, IUnknown *) {
        ask({.kind = ON_TITLE, .view = id}, text_of(from, &ICoreWebView2::get_DocumentTitle));
        return S_OK;
    }).Get(), &token);
    web->add_NavigationCompleted(Callback<ICoreWebView2NavigationCompletedEventHandler>([=](ICoreWebView2 *from, ICoreWebView2NavigationCompletedEventArgs *args) {
        UINT64 number = 0;
        args->get_NavigationId(&number);
        ask({.kind = ON_LOADED, .view = id, .a = (int64_t)number, .b = flag_of(args, &ICoreWebView2NavigationCompletedEventArgs::get_IsSuccess)},
            text_of(from, &ICoreWebView2::get_Source));
        return S_OK;
    }).Get(), &token);
    web->add_ContentLoading(Callback<ICoreWebView2ContentLoadingEventHandler>([=](ICoreWebView2 *, ICoreWebView2ContentLoadingEventArgs *args) {
        UINT64 number = 0;
        args->get_NavigationId(&number);
        ask({.kind = ON_CONTENT, .view = id, .a = (int64_t)number});
        return S_OK;
    }).Get(), &token);
    web->add_WindowCloseRequested(Callback<ICoreWebView2WindowCloseRequestedEventHandler>([=](ICoreWebView2 *, IUnknown *) {
        ask({.kind = ON_SHUT, .view = id});
        return S_OK;
    }).Get(), &token);
    web->add_ContainsFullScreenElementChanged(Callback<ICoreWebView2ContainsFullScreenElementChangedEventHandler>([=](ICoreWebView2 *from, IUnknown *) {
        ask({.kind = ON_FULL, .view = id, .a = flag_of(from, &ICoreWebView2::get_ContainsFullScreenElement)});
        return S_OK;
    }).Get(), &token);
    web->add_ProcessFailed(Callback<ICoreWebView2ProcessFailedEventHandler>([=](ICoreWebView2 *, ICoreWebView2ProcessFailedEventArgs *args) {
        COREWEBVIEW2_PROCESS_FAILED_KIND kind = COREWEBVIEW2_PROCESS_FAILED_KIND_UNKNOWN_PROCESS_EXITED;
        args->get_ProcessFailedKind(&kind);
        ask({.kind = ON_FAILED, .view = id, .a = kind});
        return S_OK;
    }).Get(), &token);
    web->add_PermissionRequested(Callback<ICoreWebView2PermissionRequestedEventHandler>([=](ICoreWebView2 *, ICoreWebView2PermissionRequestedEventArgs *args) {
        COREWEBVIEW2_PERMISSION_KIND kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
        args->get_PermissionKind(&kind);
        if (!ask({.kind = ON_ASK_RIGHT, .view = id, .a = kind})) return S_OK;
        // The answer follows the setting, so nothing is stored for the site.
        if (auto more = as<ICoreWebView2PermissionRequestedEventArgs3>(args)) more->put_SavesInProfile(FALSE);
        return args->put_State(COREWEBVIEW2_PERMISSION_STATE_DENY);
    }).Get(), &token);
    web->add_WebResourceRequested(Callback<ICoreWebView2WebResourceRequestedEventHandler>([=](ICoreWebView2 *, ICoreWebView2WebResourceRequestedEventArgs *args) {
        request(id, args);
        return S_OK;
    }).Get(), &token);
    if (auto more = as<ICoreWebView2_22>(web)) {
        more->AddWebResourceRequestedFilterWithRequestSourceKinds(L"*", COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL);
    } else {
        web->AddWebResourceRequestedFilter(L"*", COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL);
    }
    if (auto more = as<ICoreWebView2_2>(web)) {
        more->add_DOMContentLoaded(Callback<ICoreWebView2DOMContentLoadedEventHandler>([=](ICoreWebView2 *from, ICoreWebView2DOMContentLoadedEventArgs *args) {
            UINT64 number = 0;
            args->get_NavigationId(&number);
            ask({.kind = ON_DOM, .view = id, .a = (int64_t)number}, text_of(from, &ICoreWebView2::get_Source));
            return S_OK;
        }).Get(), &token);
    }
    if (auto more = as<ICoreWebView2_4>(web)) {
        more->add_DownloadStarting(Callback<ICoreWebView2DownloadStartingEventHandler>([=](ICoreWebView2 *, ICoreWebView2DownloadStartingEventArgs *args) {
            return download(id, args);
        }).Get(), &token);
        more->add_FrameCreated(Callback<ICoreWebView2FrameCreatedEventHandler>([=](ICoreWebView2 *, ICoreWebView2FrameCreatedEventArgs *args) {
            ComPtr<ICoreWebView2Frame> frame;
            if (SUCCEEDED(args->get_Frame(&frame))) watch_frame(id, frame.Get());
            return S_OK;
        }).Get(), &token);
    }
    if (auto more = as<ICoreWebView2_8>(web)) {
        more->add_IsDocumentPlayingAudioChanged(Callback<ICoreWebView2IsDocumentPlayingAudioChangedEventHandler>([=](ICoreWebView2 *from, IUnknown *) {
            auto page = as<ICoreWebView2_8>(from);
            ask({.kind = ON_SOUND, .view = id, .a = flag_of(page.Get(), &ICoreWebView2_8::get_IsDocumentPlayingAudio)});
            return S_OK;
        }).Get(), &token);
    }
    if (auto more = as<ICoreWebView2_15>(web)) {
        more->add_FaviconChanged(Callback<ICoreWebView2FaviconChangedEventHandler>([=](ICoreWebView2 *, IUnknown *) {
            ask({.kind = ON_ICON, .view = id, .a = -1});
            return S_OK;
        }).Get(), &token);
    }
    view->controller->add_GotFocus(Callback<ICoreWebView2FocusChangedEventHandler>([=](ICoreWebView2Controller *, IUnknown *) {
        ask({.kind = ON_VIEW_FOCUS, .view = id});
        return S_OK;
    }).Get(), &token);
    view->controller->add_AcceleratorKeyPressed(Callback<ICoreWebView2AcceleratorKeyPressedEventHandler>([=](ICoreWebView2Controller *, ICoreWebView2AcceleratorKeyPressedEventArgs *args) {
        COREWEBVIEW2_KEY_EVENT_KIND kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_UP;
        UINT key = 0;
        args->get_KeyEventKind(&kind);
        args->get_VirtualKey(&key);
        if (kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN) return S_OK;
        int64_t held = (GetKeyState(VK_CONTROL) < 0 ? 1 : 0) | (GetKeyState(VK_SHIFT) < 0 ? 2 : 0) | (GetKeyState(VK_MENU) < 0 ? 4 : 0);
        if (ask({.kind = ON_KEY, .view = id, .a = key, .b = held, .c = 2})) args->put_Handled(TRUE);
        return S_OK;
    }).Get(), &token);
}

static HRESULT attach(View *view, ICoreWebView2Controller *controller) {
    if (!controller) return E_POINTER;
    view->controller = controller;
    HRESULT hr = controller->get_CoreWebView2(&view->web);
    if (FAILED(hr)) return hr;
    if (view->kind == PRIVATE) {
        // An address must never reach a page that was to be private but is not.
        auto profile = profile_of(view->id);
        if (!flag_of(profile.Get(), &ICoreWebView2Profile::get_IsInPrivateModeEnabled)) return E_ACCESSDENIED;
    }
    if (auto more = as<ICoreWebView2Controller2>(view->controller)) {
        uint32_t page_color = background_of(view->owner);
        more->put_DefaultBackgroundColor({255, BYTE(page_color >> 16), BYTE(page_color >> 8), BYTE(page_color)});
    }
    ComPtr<ICoreWebView2Settings> settings;
    if (FAILED(hr = view->web->get_Settings(&settings)) || FAILED(hr = settings->put_AreHostObjectsAllowed(FALSE))) return hr;
    if (auto more = as<ICoreWebView2Settings4>(settings)) {
        if (FAILED(hr = more->put_IsPasswordAutosaveEnabled(FALSE)) || FAILED(hr = more->put_IsGeneralAutofillEnabled(FALSE))) return hr;
    }
    if (view->kind == PANEL) {
        settings->put_AreDefaultContextMenusEnabled(FALSE);
        settings->put_AreDefaultScriptDialogsEnabled(FALSE);
        settings->put_AreDevToolsEnabled(FALSE);
        settings->put_IsZoomControlEnabled(FALSE);
        settings->put_IsStatusBarEnabled(FALSE);
        if (auto more = as<ICoreWebView2Settings3>(settings)) more->put_AreBrowserAcceleratorKeysEnabled(FALSE);
        if (auto more = as<ICoreWebView2Controller4>(view->controller)) more->put_AllowExternalDrop(FALSE);
    }
    controller->put_IsVisible(FALSE);
    watch(view);
    return S_OK;
}

// The engine has answered a request for a page.
static void made(uint32_t id, HRESULT hr, ICoreWebView2Controller *controller) {
    View *view = find(id);
    if (!view) {
        if (controller) controller->Close();
        return;
    }
    if (SUCCEEDED(hr)) hr = attach(view, controller);
    ask({.kind = ON_VIEW, .view = id, .a = hr});
}

static void make_spare() {
    HRESULT hr = engine->CreateCoreWebView2Controller(frame_for(spare.owner), Callback<ICoreWebView2CreateCoreWebView2ControllerCompletedHandler>([](HRESULT hr, ICoreWebView2Controller *controller) {
        spare.there = true;
        if (spare.id || !spare.wanted) {
            made(spare.id, hr, controller);
        } else {
            spare.hr = hr;
            spare.controller = controller;
        }
        return S_OK;
    }).Get());
    if (FAILED(hr)) spare.wanted = false;
}

// Starts WebView2 with a profile folder. An ENGINE event tells how it went.
void start_engine(const std::wstring &folder, bool page) {
    spare.owner = frame_id();
    spare.wanted = page;
    HRESULT hr = CreateCoreWebView2EnvironmentWithOptions(nullptr, folder.c_str(), nullptr,
        Callback<ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler>([](HRESULT hr, ICoreWebView2Environment *made) {
            engine = made;
            if (engine && spare.wanted) make_spare();
            ask({.kind = ON_ENGINE, .a = FAILED(hr) ? hr : made ? S_OK : E_POINTER});
            return S_OK;
        }).Get());
    if (FAILED(hr)) ask({.kind = ON_ENGINE, .a = hr});
}

// Closes the page that was made early, unless a tab has got it.
extern "C" void nw_drop_spare(void) {
    if (spare.id) return;
    spare.wanted = false;
    if (spare.controller) spare.controller->Close();
    spare.controller.Reset();
}

extern "C" uint64_t nw_engine_version(uint8_t *out, size_t len) {
    return copy_out(text_of(engine.Get(), &ICoreWebView2Environment::get_BrowserVersionString), out, len);
}

// Asks for a new page with the number that Blood gives it. A VIEW event tells how it went.
extern "C" int32_t nw_view(uint32_t id, uint32_t kind) {
    if (!engine) return E_PENDING;
    if (!id || find(id) || !frame_hwnd()) return E_INVALIDARG;
    auto view = std::make_unique<View>();
    view->id = id;
    view->kind = kind;
    view->owner = frame_id();
    HWND parent = frame_hwnd();
    if (kind == PANEL) {
        parent = view->host = CreateWindowExW(0, L"STATIC", L"", WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS, 0, 0, 400, 450, frame_hwnd(), nullptr, nullptr, nullptr);
        if (!parent) return HRESULT_FROM_WIN32(GetLastError());
    }
    HWND host = view->host;
    views[id] = std::move(view);
    if (kind == NORMAL && spare.wanted && !spare.id && frame_id() == spare.owner) {
        spare.id = id;
        if (spare.there) made(id, spare.hr, std::exchange(spare.controller, nullptr).Get());
        return S_OK;
    }
    auto done = Callback<ICoreWebView2CreateCoreWebView2ControllerCompletedHandler>([=](HRESULT hr, ICoreWebView2Controller *controller) {
        made(id, hr, controller);
        return S_OK;
    });
    HRESULT hr;
    if (kind == PRIVATE) {
        ComPtr<ICoreWebView2ControllerOptions> options;
        auto more = as<ICoreWebView2Environment10>(engine);
        hr = more ? more->CreateCoreWebView2ControllerOptions(&options) : E_NOINTERFACE;
        if (SUCCEEDED(hr)) hr = options->put_ProfileName(L"NorrPrivate");
        if (SUCCEEDED(hr)) hr = options->put_IsInPrivateModeEnabled(TRUE);
        if (SUCCEEDED(hr)) hr = more->CreateCoreWebView2ControllerWithOptions(parent, options.Get(), done.Get());
    } else {
        hr = engine->CreateCoreWebView2Controller(parent, done.Get());
    }
    if (FAILED(hr)) {
        views.erase(id);
        if (host) DestroyWindow(host);
    }
    return hr;
}

extern "C" void nw_close(uint32_t id) {
    auto at = views.find(id);
    if (at == views.end()) return;
    std::unique_ptr<View> view = std::move(at->second);
    views.erase(at);
    release_held(view.get());
    if (view->controller) view->controller->Close();
    if (view->host) DestroyWindow(view->host);
}

void close_frame_views(uint32_t owner) {
    if (spare.owner == owner) nw_drop_spare();
    std::vector<uint32_t> ids;
    for (auto &[id, view] : views)
        if (view->owner == owner) ids.push_back(id);
    for (uint32_t id : ids)
        if (owner_of_view(id) == owner) nw_close(id);
}

// Keep the same controller, navigation and profile. A pending creation still belongs
// to the original HWND. Blood can wait for its VIEW event and try again.
extern "C" bool nw_reparent(uint32_t id, uint32_t owner) {
    HWND window = frame_for(owner);
    auto *view = find(id);
    if (!window || !view || view->host || !view->controller) return false;
    if (view->owner == owner) return true;
    auto controller = view->controller;
    if (FAILED(controller->put_ParentWindow(window))) return false;
    view = find(id);
    if (!view || view->controller.Get() != controller.Get()) return false;
    view->owner = owner;
    controller->NotifyParentWindowPositionChanged();
    return true;
}

// ── What Blood can do with a page ───────────────────────────────────────────────────────────

extern "C" bool nw_go(uint32_t id, const uint8_t *url, size_t len) {
    ICoreWebView2 *web = page_of(id);
    return web && SUCCEEDED(web->Navigate(wide(url, len).c_str()));
}

extern "C" bool nw_html(uint32_t id, const uint8_t *html, size_t len) {
    ICoreWebView2 *web = page_of(id);
    return web && SUCCEEDED(web->NavigateToString(wide(html, len).c_str()));
}

enum PageAct { BACK, FORWARD, RELOAD, STOP, FIND, PRINT, FOCUS_PAGE, DEV_TOOLS };

extern "C" bool nw_act(uint32_t id, uint32_t act) {
    View *view = find(id);
    if (!view || !view->web) return false;
    auto &web = view->web;
    HRESULT hr = E_NOTIMPL;
    switch (act) {
    case BACK: hr = web->GoBack(); break;
    case FORWARD: hr = web->GoForward(); break;
    case RELOAD: hr = web->Reload(); break;
    case STOP: hr = web->Stop(); break;
    case FIND: {
        auto env = as<ICoreWebView2Environment15>(engine);
        auto page = as<ICoreWebView2_28>(web);
        ComPtr<ICoreWebView2FindOptions> options;
        ComPtr<ICoreWebView2Find> search;
        if (env && page && SUCCEEDED(hr = env->CreateFindOptions(&options)) && SUCCEEDED(hr = page->get_Find(&search)))
            hr = search->Start(options.Get(), Callback<ICoreWebView2FindStartCompletedHandler>([](HRESULT) { return S_OK; }).Get());
        break;
    }
    case PRINT:
        if (auto page = as<ICoreWebView2_16>(web)) hr = page->ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER);
        break;
    case FOCUS_PAGE: hr = view->controller->MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC); break;
    case DEV_TOOLS: hr = web->OpenDevToolsWindow(); break;
    }
    return SUCCEEDED(hr);
}

extern "C" bool nw_place(uint32_t id, int32_t x, int32_t y, int32_t w, int32_t h, int32_t corner) {
    View *view = find(id);
    if (!view || !view->controller) return false;
    if (!view->host) return SUCCEEDED(view->controller->put_Bounds({x, y, x + w, y + h}));
    HRGN region = corner > 0 ? CreateRoundRectRgn(0, 0, w + 1, h + 1, corner, corner) : nullptr;
    if (!SetWindowRgn(view->host, region, TRUE) && region) DeleteObject(region);
    bool done = SUCCEEDED(view->controller->put_Bounds({0, 0, w, h}));
    SetWindowPos(view->host, HWND_TOP, x, y, w, h, SWP_SHOWWINDOW | SWP_NOACTIVATE);
    return done;
}

extern "C" bool nw_visible(uint32_t id, bool on) {
    View *view = find(id);
    return view && view->controller && SUCCEEDED(view->controller->put_IsVisible(on));
}

void views_moved() {
    // A COM call may dispatch another window message. Keep no iterators across it.
    std::vector<ComPtr<ICoreWebView2Controller>> moved;
    for (auto &[id, view] : views)
        if (view->owner == frame_id() && view->controller) moved.push_back(view->controller);
    for (auto &controller : moved) controller->NotifyParentWindowPositionChanged();
}

extern "C" uint64_t nw_source(uint32_t id, uint8_t *out, size_t len) { return copy_out(text_of(page_of(id), &ICoreWebView2::get_Source), out, len); }

// The engine owns the read-only callback buffer. Our copy is wiped after delivery.
static void json_done(uint32_t id, uint32_t tag, HRESULT hr, LPCWSTR json) {
    size_t units = json ? wcsnlen(json, MAX_MESSAGE + 1) : 0;
    bool fits = SUCCEEDED(hr) && json && units <= MAX_MESSAGE;
    auto text = fits ? std::make_unique<PrivateText>(json, units) : nullptr;
    ask_web({.kind = ON_DONE, .view = id, .a = tag, .b = fits}, std::move(text), {});
}

// Runs a script in a page or one of its frames. With a tag, a DONE event has what it gave.
extern "C" bool nw_run(uint32_t id, uint32_t frame, uint32_t tag, const uint8_t *script, size_t len) {
    View *view = find(id);
    if (!view || !view->web) return false;
    std::wstring js = wide(script, len);
    ComPtr<ICoreWebView2ExecuteScriptCompletedHandler> done;
    if (tag) done = Callback<ICoreWebView2ExecuteScriptCompletedHandler>([=](HRESULT hr, LPCWSTR json) {
        json_done(id, tag, hr, json);
        return S_OK;
    });
    if (!frame) return SUCCEEDED(view->web->ExecuteScript(js.c_str(), done.Get()));
    auto at = view->frames.find(frame);
    return at != view->frames.end() && SUCCEEDED(at->second->ExecuteScript(js.c_str(), done.Get()));
}

// A password may appear in a JSON value sent to a panel or to an isolated
// JavaScript world. The caller owns the UTF-8 bytes and clears them separately.
struct PrivateWide {
    std::vector<wchar_t> text;
    PrivateWide(const uint8_t *bytes, size_t len) {
        if (!bytes || !len || len > INT_MAX || memchr(bytes, 0, len)) return;
        int n = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, (const char *)bytes, (int)len, nullptr, 0);
        if (!n) return;
        text.resize((size_t)n + 1);
        if (MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, (const char *)bytes, (int)len, text.data(), n) != n) text[0] = 0;
    }
    PrivateWide(const PrivateWide &) = delete;
    PrivateWide &operator=(const PrivateWide &) = delete;
    ~PrivateWide() { if (!text.empty()) SecureZeroMemory(text.data(), text.size() * sizeof(wchar_t)); }
    bool valid() const { return !text.empty() && text.front(); }
};

extern "C" bool nw_post(uint32_t id, const uint8_t *json, size_t len) {
    ICoreWebView2 *web = page_of(id);
    if (!web) return false;
    PrivateWide value(json, len);
    return value.valid() && SUCCEEDED(web->PostWebMessageAsJson(value.text.data()));
}

// A script that every new document starts with. The one in slot 1 replaces the one before it, and
// a DONE event tells when it is in place.
extern "C" bool nw_start_script(uint32_t id, uint32_t slot, uint32_t tag, const uint8_t *script, size_t len) {
    View *view = find(id);
    if (!view || !view->web) return false;
    std::wstring js = wide(script, len);
    if (!slot) return SUCCEEDED(view->web->AddScriptToExecuteOnDocumentCreated(js.c_str(), nullptr));
    if (!view->start_script.empty()) view->web->RemoveScriptToExecuteOnDocumentCreated(view->start_script.c_str());
    view->start_script.clear();
    return SUCCEEDED(view->web->AddScriptToExecuteOnDocumentCreated(js.c_str(), Callback<ICoreWebView2AddScriptToExecuteOnDocumentCreatedCompletedHandler>([=](HRESULT hr, LPCWSTR name) {
        if (View *v = find(id)) {
            if (SUCCEEDED(hr) && name) v->start_script = name;
            ask({.kind = ON_DONE, .view = id, .a = tag, .b = SUCCEEDED(hr)});
        }
        return S_OK;
    }).Get()));
}

// Lets the documents go that were held back with the answer 4 to ASK_LOAD.
extern "C" void nw_release(uint32_t id) {
    if (View *view = find(id)) release_held(view);
}

// The page to answer an ASK_LOAD with, together with the answer 3.
extern "C" void nw_own_page(const uint8_t *html, size_t len) { own_page.assign((const char *)html, len); }

// Gives a page's request for a new window to a page that has not loaded anything yet. With no page
// the request is turned down.
extern "C" bool nw_adopt(uint32_t number, uint32_t id) {
    auto at = new_windows.find(number);
    if (at == new_windows.end()) return false;
    NewWindow entry = at->second;
    new_windows.erase(at);
    ICoreWebView2 *web = page_of(id);
    bool done = web && SUCCEEDED(entry.args->put_NewWindow(web));
    entry.deferral->Complete();
    return done;
}

// Sets the zoom unless `value` is 0, and gives what it is.
extern "C" double nw_zoom(uint32_t id, double value) {
    View *view = find(id);
    double now = 1;
    if (!view || !view->controller) return now;
    if (value > 0) view->controller->put_ZoomFactor(value);
    view->controller->get_ZoomFactor(&now);
    return now;
}

extern "C" void nw_mute(uint32_t id, bool on) {
    if (auto web = as<ICoreWebView2_8>(page_of(id))) web->put_IsMuted(on);
}

extern "C" bool nw_low_memory(uint32_t id, bool on) {
    auto web = as<ICoreWebView2_19>(page_of(id));
    return web && SUCCEEDED(web->put_MemoryUsageTargetLevel(on ? COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW : COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL));
}

// Puts a hidden page to sleep. An ASLEEP event tells how it went.
extern "C" bool nw_sleep(uint32_t id, uint32_t tag) {
    auto web = as<ICoreWebView2_3>(page_of(id));
    return web && SUCCEEDED(web->TrySuspend(Callback<ICoreWebView2TrySuspendCompletedHandler>([=](HRESULT hr, BOOL ok) {
        ask({.kind = ON_ASLEEP, .view = id, .a = tag, .b = SUCCEEDED(hr) && ok});
        return S_OK;
    }).Get()));
}

extern "C" void nw_wake(uint32_t id) {
    if (auto web = as<ICoreWebView2_3>(page_of(id))) web->Resume();
}

extern "C" bool nw_sleeping(uint32_t id) { return flag_of(as<ICoreWebView2_3>(page_of(id)).Get(), &ICoreWebView2_3::get_IsSuspended); }

static bool call(uint32_t id, uint32_t tag, LPCWSTR method, LPCWSTR params) {
    ICoreWebView2 *web = page_of(id);
    return web && SUCCEEDED(web->CallDevToolsProtocolMethod(method, params,
        Callback<ICoreWebView2CallDevToolsProtocolMethodCompletedHandler>([=](HRESULT hr, LPCWSTR json) {
            json_done(id, tag, hr, json);
            return S_OK;
        }).Get()));
}

// Uses only this WebView's own protocol endpoint. Blood supplies the method,
// parameters and request tag and checks the current document at every step.
extern "C" bool nw_call(uint32_t id, uint32_t tag, const uint8_t *method, size_t method_len, const uint8_t *params, size_t len) {
    if (method_len > 256 || len > MAX_MESSAGE) return false;
    PrivateWide name(method, method_len), data(params, len);
    return name.valid() && data.valid() && call(id, tag, name.text.data(), data.text.data());
}

// Asks for the list of pages that back and forward lead to. A DONE event has it as JSON.
extern "C" bool nw_steps(uint32_t id, uint32_t tag) {
    return call(id, tag, L"Page.getNavigationHistory", L"{}");
}

// Asks for the site's icon. An ICON event has the pixels. False when the site has none.
extern "C" bool nw_icon(uint32_t id, uint32_t tag) {
    auto web = as<ICoreWebView2_15>(page_of(id));
    if (!web || text_of(web.Get(), &ICoreWebView2_15::get_FaviconUri).empty()) return false;
    return SUCCEEDED(web->GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, Callback<ICoreWebView2GetFaviconCompletedHandler>([=](HRESULT hr, IStream *stream) {
        std::string rgba(32 * 32 * 4, '\0');
        if (FAILED(hr)) return S_OK;
        if (!decode_icon(stream, (uint8_t *)rgba.data())) rgba.clear();
        ask({.kind = ON_ICON, .view = id, .a = tag}, rgba);
        return S_OK;
    }).Get()));
}

// ── What all pages share ────────────────────────────────────────────────────────────────────

extern "C" void nw_profile(uint32_t id, uint32_t scheme, const uint8_t *folder, size_t len) {
    auto profile = profile_of(id);
    if (!profile) return;
    profile->put_PreferredColorScheme((COREWEBVIEW2_PREFERRED_COLOR_SCHEME)scheme);
    if (len) profile->put_DefaultDownloadFolderPath(wide(folder, len).c_str());
}

// Forgets stored data: 1 history, 2 everything that sites have stored, 4 the cache. `from` is
// seconds since 1970, and 0 means everything. A DONE event tells how it went.
extern "C" bool nw_forget(uint32_t id, uint32_t kinds, double from, uint32_t tag) {
    auto profile = as<ICoreWebView2Profile2>(profile_of(id));
    if (!profile) return false;
    uint32_t what = (kinds & 1 ? COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY : 0) | (kinds & 2 ? COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_SITE : 0) |
                    (kinds & 4 ? COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE : 0);
    auto done = Callback<ICoreWebView2ClearBrowsingDataCompletedHandler>([=](HRESULT hr) {
        ask({.kind = ON_DONE, .view = id, .a = tag, .b = SUCCEEDED(hr)});
        return S_OK;
    });
    if (from <= 0) return SUCCEEDED(profile->ClearBrowsingData((COREWEBVIEW2_BROWSING_DATA_KINDS)what, done.Get()));
    FILETIME now;
    GetSystemTimeAsFileTime(&now);
    double to = (double(uint64_t(now.dwHighDateTime) << 32 | now.dwLowDateTime) - 116444736e9) / 1e7 + 60;
    return SUCCEEDED(profile->ClearBrowsingDataInTimeRange((COREWEBVIEW2_BROWSING_DATA_KINDS)what, from, to, done.Get()));
}

// Asks what the user has allowed and denied. The DONE event has a line for each: the kind, 1 when
// it is allowed, and the site.
extern "C" bool nw_rights(uint32_t id, uint32_t tag) {
    auto profile = as<ICoreWebView2Profile4>(profile_of(id));
    return profile && SUCCEEDED(profile->GetNonDefaultPermissionSettings(
        Callback<ICoreWebView2GetNonDefaultPermissionSettingsCompletedHandler>([=](HRESULT hr, ICoreWebView2PermissionSettingCollectionView *list) {
            std::string out;
            UINT32 count = 0;
            if (SUCCEEDED(hr) && list) list->get_Count(&count);
            for (UINT32 i = 0; i < count && i < 300; i++) {
                ComPtr<ICoreWebView2PermissionSetting> item;
                COREWEBVIEW2_PERMISSION_KIND kind;
                COREWEBVIEW2_PERMISSION_STATE state;
                if (FAILED(list->GetValueAtIndex(i, &item)) || FAILED(item->get_PermissionKind(&kind)) || FAILED(item->get_PermissionState(&state))) break;
                out += std::to_string(kind) + (state == COREWEBVIEW2_PERMISSION_STATE_ALLOW ? " 1 " : " 0 ") +
                       text_of(item.Get(), &ICoreWebView2PermissionSetting::get_PermissionOrigin) + '\n';
            }
            ask({.kind = ON_DONE, .view = id, .a = tag, .b = SUCCEEDED(hr)}, out);
            return S_OK;
        }).Get()));
}

extern "C" bool nw_reset_right(uint32_t id, uint32_t kind, const uint8_t *site, size_t len, uint32_t tag) {
    auto profile = as<ICoreWebView2Profile4>(profile_of(id));
    return profile && SUCCEEDED(profile->SetPermissionState((COREWEBVIEW2_PERMISSION_KIND)kind, wide(site, len).c_str(), COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
        Callback<ICoreWebView2SetPermissionStateCompletedHandler>([=](HRESULT hr) {
            ask({.kind = ON_DONE, .view = id, .a = tag, .b = SUCCEEDED(hr)});
            return S_OK;
        }).Get()));
}

void close_everything() {
    nw_drop_spare();
    while (!views.empty()) nw_close(views.begin()->first);
    new_windows.clear();
    downloads.clear();
    engine.Reset();
}
