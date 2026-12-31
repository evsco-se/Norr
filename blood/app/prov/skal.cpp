// Slumpar indata till C++-skiktet med minneskontrollen (AddressSanitizer) påslagen. Byggs och körs
// av Skal.ps1. Allt som kommer från webben eller från ett annat program provas: text, ikoner,
// adresser som ett annat fönster skickar, ritlistor och krypterade data. Skiktets egna gränser
// följer Bloods: en buffert är aldrig större än det som skiktet får veta.
//   skal.exe FRÖ SEKUNDER PROVBILD
#include "../win/shim.h"
#include <commctrl.h>
#include <shlwapi.h>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <limits>
#include <random>

extern "C" {
bool nw_wait(Event *event);
uint64_t nw_text(uint32_t which, uint8_t *out, size_t len);
void nw_later(void);
void nw_answer(int64_t value);
int32_t nw_open(const uint8_t *title, size_t len, int32_t x, int32_t y, int32_t w, int32_t h, bool dark);
void nw_mark(uint64_t profile);
bool nw_claim(uint64_t profile);
bool nw_hand_over_mode(uint64_t profile, const uint8_t *text, size_t len, uint32_t mode);
int32_t nw_new_frame(uint32_t id, int32_t x, int32_t y, int32_t w, int32_t h, bool dark);
bool nw_use_frame(uint32_t id);
void nw_destroy_frame();
void nw_end();
bool nw_reparent(uint32_t page, uint32_t frame);
bool nw_point(uint32_t id, int32_t *x, int32_t *y);
bool nw_screen(uint32_t id, int32_t *x, int32_t *y);
bool nw_origin(int32_t *x, int32_t *y, int32_t *w, int32_t *h);
void nw_position(int32_t x, int32_t y, bool raise);
void nw_bounds(int32_t x, int32_t y, int32_t w, int32_t h);
bool nw_hand_over(uint64_t profile, const uint8_t *text, size_t len);
void nw_field_set(const uint8_t *text, size_t len);
uint64_t nw_field_get(uint8_t *out, size_t len);
void nw_field_cue(const uint8_t *text, size_t len);
void nw_field_select(int32_t from, int32_t to);
void nw_caption(const uint8_t *text, size_t len);
void nw_tip(uint32_t id, int32_t x, int32_t y, int32_t w, int32_t h, const uint8_t *text, size_t len);
void nw_draw(uint32_t surface, int32_t x, int32_t y, int32_t w, int32_t h, float scale, uint32_t back, const void *shapes, size_t count, const uint8_t *text, size_t len);
float nw_measure(const uint8_t *text, size_t len, uint32_t style);
bool nw_image(uint32_t id, const uint8_t *rgba, size_t len);
int64_t nw_seal(bool open, const uint8_t *in, size_t in_len, uint8_t *out, size_t len);
uint64_t nw_asset(const uint8_t *name, size_t len, uint8_t *out, size_t room);
uint64_t nw_program(uint8_t *out, size_t len);
bool nw_go(uint32_t id, const uint8_t *url, size_t len);
bool nw_post(uint32_t id, const uint8_t *json, size_t len);
bool nw_call(uint32_t id, uint32_t tag, const uint8_t *method, size_t method_len, const uint8_t *params, size_t len);
bool nw_run(uint32_t id, uint32_t frame, uint32_t tag, const uint8_t *script, size_t len);
bool nw_download(uint32_t number, uint32_t act, const uint8_t *path, size_t len);
uint64_t nw_source(uint32_t id, uint8_t *out, size_t len);
}

using Bytes = std::vector<uint8_t>;
static std::mt19937_64 dice;
static uint64_t upto(uint64_t most) { return dice() % (most + 1); }

struct Shape { uint32_t kind, color; float x, y, w, h, r, strength; uint32_t at, len, style, spare; };

static void must(bool ok, const char *what) {
    if (ok) return;
    printf("FEL: %s\n", what);
    fflush(stdout);
    exit(1);
}

