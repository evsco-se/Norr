// The window, its address field and menu, the mouse and the keyboard, drag and drop, and dialogs.
#include "shim.h"
#include <commctrl.h>
#include <dwmapi.h>
#include <ole2.h>
#include <shellapi.h>
#include <shobjidl.h>
#include <windowsx.h>
#include <deque>

HWND frame_window, menu_window;
uint32_t page_color = 0x171821;

static HWND field, tips;
static HFONT field_font;
static HBRUSH field_brush, page_brush;
static uint32_t field_back = 0x171923, field_ink = 0xe5e4f2;
static bool quiet_field; // while Blood itself changes the text
static RECT page;        // where the web page is; the rest is drawn by Blood
static bool full_screen, letting_go;
static WINDOWPLACEMENT before_full;
static HDC paint_dc;

constexpr UINT WM_WORK = WM_APP + 1, WM_LATER = WM_APP + 2;
constexpr UINT_PTR HANDED_URL = 0x4e424c44;
constexpr size_t MAX_HANDED = 16384;
constexpr const wchar_t *FRAME_CLASS = L"NorrBloodWindow", *MENU_CLASS = L"NorrBloodMenu", *PROFILE_PROP = L"NorrBloodProfile";

// ── Text ────────────────────────────────────────────────────────────────────────────────────

std::wstring wide(const uint8_t *text, size_t len) {
    std::wstring out;
    if (len == 0 || len > INT_MAX) return out;
    int units = MultiByteToWideChar(CP_UTF8, 0, (const char *)text, (int)len, nullptr, 0);
    out.resize(units);
    MultiByteToWideChar(CP_UTF8, 0, (const char *)text, (int)len, out.data(), units);
    return out;
}

// Lone surrogates become U+FFFD, so Blood always receives valid UTF-8.
std::string narrow(const wchar_t *text, size_t len) {
    std::string out;
    if (len == 0 || len > INT_MAX) return out;
    int bytes = WideCharToMultiByte(CP_UTF8, 0, text, (int)len, nullptr, 0, nullptr, nullptr);
    out.resize(bytes);
    WideCharToMultiByte(CP_UTF8, 0, text, (int)len, out.data(), bytes, nullptr, nullptr);
    return out;
}

std::string narrow(const wchar_t *text) { return text ? narrow(text, wcslen(text)) : std::string(); }

std::string taken(wchar_t *text) {
    std::string out = narrow(text);
    CoTaskMemFree(text);
    return out;
}

uint64_t copy_out(const std::string &text, uint8_t *out, size_t len) {
    if (out && len) memcpy(out, text.data(), text.size() < len ? text.size() : len);
    return text.size();
}

COLORREF bgr(uint32_t rgb) { return RGB(rgb >> 16 & 255, rgb >> 8 & 255, rgb & 255); }

// ── Events ──────────────────────────────────────────────────────────────────────────────────

struct Waiting {
    Event event;
    std::string text, more;
};

static void *blood_fiber, *loop_fiber;
static std::deque<Waiting> queue;
static Waiting current;
static bool in_blood = true, over, answerable;
static int64_t answer;

int64_t ask(Event event, std::string text, std::string more, int64_t otherwise) {
    if (over) return otherwise;
    event.text = text.size();
    event.more = more.size();
    if (in_blood) {
        queue.push_back({event, std::move(text), std::move(more)});
        return otherwise;
    }
    current = {event, std::move(text), std::move(more)};
    answer = otherwise;
    answerable = in_blood = true;
    SwitchToFiber(blood_fiber);
    in_blood = false;
    return answer;
}

void on_loop(std::function<void()> work) {
    auto *kept = new std::function<void()>(std::move(work));
    if (!PostMessageW(frame_window, WM_WORK, 0, (LPARAM)kept)) delete kept;
}

static int64_t modifiers() {
    return (GetKeyState(VK_CONTROL) < 0 ? 1 : 0) | (GetKeyState(VK_SHIFT) < 0 ? 2 : 0) | (GetKeyState(VK_MENU) < 0 ? 4 : 0);
}

// The look of dialogs, and the gray text in an empty field, come with version 6 of the controls.
// A program asks for it in a manifest, which Blood does not let us link in. Windows' own shell32
// has one that asks for the same. Each fiber keeps its own choice.
void use_new_controls() {
    static HANDLE context = [] {
        wchar_t shell[MAX_PATH];
        GetSystemDirectoryW(shell, MAX_PATH - 20);
        wcscat_s(shell, L"\\shell32.dll");
        ACTCTXW wanted{.cbSize = sizeof wanted, .dwFlags = ACTCTX_FLAG_RESOURCE_NAME_VALID, .lpSource = shell, .lpResourceName = MAKEINTRESOURCEW(124)};
        return CreateActCtxW(&wanted);
    }();
    ULONG_PTR cookie;
    if (context != INVALID_HANDLE_VALUE) ActivateActCtx(context, &cookie);
}

