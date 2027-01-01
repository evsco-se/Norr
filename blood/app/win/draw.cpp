// Draws lists of shapes. Blood decides what goes where, in units of 1/96 inch.
#include "shim.h"
#include <d2d1.h>
#include <dwrite.h>
#include <wincodec.h>
#include <cmath>
#include <array>

// The same layout as `Shape` in paint.blood.
struct Shape {
    uint32_t kind, color;
    float x, y, w, h;
    float r;        // the corners of a fill, the width of a line, the scale of a logo
    float strength; // 1 is solid
    uint32_t at, len; // the text, or in `at` the code point of a glyph or the other color of a shade
    uint32_t style;   // size | weight << 8 | align << 20, or the number of an image
    uint32_t spare;
};

enum Look : uint32_t { FILL, OUTLINE, TEXT, GLYPH, IMAGE, LOGO, SHADE };
enum Align : uint32_t { LEFT, CENTER, RIGHT, WRAP };

struct List {
    uint32_t back = 0;
    int32_t x = 0, y = 0, w = 0, h = 0;
    float scale = 1;
    std::vector<Shape> shapes;
    std::string text;
};

constexpr UINT SIDE = 32;
constexpr size_t ICON_BYTES = SIDE * SIDE * 4;

// The last paint of each window must survive nested paints of other windows.
using Surfaces = std::array<List, 3>; // top, menu and side
static std::map<uint32_t, Surfaces> drawings;
void forget_drawings(uint32_t id) { drawings.erase(id); }
static ComPtr<ID2D1Factory> factory;
static ComPtr<ID2D1DCRenderTarget> target;
static ComPtr<ID2D1SolidColorBrush> brush;
static ComPtr<IDWriteFactory> writer;
static std::map<uint32_t, ComPtr<IDWriteTextFormat>> formats;
static std::map<uint32_t, ComPtr<ID2D1Bitmap>> bitmaps;
static std::map<uint32_t, std::vector<uint8_t>> pixels; // what the bitmaps are made from

static D2D1_COLOR_F color_of(uint32_t rgb, float strength = 1) { return D2D1::ColorF(rgb & 0xffffff, strength); }

static HRESULT make_tools() {
    HRESULT hr = S_OK;
    if (!factory) hr = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, factory.ReleaseAndGetAddressOf());
    if (SUCCEEDED(hr) && !writer) hr = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory), (IUnknown **)writer.ReleaseAndGetAddressOf());
    if (SUCCEEDED(hr) && !target) {
        auto kind = D2D1::RenderTargetProperties(D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_IGNORE));
        hr = factory->CreateDCRenderTarget(&kind, &target);
        if (SUCCEEDED(hr)) hr = target->CreateSolidColorBrush(color_of(0), brush.ReleaseAndGetAddressOf());
    }
    return hr;
}

// Direct2D takes a while to get going, so another thread sees to that while the profile is read.
// Nothing else touches the tools before `stop_warming` has waited for it.
static PTP_WORK warming;

void start_warming() {
    warming = CreateThreadpoolWork([](PTP_CALLBACK_INSTANCE, void *, PTP_WORK) { make_tools(); }, nullptr, nullptr);
    if (warming) SubmitThreadpoolWork(warming);
}

void stop_warming() {
    if (!warming) return;
    WaitForThreadpoolWorkCallbacks(warming, FALSE);
    CloseThreadpoolWork(warming);
    warming = nullptr;
}

static HRESULT prepare() {
    stop_warming();
    return make_tools();
}