// Text som ibland är riktig UTF-8, ibland trasig, och ibland har nolltecken. Buffertens storlek är
// exakt textens, så att läsning förbi slutet märks.
static Bytes some_text(size_t most) {
    static const char *parts[] = {"å", "€", "😀", "\xed\xa0\x80", "\xff", "\xf0\x9f", "\0", "a", "/", "https://", "\n", "\xe2\x80\xae", "نص", "e\xcc\x81"};
    static const size_t sizes[] = {2, 3, 4, 3, 1, 2, 1, 1, 1, 8, 1, 3, 4, 3};
    Bytes out;
    size_t want = upto(3) ? upto(std::min(most, (size_t)64)) : upto(most);
    while (out.size() < want) {
        size_t n = upto(ARRAYSIZE(parts) - 1);
        out.insert(out.end(), parts[n], parts[n] + sizes[n]);
    }
    out.resize(want);
    out.shrink_to_fit();
    return out;
}

static float some_number() {
    static const float odd[] = {0, -0.0f, 1e30f, -1e30f, INFINITY, -INFINITY, NAN, 1e-30f, 0.5f, 65536};
    return upto(5) ? (float)((int64_t)upto(4000) - 1000) / (float)(1 + upto(3)) : odd[upto(ARRAYSIZE(odd) - 1)];
}

static bool is_utf8(const Bytes &b) {
    return b.empty() || MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, (const char *)b.data(), (int)b.size(), nullptr, 0) > 0;
}

static void try_text() {
    Bytes in = some_text(20000), out(upto(300));
    std::string round = narrow(wide(in.data(), in.size()).data(), wide(in.data(), in.size()).size());
    must(is_utf8(Bytes(round.begin(), round.end())), "texten blev inte UTF-8");
    if (is_utf8(in)) must(round.size() == in.size() && !memcmp(round.data(), in.data(), in.size()), "riktig UTF-8 ändrades");
    must(copy_out(round, out.data(), out.size()) == round.size(), "fel längd");
    // Halva tecken från en webbsida.
    std::wstring units(upto(50), L'\0');
    for (auto &u : units) u = (wchar_t)(upto(1) ? 0xd800 + upto(0x7ff) : upto(0xffff));
    std::string half = narrow(units.data(), units.size());
    must(is_utf8(Bytes(half.begin(), half.end())), "halva tecken gav inte UTF-8");
}

static void try_draw(HDC dc) {
    Bytes text = some_text(3000);
    std::vector<Shape> shapes(upto(40));
    for (auto &s : shapes) {
        s = {(uint32_t)upto(8), (uint32_t)dice(), some_number(), some_number(), some_number(), some_number(), some_number(), some_number(),
             (uint32_t)(upto(4) ? upto(text.size()) : dice()), (uint32_t)(upto(4) ? upto(80) : dice()), (uint32_t)(upto(2) ? 13 | 400 << 8 | upto(3) << 20 : dice()), 0};
        if (s.kind == 4) s.style = (uint32_t)upto(9);
    }
    float scale = upto(9) ? 1 + upto(8) / 4.0f : some_number();
    uint32_t surface = (uint32_t)upto(3);
    nw_draw(surface, (int)upto(20) - 10, 0, (int)upto(900), (int)upto(300), scale, (uint32_t)dice(), shapes.data(), shapes.size(), text.data(), text.size());
    draw_saved(surface, dc);
    must(std::isfinite(nw_measure(text.data(), text.size(), (uint32_t)(upto(1) ? 13 | 400 << 8 : dice()))), "bredden är inte ett tal");
    Bytes icon(upto(3) ? 4096 : upto(5000));
    for (auto &b : icon) b = (uint8_t)dice();
    must(nw_image((uint32_t)upto(9), icon.data(), icon.size()) == (icon.size() == 4096 || icon.empty()), "bildens storlek");
}