static void CALLBACK run_loop(void *) {
    use_new_controls();
    for (MSG message; GetMessageW(&message, nullptr, 0, 0) > 0;) {
        bool key = message.message == WM_KEYDOWN || message.message == WM_SYSKEYDOWN;
        if (key && (message.hwnd == frame_window || message.hwnd == field)) {
            if (ask({.kind = ON_KEY, .a = (int64_t)message.wParam, .b = modifiers(), .c = message.hwnd == field})) continue;
        }
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    // A fiber must never return, since that ends the thread.
    over = true;
    for (;;) {
        in_blood = true;
        SwitchToFiber(blood_fiber);
    }
}

extern "C" bool nw_wait(Event *event) {
    answerable = false;
    if (!queue.empty() && !over) {
        current = std::move(queue.front());
        queue.pop_front();
    } else {
        if (over) return false;
        in_blood = false;
        SwitchToFiber(loop_fiber);
        if (over) return false;
    }
    *event = current.event;
    return true;
}

extern "C" void nw_answer(int64_t value) {
    if (answerable) answer = value;
}

extern "C" uint64_t nw_text(uint32_t which, uint8_t *out, size_t len) { return copy_out(which ? current.more : current.text, out, len); }

extern "C" void nw_later(void) { PostMessageW(frame_window, WM_LATER, 0, 0); }

extern "C" void nw_timer(uint32_t id, uint32_t ms) {
    if (ms) SetTimer(frame_window, id, ms, nullptr);
    else KillTimer(frame_window, id);
}

// ── Drag and drop ───────────────────────────────────────────────────────────────────────────

constexpr size_t MAX_DROP_UNITS = 16384;

static FORMATETC global_format(UINT id) { return {(CLIPFORMAT)id, nullptr, DVASPECT_CONTENT, -1, TYMED_HGLOBAL}; }

static std::string dropped_text(IDataObject *data, UINT id) {
    FORMATETC format = global_format(id);
    STGMEDIUM medium{};
    if (FAILED(data->GetData(&format, &medium))) return {};
    std::string out;
    if (auto *text = (const wchar_t *)GlobalLock(medium.hGlobal)) {
        size_t most = GlobalSize(medium.hGlobal) / sizeof(wchar_t);
        out = narrow(text, wcsnlen(text, most < MAX_DROP_UNITS ? most : MAX_DROP_UNITS));
        GlobalUnlock(medium.hGlobal);
    }
    ReleaseStgMedium(&medium);
    return out;
}

// The paths of at most 20 files, with a line feed after each.
static std::string dropped_files(IDataObject *data) {
    FORMATETC format = global_format(CF_HDROP);
    STGMEDIUM medium{};
    if (FAILED(data->GetData(&format, &medium))) return {};
    std::string out;
    auto drop = (HDROP)medium.hGlobal;
    UINT count = DragQueryFileW(drop, UINT_MAX, nullptr, 0);
    for (UINT i = 0; i < count && i < 20; i++) {
        std::wstring name(DragQueryFileW(drop, i, nullptr, 0) + 1, L'\0');
        name.resize(DragQueryFileW(drop, i, name.data(), (UINT)name.size()));
        out += narrow(name.data(), name.size()) + '\n';
    }
    ReleaseStgMedium(&medium);
    return out;
}

class DropTarget : public Microsoft::WRL::RuntimeClass<Microsoft::WRL::RuntimeClassFlags<Microsoft::WRL::ClassicCom>, IDropTarget> {
    bool useful = false;

    void over(POINTL at, DWORD *effect) {
        POINT p{at.x, at.y};
        ScreenToClient(frame_window, &p);
        bool wanted = useful && ask({.kind = ON_DROP_OVER, .a = p.x, .b = p.y});
        *effect &= wanted ? DROPEFFECT_COPY | DROPEFFECT_LINK : DROPEFFECT_NONE;
    }

public:
    STDMETHODIMP DragEnter(IDataObject *data, DWORD, POINTL at, DWORD *effect) override {
        FORMATETC files = global_format(CF_HDROP), text = global_format(CF_UNICODETEXT);
        useful = data->QueryGetData(&files) == S_OK || data->QueryGetData(&text) == S_OK;
        over(at, effect);
        return S_OK;
    }
    STDMETHODIMP DragOver(DWORD, POINTL at, DWORD *effect) override {
        over(at, effect);
        return S_OK;
    }
    STDMETHODIMP DragLeave() override {
        ask({.kind = ON_DROP_LEAVE});
        return S_OK;
    }
    STDMETHODIMP Drop(IDataObject *data, DWORD, POINTL at, DWORD *effect) override {
        over(at, effect);
        POINT p{at.x, at.y};
        ScreenToClient(frame_window, &p);
        if (*effect == DROPEFFECT_NONE) {
            ask({.kind = ON_DROP_LEAVE});
            return S_OK;
        }
        // c tells what the text is: files, a link with its title on the next line, or plain text.
        std::string text = dropped_files(data);
        int64_t what = 0;
        if (text.empty()) { text = dropped_text(data, RegisterClipboardFormatW(L"text/x-moz-url")); what = 1; }
        if (text.empty()) { text = dropped_text(data, RegisterClipboardFormatW(L"UniformResourceLocatorW")); what = 2; }
        if (text.empty()) text = dropped_text(data, CF_UNICODETEXT);
        ask({.kind = ON_DROP, .a = p.x, .b = p.y, .c = what}, text);
        return S_OK;
    }
};

extern "C" bool nw_copy(const uint8_t *text, size_t len) {
    std::wstring value = wide(text, len);
    if (!OpenClipboard(frame_window)) return false;
    bool done = false;
    if (EmptyClipboard()) {
        if (HGLOBAL memory = GlobalAlloc(GMEM_MOVEABLE, (value.size() + 1) * sizeof(wchar_t))) {
            if (void *out = GlobalLock(memory)) {
                memcpy(out, value.c_str(), (value.size() + 1) * sizeof(wchar_t));
                GlobalUnlock(memory);
                done = SetClipboardData(CF_UNICODETEXT, memory) != nullptr;
            }
            if (!done) GlobalFree(memory);
        }
    }
    CloseClipboard();
    return done;
}

// ── The window ──────────────────────────────────────────────────────────────────────────────

static int px(int dip) { return MulDiv(dip, GetDpiForWindow(frame_window), 96); }

static void send_size() {
    RECT r;
    GetClientRect(frame_window, &r);
    int64_t state = (IsZoomed(frame_window) ? 1 : 0) | (IsIconic(frame_window) ? 2 : 0);
    ask({.kind = ON_SIZE, .view = GetDpiForWindow(frame_window), .a = r.right, .b = r.bottom, .c = state});
}

static void set_field_font() {
    HFONT old = field_font;
    field_font = CreateFontW(-px(14), 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
                             CLEARTYPE_QUALITY, 0, L"Segoe UI");
    SendMessageW(field, WM_SETFONT, (WPARAM)field_font, TRUE);
    // Windows only makes the margins of the font when the field already has its size.
    SendMessageW(field, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, MAKELPARAM(px(4), px(4)));
    if (old) DeleteObject(old);
}

static LRESULT hit_test(LPARAM where) {
    POINT p{GET_X_LPARAM(where), GET_Y_LPARAM(where)};
    ScreenToClient(frame_window, &p);
    if (!full_screen && !IsZoomed(frame_window)) {
        RECT r;
        GetClientRect(frame_window, &r);
        int edge = px(5);
        bool left = p.x < edge, right = p.x >= r.right - edge;
        if (p.y < edge) return left ? HTTOPLEFT : right ? HTTOPRIGHT : HTTOP;
        if (p.y >= r.bottom - edge) return left ? HTBOTTOMLEFT : right ? HTBOTTOMRIGHT : HTBOTTOM;
        if (left) return HTLEFT;
        if (right) return HTRIGHT;
    }
    return !full_screen && ask({.kind = ON_HIT, .a = p.x, .b = p.y}) ? HTCAPTION : HTCLIENT;
}

static void paint_frame() {
    PAINTSTRUCT ps;
    HDC dc = BeginPaint(frame_window, &ps);
    RECT exposed;
    if (IntersectRect(&exposed, &ps.rcPaint, &page)) FillRect(dc, &exposed, page_brush);
    RECT all;
    GetClientRect(frame_window, &all);
    RECT top{0, 0, all.right, page.top}, side{0, 0, page.left, all.bottom};
    HDC outer = paint_dc;
    paint_dc = dc;
    for (uint32_t surface : {0u, 2u}) {
        RECT &part = surface ? side : top;
        if (full_screen || !IntersectRect(&exposed, &ps.rcPaint, &part)) continue;
        if (in_blood) draw_saved(surface, dc);
        else ask({.kind = ON_PAINT, .view = surface});
    }
    paint_dc = outer;
    EndPaint(frame_window, &ps);
}

static void pointer(int64_t what, LPARAM at, int64_t button, WPARAM keys = 0) {
    ask({.kind = ON_POINTER, .view = (uint32_t)what, .a = GET_X_LPARAM(at), .b = GET_Y_LPARAM(at), .c = button, .d = keys & MK_SHIFT ? 1 : 0});
}

static void let_go() {
    letting_go = true;
    if (GetCapture() == frame_window) ReleaseCapture();
    letting_go = false;
}

static LRESULT CALLBACK frame_proc(HWND window, UINT message, WPARAM wp, LPARAM lp) {
    switch (message) {
    case WM_NCCALCSIZE:
        if (!wp) break;
        // The whole window is client area. A maximized one is larger than the screen unless told.
        if (IsZoomed(window) && !full_screen) {
            MONITORINFO info{sizeof info};
            if (GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &info)) ((NCCALCSIZE_PARAMS *)lp)->rgrc[0] = info.rcWork;
        }
        return 0;
    case WM_GETMINMAXINFO:
        if (!frame_window) break;
        ((MINMAXINFO *)lp)->ptMinTrackSize = {px(620), px(440)};
        return 0;
    case WM_ERASEBKGND: return 1;
    }
    if (!frame_window || window != frame_window) return DefWindowProcW(window, message, wp, lp);
    switch (message) {
    case WM_NCHITTEST: return hit_test(lp);
    case WM_NCACTIVATE: return DefWindowProcW(window, message, wp, -1); // no frame of its own
    case WM_DPICHANGED: {
        set_field_font();
        auto *r = (const RECT *)lp;
        SetWindowPos(window, nullptr, r->left, r->top, r->right - r->left, r->bottom - r->top, SWP_NOZORDER | SWP_NOACTIVATE);
        send_size();
        return 0;
    }
    case WM_SIZE: send_size(); return 0;
    case WM_MOVE:
        ask({.kind = ON_MOVED});
        views_moved();
        return 0;
    case WM_ACTIVATE:
        ask({.kind = ON_ACTIVE, .a = LOWORD(wp) != WA_INACTIVE});
        break;
    case WM_PAINT: paint_frame(); return 0;
    case WM_CTLCOLOREDIT:
        SetTextColor((HDC)wp, bgr(field_ink));
        SetBkColor((HDC)wp, bgr(field_back));
        return (LRESULT)field_brush;
    case WM_COMMAND:
        if ((HWND)lp != field) break;
        if (HIWORD(wp) == EN_CHANGE && !quiet_field) ask({.kind = ON_TYPED});
        if (HIWORD(wp) == EN_SETFOCUS || HIWORD(wp) == EN_KILLFOCUS) {
            // The click that gives focus also places the caret, so the selection has to wait.
            if (HIWORD(wp) == EN_SETFOCUS) PostMessageW(field, EM_SETSEL, 0, -1);
            ask({.kind = ON_FIELD_FOCUS, .a = HIWORD(wp) == EN_SETFOCUS});
        }
        return 0;
    case WM_MOUSEMOVE: {
        TRACKMOUSEEVENT track{sizeof track, TME_LEAVE, window, 0};
        TrackMouseEvent(&track);
        pointer(MOVE, lp, 0);
        return 0;
    }
    case WM_MOUSELEAVE: pointer(LEAVE, 0, 0); return 0;
    case WM_LBUTTONDOWN: case WM_LBUTTONDBLCLK: case WM_MBUTTONDOWN: case WM_MBUTTONDBLCLK:
        SetCapture(window);
        pointer(DOWN, lp, message == WM_MBUTTONDOWN || message == WM_MBUTTONDBLCLK ? 2 : 0, wp);
        return 0;
    case WM_LBUTTONUP: case WM_MBUTTONUP:
        pointer(UP, lp, message == WM_MBUTTONUP ? 2 : 0, wp);
        let_go();
        return 0;
    case WM_RBUTTONUP: pointer(UP, lp, 1, wp); return 0;
    case WM_XBUTTONUP: pointer(UP, lp, HIWORD(wp) == XBUTTON1 ? 3 : 4, wp); return TRUE;
    case WM_CAPTURECHANGED:
        if (!letting_go) pointer(CANCEL, 0, 0);
        return 0;
    case WM_CANCELMODE: let_go(); pointer(CANCEL, 0, 0); break;
    case WM_MOUSEWHEEL: {
        POINT p{GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        ScreenToClient(window, &p);
        ask({.kind = ON_WHEEL, .a = p.x, .b = p.y, .c = GET_WHEEL_DELTA_WPARAM(wp)});
        return 0;
    }
    case WM_TIMER: ask({.kind = ON_TICK, .a = (int64_t)wp}); return 0;
    case WM_LATER: ask({.kind = ON_LATER}); return 0;
    case WM_WORK: {
        std::unique_ptr<std::function<void()>> work((std::function<void()> *)lp);
        (*work)();
        return 0;
    }
    case WM_COPYDATA: {
        auto *data = (const COPYDATASTRUCT *)lp;
        if (!data || data->dwData != HANDED_URL || !data->lpData || data->cbData > MAX_HANDED) return FALSE;
        std::string text((const char *)data->lpData, data->cbData);
        on_loop([text] { ask({.kind = ON_HANDED}, text); });
        if (IsIconic(window)) ShowWindow(window, SW_RESTORE);
        SetForegroundWindow(window);
        return TRUE;
    }
    case WM_CLOSE: ask({.kind = ON_CLOSE}); return 0;
    case WM_DESTROY: PostQuitMessage(0); return 0;
    }
    return DefWindowProcW(window, message, wp, lp);
}

static ATOM new_class(const wchar_t *name, WNDPROC proc, UINT style) {
    WNDCLASSEXW c{.cbSize = sizeof c, .style = style, .lpfnWndProc = proc, .hInstance = GetModuleHandleW(nullptr)};
    c.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    c.hIcon = LoadIconW(c.hInstance, MAKEINTRESOURCEW(1));
    c.lpszClassName = name;
    return RegisterClassExW(&c);
}

static LRESULT CALLBACK menu_proc(HWND window, UINT message, WPARAM wp, LPARAM lp) {
    auto tell = [&](int64_t what, int64_t button) {
        ask({.kind = ON_MENU, .view = (uint32_t)what, .a = GET_X_LPARAM(lp), .b = GET_Y_LPARAM(lp), .c = button, .d = wp & MK_SHIFT ? 1 : 0});
    };
    switch (message) {
    case WM_PAINT: {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(window, &ps);
        HDC outer = paint_dc;
        paint_dc = dc;
        if (in_blood) draw_saved(1, dc);
        else ask({.kind = ON_PAINT, .view = 1});
        paint_dc = outer;
        EndPaint(window, &ps);
        return 0;
    }
    case WM_ERASEBKGND: return 1;
    case WM_MOUSEACTIVATE: return MA_NOACTIVATE;
    case WM_MOUSEMOVE: {
        TRACKMOUSEEVENT track{sizeof track, TME_LEAVE, window, 0};
        TrackMouseEvent(&track);
        tell(MOVE, 0);
        return 0;
    }
    case WM_MOUSELEAVE: tell(LEAVE, 0); return 0;
    case WM_LBUTTONUP: tell(UP, 0); return 0;
    case WM_MBUTTONUP: tell(UP, 2); return 0;
    case WM_RBUTTONUP: tell(UP, 1); return 0;
    case WM_MOUSEWHEEL: ask({.kind = ON_WHEEL, .view = 1, .c = GET_WHEEL_DELTA_WPARAM(wp)}); return 0;
    }
    return DefWindowProcW(window, message, wp, lp);
}

// The window as it is before anything is known about it: hidden, and without a place.
static HRESULT make_frame() {
    if (frame_window) return S_OK;
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    HRESULT hr = OleInitialize(nullptr);
    if (FAILED(hr)) return hr;
    if (!new_class(FRAME_CLASS, frame_proc, CS_DBLCLKS) || !new_class(MENU_CLASS, menu_proc, 0)) return HRESULT_FROM_WIN32(GetLastError());
    frame_window = CreateWindowExW(WS_EX_APPWINDOW, FRAME_CLASS, L"", WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, 0, 0, 1, 1, nullptr, nullptr,
                                   GetModuleHandleW(nullptr), nullptr);
    return frame_window ? S_OK : HRESULT_FROM_WIN32(GetLastError());
}

// Begins what takes the longest, so that it goes on while Blood reads the profile: the engine, and
// with `page` also a page for the first tab. nw_open tells whether there is a window.
extern "C" void nw_prepare(const uint8_t *folder, size_t len, bool page) {
    if (FAILED(make_frame())) return;
    start_warming();
    start_engine(wide(folder, len), page);
}

// Gives the window its place and what belongs in it, without showing it. A width of 0 lets this
// function choose the place.
extern "C" int32_t nw_open(const uint8_t *title, size_t len, int32_t x, int32_t y, int32_t w, int32_t h, bool dark) {
    HRESULT hr = make_frame();
    if (FAILED(hr)) return hr;
    INITCOMMONCONTROLSEX controls{sizeof controls, ICC_WIN95_CLASSES};
    InitCommonControlsEx(&controls);
    int screen_w = GetSystemMetrics(SM_CXSCREEN), screen_h = GetSystemMetrics(SM_CYSCREEN);
    if (w <= 0) {
        UINT dpi = GetDpiForSystem();
        w = std::min(MulDiv(1280, dpi, 96), screen_w - 44);
        h = std::min(MulDiv(840, dpi, 96), screen_h - 100);
        x = (screen_w - w) / 2;
        y = (screen_h - h) / 2 - 18;
    }
    blood_fiber = ConvertThreadToFiber(nullptr);
    use_new_controls();
    loop_fiber = CreateFiberEx(64 << 10, 4 << 20, 0, run_loop, nullptr);
    if (!blood_fiber || !loop_fiber) return HRESULT_FROM_WIN32(GetLastError());
    HINSTANCE instance = GetModuleHandleW(nullptr);
    HWND window = frame_window;
    SetWindowTextW(window, wide(title, len).c_str());
    field = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL, 0, 0, 1, 1, window, nullptr, instance, nullptr);
    tips = CreateWindowExW(WS_EX_TOPMOST, TOOLTIPS_CLASSW, nullptr, WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX, CW_USEDEFAULT, CW_USEDEFAULT,
                           CW_USEDEFAULT, CW_USEDEFAULT, window, nullptr, instance, nullptr);
    if (!field) return HRESULT_FROM_WIN32(GetLastError());
    field_brush = CreateSolidBrush(bgr(field_back));
    page_brush = CreateSolidBrush(bgr(page_color));
    SendMessageW(field, EM_SETLIMITTEXT, 16384, 0);
    set_field_font();
    BOOL value = dark;
    DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, &value, sizeof value);
    // Windows also asks for the client area again, now that the window has no frame. On the way to
    // a screen with another scale the size changes, so it is set once more.
    for (int i = 0; i < 2; i++) SetWindowPos(window, nullptr, x, y, w, h, SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE);
    return S_OK;
}

