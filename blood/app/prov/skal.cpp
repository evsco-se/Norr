// Slumpar indata till C++-skiktet med minneskontrollen (AddressSanitizer) påslagen. Byggs och körs
// av Skal.ps1. Allt som kommer från webben eller från ett annat program provas: text, ikoner,
// adresser som ett annat fönster skickar, ritlistor och krypterade data. Skiktets egna gränser
// följer Bloods: en buffert är aldrig större än det som skiktet får veta.
//   skal.exe FRÖ SEKUNDER PROVBILD
#include "../win/shim.h"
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
    bool sent = nw_hand_over(upto(5) ? mark : mark + 2, text.data(), text.size());
    COPYDATASTRUCT odd{upto(1) ? 0x4e424c44 : (ULONG_PTR)dice(), (DWORD)text.size(), upto(3) ? (void *)text.data() : nullptr};
    if (odd.lpData) SendMessageW(frame_window, WM_COPYDATA, 0, (LPARAM)&odd);
    // Meddelanden som vem som helst kan skicka till ett fönster.
    static const UINT kinds[] = {WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONUP, WM_MOUSEWHEEL, WM_KEYDOWN, WM_CHAR, WM_TIMER, WM_NCHITTEST, WM_SIZE, WM_CAPTURECHANGED, WM_SETTINGCHANGE};
    for (uint64_t n = upto(4); n; n--) {
        UINT kind = kinds[upto(ARRAYSIZE(kinds) - 1)];
        PostMessageW(frame_window, kind, (WPARAM)upto(300), kind == WM_SETTINGCHANGE ? 0 : (LPARAM)(uint32_t)dice());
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

int main(int count, char **args) {
    // Visar att kontrollen verkligen är på: läser en byte för mycket med vilje.
    if (count > 1 && !strcmp(args[1], "fel")) return Bytes(3)[dice() % 1 + 3];
    uint64_t seed = count > 1 ? strtoull(args[1], nullptr, 10) : 1, seconds = count > 2 ? strtoull(args[2], nullptr, 10) : 20;
    Bytes png = read_file(count > 3 ? args[3] : "");
    must(png.size() > 60, "provbilden saknas");
    dice.seed(seed);
    uint64_t mark = (uint64_t)GetCurrentProcessId() << 20 | 1;
    must(nw_open((const uint8_t *)"Prov", 4, 0, 0, 900, 600, true) == S_OK, "fönstret");
    nw_mark(mark);
    HDC dc = CreateCompatibleDC(nullptr);
    BITMAPINFO info{{sizeof(BITMAPINFOHEADER), 900, -300, 1, 32, BI_RGB}};
    void *bits;
    SelectObject(dc, CreateDIBSection(dc, &info, DIB_RGB_COLORS, &bits, nullptr, 0));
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
        Bytes name = some_text(30), out(upto(5000));
        nw_asset(name.data(), name.size(), out.data(), out.size());
        must(nw_asset((const uint8_t *)"cookies.js", 10, out.data(), out.size()) > 0 && nw_program(out.data(), out.size()) > 0, "filerna");
        // Sidor och hämtningar som inte finns.
        uint32_t id = (uint32_t)dice();
        must(!nw_go(id, name.data(), name.size()) && !nw_run(id, id, id, name.data(), name.size()) && !nw_download(id, id & 3, name.data(), name.size()) && nw_source(id, out.data(), out.size()) == 0, "en sida som inte finns");
    }
    printf("frö %llu: %llu varv utan fel\n", (unsigned long long)seed, (unsigned long long)rounds);
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 0); // utan fönstrets vanliga avslut
}