// En begränsad omritning ska ge exakt samma bild som en hel. Använd två
// separata rektanglar som när pekaren flyttas mellan två knappar.
static void try_hover(HDC dc, uint32_t *pixels) {
    static const char text[] = "Flik 123 åäö";
    for (float scale : {1.0f, 1.25f, 1.5f, 1.75f, 2.0f}) {
        std::vector<Shape> list;
        list.push_back({6, 0xad9aff, 0, 0, 800, 270, 0, 1, 0x8fe6d7});
        for (int i = 0; i < 10; ++i) {
            float x = 14.0f + i * 87.5f;
            list.push_back({0, 0x383a49, x, 12, 72, 33, 7, 1});
            list.push_back({2, 0xf2f1fc, x, 12, 72, 33, 0, 1, 0, sizeof(text) - 1, 13 | 400 << 8});
            list.push_back({3, 0xc3b9ff, x + 7.5f, 60, 0, 0, 0, 1, 0xe710, 15, 15});
        }
        nw_draw(0, 15, 8, 870, 270, scale, 0x171821, list.data(), list.size(), (const uint8_t *)text, sizeof(text) - 1);
        draw_saved(0, dc);
        GdiFlush();
        std::vector<uint32_t> full(pixels, pixels + 900 * 300);
        for (int j = 0; j < 20; ++j) {
            int x = (int)upto(500), y = (int)upto(110);
            HRGN mask = CreateRectRgn(22 + x, y + 10, x + 58, y + 38);
            HRGN next = CreateRectRgn(x + 99, y + 10, x + 144, y + 41);
            CombineRgn(mask, mask, next, RGN_OR);
            SelectClipRgn(dc, mask);
            std::fill_n(pixels, 900 * 300, 0x213243);
            draw_saved(0, dc);
            GdiFlush();
            for (int v = 0; v < 300; ++v) for (int u = 0; u < 900; ++u) {
                bool inside = (u >= x + 22 && u < x + 58 && v >= y + 10 && v < y + 38) ||
                              (u >= x + 99 && u < x + 144 && v >= y + 10 && v < y + 41);
                int k = v * 900 + u;
                must((pixels[k] & 0xffffff) == (inside ? full[k] & 0xffffff : 0x213243), "delvis omritning ändrade bilden");
            }
            SelectClipRgn(dc, nullptr);
            DeleteObject(next);
            DeleteObject(mask);
        }
    }
}

static Bytes read_file(const char *name) {
    Bytes out;
    if (FILE *f = nullptr; !fopen_s(&f, name, "rb") && f) {
        uint8_t part[4096];
        for (size_t n; (n = fread(part, 1, sizeof part, f)) > 0;) out.insert(out.end(), part, part + n);
        fclose(f);
    }
    return out;
}

static void try_icon(const Bytes &png) {
    Bytes file = png, pixels(4096);
    if (upto(9) == 0) file.resize(upto(file.size()));
    for (uint64_t n = upto(6); n && !file.empty(); n--) file[upto(1) ? upto(std::min<size_t>(file.size() - 1, 60)) : upto(file.size() - 1)] = (uint8_t)dice();
    ComPtr<IStream> stream;
    stream.Attach(SHCreateMemStream(file.data(), (UINT)file.size()));
    decode_icon(stream.Get(), pixels.data());
}

static void try_seal() {
    Bytes in = some_text(4000), sealed(16384);
    // Windows krypterar inte en tom buffert utan adress. Programmet har alltid något att kryptera.
    if (in.empty()) in.push_back('a');
    Bytes back(in.size());
    int64_t size = nw_seal(false, in.data(), in.size(), sealed.data(), sealed.size());
    must(size > 0 && size <= (int64_t)sealed.size(), "krypteringen");
    sealed.resize((size_t)size);
    sealed.shrink_to_fit();
    must(nw_seal(true, sealed.data(), sealed.size(), back.data(), back.size()) == (int64_t)in.size() && back == in, "dekrypteringen");
    Bytes tight(upto(in.size() + 1));
    must(nw_seal(true, sealed.data(), sealed.size(), tight.data(), tight.size()) == (int64_t)in.size(), "storleken vid för liten buffert");
    sealed[upto(sealed.size() - 1)] ^= (uint8_t)(1 + upto(254));
    if (upto(3) == 0) sealed.resize(upto(sealed.size()));
    int64_t bad = nw_seal(true, sealed.data(), sealed.size(), back.data(), back.size());
    // Ett fåtal byte i Windows eget format får ändras utan att innehållet gör det.
    must(bad < 0 || back == in, "ändrade data godkändes");
}

