//! Native chrome. Geometry is in 96-dpi units, shared by rendering and hit testing.
use std::{cell::RefCell, collections::BTreeMap};
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::HDC,
        },
    },
    core::{Result, w},
};
use windows_numerics::Vector2;

pub const TAB_ROW_HEIGHT: f32 = 42.;
pub const HEIGHT: f32 = 94.;
pub const BAR_HEIGHT: f32 = 34.;
pub const PIN_WIDTH: f32 = 42.;
pub const INSPECTOR_BAR: f32 = 34.;
pub const DIVIDER: f32 = 6.;
pub const FIELD: u32 = 0x171923;
const BAR: u32 = 0x252733;
const TOP: u32 = 0x171821;
pub const ACCENT: u32 = 0xc3acff;
pub const PRIVATE: u32 = 0x8fe6d7;
pub const TEXT: u32 = 0xf2f1fc;
pub const MUTED: u32 = 0xbfbfce;
pub const FAINT: u32 = 0x77798d;
pub const HOVER: u32 = 0x383a49;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Action {
    #[default]
    None,
    Caption,
    Tab(usize),
    /// Highlight on the source tab while releasing would move it to a window.
    Detach(usize, &'static str),
    CloseTab(usize),
    Add,
    AddPrivate,
    Tabs,
    Bar(usize),
    SiteIcon,
    Min,
    Max,
    Quit,
    Back,
    Forward,
    Reload,
    Home,
    Address,
    Inspect,
    UndockInspector,
    ResizeInspector,
    Star,
    Shield,
    Bookmarks,
    History,
    Downloads,
    /// One of Norr's own pages, by name.
    Page(&'static str),
    Cast,
    Find,
    Print,
    Fullscreen,
    NewWindow,
    ToggleBar,
    ViewSource,
    PictureInPicture,
    CastVideo,
    CastScreen,
    Menu,
    Vault,
    Scripts,
    Next,
    Prev,
    Restore,
    SaveMemory,
    AutoAcceptCookies,
    ToggleShield,
    Refresh,
    ZoomIn,
    ZoomOut,
    ZoomReset,
}

/// Bookmarks bar positions, measured once per change instead of on every paint.
#[derive(Clone, PartialEq)]
pub enum BarKind {
    Bookmark(usize),
    Folder(String),
    /// Everything that didn't fit, from this position in bar_entries().
    More(usize),
    Hint,
}
#[derive(Clone)]
pub struct BarSlot {
    pub x: f32,
    pub w: f32,
    pub kind: BarKind,
    pub text: String,
    pub icon: Option<ID2D1Bitmap>,
}

#[derive(Clone, Copy)]
pub struct StripAnimation {
    pub progress: f32,
    pub removal: Option<(Layout, usize)>,
}
impl StripAnimation {
    fn interpolate(&self, before: f32, after: f32) -> f32 {
        before + (after - before) * self.progress
    }
    fn tab(&self, i: usize, x: f32, width: f32) -> (f32, f32) {
        if let Some((old, removed)) = self.removal {
            let from = if i < removed { i } else { i + 1 };
            if from < old.pins || (old.first..old.end).contains(&from) {
                return (
                    self.interpolate(old.tab_x(from), x),
                    self.interpolate(old.tab_width(from), width),
                );
            }
        }
        (x, width)
    }
}

#[derive(Clone, Copy)]
pub struct Layout {
    pub w: f32,
    pins: usize,
    first: usize,
    end: usize,
    tab_w: f32,
    add_x: f32,
}
impl Layout {
    /// Pinned tabs come first and are always visible.
    pub fn new(w: f32, pins: usize, count: usize, active: usize) -> Self {
        let pinned = pins as f32 * PIN_WIDTH;
        let room = (w - 248. - pinned).max(95.);
        let normal = count.saturating_sub(pins);
        let visible = normal.min((room / 118.).max(1.) as usize);
        let first = pins
            + active
                .saturating_sub(pins + visible.saturating_sub(1))
                .min(normal - visible);
        let tab_w = (room / visible.max(1) as f32).min(245.).floor();
        Self {
            w,
            pins,
            first,
            end: first + visible,
            tab_w,
            add_x: 30. + pinned + visible as f32 * tab_w,
        }
    }
    /// The visible tabs with their left edge and width.
    pub fn tabs(&self) -> impl Iterator<Item = (usize, f32, f32)> + '_ {
        (0..self.pins)
            .chain(self.first..self.end)
            .map(|i| (i, self.tab_x(i), self.tab_width(i)))
    }
    /// Only snapshot the two runs that the painter will actually draw.
    pub fn visible<'a, T>(&self, tabs: &'a [T]) -> impl Iterator<Item = &'a T> {
        tabs[..self.pins].iter().chain(&tabs[self.first..self.end])
    }
    fn tab_width(&self, i: usize) -> f32 {
        if i < self.pins { PIN_WIDTH } else { self.tab_w }
    }
    /// Where a dragged tab, or a new one, would be placed.
    pub fn slot(&self, x: f32) -> usize {
        self.tabs()
            .find(|(_, left, width)| x < left + width / 2.)
            .map_or(self.end.max(self.pins), |(i, _, _)| i)
    }
    pub fn slot_x(&self, slot: usize) -> f32 {
        self.tabs()
            .find(|(i, _, _)| *i == slot)
            .map_or(self.add_x - 20., |(_, x, _)| x)
    }
    pub fn edit(&self, private: bool) -> (f32, f32, f32, f32) {
        let badge = if private { 90. } else { 0. };
        (195., 59., (self.w - 428. - badge).max(20.), 21.)
    }
    fn tab_x(&self, i: usize) -> f32 {
        if i < self.pins {
            return 10. + i as f32 * PIN_WIDTH;
        }
        10. + self.pins as f32 * PIN_WIDTH + (i - self.first) as f32 * self.tab_w
    }
    pub fn hit(&self, x: f32, y: f32) -> Action {
        use Action::*;
        let w = self.w;
        if y < TAB_ROW_HEIGHT {
            if x >= w - 46. {
                return Quit;
            }
            if x >= w - 92. {
                return Max;
            }
            if x >= w - 138. {
                return Min;
            }
            if x >= w - 178. {
                return Tabs;
            }
            if y >= 6. && (x - self.add_x).abs() < 17. {
                return Add;
            }
            if y >= 6. {
                for (i, left, width) in self.tabs() {
                    let dx = x - left;
                    if (0.0..width).contains(&dx) {
                        if i >= self.pins
                            && (dx - width + 21.).abs() <= 11.
                            && (y - 24.).abs() <= 11.
                        {
                            return CloseTab(i);
                        }
                        return Tab(i);
                    }
                }
            }
            return Caption;
        }
        if (y - 68.).abs() <= 18. {
            for (cx, a) in [
                (25., Back),
                (60., Forward),
                (95., Reload),
                (130., Home),
                (w - 211., Star),
                (w - 97., Bookmarks),
                (w - 61., Downloads),
                (w - 25., Menu),
            ] {
                if (x - cx).abs() < 17. {
                    return a;
                }
            }
            if (x - (w - 152.)).abs() < 29. {
                return Shield;
            }
            if (154.0..192.).contains(&x) {
                return SiteIcon;
            }
            if x >= 152. && x <= w - 190. {
                return Address;
            }
        }
        None
    }
}

