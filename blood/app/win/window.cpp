// The window, its address field and menu, the mouse and the keyboard, drag and drop, and dialogs.
#include "shim.h"
#include <commctrl.h>
#include <dwmapi.h>
#include <ole2.h>
#include <shellapi.h>
#include <shobjidl.h>
#include <windowsx.h>
#include <deque>

// All windows and WebView2 callbacks run on one UI thread. A Windows callback can
// suspend on the other fiber while Blood closes its window or acts on another one.
struct Frame {
    uint32_t id;
    HWND window{}, menu{}, field{}, tips{};
    HFONT field_font{};
    HBRUSH field_brush{}, page_brush{};
    uint32_t field_back = 0x171923, field_ink = 0xe5e4f2, page_color = 0x171821;
    bool quiet_field{}; // while Blood itself changes the text
    RECT page{};        // where the web page is
    bool full_screen{}, letting_go{}, accepts_drop{}, closing{};
    WINDOWPLACEMENT before_full{};
    HDC paint_dc{};

    ~Frame() {
        if (field_font) DeleteObject(field_font);
        if (field_brush) DeleteObject(field_brush);
        if (page_brush) DeleteObject(page_brush);
    }
};

using Owner = std::shared_ptr<Frame>;
static std::map<uint32_t, Owner> frames;
static Owner active;

static Owner frame(uint32_t id) {
    auto at = frames.find(id);
    return at != frames.end() && !at->second->closing ? at->second : nullptr;
}

static Owner owner_of(HWND window) {
    if (window) {
        for (auto &[id, f] : frames)
            if (window == f->window || window == f->field || window == f->menu) return f;
    }
    return {};
}

// Preserve the caller's context even if a nested dispatch switches frames or closes one.
struct Context {
    Owner outer = active;
    Context() = default;
    explicit Context(Owner owner) { active = std::move(owner); }
    ~Context() { active = std::move(outer); }
};

uint32_t frame_id() { return active ? active->id : 0; }
HWND frame_hwnd() { return active ? active->window : nullptr; }
HWND frame_for(uint32_t id) { auto f = frame(id); return f ? f->window : nullptr; }
uint32_t background_of(uint32_t id) { auto f = frame(id); return f ? f->page_color : 0; }

extern "C" bool nw_use_frame(uint32_t id) {
    auto f = frame(id);
    if (!f) return false;
    active = std::move(f);
    return true;
}

constexpr UINT WM_WORK = WM_APP + 1, WM_LATER = WM_APP + 2;
constexpr UINT_PTR HANDED[] = {0x4e424c44, 0x4e424c46, 0x4e424c50, 0x4e424c55, 0x4e424c56};
constexpr size_t MAX_HANDED = 16384;
constexpr const wchar_t *FRAME_CLASS = L"NorrBloodWindow", *MENU_CLASS = L"NorrBloodMenu", *PROFILE_PROP = L"NorrBloodProfile";
constexpr const wchar_t *COMMAND_PROP = L"NorrBloodCommands";
static const HANDLE COMMAND_VERSION = (HANDLE)(uintptr_t)1;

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

PrivateText::PrivateText(const wchar_t *text, size_t units) {
    if (!text || !units || units > INT_MAX) return;
    int n = WideCharToMultiByte(CP_UTF8, 0, text, (int)units, nullptr, 0, nullptr, nullptr);
    if (!n) return;
    bytes.resize(n);
    if (WideCharToMultiByte(CP_UTF8, 0, text, (int)units, (char *)bytes.data(), n, nullptr, nullptr) != n) {
        wipe();
        bytes.clear();
    }
}

struct Waiting {
    Event event;
    std::string text, more;
    std::unique_ptr<PrivateText> message;
};

static void *blood_fiber, *loop_fiber;
static std::deque<Waiting> queue;
static Waiting current;
static bool in_blood = true, over, answerable;
static int64_t answer;

static bool page_event(const Event &e) {
    return (e.kind >= ON_VIEW && e.kind <= ON_FRAME && e.kind != ON_SAVING) || (e.kind == ON_KEY && e.c == 2);
}

static bool global_event(uint32_t kind) {
    return kind == ON_ENGINE || kind == ON_SAVING || kind == ON_PRESSURE || kind == ON_FETCHED || kind == ON_CHILD;
}

static int64_t dispatch(Event event, std::string &&text, std::string &&more, int64_t otherwise, std::unique_ptr<PrivateText> message) {
    if (over || frames.empty()) return otherwise;
    if (!global_event(event.kind)) {
        // Worker completions identify their original window.
        if (event.kind != ON_HELLO && event.kind != ON_HTTP && event.kind != ON_CAST) event.frame = page_event(event) ? owner_of_view(event.view) : frame_id();
        if (!event.frame || !frame_for(event.frame)) return otherwise;
    }
    event.text = message ? message->bytes.size() : text.size();
    event.more = more.size();
    if (in_blood) {
        queue.push_back({event, std::move(text), std::move(more), std::move(message)});
        return otherwise;
    }
    current = {event, std::move(text), std::move(more), std::move(message)};
    answer = otherwise;
    answerable = in_blood = true;
    Context keep;
    SwitchToFiber(blood_fiber);
    in_blood = false;
    return answer;
}