// Fönstret visas aldrig. Händelserna går hela vägen genom fibrerna, som i programmet.
static void try_window(uint64_t mark) {
    Bytes text = some_text(17000), out(upto(400));
    nw_field_set(text.data(), text.size());
    uint64_t size = nw_field_get(out.data(), out.size());
    Bytes all(size);
    must(nw_field_get(all.data(), all.size()) == size && is_utf8(all), "adressfältet");
    nw_field_cue(text.data(), text.size());
    nw_field_select((int32_t)dice(), (int32_t)dice());
    nw_caption(text.data(), text.size());
    nw_tip((uint32_t)upto(5), 0, 0, (int)upto(50), 20, text.data(), text.size());
    bool sent = false;
    HWND recipient = frame_hwnd();
    uint64_t profile = upto(5) ? mark : mark + 2;
    COPYDATASTRUCT odd{upto(1) ? 0x4e424c44 : (ULONG_PTR)dice(), (DWORD)text.size(), upto(3) ? (void *)text.data() : nullptr};
    on_loop([&] {
        sent = nw_hand_over(profile, text.data(), text.size());
        if (odd.lpData) SendMessageW(recipient, WM_COPYDATA, 0, (LPARAM)&odd);
    });
    // Meddelanden som vem som helst kan skicka till ett fönster.
    static const UINT kinds[] = {WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONUP, WM_MOUSEWHEEL, WM_KEYDOWN, WM_CHAR, WM_TIMER, WM_NCHITTEST, WM_SIZE, WM_CAPTURECHANGED, WM_SETTINGCHANGE};
    for (uint64_t n = upto(4); n; n--) {
        UINT kind = kinds[upto(ARRAYSIZE(kinds) - 1)];
        PostMessageW(frame_hwnd(), kind, (WPARAM)upto(300), kind == WM_SETTINGCHANGE ? 0 : (LPARAM)(uint32_t)dice());
    }
    nw_later();
    bool handed = false;
    for (Event event{}; nw_wait(&event);) {
        Bytes got(event.text), few(upto(5));
        must(nw_text(0, got.data(), got.size()) == event.text && nw_text(0, few.data(), few.size()) == event.text && nw_text(1, few.data(), few.size()) == event.more, "händelsens text");
        if (event.kind == ON_HANDED && got == text) handed = true;
        nw_answer(upto(1));
        if (event.kind == ON_LATER) break;
    }
    if (sent && text.size() <= 16384) must(handed, "adressen kom inte fram");
}

// Ett annat program får svar först när Blood har prövat adressen. Skicka från
// meddelandeloopen så att Blood-fibern kan läsa frågan och svara precis som i appen.
static void delivery(uint64_t mark, uint32_t target, uint32_t mode, const char *text, bool accept) {
    size_t len = strlen(text);
    int result = -1;
    on_loop([&] { result = nw_hand_over_mode(mark, (const uint8_t *)text, len, mode); });
    nw_later();
    bool seen = false;
    for (Event e{}; nw_wait(&e);) {
        if (e.kind == ON_LATER) break;
        if (e.kind != ON_HANDED) continue;
        must(result < 0 && !seen && e.frame == target && e.a == mode && e.text == len, "svar före kontroll eller fel mottagare");
        Bytes got(len);
        must(nw_text(0, got.data(), len) == len && (!len || !memcmp(got.data(), text, len)), "ändrad adress");
        seen = true;
        nw_answer(accept);
    }
    must(seen && result == (int)accept, "fel svar på överlämning");
}

static LRESULT CALLBACK old_window(HWND window, UINT msg, WPARAM wp, LPARAM lp, UINT_PTR, DWORD_PTR) {
    must(msg != WM_COPYDATA, "ett äldre fönster fick en privat adress");
    return DefSubclassProc(window, msg, wp, lp);
}