extern "C" void nw_show(bool maximized) {
    ShowWindow(frame_window, maximized ? SW_SHOWMAXIMIZED : SW_SHOW);
    RegisterDragDrop(frame_window, Microsoft::WRL::Make<DropTarget>().Get());
}

// Whether enough of a title bar at this place is on a screen to take hold of it.
extern "C" bool nw_on_screen(int32_t x, int32_t y, int32_t w) {
    RECT title{x + 60, y, x + w - 60, y + 40};
    return MonitorFromRect(&title, MONITOR_DEFAULTTONULL) != nullptr;
}

extern "C" void nw_size(int32_t *w, int32_t *h, uint32_t *dpi, bool *maximized) {
    RECT r{};
    GetClientRect(frame_window, &r);
    *w = r.right;
    *h = r.bottom;
    *dpi = GetDpiForWindow(frame_window);
    *maximized = IsZoomed(frame_window);
}

// The place of the window when it is neither maximized nor full screen.
extern "C" bool nw_placement(int32_t *x, int32_t *y, int32_t *w, int32_t *h, bool *maximized) {
    WINDOWPLACEMENT p{sizeof p};
    if (full_screen) p = before_full;
    else if (!GetWindowPlacement(frame_window, &p)) return false;
    RECT &r = p.rcNormalPosition;
    *x = r.left;
    *y = r.top;
    *w = r.right - r.left;
    *h = r.bottom - r.top;
    *maximized = p.showCmd == SW_SHOWMAXIMIZED || (p.showCmd == SW_SHOWMINIMIZED && p.flags & WPF_RESTORETOMAXIMIZED);
    return true;
}