pub struct TabLabel {
    pub title: String,
    pub home: bool,
    pub private: bool,
    pub favicon: Option<ID2D1Bitmap>,
    pub sleeping: bool,
    pub audio: bool,
    pub muted: bool,
}
pub struct View {
    pub bar: Option<Vec<BarSlot>>,
    /// Where a dragged tab or link would land: position, and in the bar or not.
    pub drop: Option<(f32, bool)>,
    pub animation: Option<StripAnimation>,
    pub floating: Option<bool>,
    /// Norr's own pages and the source viewer can't be bookmarked.
    pub own_page: bool,
    /// In Layout::tabs order. The active index and actions use absolute indices.
    pub labels: Vec<TabLabel>,
    pub active: usize,
    pub active_home: bool,
    pub active_private: bool,
    pub hover: Action,
    pub panel: Action,
    pub maximized: bool,
    pub focused: bool,
    pub bookmarked: bool,
    pub protected: bool,
    pub blocked: u32,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
    pub http: bool,
}

fn color(v: u32) -> D2D1_COLOR_F {
    let v = crate::i18n::palette(v);
    D2D1_COLOR_F {
        r: ((v >> 16) & 255) as f32 / 255.,
        g: ((v >> 8) & 255) as f32 / 255.,
        b: (v & 255) as f32 / 255.,
        a: 1.,
    }
}
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

const ICON_SIZE: u32 = 32;
const ICON_BYTES: usize = (ICON_SIZE * ICON_SIZE * 4) as usize;

// Direct2D needs premultiplied BGRA, including at the translucent edges.
fn favicon_pixels(rgba: &[u8]) -> Option<[u8; ICON_BYTES]> {
    let mut bgra: [u8; ICON_BYTES] = rgba.try_into().ok()?;
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
    Some(bgra)
}