static void try_delivery(uint64_t mark) {
    delivery(mark, 1, 0, "ogiltig", false);
    delivery(mark, 1, 4, "https://a.test/", false);
    delivery(mark, 1, 0, "https://a.test/", true);
    // Vid återinträde på Blood-fibern får ingen fråga lämnas i kön.
    must(!nw_hand_over_mode(mark, nullptr, 0, 2), "överlämning utan svar");
    HWND window = frame_hwnd();
    must(RemovePropW(window, L"NorrBloodCommands") != nullptr, "versionsmarkör saknas");
    must(SetWindowSubclass(window, old_window, 0, 0), "äldre mottagare kunde inte provas");
    int result = -1;
    on_loop([&] { result = nw_hand_over_mode(mark, (const uint8_t *)"https://a.test/", 15, 4); });
    nw_later();
    for (Event e{}; nw_wait(&e);) {
        must(e.kind != ON_HANDED, "vägrad överlämning låg kvar i kön");
        if (e.kind == ON_LATER) break;
    }
    must(result == 0 && RemoveWindowSubclass(window, old_window, 0), "saknad version godkändes");
    nw_mark(mark);
}

// Olika mottagare, även då fönstret där arbetet började stängs innan svaret kommer.
static void try_frames(uint64_t mark, uint32_t id, HDC dc) {
    HWND first = frame_hwnd();
    must(!nw_use_frame(0) && nw_new_frame(0, 0, 0, 900, 600, false) < 0, "reserverat nummer");
    nw_field_set((const uint8_t *)"ett", 3);
    Shape empty{};
    nw_draw(0, 0, 0, 10, 10, 1, 0xff0000, &empty, 0, (const uint8_t *)"", 0);
    nw_later();
    must(nw_new_frame(id, 20, 40, 900, 600, false) == S_OK, "nytt fönster");
    HWND second = frame_hwnd();
    must(first != second && nw_new_frame(id, 0, 0, 0, 0, false) < 0 && frame_hwnd() == second, "dubbelt nummer");
    must(!nw_reparent((uint32_t)dice(), 1), "flytt av okänd sida");
    nw_field_set((const uint8_t *)"två", 4);
    nw_draw(0, 0, 0, 10, 10, 1, 0x0000ff, &empty, 0, (const uint8_t *)"", 0);
    nw_bounds(20, 30, 920, 600);
    nw_position(10, 20, false);
    int32_t x, y, w, h;
    must(nw_origin(&x, &y, &w, &h) && x == 10 && y == 20 && w == 920 && h == 600, "fönstrets läge");
    int32_t a = x = (int16_t)dice(), b = y = (int16_t)dice();
    must(nw_screen(id, &x, &y) && nw_point(id, &x, &y) && x == a && y == b, "skärm och klientyta");
    // WM_WORK får aldrig få ett annat program att välja vilken minnesadress som anropas.
    PostMessageW(second, WM_APP + 1, (WPARAM)dice(), (LPARAM)dice());
    nw_later();
    for (uint32_t expected : {1u, id}) {
        Event e{};
        do { must(nw_wait(&e), "meddelandeloopen avslutades"); } while (e.kind != ON_LATER);
        must(e.frame == expected && frame_hwnd() == (expected == 1 ? first : second), "händelse i fel fönster");
        must(nw_field_get(nullptr, 0) == (expected == 1 ? 3 : 4), "adressfälten blandades");
        draw_saved(0, dc);
        must(GetPixel(dc, 2, 2) == (expected == 1 ? RGB(255, 0, 0) : RGB(0, 0, 255)), "ritlistorna blandades");
    }
    // Rusts frames_accept_only_empty_known_messages. En adress har ett eget kommando.
    uint8_t bad[] = {0xff, 0};
    on_loop([&] {
        char valid[] = "ok";
        for (ULONG_PTR code : {0x4e424c46u, 0x4e424c50u, 0u}) {
            COPYDATASTRUCT data{code, 2, valid};
            must(!SendMessageW(first, WM_COPYDATA, 0, (LPARAM)&data), "förvanskat kommando");
        }
        for (ULONG_PTR code : {0x4e424c44u, 0x4e424c55u, 0x4e424c56u}) {
            COPYDATASTRUCT data{code, 2, bad};
            must(!SendMessageW(first, WM_COPYDATA, 0, (LPARAM)&data), "ogiltig text i kommando");
            data.cbData = 0;
            must(!SendMessageW(first, WM_COPYDATA, 0, (LPARAM)&data), "tom adress");
        }
    });
    const auto *url = (const uint8_t *)"https://a.test/";
    for (uint32_t mode = 1; mode <= 4; mode++) {
        must(!nw_hand_over_mode(mark, url, mode < 3 ? 15 : 0, mode), "fel längd för kommando");
        delivery(mark, 1, mode, mode < 3 ? "" : (const char *)url, true);
        must(frame_hwnd() == second, "svaret bytte mottagarfönster");
    }
    must(!nw_hand_over_mode(mark, nullptr, 0, 5), "okänt fönsterkommando");
    must(!nw_hand_over_mode(mark, bad, sizeof bad, 3), "felaktig UTF-8");
    // Den andra fibern befinner sig fortfarande i det andra fönstret. Ett
    // gemensamt arbete ska behålla det fönster som Blood just valde.
    on_loop([] { ask({.kind = ON_PRESSURE}); });
    for (Event e{};;) {
        must(nw_use_frame(1) && nw_wait(&e), "global händelse uteblev");
        if (e.kind == ON_PRESSURE) {
            must(!e.frame && frame_hwnd() == first, "gemensamt arbete bytte fönster");
            break;
        }
    }
    must(nw_use_frame(id), "fönster saknas");
    // Ett nekat Hello-svar till första fönstret får inte följa valt fönster.
    // Ett nummer i ett vanligt Windows-meddelande får inte skapa ett svar.
    PostMessageW(second, WM_APP + ON_HELLO, 7, 1);
    ask({.kind = ON_HELLO, .a = 8, .frame = 1});
    nw_later();
    bool denied = false;
    for (Event e{}; nw_wait(&e);) {
        if (e.kind == ON_LATER) break;
        if (e.kind == ON_HELLO) {
            must(!denied && e.frame == 1 && e.a == 8 && !e.b && frame_hwnd() == first, "Hello-svar i fel fönster");
            denied = true;
        }
    }
    must(denied && frame_hwnd() == second, "nekad fråga försvann");
    // Även korta meddelanden måste kunna stå i kö utan text i flyttade objekt.
    for (auto *word : {L"k", L"Ett längre provmeddelande med ÅäÖ"}) {
        auto value = std::make_unique<PrivateText>(word, wcslen(word));
        ask_web({.kind = ON_TYPED}, std::move(value), {});
    }
    for (auto *word : {L"k", L"Ett längre provmeddelande med ÅäÖ"}) {
        Event e{};
        must(nw_wait(&e) && e.kind == ON_TYPED && e.frame == id, "köad text");
        Bytes got(e.text);
        auto expected = narrow(word);
        must(nw_text(0, got.data(), got.size()) == expected.size() && expected == std::string(got.begin(), got.end()), "texten ändrades i kön");
    }
    ask_web({.kind = ON_TYPED}, std::make_unique<PrivateText>(L"stryk", 5), {});
    ask({.kind = ON_HELLO, .a = 9, .frame = id});
    ask({.kind = ON_TYPED});
    nw_later();
    bool done = false;
    on_loop([&done] { done = true; ask({.kind = ON_PRESSURE}); });
    nw_destroy_frame();
    must(!nw_use_frame(id) && !nw_point(id, &x, &y) && nw_use_frame(1), "stängt fönster återanvändes");
    nw_later();
    bool pressure = false;
    for (Event e{}; nw_wait(&e);) {
        must(e.frame != id, "gammal händelse levererades");
        must(e.kind != ON_HELLO, "gammalt Hello-svar levererades");
        if (e.kind == ON_PRESSURE && !e.frame) pressure = true;
        if (e.kind == ON_LATER) break;
    }
    must(done && pressure && frame_hwnd() == first, "arbete tappades vid stängning");
}