extern "C" void nw_caption(const uint8_t *text, size_t len) { SetWindowTextW(frame_window, wide(text, len).c_str()); }

// Where the web page is. Everything else is drawn by Blood.
extern "C" void nw_page(int32_t x, int32_t y, int32_t w, int32_t h) { page = {x, y, x + w, y + h}; }

extern "C" void nw_redraw(void) {
    RECT r;
    GetClientRect(frame_window, &r);
    RECT top{0, 0, r.right, page.top}, side{0, 0, page.left, r.bottom};
    InvalidateRect(frame_window, &top, FALSE);
    if (page.left > 0) InvalidateRect(frame_window, &side, FALSE);
}

HDC painting() { return paint_dc; }

enum WindowAct { MINIMIZE, MAXIMIZE, ASK_CLOSE, DESTROY, FRONT, FOCUS_FRAME };

extern "C" void nw_window(uint32_t what) {
    switch (what) {
    case MINIMIZE: ShowWindow(frame_window, SW_MINIMIZE); break;
    case MAXIMIZE: ShowWindow(frame_window, IsZoomed(frame_window) ? SW_RESTORE : SW_MAXIMIZE); break;
    case ASK_CLOSE: PostMessageW(frame_window, WM_CLOSE, 0, 0); break;
    case DESTROY:
        RevokeDragDrop(frame_window);
        RemovePropW(frame_window, PROFILE_PROP);
        DestroyWindow(frame_window);
        break;
    case FRONT: SetForegroundWindow(frame_window); break;
    case FOCUS_FRAME: SetFocus(frame_window); break;
    }
}