pub struct Painter {
    dw: IDWriteFactory,
    factory: ID2D1Factory,
    dc: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    tab: IDWriteTextFormat,
    small: IDWriteTextFormat,
    icon: IDWriteTextFormat,
    tiny: IDWriteTextFormat,
    // Only fixed Fluent icon code points and their font sizes. Never retain
    // page titles, bookmark text, URLs, counters, brushes or rendered pixels.
    glyphs: RefCell<BTreeMap<(u16, bool), IDWriteTextLayout>>,
}
impl Painter {
    pub fn new() -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dc = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                ..Default::default()
            })?;
            let brush = dc.CreateSolidColorBrush(&color(TEXT), None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let format = |face, size, weight, align| -> Result<IDWriteTextFormat> {
                let f = dw.CreateTextFormat(
                    face,
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("sv-SE"),
                )?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                f.SetTextAlignment(align)?;
                Ok(f)
            };
            let tab = format(
                w!("Segoe UI"),
                13.,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            )?;
            tab.SetTrimming(
                &DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                },
                &dw.CreateEllipsisTrimmingSign(&tab)?,
            )?;
            let small = format(
                w!("Segoe UI"),
                12.,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
            let icon = format(
                w!("Segoe Fluent Icons"),
                16.,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
            let tiny = format(
                w!("Segoe Fluent Icons"),
                12.,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            )?;
            Ok(Self {
                dw,
                factory,
                dc,
                brush,
                tab,
                small,
                icon,
                tiny,
                glyphs: RefCell::default(),
            })
        }
    }
    pub fn favicon(&self, rgba: &[u8]) -> Option<ID2D1Bitmap> {
        let bgra = favicon_pixels(rgba)?;
        let size = D2D_SIZE_U {
            width: ICON_SIZE,
            height: ICON_SIZE,
        };
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.,
            dpiY: 96.,
        };
        unsafe {
            self.dc
                .CreateBitmap(size, Some(bgra.as_ptr().cast()), ICON_SIZE * 4, &props)
                .ok()
        }
    }
    pub fn measure(&self, text: &str) -> f32 {
        let text: Vec<u16> = text.encode_utf16().take(200).collect();
        let mut size = DWRITE_TEXT_METRICS::default();
        unsafe {
            self.dw
                .CreateTextLayout(&text, &self.tab, 2000., 30.)
                .and_then(|layout| layout.GetMetrics(&mut size))
                .map_or(0., |_| size.widthIncludingTrailingWhitespace)
        }
    }
    /// Draw a list window with the same colors, fonts and icons as the toolbar.
    pub fn list(&self, hdc: HDC, bounds: RECT, scale: f32, draw: impl FnOnce(&Self)) -> Result<()> {
        unsafe {
            self.dc.BindDC(hdc, &bounds)?;
            self.dc.SetDpi(96. * scale, 96. * scale);
            self.dc.BeginDraw();
            self.dc.Clear(Some(&color(0x20222d)));
        }
        draw(self);
        unsafe { self.dc.EndDraw(None, None) }
    }
    pub fn label(&self, text: &str, b: D2D_RECT_F, c: u32) {
        self.text(text, &self.tab, b, c);
    }
    pub fn small_label(&self, text: &str, b: D2D_RECT_F, c: u32) {
        self.text(text, &self.small, b, c);
    }
    pub fn image(&self, bitmap: &ID2D1Bitmap, x: f32, y: f32, scale: f32, opacity: f32) {
        // Align to physical pixels even on fractionally scaled monitors.
        let snap = |dip: f32| (dip * scale).round() / scale;
        let size = snap(16.);
        let dest = rect(snap(x - size / 2.), snap(y - size / 2.), size, size);
        unsafe {
            self.dc.DrawBitmap(
                bitmap,
                Some(&dest),
                opacity,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    }
    fn ink(&self, c: u32) -> &ID2D1SolidColorBrush {
        unsafe {
            self.brush.SetColor(&color(c));
        }
        &self.brush
    }
    pub fn fill(&self, b: D2D_RECT_F, r: f32, c: u32) {
        let round = D2D1_ROUNDED_RECT {
            rect: b,
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.dc.FillRoundedRectangle(&round, self.ink(c));
        }
    }
    fn text(&self, t: &str, f: &IDWriteTextFormat, b: D2D_RECT_F, c: u32) {
        unsafe {
            self.dc.DrawText(
                &t.encode_utf16().collect::<Vec<_>>(),
                f,
                &b,
                self.ink(c),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
    pub fn glyph(&self, t: &'static str, x: f32, y: f32, c: u32, tiny: bool) {
        use std::collections::btree_map::Entry;
        let format = if tiny { &self.tiny } else { &self.icon };
        let bounds = rect(x - 12., y - 12., 24., 24.);
        // Natural DirectWrite layouts are in DIPs. Direct2D still handles
        // the current DPI, pixel alignment, foreground color and clipping.
        let mut units = t.encode_utf16();
        let (Some(code @ 0xe000..=0xf8ff), None) = (units.next(), units.next()) else {
            return self.text(t, format, bounds, c);
        };
        let Ok(mut glyphs) = self.glyphs.try_borrow_mut() else {
            return self.text(t, format, bounds, c);
        };
        unsafe {
            let layout = match glyphs.entry((code, tiny)) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    let Ok(layout) = self.dw.CreateTextLayout(&[code], format, 24., 24.) else {
                        return self.text(t, format, bounds, c);
                    };
                    entry.insert(layout)
                }
            };
            self.dc.DrawTextLayout(
                Vector2 {
                    X: bounds.left,
                    Y: bounds.top,
                },
                &*layout,
                self.ink(c),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
    }
    fn path(
        &self,
        x: f32,
        y: f32,
        s: f32,
        coords: &[(f32, f32)],
        c: u32,
        line: bool,
    ) -> Result<()> {
        unsafe {
            let geo = self.factory.CreatePathGeometry()?;
            let sink = geo.Open()?;
            let points = coords
                .iter()
                .map(|(a, b)| Vector2 {
                    X: x + s * a,
                    Y: y + s * b,
                })
                .collect::<Vec<_>>();
            sink.BeginFigure(points[0], D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(&points[1..]);
            sink.EndFigure(if line {
                D2D1_FIGURE_END_OPEN
            } else {
                D2D1_FIGURE_END_CLOSED
            });
            sink.Close()?;
            if line {
                self.dc.DrawGeometry(&geo, self.ink(c), 1.6, None);
            } else {
                self.dc.FillGeometry(&geo, self.ink(c), None);
            }
        }
        Ok(())
    }
    pub fn logo(&self, x: f32, y: f32) {
        let _ = self.path(
            x - 9.,
            y - 6.5,
            0.28,
            &[
                (0., 44.),
                (22., 5.),
                (31., 21.),
                (24., 33.),
                (22., 29.),
                (13.5, 44.),
            ],
            ACCENT,
            false,
        );
        let _ = self.path(
            x - 9.,
            y - 6.5,
            0.28,
            &[
                (19., 44.),
                (42., 3.),
                (65., 44.),
                (50., 44.),
                (42., 29.),
                (33.5, 44.),
            ],
            ACCENT,
            false,
        );
    }
    fn bookmarks_bar(&self, bar: &[BarSlot], hover: Action, scale: f32) {
        let y = HEIGHT + BAR_HEIGHT / 2. - 2.;
        for (i, slot) in bar.iter().enumerate() {
            if slot.kind == BarKind::Hint {
                self.label(&slot.text, rect(slot.x, y - 14., slot.w, 28.), MUTED);
                continue;
            }
            if hover == Action::Bar(i) {
                self.fill(rect(slot.x, y - 14., slot.w, 28.), 7., HOVER);
            }
            if let BarKind::More(_) = slot.kind {
                self.glyph("\u{e712}", slot.x + slot.w / 2., y, TEXT, true);
                continue;
            }
            match (&slot.icon, &slot.kind) {
                (Some(icon), _) => self.image(icon, slot.x + 16., y, scale, 1.),
                (_, BarKind::Folder(_)) => self.glyph("\u{e8b7}", slot.x + 16., y, ACCENT, false),
                _ => self.glyph("\u{e774}", slot.x + 16., y, MUTED, false),
            }
            self.label(
                &slot.text,
                rect(slot.x + 30., y - 15., slot.w - 38., 30.),
                TEXT,
            );
        }
    }

    pub fn inspector_bar(&self, hdc: HDC, bounds: RECT, scale: f32, hover: Action) -> Result<()> {
        let w = (bounds.right - bounds.left) as f32 / scale;
        let y = INSPECTOR_BAR / 2.;
        unsafe {
            self.dc.BindDC(hdc, &bounds)?;
            self.dc.SetDpi(96. * scale, 96. * scale);
            self.dc.BeginDraw();
            self.dc.Clear(Some(&color(TOP)));
        }
        self.glyph("\u{e943}", 21., y, ACCENT, false);
        self.text(
            crate::i18n::tr("Granska"),
            &self.tab,
            rect(36., 0., w - 104., INSPECTOR_BAR),
            TEXT,
        );
        for (x, action, glyph) in [
            (w - 50., Action::UndockInspector, "\u{e8a7}"),
            (w - 18., Action::Inspect, "\u{e711}"),
        ] {
            if hover == action {
                self.fill(rect(x - 13., y - 13., 26., 26.), 6., HOVER);
            }
            self.glyph(glyph, x, y, MUTED, true);
        }
        unsafe { self.dc.EndDraw(None, None) }
    }

    pub fn paint(&self, hdc: HDC, bounds: RECT, scale: f32, l: &Layout, v: &View) -> Result<()> {
        use Action::*;
        let w = l.w;
        let h = v.hover;
        unsafe {
            self.dc.BindDC(hdc, &bounds)?;
            self.dc.SetDpi(96. * scale, 96. * scale);
            self.dc.BeginDraw();
            self.dc.Clear(Some(&color(TOP)));
        }
        let bar_height = if v.bar.is_some() { BAR_HEIGHT } else { 0. };
        self.fill(
            rect(
                0.,
                TAB_ROW_HEIGHT,
                w,
                HEIGHT + bar_height - TAB_ROW_HEIGHT + 1.,
            ),
            0.,
            BAR,
        );
        for ((i, x, tw), tab) in l.tabs().zip(&v.labels) {
            let (x, tw) = v.animation.map_or((x, tw), |a| a.tab(i, x, tw));
            let pinned = i < l.pins;
            if let Detach(from, hint) = h
                && from == i
            {
                let tint = if tab.private { PRIVATE } else { ACCENT };
                self.fill(rect(x, 6., tw - 2., 34.), 9., tint);
                self.glyph("\u{e8a7}", x + 20., 23., FIELD, false);
                if !pinned {
                    self.text(
                        crate::i18n::tr(hint),
                        &self.tab,
                        rect(x + 36., 8., tw - 44., 30.),
                        FIELD,
                    );
                }
                continue;
            }
            let cx = x + tw - 21.;
            let active = v.active == i;
            let arrival = v
                .animation
                .filter(|a| active && a.removal.is_none())
                .map(|a| a.progress);
            if let Some(t) = arrival {
                // Unfold the tab from its landing position. Clip text, badge
                // and background as a unit, including pinned tabs.
                let extra = (1. - t) * (tw - 10.) * 0.5;
                unsafe {
                    self.dc.PushAxisAlignedClip(
                        &rect(x + extra, 0., tw - 2. * extra, TAB_ROW_HEIGHT),
                        D2D1_ANTIALIAS_MODE_ALIASED,
                    );
                }
            }
            if active {
                self.fill(rect(x, 6., tw - 2., 45.), 11., BAR);
                self.fill(rect(x, 32., tw - 2., 11.), 0., BAR);
            } else if h == Tab(i) || h == CloseTab(i) {
                self.fill(rect(x, 6., tw - 2., 34.), 9., 0x20222e);
            } else if i + 1 != v.active {
                self.fill(rect(x + tw - 1., 15., 1., 18.), 0., 0x383a46);
            }
            if tab.private {
                self.fill(rect(x + 9., 13., 22., 22.), 7., 0x204342);
                self.glyph("\u{e72e}", x + 20., 24., PRIVATE, true);
            } else if tab.home {
                self.logo(x + 20., 24.)
            } else if let Some(bitmap) = &tab.favicon {
                self.image(
                    bitmap,
                    x + 20.,
                    24.,
                    scale,
                    if tab.sleeping { 0.6 } else { 1. },
                );
            } else {
                self.glyph(
                    "\u{e774}",
                    x + 20.,
                    24.,
                    if active { ACCENT } else { MUTED },
                    false,
                )
            }
            if let Some(t) = arrival {
                let width = (tw - 10.) * (1. - t);
                self.fill(
                    rect(x + (tw - width) * 0.5, 6., width, 2.),
                    1.,
                    if tab.private { PRIVATE } else { ACCENT },
                );
            }
            if pinned {
                if arrival.is_some() {
                    unsafe { self.dc.PopAxisAlignedClip() };
                }
                if tab.audio && !tab.muted {
                    self.fill(rect(x + 26., 29., 6., 6.), 3., ACCENT);
                }
                continue;
            }
            let mut title_width = tw - 72.;
            if tab.sleeping || tab.audio || tab.muted {
                let (glyph, color) = if tab.muted {
                    ("\u{e74f}", MUTED)
                } else if tab.sleeping {
                    ("\u{e708}", FAINT)
                } else {
                    ("\u{e767}", ACCENT)
                };
                self.glyph(glyph, cx - 20., 24., color, true);
                title_width -= 18.;
            }
            self.text(
                &tab.title,
                &self.tab,
                rect(x + 37., 9., title_width, 30.),
                if active {
                    TEXT
                } else if tab.sleeping {
                    FAINT
                } else {
                    MUTED
                },
            );
            if h == CloseTab(i) {
                self.fill(rect(cx - 10., 14., 20., 20.), 5., HOVER)
            }
            self.glyph("\u{e711}", cx, 24., MUTED, true);
            if arrival.is_some() {
                unsafe { self.dc.PopAxisAlignedClip() };
            }
        }
        let add_x = v
            .animation
            .and_then(|a| a.removal.map(|(old, _)| a.interpolate(old.add_x, l.add_x)))
            .unwrap_or(l.add_x);
        for (x, a, g) in [(add_x, Add, "\u{e710}"), (w - 158., Tabs, "\u{e70d}")] {
            if h == a || v.panel == a {
                self.fill(rect(x - 15., 8., 30., 30.), 7., HOVER)
            }
            self.glyph(
                g,
                x,
                23.,
                if v.panel == a { ACCENT } else { TEXT },
                a == Tabs,
            );
        }
        for (x, a, g) in [
            (w - 115., Min, "\u{e921}"),
            (
                w - 69.,
                Max,
                if v.maximized { "\u{e923}" } else { "\u{e922}" },
            ),
            (w - 23., Quit, "\u{e8bb}"),
        ] {
            if h == a {
                self.fill(
                    rect(x - 23., 0., 46., 42.),
                    0.,
                    if a == Quit { 0xc42b42 } else { HOVER },
                )
            }
            self.glyph(g, x, 21., TEXT, true);
        }
        let private = v.active_private;
        if v.focused || private {
            self.fill(
                rect(151., 49., w - 340., 38.),
                19.,
                if private { PRIVATE } else { ACCENT },
            )
        }
        self.fill(rect(152.5, 50.5, w - 343., 35.), 17.5, FIELD);
        if private {
            let badge = rect(w - 316., 56., 80., 24.);
            self.fill(badge, 12., 0x204342);
            self.text(crate::i18n::tr("Inkognito"), &self.small, badge, PRIVATE);
        }
        if h == SiteIcon {
            self.fill(rect(158., 54., 32., 28.), 14., HOVER);
        }
        if v.own_page {
            self.logo(174., 68.)
        } else if v.active_home {
            self.glyph("\u{e721}", 174., 68., MUTED, false)
        } else if v.http {
            self.glyph("\u{e7ba}", 174., 68., 0xf7bb8d, false)
        } else {
            self.glyph("\u{e774}", 174., 68., MUTED, false)
        }
        for (x, a, g, enabled) in [
            (25., Back, "\u{e72b}", v.back),
            (60., Forward, "\u{e72a}", v.forward),
            (
                95.,
                Reload,
                if v.loading { "\u{e711}" } else { "\u{e72c}" },
                true,
            ),
            (130., Home, "\u{e80f}", true),
            (
                w - 211.,
                Star,
                if v.bookmarked { "\u{e735}" } else { "\u{e734}" },
                !v.active_home && !v.own_page,
            ),
            (w - 97., Bookmarks, "\u{e8a4}", true),
            (w - 61., Downloads, "\u{e896}", true),
            (w - 25., Menu, "\u{e712}", true),
        ] {
            if enabled && (h == a || v.panel == a) {
                self.fill(
                    rect(x - 15., 53., 30., 30.),
                    if a == Star { 15. } else { 7. },
                    HOVER,
                )
            }
            self.glyph(
                g,
                x,
                68.,
                if !enabled {
                    FAINT
                } else if v.panel == a || (a == Star && v.bookmarked) {
                    ACCENT
                } else {
                    TEXT
                },
                false,
            );
        }
        let x = w - 152.;
        let c = if v.protected { ACCENT } else { MUTED };
        self.fill(
            rect(x - 28., 52., 56., 32.),
            10.,
            if h == Shield || v.panel == Shield {
                0x49405e
            } else if v.protected {
                0x39324f
            } else {
                HOVER
            },
        );
        let _ = self.path(
            x - 19.,
            59.,
            1.,
            &[
                (8., 0.),
                (15.5, 3.),
                (15., 10.),
                (13., 14.),
                (8., 18.),
                (3., 14.),
                (1., 10.),
                (0.5, 3.),
            ],
            c,
            false,
        );
        let _ = self.path(
            x - 19.,
            59.,
            1.,
            if v.protected {
                &[(4.5, 8.), (7., 10.5), (11.5, 5.5)]
            } else {
                &[(4., 8.), (12., 8.)]
            },
            BAR,
            true,
        );
        let counter = if !v.protected {
            crate::i18n::tr("Av").into()
        } else if v.blocked > 99 {
            "99+".into()
        } else {
            v.blocked.to_string()
        };
        self.text(&counter, &self.small, rect(x - 1., 53., 26., 30.), c);
        if let Some(bar) = &v.bar {
            self.bookmarks_bar(bar, h, scale);
        }
        if let Some(docking) = v.floating {
            // Leave all tab content, including the title, visible.
            let accent = if v.active_private { PRIVATE } else { ACCENT };
            let x = l.add_x + 26.;
            if x + 151. < w - 178. {
                self.fill(
                    rect(x, 10., 148., 25.),
                    12.5,
                    if docking { accent } else { BAR },
                );
                let ink = if docking { FIELD } else { accent };
                self.glyph(
                    if docking { "\u{e710}" } else { "\u{e8a7}" },
                    x + 16.,
                    22.5,
                    ink,
                    true,
                );
                self.small_label(
                    crate::i18n::tr(if docking {
                        "Infoga flik"
                    } else {
                        "Flytta fönster"
                    }),
                    rect(x + 22., 10., 116., 25.),
                    ink,
                );
            }
            self.fill(rect(0., TAB_ROW_HEIGHT - 2., w, 2.), 0., accent);
        }
        if let Some((x, in_bar)) = v.drop {
            let y = if in_bar { HEIGHT + 4. } else { 9. };
            self.fill(rect(x - 1.5, y, 3., 27.), 1.5, ACCENT);
            if !in_bar {
                self.fill(rect(x - 3.5, y - 2., 7., 7.), 3.5, ACCENT);
                self.fill(rect(x - 3.5, y + 22., 7., 7.), 3.5, ACCENT);
            }
        }
        unsafe { self.dc.EndDraw(Option::None, Option::None) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::{ffi::c_void, time::Instant};
    use windows::Win32::Graphics::Gdi::{
        BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GdiFlush, HBITMAP, HGDIOBJ, SelectObject,
    };

    struct Surface {
        dc: HDC,
        bitmap: HBITMAP,
        old: HGDIOBJ,
        pixels: *mut c_void,
        bounds: RECT,
    }
    impl Drop for Surface {
        fn drop(&mut self) {
            unsafe {
                if !self.old.is_invalid() {
                    SelectObject(self.dc, self.old);
                }
                if !self.bitmap.is_invalid() {
                    let _ = DeleteObject(self.bitmap.into());
                }
                let _ = DeleteDC(self.dc);
            }
        }
    }
    impl Surface {
        fn new(width: i32, height: i32) -> Self {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            unsafe {
                let dc = CreateCompatibleDC(None);
                assert!(!dc.is_invalid());
                let mut s = Self {
                    dc,
                    bitmap: HBITMAP::default(),
                    old: HGDIOBJ::default(),
                    pixels: std::ptr::null_mut(),
                    bounds: RECT {
                        left: 0,
                        top: 0,
                        right: width,
                        bottom: height,
                    },
                };
                s.bitmap =
                    CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut s.pixels, None, 0)
                        .unwrap();
                s.old = SelectObject(dc, s.bitmap.into());
                assert!(!s.old.is_invalid() && !s.pixels.is_null());
                s
            }
        }
        fn snapshot(&self) -> Vec<u32> {
            // EndDraw and GdiFlush finish all writes. A 32-bit DIB has
            // exactly width pixels per scan line. Copy before drawing again.
            let count = (self.bounds.right * self.bounds.bottom) as usize;
            unsafe {
                assert!(GdiFlush().as_bool());
                std::slice::from_raw_parts(self.pixels.cast::<u32>(), count).to_vec()
            }
        }
    }

    #[test]
    fn closing_gap_tracks_the_same_tab_after_removal() {
        let old = Layout::new(1200., 1, 4, 1);
        let new = Layout::new(1200., 1, 3, 1);
        let mut frame = StripAnimation {
            progress: 0.,
            removal: Some((old, 1)),
        };
        let end = (new.tab_x(1), new.tab_width(1));
        assert_eq!(frame.tab(1, end.0, end.1), (old.tab_x(2), old.tab_width(2)));
        assert_eq!(frame.tab(0, 10., PIN_WIDTH), (10., PIN_WIDTH));
        frame.progress = 1.;
        assert_eq!(frame.tab(1, end.0, end.1), end);
    }

    #[test]
    #[ignore = "Off-screen Direct2D pixel comparison and icon drawing timings"]
    fn glyph_layout_pixels_and_timing() {
        const ICONS: [&str; 45] = [
            "\u{e708}", "\u{e70d}", "\u{e70f}", "\u{e710}", "\u{e711}", "\u{e712}", "\u{e713}",
            "\u{e718}", "\u{e71e}", "\u{e721}", "\u{e72a}", "\u{e72b}", "\u{e72c}", "\u{e72e}",
            "\u{e734}", "\u{e735}", "\u{e738}", "\u{e749}", "\u{e74d}", "\u{e74f}", "\u{e767}",
            "\u{e774}", "\u{e77a}", "\u{e78b}", "\u{e7a7}", "\u{e7ba}", "\u{e7e8}", "\u{e80f}",
            "\u{e81c}", "\u{e896}", "\u{e8a4}", "\u{e8a5}", "\u{e8a7}", "\u{e8b7}", "\u{e8bb}",
            "\u{e8c8}", "\u{e8d7}", "\u{e921}", "\u{e922}", "\u{e923}", "\u{e943}", "\u{ea18}",
            "\u{ec15}", "\u{ec7a}", "\u{ed1a}",
        ];
        const PER_FRAME: usize = ICONS.len() * 2;
        const SAMPLES: usize = 31;
        const FRAMES: usize = 12;

        // Reuse layouts across DPI changes on the same renderer.
        let painter = Painter::new().unwrap();
        for scale in [1.0_f32, 1.25, 1.5] {
            let surfaces =
                [(); 2].map(|_| Surface::new((420. * scale) as i32, (168. * scale) as i32));
            let draw = |cached: bool, variant: usize| {
                let target = &surfaces[usize::from(cached)];
                painter
                    .list(target.dc, target.bounds, scale, |p| {
                        for i in 0..PER_FRAME {
                            let icon = ICONS[i % ICONS.len()];
                            let tiny = i >= ICONS.len();
                            let mut x = 14. + 28. * (i % 15) as f32;
                            let mut y = 14. + 28. * (i / 15) as f32;
                            if variant % 2 == 1 {
                                // Fractional origins and partial clipping at the DIB edges.
                                x += match i % 15 {
                                    0 => -10.5,
                                    14 => 10.25,
                                    _ => 0.5,
                                };
                                y += 0.25;
                            }
                            let c = [TEXT, ACCENT, FAINT, PRIVATE][(i + variant) % 4];
                            if cached {
                                p.glyph(icon, x, y, c, tiny);
                            } else {
                                let format = if tiny { &p.tiny } else { &p.icon };
                                p.text(icon, format, rect(x - 12., y - 12., 24., 24.), c);
                            }
                        }
                    })
                    .unwrap();
            };
            for variant in 0..4 {
                draw(false, variant);
                draw(true, variant);
                let a = surfaces[0].snapshot();
                let b = surfaces[1].snapshot();
                assert!(a.iter().any(|&v| v != a[0]), "blank reference");
                let differences = a.iter().zip(&b).filter(|(x, y)| x != y).count();
                assert_eq!(differences, 0, "scale {scale}, variant {variant}");
                assert_eq!(painter.glyphs.borrow().len(), PER_FRAME);
            }
            // Exclude warm-up and pixel reads. Alternate which path goes first.
            let mut timings = [[0_u128; SAMPLES]; 2];
            for i in 0..SAMPLES {
                for cached in [i % 2 == 0, i % 2 != 0] {
                    let start = Instant::now();
                    for frame in 0..FRAMES {
                        draw(cached, frame);
                    }
                    assert!(unsafe { GdiFlush() }.as_bool());
                    timings[usize::from(cached)][i] = start.elapsed().as_nanos();
                }
            }
            let [original, cached] = timings.map(|mut block| {
                block.sort_unstable();
                block[SAMPLES / 2] as f64 / FRAMES as f64 / 1000.
            });
            println!(
                "scale={scale} identical_bitmaps=4 samples={SAMPLES} frames_per_sample={FRAMES} \
                icons_per_frame={PER_FRAME} draws_per_path={} cached_layouts={} \
                median_original_us={original:.2} median_cached_us={cached:.2} speedup={:.3}x",
                PER_FRAME * SAMPLES * FRAMES,
                painter.glyphs.borrow().len(),
                original / cached,
            );
        }
    }

    #[test]
    fn pinned_tabs_stay_visible_and_have_no_close_button() {
        let l = Layout::new(1000., 2, 30, 29);
        let shown: Vec<_> = l.tabs().map(|(i, _, _)| i).collect();
        assert_eq!(shown[..2], [0, 1]);
        assert_eq!(*shown.last().unwrap(), 29);
        assert_eq!(l.hit(10. + PIN_WIDTH - 21., 24.), Action::Tab(0));
        assert_eq!(l.hit(10. + PIN_WIDTH + 5., 24.), Action::Tab(1));
        let l = Layout::new(1280., 0, 3, 0);
        assert_eq!(l.hit(15., 24.), Action::Tab(0));
        assert_eq!(l.hit(10. + 245. - 21., 24.), Action::CloseTab(0));
        assert_eq!((l.slot(0.), l.slot(300.), l.slot(900.)), (0, 1, 3));
        assert_eq!(Layout::new(1280., 1, 1, 0).tabs().count(), 1);
    }

    #[test]
    #[ignore = "Release profile measurement"]
    fn label_cost() {
        let titles: Vec<_> = (0..300)
            .map(|i| format!("Dokument {i} • Bokmärken och webbsidor"))
            .collect();
        let layout = Layout::new(1280., 3, 300, 294);
        crate::performance::compare(
            "paint.labels",
            || &titles,
            |t| t.to_vec(),
            |t| layout.visible(t).cloned().collect::<Vec<_>>(),
        );
    }
    #[test]
    fn visible_labels_match_painted_indices_for_large_sessions() {
        for (count, pins) in [(0usize, 0), (1, 0), (1, 1), (300, 0), (300, 3), (300, 300)] {
            let tabs: Vec<_> = (0..count).collect();
            for active in [0, pins, count / 2, count.saturating_sub(1)] {
                let layout = Layout::new(1280., pins, count, active);
                let labels: Vec<_> = layout.visible(&tabs).copied().collect();
                let drawn: Vec<_> = layout.tabs().map(|(i, _, _)| i).collect();
                assert_eq!(labels, drawn);
                if active < count {
                    assert!(labels.contains(&active));
                }
                if count == 300 && pins < 4 {
                    assert!(labels.len() < 15);
                }
            }
        }
    }

    #[test]
    fn favicon_checks_size_and_premultiplies_alpha() {
        let mut rgba = [0; ICON_BYTES];
        rgba[..12].copy_from_slice(&[21, 33, 75, 255, 255, 63, 24, 128, 200, 150, 100, 0]);
        let bgra = favicon_pixels(&rgba).unwrap();
        assert_eq!(
            &bgra[..12],
            &[75, 33, 21, 255, 12, 32, 128, 128, 0, 0, 0, 0]
        );
        assert!(favicon_pixels(&rgba[1..]).is_none());
    }
}