static IDWriteTextFormat *format_of(uint32_t style, bool symbols) {
    uint32_t key = style | (symbols ? 1u << 31 : 0);
    auto &format = formats[key];
    if (format || !writer) return format.Get();
    float size = float(style & 255);
    auto weight = DWRITE_FONT_WEIGHT(std::clamp(style >> 8 & 4095, 100u, 900u));
    if (FAILED(writer->CreateTextFormat(symbols ? L"Segoe Fluent Icons" : L"Segoe UI", nullptr, weight, DWRITE_FONT_STYLE_NORMAL,
                                        DWRITE_FONT_STRETCH_NORMAL, size ? size : 13, L"sv-SE", &format))) return nullptr;
    uint32_t align = style >> 20 & 3;
    format->SetParagraphAlignment(align == WRAP ? DWRITE_PARAGRAPH_ALIGNMENT_NEAR : DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    format->SetWordWrapping(align == WRAP ? DWRITE_WORD_WRAPPING_WRAP : DWRITE_WORD_WRAPPING_NO_WRAP);
    format->SetTextAlignment(align == CENTER ? DWRITE_TEXT_ALIGNMENT_CENTER : align == RIGHT ? DWRITE_TEXT_ALIGNMENT_TRAILING : DWRITE_TEXT_ALIGNMENT_LEADING);
    ComPtr<IDWriteInlineObject> dots;
    if (!symbols && align != WRAP && SUCCEEDED(writer->CreateEllipsisTrimmingSign(format.Get(), &dots))) {
        DWRITE_TRIMMING trim{DWRITE_TRIMMING_GRANULARITY_CHARACTER, 0, 0};
        format->SetTrimming(&trim, dots.Get());
    }
    return format.Get();
}

static ID2D1Bitmap *bitmap_of(uint32_t id) {
    auto &bitmap = bitmaps[id];
    auto found = pixels.find(id);
    if (!bitmap && found != pixels.end()) {
        auto kind = D2D1::BitmapProperties(D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED));
        target->CreateBitmap(D2D1::SizeU(SIDE, SIDE), found->second.data(), SIDE * 4, &kind, &bitmap);
    }
    return bitmap.Get();
}

static void draw_polygon(float x, float y, float scale, const D2D1_POINT_2F *points, UINT count) {
    ComPtr<ID2D1PathGeometry> path;
    ComPtr<ID2D1GeometrySink> sink;
    if (FAILED(factory->CreatePathGeometry(&path)) || FAILED(path->Open(&sink))) return;
    for (UINT i = 0; i < count; i++) {
        auto p = D2D1::Point2F(x + scale * points[i].x, y + scale * points[i].y);
        if (i) sink->AddLine(p);
        else sink->BeginFigure(p, D2D1_FIGURE_BEGIN_FILLED);
    }
    sink->EndFigure(D2D1_FIGURE_END_CLOSED);
    if (SUCCEEDED(sink->Close())) target->FillGeometry(path.Get(), brush.Get());
}

static void draw_logo(const Shape &s) {
    static const D2D1_POINT_2F left[] = {{0, 44}, {22, 5}, {31, 21}, {24, 33}, {22, 29}, {13.5f, 44}};
    static const D2D1_POINT_2F right[] = {{19, 44}, {42, 3}, {65, 44}, {50, 44}, {42, 29}, {33.5f, 44}};
    draw_polygon(s.x - 9 * s.r, s.y - 6.5f * s.r, 0.28f * s.r, left, ARRAYSIZE(left));
    draw_polygon(s.x - 9 * s.r, s.y - 6.5f * s.r, 0.28f * s.r, right, ARRAYSIZE(right));
}

// Light that falls over a surface from its upper left corner, in the shape's two colors. The
// line goes as in CSS at 158 degrees, from one corner to the other.
static void draw_shade(D2D1_RECT_F box, const Shape &s) {
    constexpr float across = 0.37461f, down = 0.92718f;
    float half = (s.w * across + s.h * down) / 2, x = (box.left + box.right) / 2, y = (box.top + box.bottom) / 2;
    D2D1_GRADIENT_STOP steps[] = {{0, color_of(s.color, 0.15f)}, {0.46f, color_of(s.color, 0.015f)}, {1, color_of(s.at, 0.055f)}};
    ComPtr<ID2D1GradientStopCollection> stops;
    ComPtr<ID2D1LinearGradientBrush> light;
    auto line = D2D1::LinearGradientBrushProperties({x - across * half, y - down * half}, {x + across * half, y + down * half});
    if (FAILED(target->CreateGradientStopCollection(steps, ARRAYSIZE(steps), &stops)) || FAILED(target->CreateLinearGradientBrush(line, stops.Get(), &light))) return;
    target->FillRectangle(box, light.Get());
}