extern "C" void nw_full_screen(bool on) {
    if (full_screen == on) return;
    full_screen = on;
    LONG_PTR style = GetWindowLongPtrW(frame_window, GWL_STYLE), edge = WS_CAPTION | WS_THICKFRAME;
    ShowWindow(field, on ? SW_HIDE : SW_SHOW);
    if (on) {
        before_full = {sizeof before_full};
        GetWindowPlacement(frame_window, &before_full);
        SetWindowLongPtrW(frame_window, GWL_STYLE, style & ~edge);
        MONITORINFO info{sizeof info};
        GetMonitorInfoW(MonitorFromWindow(frame_window, MONITOR_DEFAULTTONEAREST), &info);
        RECT &r = info.rcMonitor;
        SetWindowPos(frame_window, HWND_TOP, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_FRAMECHANGED | SWP_NOOWNERZORDER);
    } else {
        SetWindowLongPtrW(frame_window, GWL_STYLE, style | edge);
        SetWindowPlacement(frame_window, &before_full);
        SetWindowPos(frame_window, nullptr, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER);
    }
    InvalidateRect(frame_window, nullptr, FALSE);
}

extern "C" void nw_theme(bool dark, uint32_t back, uint32_t ink, uint32_t behind_page) {
    BOOL value = dark;
    DwmSetWindowAttribute(frame_window, DWMWA_USE_IMMERSIVE_DARK_MODE, &value, sizeof value);
    field_back = back;
    field_ink = ink;
    page_color = behind_page;
    DeleteObject(field_brush);
    DeleteObject(page_brush);
    field_brush = CreateSolidBrush(bgr(back));
    page_brush = CreateSolidBrush(bgr(behind_page));
    InvalidateRect(field, nullptr, TRUE);
    InvalidateRect(frame_window, nullptr, TRUE);
}