int64_t ask(Event event, std::string text, std::string more, int64_t otherwise) {
    return dispatch(event, std::move(text), std::move(more), otherwise, {});
}

void ask_web(Event event, std::unique_ptr<PrivateText> text, std::string source) {
    dispatch(event, {}, std::move(source), 0, std::move(text));
}

// A message-only window outlives every frame. A posted message is just a wakeup.
// Only the queue, protected against concurrent workers, can supply a callable.
static HWND receiver;
static SRWLOCK work_lock = SRWLOCK_INIT;
static std::deque<std::function<void()>> jobs;

static bool post_work(std::function<void()> work) {
    AcquireSRWLockExclusive(&work_lock);
    bool posted = receiver && PostMessageW(receiver, WM_WORK, 0, 0);
    if (posted) jobs.push_back(std::move(work));
    ReleaseSRWLockExclusive(&work_lock);
    return posted;
}

void on_loop(std::function<void()> work) { post_work(std::move(work)); }

static bool on_frame(std::function<void()> work) {
    return post_work([target = std::weak_ptr<Frame>(active), work = std::move(work)] {
        auto owner = target.lock();
        if (!owner || owner->closing) return;
        Context here(std::move(owner));
        work();
    });
}

static void dispatch_work() {
    std::function<void()> work;
    AcquireSRWLockExclusive(&work_lock);
    if (!jobs.empty()) {
        work = std::move(jobs.front());
        jobs.pop_front();
    }
    ReleaseSRWLockExclusive(&work_lock);
    if (work) work();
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
        if (key) {
            HWND captured = message.wParam == VK_ESCAPE ? GetCapture() : nullptr;
            auto owner = owner_of(captured ? captured : message.hwnd);
            if (owner && (captured == owner->window || message.hwnd == owner->window || message.hwnd == owner->field)) {
                Context here(std::move(owner));
                if (ask({.kind = ON_KEY, .a = (int64_t)message.wParam, .b = modifiers(), .c = message.hwnd == active->field})) continue;
            }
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
    uint32_t selected = frame_id();
    while (!over) {
        // Wipe on consumption and on every dropped event, before waiting for
        // the next message. That wait can last indefinitely.
        current.message.reset();
        if (!queue.empty()) {
            current = std::move(queue.front());
            queue.pop_front();
        } else {
            in_blood = false;
            SwitchToFiber(loop_fiber);
            if (over) return false;
        }
        // A tab could have moved or been closed while its event was waiting.
        if (frames.empty()) continue;
        Event &e = current.event;
        if (page_event(e) && !(e.frame = owner_of_view(e.view))) continue;
        if (e.frame && !nw_use_frame(e.frame)) continue;
        // For process-wide work keep Blood's selection, not the last callback's.
        if (!e.frame && !nw_use_frame(selected)) active = frames.begin()->second;
        *event = e;
        return true;
    }
    return false;
}

extern "C" void nw_answer(int64_t value) {
    if (answerable) answer = value;
}

extern "C" uint64_t nw_text(uint32_t which, uint8_t *out, size_t len) {
    if (which || !current.message) return copy_out(which ? current.more : current.text, out, len);
    auto &bytes = current.message->bytes;
    if (out && len && !bytes.empty()) memcpy(out, bytes.data(), std::min(len, bytes.size()));
    return bytes.size();
}

extern "C" void nw_later(void) { PostMessageW(active->window, WM_LATER, 0, 0); }

extern "C" void nw_timer(uint32_t id, uint32_t ms) {
    if (ms) SetTimer(active->window, id, ms, nullptr);
    else KillTimer(active->window, id);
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
    uint32_t owner = frame_id();

    void over(POINTL at, DWORD *effect) {
        Context here(frame(owner));
        if (!active) { *effect = DROPEFFECT_NONE; return; }
        POINT p{at.x, at.y};
        ScreenToClient(active->window, &p);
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
        Context here(frame(owner));
        if (active) ask({.kind = ON_DROP_LEAVE});
        return S_OK;
    }
    STDMETHODIMP Drop(IDataObject *data, DWORD, POINTL at, DWORD *effect) override {
        over(at, effect);
        Context here(frame(owner));
        if (!active) { *effect = DROPEFFECT_NONE; return S_OK; }
        POINT p{at.x, at.y};
        ScreenToClient(active->window, &p);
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
    if (!OpenClipboard(active->window)) return false;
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

static int px(int dip) { return MulDiv(dip, GetDpiForWindow(active->window), 96); }

static void send_size() {
    RECT r;
    GetClientRect(active->window, &r);
    int64_t state = (IsZoomed(active->window) ? 1 : 0) | (IsIconic(active->window) ? 2 : 0);
    ask({.kind = ON_SIZE, .view = GetDpiForWindow(active->window), .a = r.right, .b = r.bottom, .c = state});
}

static void set_field_font() {
    HFONT old = active->field_font;
    active->field_font = CreateFontW(-px(14), 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
                             CLEARTYPE_QUALITY, 0, L"Segoe UI");
    SendMessageW(active->field, WM_SETFONT, (WPARAM)active->field_font, TRUE);
    // Windows only makes the margins of the font when the field already has its size.
    SendMessageW(active->field, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, MAKELPARAM(px(4), px(4)));
    if (old) DeleteObject(old);
}

static LRESULT hit_test(LPARAM where) {
    POINT p{GET_X_LPARAM(where), GET_Y_LPARAM(where)};
    ScreenToClient(active->window, &p);
    if (!active->full_screen && !IsZoomed(active->window)) {
        RECT r;
        GetClientRect(active->window, &r);
        int edge = px(5);
        bool left = p.x < edge, right = p.x >= r.right - edge;
        if (p.y < edge) return left ? HTTOPLEFT : right ? HTTOPRIGHT : HTTOP;
        if (p.y >= r.bottom - edge) return left ? HTBOTTOMLEFT : right ? HTBOTTOMRIGHT : HTBOTTOM;
        if (left) return HTLEFT;
        if (right) return HTRIGHT;
    }
    return !active->full_screen && ask({.kind = ON_HIT, .a = p.x, .b = p.y}) ? HTCAPTION : HTCLIENT;
}

static void paint_frame() {
    PAINTSTRUCT ps;
    HDC dc = BeginPaint(active->window, &ps);
    RECT exposed;
    if (IntersectRect(&exposed, &ps.rcPaint, &active->page)) FillRect(dc, &exposed, active->page_brush);
    RECT all;
    GetClientRect(active->window, &all);
    RECT top{active->page.left, 0, all.right, active->page.top}, side{0, 0, active->page.left, all.bottom};
    HDC outer = active->paint_dc;
    active->paint_dc = dc;
    for (uint32_t surface : {0u, 2u}) {
        RECT &part = surface ? side : top;
        if (active->full_screen || !IntersectRect(&exposed, &ps.rcPaint, &part)) continue;
        if (in_blood) draw_saved(surface, dc);
        else ask({.kind = ON_PAINT, .view = surface});
    }
    active->paint_dc = outer;
    EndPaint(active->window, &ps);
}

static void pointer(int64_t what, LPARAM at, int64_t button, WPARAM keys = 0) {
    ask({.kind = ON_POINTER, .view = (uint32_t)what, .a = GET_X_LPARAM(at), .b = GET_Y_LPARAM(at), .c = button, .d = keys & MK_SHIFT ? 1 : 0});
}

static void let_go() {
    active->letting_go = true;
    if (GetCapture() == active->window) ReleaseCapture();
    active->letting_go = false;
}

extern "C" void nw_capture_end() { let_go(); }

// Window commands 1 and 2 have an empty payload. Commands that carry an address
// always have a nonempty UTF-8 payload. Blood checks the address itself.
static bool valid_delivery(uint32_t mode, const void *text, size_t len) {
    if (mode >= ARRAYSIZE(HANDED)) return false;
    if (mode == 1 || mode == 2) return !len;
    return len && len <= MAX_HANDED && text && !memchr(text, 0, len) &&
        MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, (const char *)text, (int)len, nullptr, 0) > 0;
}

static LRESULT CALLBACK frame_proc(HWND window, UINT message, WPARAM wp, LPARAM lp) {
    if (window == receiver) {
        if (message == WM_WORK) { dispatch_work(); return 0; }
        return DefWindowProcW(window, message, wp, lp);
    }
    Context here(owner_of(window));
    switch (message) {
    case WM_NCCALCSIZE:
        if (!wp) break;
        // The whole window is client area. A maximized one is larger than the screen unless told.
        if (IsZoomed(window) && active && !active->full_screen) {
            MONITORINFO info{sizeof info};
            if (GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &info)) ((NCCALCSIZE_PARAMS *)lp)->rgrc[0] = info.rcWork;
        }
        return 0;
    case WM_GETMINMAXINFO:
        if (!active) break;
        ((MINMAXINFO *)lp)->ptMinTrackSize = {px(620), px(440)};
        return 0;
    case WM_ERASEBKGND: return 1;
    }
    if (!active || active->closing || window != active->window) return DefWindowProcW(window, message, wp, lp);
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
        SetTextColor((HDC)wp, bgr(active->field_ink));
        SetBkColor((HDC)wp, bgr(active->field_back));
        return (LRESULT)active->field_brush;
    case WM_COMMAND:
        if ((HWND)lp != active->field) break;
        if (HIWORD(wp) == EN_CHANGE && !active->quiet_field) ask({.kind = ON_TYPED});
        if (HIWORD(wp) == EN_SETFOCUS || HIWORD(wp) == EN_KILLFOCUS) {
            // The click that gives focus also places the caret, so the selection has to wait.
            if (HIWORD(wp) == EN_SETFOCUS) PostMessageW(active->field, EM_SETSEL, 0, -1);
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
        if (!active->letting_go) pointer(CANCEL, 0, 0);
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
    case WM_COPYDATA: {
        // The sender needs Blood's answer, not the result of enqueueing a job.
        // A reentrant message cannot be answered and must not run later.
        if (in_blood) return FALSE;
        auto *data = (const COPYDATASTRUCT *)lp;
        if (!data || !GetPropW(window, PROFILE_PROP)) return FALSE;
        uint32_t mode = 0;
        while (mode < ARRAYSIZE(HANDED) && HANDED[mode] != data->dwData) ++mode;
        if (!valid_delivery(mode, data->lpData, data->cbData)) return FALSE;
        std::string text;
        if (data->cbData) text.assign((const char *)data->lpData, data->cbData);
        return ask({.kind = ON_HANDED, .a = mode}, std::move(text)) == 1;
    }
    case WM_CLOSE: ask({.kind = ON_CLOSE}); return 0;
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
    Context here(owner_of(window));
    if (!active || active->closing || window != active->menu) return DefWindowProcW(window, message, wp, lp);
    auto tell = [&](int64_t what, int64_t button) {
        ask({.kind = ON_MENU, .view = (uint32_t)what, .a = GET_X_LPARAM(lp), .b = GET_Y_LPARAM(lp), .c = button, .d = wp & MK_SHIFT ? 1 : 0});
    };
    switch (message) {
    case WM_PAINT: {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(window, &ps);
        HDC outer = active->paint_dc;
        active->paint_dc = dc;
        if (in_blood) draw_saved(1, dc);
        else ask({.kind = ON_PAINT, .view = 1});
        active->paint_dc = outer;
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

// Create a hidden window. nw_prepare starts the first one before reading the profile.
static HRESULT make_frame(uint32_t id) {
    if (!id || frames.count(id)) return E_INVALIDARG;
    auto created = std::make_shared<Frame>();
    created->id = id;
    created->window = CreateWindowExW(WS_EX_APPWINDOW, FRAME_CLASS, L"", WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, 0, 0, 1, 1,
                                      nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
    if (!created->window) return HRESULT_FROM_WIN32(GetLastError() ? GetLastError() : ERROR_INVALID_WINDOW_HANDLE);
    frames[id] = created;
    active = std::move(created);
    return S_OK;
}

static HRESULT first_frame() {
    if (active) return S_OK;
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    HRESULT hr = OleInitialize(nullptr);
    if (FAILED(hr)) return hr;
    if (!new_class(FRAME_CLASS, frame_proc, CS_DBLCLKS) || !new_class(MENU_CLASS, menu_proc, 0)) return HRESULT_FROM_WIN32(GetLastError());
    return make_frame(1);
}

extern "C" void nw_destroy_frame() {
    auto owner = active;
    if (!owner || owner->closing) return;
    owner->closing = true;
    nw_hello_cancel(owner->id);
    if (owner->accepts_drop) RevokeDragDrop(owner->window);
    RemovePropW(owner->window, PROFILE_PROP);
    RemovePropW(owner->window, COMMAND_PROP);
    close_frame_views(owner->id);
    DestroyWindow(owner->window);
    owner->window = nullptr;
    forget_drawings(owner->id);
    frames.erase(owner->id);
    active = frames.empty() ? nullptr : frames.begin()->second;
    if (frames.empty()) PostQuitMessage(0);
}

// Begins what takes the longest, so that it goes on while Blood reads the profile: the engine, and
// with `page` also a page for the first tab. nw_open tells whether there is a window.
extern "C" void nw_prepare(const uint8_t *folder, size_t len, bool early) {
    if (FAILED(first_frame())) return;
    start_warming();
    start_engine(wide(folder, len), early);
}

// Gives the window its place and what belongs in it, without showing it. A width of 0 lets this
// function choose the place.
static HRESULT place_frame(const std::wstring &title, int32_t x, int32_t y, int32_t w, int32_t h, bool dark) {
    int screen_w = GetSystemMetrics(SM_CXSCREEN), screen_h = GetSystemMetrics(SM_CYSCREEN);
    if (w <= 0) {
        UINT dpi = GetDpiForSystem();
        w = std::min(MulDiv(1280, dpi, 96), screen_w - 44);
        h = std::min(MulDiv(840, dpi, 96), screen_h - 100);
        x = (screen_w - w) / 2;
        y = (screen_h - h) / 2 - 18;
    }
    HINSTANCE instance = GetModuleHandleW(nullptr);
    HWND window = active->window;
    SetWindowTextW(window, title.c_str());
    active->field = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL, 0, 0, 1, 1, window, nullptr, instance, nullptr);
    if (!active->field) return HRESULT_FROM_WIN32(GetLastError() ? GetLastError() : ERROR_INVALID_WINDOW_HANDLE);
    active->tips = CreateWindowExW(WS_EX_TOPMOST, TOOLTIPS_CLASSW, nullptr, WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX, CW_USEDEFAULT, CW_USEDEFAULT,
                           CW_USEDEFAULT, CW_USEDEFAULT, window, nullptr, instance, nullptr);
    active->field_brush = CreateSolidBrush(bgr(active->field_back));
    active->page_brush = CreateSolidBrush(bgr(active->page_color));
    SendMessageW(active->field, EM_SETLIMITTEXT, 16384, 0);
    set_field_font();
    BOOL value = dark;
    DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, &value, sizeof value);
    // Windows also asks for the client area again, now that the window has no frame. On the way to
    // a screen with another scale the size changes, so it is set once more.
    for (int i = 0; i < 2; i++) SetWindowPos(window, nullptr, x, y, w, h, SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE);
    return S_OK;
}

extern "C" int32_t nw_open(const uint8_t *title, size_t len, int32_t x, int32_t y, int32_t w, int32_t h, bool dark) {
    HRESULT hr = first_frame();
    if (FAILED(hr)) return hr;
    INITCOMMONCONTROLSEX controls{sizeof controls, ICC_WIN95_CLASSES};
    InitCommonControlsEx(&controls);
    blood_fiber = ConvertThreadToFiber(nullptr);
    if (!blood_fiber) return HRESULT_FROM_WIN32(GetLastError());
    use_new_controls();
    loop_fiber = CreateFiberEx(64 << 10, 4 << 20, 0, run_loop, nullptr);
    if (!loop_fiber) return HRESULT_FROM_WIN32(GetLastError());
    receiver = CreateWindowExW(0, FRAME_CLASS, L"", 0, 0, 0, 0, 0, HWND_MESSAGE, nullptr, GetModuleHandleW(nullptr), nullptr);
    if (!receiver) return HRESULT_FROM_WIN32(GetLastError() ? GetLastError() : ERROR_INVALID_WINDOW_HANDLE);
    return place_frame(wide(title, len), x, y, w, h, dark);
}

extern "C" int32_t nw_new_frame(uint32_t id, int32_t x, int32_t y, int32_t w, int32_t h, bool dark) {
    auto previous = active;
    HRESULT hr = make_frame(id);
    if (FAILED(hr)) return hr;
    hr = place_frame(L"Norr", x, y, w, h, dark);
    if (FAILED(hr)) {
        nw_destroy_frame();
        active = std::move(previous);
    }
    return hr;
}

static void enable_drop() {
    if (!active->accepts_drop) active->accepts_drop = SUCCEEDED(RegisterDragDrop(active->window, Microsoft::WRL::Make<DropTarget>().Get()));
}

extern "C" void nw_show(bool maximized) {
    ShowWindow(active->window, maximized ? SW_SHOWMAXIMIZED : SW_SHOW);
    enable_drop();
}

extern "C" void nw_reveal() {
    ShowWindow(active->window, SW_SHOWNOACTIVATE);
    enable_drop();
}

extern "C" void nw_front() {
    ShowWindow(active->window, IsIconic(active->window) ? SW_RESTORE : SW_SHOW);
    enable_drop();
    SetForegroundWindow(active->window);
}

extern "C" bool nw_point(uint32_t id, int32_t *x, int32_t *y) {
    POINT p{};
    if (id) {
        HWND window = frame_for(id);
        p = {*x, *y};
        if (!window || !ScreenToClient(window, &p)) return false;
    } else if (!GetCursorPos(&p)) return false;
    *x = p.x;
    *y = p.y;
    return true;
}

extern "C" bool nw_screen(uint32_t id, int32_t *x, int32_t *y) {
    HWND window = frame_for(id);
    POINT p{*x, *y};
    if (!window || !ClientToScreen(window, &p)) return false;
    *x = p.x;
    *y = p.y;
    return true;
}

extern "C" uint32_t nw_under(int32_t x, int32_t y) {
    auto owner = owner_of(GetAncestor(WindowFromPoint({x, y}), GA_ROOT));
    return owner && !owner->closing ? owner->id : 0;
}

extern "C" uint32_t nw_foreground() {
    auto owner = owner_of(GetForegroundWindow());
    return owner && !owner->closing ? owner->id : 0;
}

static void bounds(const RECT &r, int32_t *x, int32_t *y, int32_t *w, int32_t *h) {
    *x = r.left;
    *y = r.top;
    *w = r.right - r.left;
    *h = r.bottom - r.top;
}

extern "C" bool nw_monitor(int32_t x, int32_t y, int32_t *left, int32_t *top, int32_t *w, int32_t *h) {
    MONITORINFO info{sizeof info};
    if (!GetMonitorInfoW(MonitorFromPoint({x, y}, MONITOR_DEFAULTTONEAREST), &info)) return false;
    bounds(info.rcWork, left, top, w, h);
    return true;
}

extern "C" bool nw_origin(int32_t *x, int32_t *y, int32_t *w, int32_t *h) {
    RECT r;
    if (!GetWindowRect(frame_hwnd(), &r)) return false;
    bounds(r, x, y, w, h);
    return true;
}

extern "C" void nw_position(int32_t x, int32_t y, bool raise) {
    SetWindowPos(frame_hwnd(), HWND_TOP, x, y, 0, 0, SWP_NOACTIVATE | SWP_NOSIZE | (raise ? 0 : SWP_NOZORDER));
}

extern "C" void nw_bounds(int32_t x, int32_t y, int32_t w, int32_t h) {
    SetWindowPos(frame_hwnd(), nullptr, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
}

extern "C" void nw_restore(int32_t x, int32_t y, int32_t w, int32_t h, bool maximized) {
    WINDOWPLACEMENT p{sizeof p};
    p.showCmd = maximized ? SW_SHOWMAXIMIZED : SW_SHOWNOACTIVATE;
    p.rcNormalPosition = {x, y, x + w, y + h};
    SetWindowPlacement(frame_hwnd(), &p);
}

// Whether enough of a title bar at this place is on a screen to take hold of it.
extern "C" bool nw_on_screen(int32_t x, int32_t y, int32_t w) {
    RECT title{x + 60, y, x + w - 60, y + 40};
    return MonitorFromRect(&title, MONITOR_DEFAULTTONULL) != nullptr;
}

extern "C" void nw_size(int32_t *w, int32_t *h, uint32_t *dpi, bool *maximized) {
    RECT r{};
    GetClientRect(active->window, &r);
    *w = r.right;
    *h = r.bottom;
    *dpi = GetDpiForWindow(active->window);
    *maximized = IsZoomed(active->window);
}

// The place of the window when it is neither maximized nor full screen.
extern "C" bool nw_placement(int32_t *x, int32_t *y, int32_t *w, int32_t *h, bool *maximized) {
    WINDOWPLACEMENT p{sizeof p};
    if (active->full_screen) p = active->before_full;
    else if (!GetWindowPlacement(active->window, &p)) return false;
    RECT &r = p.rcNormalPosition;
    *x = r.left;
    *y = r.top;
    *w = r.right - r.left;
    *h = r.bottom - r.top;
    *maximized = p.showCmd == SW_SHOWMAXIMIZED || (p.showCmd == SW_SHOWMINIMIZED && p.flags & WPF_RESTORETOMAXIMIZED);
    return true;
}

extern "C" void nw_caption(const uint8_t *text, size_t len) { SetWindowTextW(active->window, wide(text, len).c_str()); }

// Where the web page is. Everything else is drawn by Blood.
extern "C" void nw_page(int32_t x, int32_t y, int32_t w, int32_t h) { active->page = {x, y, x + w, y + h}; }

extern "C" void nw_redraw(void) {
    RECT r;
    GetClientRect(active->window, &r);
    RECT top{0, 0, r.right, active->page.top}, side{0, 0, active->page.left, r.bottom};
    InvalidateRect(active->window, &top, FALSE);
    if (active->page.left > 0) InvalidateRect(active->window, &side, FALSE);
}

extern "C" void nw_invalidate(int32_t left, int32_t top, int32_t right, int32_t bottom) {
    RECT area{left, top, right, bottom};
    InvalidateRect(active->window, &area, FALSE);
}

HDC painting() { return active->paint_dc; }

enum WindowAct { MINIMIZE, MAXIMIZE, ASK_CLOSE, DESTROY, FRONT, FOCUS_FRAME };

extern "C" void nw_window(uint32_t what) {
    switch (what) {
    case MINIMIZE: ShowWindow(active->window, SW_MINIMIZE); break;
    case MAXIMIZE: ShowWindow(active->window, IsZoomed(active->window) ? SW_RESTORE : SW_MAXIMIZE); break;
    case ASK_CLOSE: PostMessageW(active->window, WM_CLOSE, 0, 0); break;
    case DESTROY: nw_destroy_frame(); break;
    case FRONT: SetForegroundWindow(active->window); break;
    case FOCUS_FRAME: SetFocus(active->window); break;
    }
}

extern "C" void nw_full_screen(bool on) {
    if (active->full_screen == on) return;
    active->full_screen = on;
    LONG_PTR style = GetWindowLongPtrW(active->window, GWL_STYLE), edge = WS_CAPTION | WS_THICKFRAME;
    ShowWindow(active->field, on ? SW_HIDE : SW_SHOW);
    if (on) {
        active->before_full = {sizeof active->before_full};
        GetWindowPlacement(active->window, &active->before_full);
        SetWindowLongPtrW(active->window, GWL_STYLE, style & ~edge);
        MONITORINFO info{sizeof info};
        GetMonitorInfoW(MonitorFromWindow(active->window, MONITOR_DEFAULTTONEAREST), &info);
        RECT &r = info.rcMonitor;
        SetWindowPos(active->window, HWND_TOP, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_FRAMECHANGED | SWP_NOOWNERZORDER);
    } else {
        SetWindowLongPtrW(active->window, GWL_STYLE, style | edge);
        SetWindowPlacement(active->window, &active->before_full);
        SetWindowPos(active->window, nullptr, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER);
    }
    InvalidateRect(active->window, nullptr, FALSE);
}

extern "C" void nw_theme(bool dark, uint32_t back, uint32_t ink, uint32_t behind_page) {
    BOOL value = dark;
    DwmSetWindowAttribute(active->window, DWMWA_USE_IMMERSIVE_DARK_MODE, &value, sizeof value);
    active->field_back = back;
    active->field_ink = ink;
    active->page_color = behind_page;
    DeleteObject(active->field_brush);
    DeleteObject(active->page_brush);
    active->field_brush = CreateSolidBrush(bgr(back));
    active->page_brush = CreateSolidBrush(bgr(behind_page));
    InvalidateRect(active->field, nullptr, TRUE);
    InvalidateRect(active->window, nullptr, TRUE);
}

extern "C" void nw_cursor(uint32_t kind) {
    LPCWSTR names[] = {IDC_ARROW, IDC_HAND, IDC_NO, IDC_SIZEALL};
    SetCursor(LoadCursorW(nullptr, names[kind < 4 ? kind : 0]));
}

extern "C" void nw_tip(uint32_t id, int32_t x, int32_t y, int32_t w, int32_t h, const uint8_t *text, size_t len) {
    std::wstring value = wide(text, len);
    TTTOOLINFOW tool{.cbSize = sizeof tool, .uFlags = TTF_SUBCLASS, .hwnd = active->window, .uId = id};
    tool.rect = {x, y, x + w, y + h};
    tool.lpszText = value.data();
    SendMessageW(active->tips, TTM_DELTOOLW, 0, (LPARAM)&tool);
    if (w > 0 && !value.empty()) SendMessageW(active->tips, TTM_ADDTOOLW, 0, (LPARAM)&tool);
}

// ── The address field ───────────────────────────────────────────────────────────────────────

extern "C" void nw_field_place(int32_t x, int32_t y, int32_t w, int32_t h) { MoveWindow(active->field, x, y, w, h, TRUE); }

extern "C" void nw_field_set(const uint8_t *text, size_t len) {
    active->quiet_field = true;
    SetWindowTextW(active->field, wide(text, len).c_str());
    active->quiet_field = false;
}

extern "C" uint64_t nw_field_get(uint8_t *out, size_t len) {
    std::wstring text(GetWindowTextLengthW(active->field) + 1, L'\0');
    text.resize(GetWindowTextW(active->field, text.data(), (int)text.size()));
    return copy_out(narrow(text.data(), text.size()), out, len);
}

// Counts in UTF-16 units. -1 is the end of the text.
extern "C" void nw_field_select(int32_t from, int32_t to) { SendMessageW(active->field, EM_SETSEL, from, to); }

extern "C" void nw_field_focus(void) { SetFocus(active->field); }

extern "C" bool nw_field_focused(void) { return GetFocus() == active->field; }

extern "C" void nw_field_cue(const uint8_t *text, size_t len) { SendMessageW(active->field, EM_SETCUEBANNER, TRUE, (LPARAM)wide(text, len).c_str()); }

// ── The menu ────────────────────────────────────────────────────────────────────────────────

// Shows the menu at a place in the window. It gets the size it fits in, which is written back.
extern "C" bool nw_menu(int32_t x, int32_t y, int32_t *w, int32_t *h, int32_t least) {
    POINT origin{x, y};
    ClientToScreen(active->window, &origin);
    MONITORINFO info{sizeof info};
    GetMonitorInfoW(MonitorFromPoint(origin, MONITOR_DEFAULTTONEAREST), &info);
    RECT &work = info.rcWork;
    *w = std::clamp(*w, 1, std::max((int)(work.right - work.left), 1));
    *h = std::min(*h, std::max((int)(work.bottom - origin.y) - 8, least));
    origin.x = std::max(std::min(origin.x, work.right - *w), work.left);
    origin.y = std::max(std::min(origin.y, work.bottom - *h), work.top);
    if (!active->menu) {
        active->menu = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, MENU_CLASS, nullptr, WS_POPUP, origin.x, origin.y, *w, *h,
                                      active->window, nullptr, GetModuleHandleW(nullptr), nullptr);
        if (!active->menu) return false;
        DWM_WINDOW_CORNER_PREFERENCE round = DWMWCP_ROUND;
        COLORREF border = 0x005a4844;
        DwmSetWindowAttribute(active->menu, DWMWA_WINDOW_CORNER_PREFERENCE, &round, sizeof round);
        DwmSetWindowAttribute(active->menu, DWMWA_BORDER_COLOR, &border, sizeof border);
    }
    SetWindowPos(active->menu, HWND_TOP, origin.x, origin.y, *w, *h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    InvalidateRect(active->menu, nullptr, FALSE);
    return true;
}

extern "C" void nw_menu_redraw(void) {
    if (active->menu) InvalidateRect(active->menu, nullptr, FALSE);
}

extern "C" void nw_menu_hide(void) {
    // The menu may be closed by a click in itself, so it has to outlive this call.
    if (HWND old = active->menu) {
        active->menu = nullptr;
        ShowWindow(old, SW_HIDE);
        on_frame([old] { if (GetWindow(old, GW_OWNER) == active->window) DestroyWindow(old); });
    }
}

// ── Dialogs. They run from the message loop, and a CHOSEN event has the answer. ─────────────

extern "C" void nw_notice(uint32_t id, const uint8_t *text, size_t len, uint32_t kind) {
    std::wstring value = wide(text, len);
    on_frame([=] {
        UINT look = kind == 2 ? MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 : MB_OK | (kind == 1 ? MB_ICONERROR : MB_ICONWARNING);
        int reply = MessageBoxW(active->window, value.c_str(), L"Norr-Blood", look);
        ask({.kind = ON_CHOSEN, .a = id, .b = reply == IDYES || reply == IDOK});
    });
}

enum Pick { SAVE_FILE, OPEN_FILE, FOLDER };

extern "C" void nw_pick(uint32_t id, uint32_t kind, const uint8_t *path, size_t len, const uint8_t *endings, size_t endings_len) {
    std::wstring start = wide(path, len), filter = wide(endings, endings_len);
    on_frame([=] {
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
            if (SUCCEEDED(dialog->Show(active->window)) && SUCCEEDED(dialog->GetResult(&item)) && SUCCEEDED(item->GetDisplayName(SIGDN_FILESYSPATH, &name)))
                chosen = taken(name);
        }
        ask({.kind = ON_CHOSEN, .a = id, .b = !chosen.empty()}, chosen);
    });
}

extern "C" bool nw_launch(const uint8_t *file, size_t len, const uint8_t *args, size_t args_len) {
    std::wstring rest = wide(args, args_len);
    return (INT_PTR)ShellExecuteW(active->window, nullptr, wide(file, len).c_str(), rest.empty() ? nullptr : rest.c_str(), nullptr, SW_SHOWNORMAL) > 32;
}

// ── A single process per profile ────────────────────────────────────────────────────────────

// Reserve the profile before opening its database. The handle dies with this
// process, including after a crash. A second process can arrive before nw_mark.
static HANDLE claim;
static bool waiting_for_owner;
static HWND recipient(uint64_t profile);

extern "C" bool nw_claim(uint64_t profile) {
    if (claim) return false;
    wchar_t name[64];
    swprintf_s(name, L"Local\\NorrBloodProfile-%016llx", (unsigned long long)(profile | 1));
    claim = CreateMutexW(nullptr, FALSE, name);
    waiting_for_owner = claim && GetLastError() == ERROR_ALREADY_EXISTS;
    // Older builds advertised their window, but did not yet hold this mutex.
    if (claim && (waiting_for_owner || recipient(profile))) {
        CloseHandle(claim);
        claim = nullptr;
    }
    return claim != nullptr;
}

extern "C" void nw_mark(uint64_t profile) {
    SetPropW(active->window, COMMAND_PROP, COMMAND_VERSION);
    SetPropW(active->window, PROFILE_PROP, (HANDLE)(uintptr_t)(profile | 1));
}

static HWND recipient(uint64_t profile) {
    // FindWindowEx with a moving "last" can miss the owner when another
    // process closes that window in the middle of our search.
    struct Search { HANDLE mark; HWND found; } search{(HANDLE)(uintptr_t)(profile | 1), nullptr};
    EnumWindows([](HWND window, LPARAM lp) -> BOOL {
        auto *s = (Search *)lp;
        wchar_t name[64];
        if (!GetClassNameW(window, name, 64) || wcscmp(name, FRAME_CLASS) || GetPropW(window, PROFILE_PROP) != s->mark) return TRUE;
        s->found = window;
        return FALSE;
    }, (LPARAM)&search);
    return search.found;
}

extern "C" bool nw_hand_over_mode(uint64_t profile, const uint8_t *text, size_t len, uint32_t mode) {
    if (!valid_delivery(mode, text, len)) return false;
    HWND found = recipient(profile);
    ULONGLONG until = GetTickCount64() + 5000;
    while (!found && waiting_for_owner && GetTickCount64() < until) {
        Sleep(25);
        found = recipient(profile);
    }
    if (!found) return false;
    // Older builds know only the original URL command. In particular a private
    // URL must never be sent to a receiver that cannot handle its opcode.
    if (mode && GetPropW(found, COMMAND_PROP) != COMMAND_VERSION) return false;
    DWORD process = 0;
    GetWindowThreadProcessId(found, &process);
    AllowSetForegroundWindow(process);
    COPYDATASTRUCT data{HANDED[mode], (DWORD)len, len ? (void *)text : nullptr};
    DWORD_PTR accepted = 0;
    // A timed-out message can still arrive. Never retry a delivery.
    return SendMessageTimeoutW(found, WM_COPYDATA, 0, (LPARAM)&data, SMTO_ABORTIFHUNG, 5000, &accepted) && accepted == TRUE;
}

extern "C" bool nw_hand_over(uint64_t profile, const uint8_t *text, size_t len) {
    return nw_hand_over_mode(profile, text, len, 0);
}

void end_windows() {
    nw_cast_close(0);
    nw_http_cancel(0);
    nw_hello_cancel(0);
    current.message.reset();
    queue.clear();
    while (!frames.empty()) {
        active = frames.begin()->second;
        nw_destroy_frame();
    }
    AcquireSRWLockExclusive(&work_lock);
    HWND old = receiver;
    receiver = nullptr;
    jobs.clear();
    ReleaseSRWLockExclusive(&work_lock);
    if (old) DestroyWindow(old);
    active.reset();
    if (loop_fiber) DeleteFiber(loop_fiber);
    if (blood_fiber) ConvertFiberToThread();
    if (claim) CloseHandle(claim);
}