static void draw_shape(const List &list, const Shape &s) {
    auto box = D2D1::RectF(s.x, s.y, s.x + s.w, s.y + s.h);
    brush->SetColor(color_of(s.color, s.strength));
    switch (s.kind) {
    case FILL: target->FillRoundedRectangle(D2D1::RoundedRect(box, s.r, s.r), brush.Get()); break;
    case OUTLINE: {
        auto inside = D2D1::RectF(box.left + 0.5f, box.top + 0.5f, box.right - 0.5f, box.bottom - 0.5f);
        target->DrawRoundedRectangle(D2D1::RoundedRect(inside, s.r, s.r), brush.Get());
        break;
    }
    case TEXT: {
        if (s.at > list.text.size() || s.len > list.text.size() - s.at) break;
        std::wstring text = wide((const uint8_t *)list.text.data() + s.at, s.len);
        if (auto *format = format_of(s.style, false)) target->DrawText(text.data(), (UINT)text.size(), format, box, brush.Get(), D2D1_DRAW_TEXT_OPTIONS_CLIP);
        break;
    }
    case GLYPH: {
        wchar_t code = (wchar_t)s.at;
        auto around = D2D1::RectF(s.x - 12, s.y - 12, s.x + 12, s.y + 12);
        if (auto *format = format_of((s.style & 255) | 400 << 8 | CENTER << 20, true)) target->DrawText(&code, 1, format, around, brush.Get(), D2D1_DRAW_TEXT_OPTIONS_CLIP);
        break;
    }
    case IMAGE:
        // On whole pixels, also on a screen with a scale like 125 %.
        if (auto *bitmap = bitmap_of(s.style)) {
            auto snap = [&](float v) { return std::round(v * list.scale) / list.scale; };
            float size = snap(16), left = snap(s.x - size / 2), top = snap(s.y - size / 2);
            target->DrawBitmap(bitmap, D2D1::RectF(left, top, left + size, top + size), s.strength, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
        }
        break;
    case LOGO: draw_logo(s); break;
    case SHADE: draw_shade(box, s); break;
    }
}

void draw_saved(uint32_t surface, HDC dc) {
    auto at = drawings.find(frame_id());
    if (at == drawings.end() || surface >= at->second.size()) return;
    const List &list = at->second[surface];
    RECT bounds{list.x, list.y, list.x + list.w, list.y + list.h};
    RECT clip{};
    bool partial = GetClipBox(dc, &clip) != ERROR && !EqualRect(&clip, &bounds);
    if (partial && !IntersectRect(&clip, &clip, &bounds)) return;
    if (list.w <= 0 || list.h <= 0 || FAILED(prepare()) || FAILED(target->BindDC(dc, &bounds))) return;
    target->SetDpi(96 * list.scale, 96 * list.scale);
    target->BeginDraw();
    target->Clear(color_of(list.back));
    // DrawText performs text layout even for a run outside the visible DC.
    // Its exact boxes are clipped above. Keep an extra pixel at the edges.
    if (!partial || EqualRect(&clip, &bounds)) {
        for (const Shape &s : list.shapes) draw_shape(list, s);
    } else {
        auto visible = D2D1::RectF((clip.left - list.x - 1) / list.scale, (clip.top - list.y - 1) / list.scale,
                                   (clip.right - list.x + 1) / list.scale, (clip.bottom - list.y + 1) / list.scale);
        for (const Shape &s : list.shapes) {
            if (s.kind == TEXT && (s.x > visible.right || s.y > visible.bottom ||
                s.x + s.w < visible.left || s.y + s.h < visible.top)) continue;
            if (s.kind == GLYPH && (s.x - 12 > visible.right || s.y - 12 > visible.bottom ||
                s.x + 12 < visible.left || s.y + 12 < visible.top)) continue;
            draw_shape(list, s);
        }
    }
    if (FAILED(target->EndDraw())) {
        // Made again next time, together with the bitmaps that belong to it.
        bitmaps.clear();
        target.Reset();
    }
}

// Replaces what a surface shows. Inside a PAINT event it is drawn at once.
extern "C" void nw_draw(uint32_t surface, int32_t x, int32_t y, int32_t w, int32_t h, float scale, uint32_t back, const Shape *shapes, size_t count,
                        const uint8_t *text, size_t len) {
    if (!frame_id() || surface >= std::tuple_size_v<Surfaces> || !(scale > 0)) return;
    drawings[frame_id()][surface] = {back, x, y, w, h, scale, std::vector<Shape>(shapes, shapes + count), std::string((const char *)text, len)};
    if (HDC dc = painting()) draw_saved(surface, dc);
}

extern "C" float nw_measure(const uint8_t *text, size_t len, uint32_t style) {
    std::wstring value = wide(text, len);
    if (value.size() > 200) value.resize(200);
    ComPtr<IDWriteTextLayout> layout;
    DWRITE_TEXT_METRICS size{};
    if (FAILED(prepare())) return 0;
    auto *format = format_of(style, false);
    if (!format || FAILED(writer->CreateTextLayout(value.data(), (UINT)value.size(), format, 2000, 30, &layout)) || FAILED(layout->GetMetrics(&size))) return 0;
    return size.widthIncludingTrailingWhitespace;
}

// 32×32 pixels as RGBA. No pixels forgets the image.
extern "C" bool nw_image(uint32_t id, const uint8_t *rgba, size_t len) {
    bitmaps.erase(id);
    pixels.erase(id);
    if (len != ICON_BYTES) return len == 0;
    std::vector<uint8_t> out(ICON_BYTES);
    for (size_t i = 0; i < ICON_BYTES; i += 4) {
        // Direct2D wants the colours multiplied by the alpha.
        uint32_t alpha = rgba[i + 3];
        for (int c = 0; c < 3; c++) out[i + 2 - c] = uint8_t((rgba[i + c] * alpha + 127) / 255);
        out[i + 3] = (uint8_t)alpha;
    }
    pixels[id] = std::move(out);
    return true;
}

// A site's icon as 32×32 RGBA. The file comes from the web, so only a PNG of a sensible size is
// decoded. The smooth scaling is done with multiplied alpha, which keeps soft edges clean.
bool decode_icon(IStream *stream, uint8_t *rgba) {
    static const uint8_t start[16] = {0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n', 0, 0, 0, 13, 'I', 'H', 'D', 'R'};
    uint8_t head[24];
    ULONG got = 0;
    ULARGE_INTEGER size{};
    if (!stream || FAILED(stream->Seek({}, STREAM_SEEK_END, &size)) || size.QuadPart < 33 || size.QuadPart > 1 << 20) return false;
    if (FAILED(stream->Seek({}, STREAM_SEEK_SET, nullptr)) || FAILED(stream->Read(head, sizeof head, &got)) || got != sizeof head) return false;
    auto side = [&](int at) { return uint32_t(head[at]) << 24 | head[at + 1] << 16 | head[at + 2] << 8 | head[at + 3]; };
    if (memcmp(head, start, sizeof start) || side(16) - 1 >= 1024 || side(20) - 1 >= 1024) return false;
    ComPtr<IWICBitmapDecoder> decoder;
    ComPtr<IWICBitmapFrameDecode> frame;
    ComPtr<IWICImagingFactory> images;
    ComPtr<IWICBitmapScaler> scaler;
    ComPtr<IWICBitmapSource> source, multiplied;
    UINT w = 0, h = 0;
    if (FAILED(stream->Seek({}, STREAM_SEEK_SET, nullptr)) ||
        FAILED(CoCreateInstance(CLSID_WICPngDecoder, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&decoder))) ||
        FAILED(decoder->Initialize(stream, WICDecodeMetadataCacheOnDemand)) || FAILED(decoder->GetFrame(0, &frame)) || FAILED(frame->GetSize(&w, &h))) return false;
    if (w == SIDE && h == SIDE) {
        if (FAILED(WICConvertBitmapSource(GUID_WICPixelFormat32bppRGBA, frame.Get(), &source))) return false;
    } else if (FAILED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&images))) ||
               FAILED(images->CreateBitmapScaler(&scaler)) || FAILED(WICConvertBitmapSource(GUID_WICPixelFormat32bppPBGRA, frame.Get(), &multiplied)) ||
               FAILED(scaler->Initialize(multiplied.Get(), SIDE, SIDE, WICBitmapInterpolationModeHighQualityCubic)) ||
               FAILED(WICConvertBitmapSource(GUID_WICPixelFormat32bppRGBA, scaler.Get(), &source))) {
        return false;
    }
    return SUCCEEDED(source->CopyPixels(nullptr, SIDE * 4, (UINT)ICON_BYTES, rgba));
}