extern "C" void nw_cursor(uint32_t kind) {
    LPCWSTR names[] = {IDC_ARROW, IDC_HAND, IDC_NO, IDC_SIZEALL};
    SetCursor(LoadCursorW(nullptr, names[kind < 4 ? kind : 0]));
}

extern "C" void nw_tip(uint32_t id, int32_t x, int32_t y, int32_t w, int32_t h, const uint8_t *text, size_t len) {
    std::wstring value = wide(text, len);
    TTTOOLINFOW tool{.cbSize = sizeof tool, .uFlags = TTF_SUBCLASS, .hwnd = frame_window, .uId = id};
    tool.rect = {x, y, x + w, y + h};
    tool.lpszText = value.data();
    SendMessageW(tips, TTM_DELTOOLW, 0, (LPARAM)&tool);
    if (w > 0 && !value.empty()) SendMessageW(tips, TTM_ADDTOOLW, 0, (LPARAM)&tool);
}

// ── The address field ───────────────────────────────────────────────────────────────────────

extern "C" void nw_field_place(int32_t x, int32_t y, int32_t w, int32_t h) { MoveWindow(field, x, y, w, h, TRUE); }

extern "C" void nw_field_set(const uint8_t *text, size_t len) {
    quiet_field = true;
    SetWindowTextW(field, wide(text, len).c_str());
    quiet_field = false;
}

