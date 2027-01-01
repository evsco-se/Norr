// The layer between Blood and Windows. It turns window messages and COM calls into events, and
// offers plain functions with UTF-8 text. It takes no decisions: whether a request is stopped, what
// a click means and where things are drawn is decided in the .blood files.
//
// Blood asks for one event at a time with nw_wait. Windows wants its answers at once, also in the
// middle of a loop of its own, for example while the user resizes the window. So the message loop
// has a fiber to itself: an event switches to Blood, and nw_wait switches back.
#pragma once

#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <objbase.h>
#include <wrl.h>
#include <stdint.h>
#include <algorithm>
#include <functional>
#include <map>
#include <memory>
#include <string>
#include <vector>

using Microsoft::WRL::Callback;
using Microsoft::WRL::ComPtr;

// The same layout as `Event` in event.blood.
struct Event {
    uint32_t kind, view;
    int64_t a, b, c, d;
    uint64_t text, more; // the lengths of the texts that nw_text gives
    uint32_t frame;      // zero for the whole process
};

enum Kind : uint32_t {
    ON_SIZE = 1, ON_HIT, ON_POINTER, ON_WHEEL, ON_KEY, ON_TYPED, ON_FIELD_FOCUS, ON_TICK, ON_LATER, ON_CLOSE,
    ON_ACTIVE, ON_MOVED, ON_DROP_OVER, ON_DROP_LEAVE, ON_DROP, ON_MENU, ON_HANDED, ON_PAINT, ON_CHOSEN, ON_PRESSURE,
    ON_ENGINE = 30, ON_VIEW, ON_ASK_GO, ON_SOURCE, ON_HISTORY, ON_TITLE, ON_LOADED, ON_ASK_WINDOW, ON_ASK_LOAD, ON_CONTENT,
    ON_DOM, ON_MESSAGE, ON_SOUND, ON_FULL, ON_FAILED, ON_ASK_RIGHT, ON_ASK_SAVE, ON_SAVING, ON_ICON, ON_DONE,
    ON_SHUT, ON_ASLEEP, ON_VIEW_FOCUS, ON_FRAME,
    ON_FETCHED = 60, ON_CHILD, ON_HELLO, ON_HTTP, ON_CAST,
};

enum Pointer : int64_t { MOVE, LEAVE, DOWN, UP, CANCEL };

// Hands an event to Blood and returns the answer. When Blood is at work already, the event waits
// for its turn, and `otherwise` is the answer.
int64_t ask(Event event, std::string text = {}, std::string more = {}, int64_t otherwise = 0);

// Keep WebView messages in a single buffer, including messages too short for
// std::string to use the heap. Only the pointer moves between fibers.
struct PrivateText {
    std::vector<uint8_t> bytes;
    PrivateText(const wchar_t *text, size_t units);
    PrivateText(const PrivateText &) = delete;
    PrivateText &operator=(const PrivateText &) = delete;
    void wipe() { if (!bytes.empty()) SecureZeroMemory(bytes.data(), bytes.size()); }
    ~PrivateText() { wipe(); }
};
void ask_web(Event event, std::unique_ptr<PrivateText> text, std::string source);
extern "C" void nw_hello_cancel(uint32_t frame);
extern "C" void nw_http_cancel(uint32_t id);
extern "C" void nw_cast_close(uint32_t id);

// Runs `work` from the message loop, when nothing else is going on. Works from any thread.
void on_loop(std::function<void()> work);

std::wstring wide(const uint8_t *text, size_t len);
std::string narrow(const wchar_t *text, size_t len);
std::string narrow(const wchar_t *text);
// The text that a COM call gave, which is freed.
std::string taken(wchar_t *text);
// Copies as much of `text` as there is room for, and returns its whole length.
uint64_t copy_out(const std::string &text, uint8_t *out, size_t len);

COLORREF bgr(uint32_t rgb);

// window.cpp. The frame selected by Blood or by a Windows callback (UI thread only).
uint32_t frame_id();
HWND frame_hwnd();
HWND frame_for(uint32_t id);
uint32_t background_of(uint32_t id);
void end_windows();
HDC painting(); // what is being painted right now, or null

// draw.cpp
void forget_drawings(uint32_t id);
void draw_saved(uint32_t surface, HDC dc);
void start_warming();
void stop_warming();

// web.cpp
void start_engine(const std::wstring &folder, bool page);
uint32_t owner_of_view(uint32_t id);
void close_frame_views(uint32_t owner);
void views_moved();
void close_everything();
bool decode_icon(IStream *stream, uint8_t *rgba);