int main(int count, char **args) {
    // Visar att kontrollen verkligen är på: läser en byte för mycket med vilje.
    if (count > 1 && !strcmp(args[1], "fel")) return Bytes(3)[dice() % 1 + 3];
    uint64_t seed = count > 1 ? strtoull(args[1], nullptr, 10) : 1, seconds = count > 2 ? strtoull(args[2], nullptr, 10) : 20;
    Bytes png = read_file(count > 3 ? args[3] : "");
    must(png.size() > 60, "provbilden saknas");
    dice.seed(seed);
    uint64_t mark = (uint64_t)GetCurrentProcessId() << 20 | 1;
    must(nw_claim(mark), "profilens lås");
    must(nw_open((const uint8_t *)"Prov", 4, 0, 0, 900, 600, true) == S_OK, "fönstret");
    nw_mark(mark);
    try_delivery(mark);
    HDC dc = CreateCompatibleDC(nullptr);
    BITMAPINFO info{{sizeof(BITMAPINFOHEADER), 900, -300, 1, 32, BI_RGB}};
    void *bits;
    SelectObject(dc, CreateDIBSection(dc, &info, DIB_RGB_COLORS, &bits, nullptr, 0));
    try_frames(mark, 2, dc);
    try_hover(dc, static_cast<uint32_t *>(bits));
    Bytes ok(4096);
    ComPtr<IStream> stream;
    stream.Attach(SHCreateMemStream(png.data(), (UINT)png.size()));
    must(decode_icon(stream.Get(), ok.data()), "den hela provbilden ska gå att läsa");

    uint64_t rounds = 0;
    for (ULONGLONG end = GetTickCount64() + seconds * 1000; GetTickCount64() < end; rounds++) {
        for (int n = 0; n < 20; n++) try_text(), try_icon(png);
        try_draw(dc);
        try_seal();
        try_window(mark);
        if (!(rounds % 20)) try_frames(mark, (uint32_t)rounds + 3, dc);
        Bytes name = some_text(30), out(upto(5000));
        nw_asset(name.data(), name.size(), out.data(), out.size());
        must(nw_asset((const uint8_t *)"cookies.js", 10, out.data(), out.size()) > 0 && nw_program(out.data(), out.size()) > 0, "filerna");
        // Sidor och hämtningar som inte finns.
        uint32_t id = (uint32_t)dice();
        must(!nw_call(id, id, name.data(), name.size(), out.data(), out.size()) && !nw_post(id, name.data(), name.size()), "CDP till saknad sida");
        auto sample = wide(name.data(), name.size());
        PrivateText scratch(sample.data(), sample.size());
        must(std::string(scratch.bytes.begin(), scratch.bytes.end()) == narrow(sample.data(), sample.size()), "meddelandets kodning");
        scratch.wipe();
        must(std::all_of(scratch.bytes.begin(), scratch.bytes.end(), [](auto c) { return !c; }), "meddelandet nollställdes inte");
        must(!nw_go(id, name.data(), name.size()) && !nw_run(id, id, id, name.data(), name.size()) && !nw_download(id, id & 3, name.data(), name.size()) && nw_source(id, out.data(), out.size()) == 0, "en sida som inte finns");
    }
    must(nw_new_frame(UINT32_MAX, 20, 40, 900, 600, true) == S_OK, "sista provfönstret");
    nw_mark(mark);
    must(nw_use_frame(1), "första fönstret försvann");
    nw_destroy_frame();
    must(!nw_use_frame(1) && nw_use_frame(UINT32_MAX), "andra fönstret överlevde inte");
    delivery(mark, UINT32_MAX, 2, "", true);
    nw_destroy_frame();
    Event quit{};
    must(!nw_wait(&quit), "sista stängningen avslutade inte loopen");
    nw_end();
    printf("frö %llu: %llu varv utan fel\n", (unsigned long long)seed, (unsigned long long)rounds);
    fflush(stdout);
    return 0;
}