extern "C" uint64_t nw_field_get(uint8_t *out, size_t len) {
    std::wstring text(GetWindowTextLengthW(field) + 1, L'\0');
    text.resize(GetWindowTextW(field, text.data(), (int)text.size()));
    return copy_out(narrow(text.data(), text.size()), out, len);
}

// Counts in UTF-16 units. -1 is the end of the text.
extern "C" void nw_field_select(int32_t from, int32_t to) { SendMessageW(field, EM_SETSEL, from, to); }

extern "C" void nw_field_focus(void) { SetFocus(field); }

extern "C" bool nw_field_focused(void) { return GetFocus() == field; }

extern "C" void nw_field_cue(const uint8_t *text, size_t len) { SendMessageW(field, EM_SETCUEBANNER, TRUE, (LPARAM)wide(text, len).c_str()); }

// ── The menu ────────────────────────────────────────────────────────────────────────────────

// Shows the menu at a place in the window. It gets the size it fits in, which is written back.
extern "C" bool nw_menu(int32_t x, int32_t y, int32_t *w, int32_t *h, int32_t least) {
    POINT origin{x, y};
    ClientToScreen(frame_window, &origin);
    MONITORINFO info{sizeof info};
    GetMonitorInfoW(MonitorFromPoint(origin, MONITOR_DEFAULTTONEAREST), &info);
    RECT &work = info.rcWork;
    *w = std::clamp(*w, 1, std::max((int)(work.right - work.left), 1));
    *h = std::min(*h, std::max((int)(work.bottom - origin.y) - 8, least));
    origin.x = std::max(std::min(origin.x, work.right - *w), work.left);
    origin.y = std::max(std::min(origin.y, work.bottom - *h), work.top);
    if (!menu_window) {
        menu_window = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, MENU_CLASS, nullptr, WS_POPUP, origin.x, origin.y, *w, *h,
                                      frame_window, nullptr, GetModuleHandleW(nullptr), nullptr);
        if (!menu_window) return false;
        DWM_WINDOW_CORNER_PREFERENCE round = DWMWCP_ROUND;
        COLORREF border = 0x005a4844;
        DwmSetWindowAttribute(menu_window, DWMWA_WINDOW_CORNER_PREFERENCE, &round, sizeof round);
        DwmSetWindowAttribute(menu_window, DWMWA_BORDER_COLOR, &border, sizeof border);
    }
    SetWindowPos(menu_window, HWND_TOP, origin.x, origin.y, *w, *h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    InvalidateRect(menu_window, nullptr, FALSE);
    return true;
}

extern "C" void nw_menu_redraw(void) {
    if (menu_window) InvalidateRect(menu_window, nullptr, FALSE);
}

extern "C" void nw_menu_hide(void) {
    // The menu may be closed by a click in itself, so it has to outlive this call.
    if (HWND old = menu_window) {
        menu_window = nullptr;
        ShowWindow(old, SW_HIDE);
        on_loop([old] { DestroyWindow(old); });
    }
}

// ── Dialogs. They run from the message loop, and a CHOSEN event has the answer. ─────────────

extern "C" void nw_notice(uint32_t id, const uint8_t *text, size_t len, uint32_t kind) {
    std::wstring value = wide(text, len);
    on_loop([=] {
        UINT look = kind == 2 ? MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 : MB_OK | (kind == 1 ? MB_ICONERROR : MB_ICONWARNING);
        int reply = MessageBoxW(frame_window, value.c_str(), L"Norr-Blood", look);
        ask({.kind = ON_CHOSEN, .a = id, .b = reply == IDYES || reply == IDOK});
    });
}

enum Pick { SAVE_FILE, OPEN_FILE, FOLDER };

extern "C" void nw_pick(uint32_t id, uint32_t kind, const uint8_t *path, size_t len, const uint8_t *endings, size_t endings_len) {
    std::wstring start = wide(path, len), filter = wide(endings, endings_len);
    on_loop([=] {
        ComPtr<IFileDialog> dialog;
        std::string chosen;
        HRESULT hr = CoCreateInstance(kind == SAVE_FILE ? CLSID_FileSaveDialog : CLSID_FileOpenDialog, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&dialog));
        if (SUCCEEDED(hr)) {
            DWORD options = 0;
            dialog->GetOptions(&options);
            dialog->SetOptions(options | FOS_FORCEFILESYSTEM | (kind == FOLDER ? FOS_PICKFOLDERS : 0) | (kind == SAVE_FILE ? FOS_OVERWRITEPROMPT : 0));
            size_t slash = start.find_last_of(L"\\/");
            std::wstring folder = kind == FOLDER ? start : slash == std::wstring::npos ? L"" : start.substr(0, slash);
            ComPtr<IShellItem> place;
            if (!folder.empty() && SUCCEEDED(SHCreateItemFromParsingName(folder.c_str(), nullptr, IID_PPV_ARGS(&place)))) dialog->SetFolder(place.Get());
            if (kind == SAVE_FILE) dialog->SetFileName(start.substr(slash == std::wstring::npos ? 0 : slash + 1).c_str());
            COMDLG_FILTERSPEC spec{filter.c_str(), filter.c_str()};
            if (!filter.empty()) dialog->SetFileTypes(1, &spec);
            ComPtr<IShellItem> item;
            wchar_t *name = nullptr;
            if (SUCCEEDED(dialog->Show(frame_window)) && SUCCEEDED(dialog->GetResult(&item)) && SUCCEEDED(item->GetDisplayName(SIGDN_FILESYSPATH, &name)))
                chosen = taken(name);
        }
        ask({.kind = ON_CHOSEN, .a = id, .b = !chosen.empty()}, chosen);
    });
}

extern "C" bool nw_launch(const uint8_t *file, size_t len, const uint8_t *args, size_t args_len) {
    std::wstring rest = wide(args, args_len);
    return (INT_PTR)ShellExecuteW(frame_window, nullptr, wide(file, len).c_str(), rest.empty() ? nullptr : rest.c_str(), nullptr, SW_SHOWNORMAL) > 32;
}

// ── One window for each profile ─────────────────────────────────────────────────────────────

extern "C" void nw_mark(uint64_t profile) { SetPropW(frame_window, PROFILE_PROP, (HANDLE)(uintptr_t)(profile | 1)); }

// Gives an address to a window that has the same profile open. False when there is none.
extern "C" bool nw_hand_over(uint64_t profile, const uint8_t *text, size_t len) {
    struct Search { HANDLE mark; HWND found; } search{(HANDLE)(uintptr_t)(profile | 1), nullptr};
    EnumWindows([](HWND window, LPARAM lp) -> BOOL {
        auto *s = (Search *)lp;
        wchar_t name[64];
        if (!GetClassNameW(window, name, 64) || wcscmp(name, FRAME_CLASS) || GetPropW(window, PROFILE_PROP) != s->mark) return TRUE;
        s->found = window;
        return FALSE;
    }, (LPARAM)&search);
    if (!search.found || len > MAX_HANDED) return false;
    DWORD process = 0;
    GetWindowThreadProcessId(search.found, &process);
    AllowSetForegroundWindow(process);
    COPYDATASTRUCT data{HANDED_URL, (DWORD)len, (void *)text};
    DWORD_PTR taken_care_of = 0;
    return SendMessageTimeoutW(search.found, WM_COPYDATA, 0, (LPARAM)&data, SMTO_ABORTIFHUNG, 5000, &taken_care_of) && taken_care_of;
}
