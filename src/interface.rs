//! Native Slint surfaces. Browser actions, the EDIT control's IME and focus,
//! mouse capture and WebView2 continue to share the host's Win32 apartment.
mod geometry;
mod surface;
use super::*;
use geometry::{Button, Rail, Toolbar};
pub(crate) use geometry::{CREDITS, HEIGHT};
use i18n::tr;
use slint::{Color, Model, SharedString};
use surface::{Surface, reconcile};
use windows::Win32::{
    Foundation::POINT,
    Graphics::Gdi::{HDC, RectVisible},
};
slint::include_modules!();

pub(crate) const TIMER: usize = 4;
pub(crate) fn parse_accent(s: &str) -> Option<u32> {
    let digits = s.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}

// Preserve hue while keeping accent icons legible in either appearance.
pub(crate) fn accent(s: &str, light: bool) -> u32 {
    let c = parse_accent(s).unwrap_or(0xad9aff);
    let rgb = [(c >> 16) as u8, (c >> 8) as u8, c as u8];
    let brightness = (u32::from(rgb[0]) * 3 + u32::from(rgb[1]) * 6 + u32::from(rgb[2])) / 10;
    let [r, g, b] = rgb.map(|channel| {
        let v = u32::from(channel);
        if light && brightness > 110 {
            v * 110 / brightness
        } else if !light && brightness < 152 {
            255 - (255 - v) * 103 / (255 - brightness)
        } else {
            v
        }
    });
    r << 16 | g << 8 | b
}

#[derive(Default)]
pub(crate) struct Chrome {
    rail: OnceCell<Surface>,
    toolbar: OnceCell<Surface>,
    credits: OnceCell<Surface>,
    pub about: Cell<bool>,
    pub follow_active: Cell<bool>,
    pub expand_narrow: Cell<bool>,
    scroll: Cell<usize>,
    wheel: Cell<i32>,
}

impl Chrome {
    pub fn new() -> windows::core::Result<Self> {
        let ui = Self::default();
        let create = || {
            Surface::new().map_err(|error| {
                windows::core::Error::new(
                    windows::Win32::Foundation::E_FAIL,
                    format!("Slint: {error}"),
                )
            })
        };
        let side = create()?;
        side.frame.set_rail(true);
        let _ = ui.rail.set(side);
        let _ = ui.toolbar.set(create()?);
        Ok(ui)
    }
}

impl App {
    pub(crate) fn rail_width(&self) -> f32 {
        if self.fullscreen.get() {
            return 0.;
        }
        let settings = self.settings.borrow();
        if !settings.vertical_tabs {
            return 0.;
        }
        if settings.sidebar
            && (self.client().right >= self.px(860.) || self.interface.expand_narrow.get())
        {
            232.
        } else {
            56.
        }
    }

    pub(crate) fn rail(&self) -> Option<Rail> {
        let width = self.rail_width();
        if width == 0. {
            return None;
        }
        let ui = &self.interface;
        let rail = Rail::new(
            width > 100.,
            self.client().bottom as f32 / self.scale.get(),
            self.tabs.borrow().len(),
            ui.scroll.get(),
            ui.follow_active.get().then(|| self.active.get()),
        );
        Some(rail)
    }

    pub(crate) fn toolbar(&self) -> Option<Toolbar> {
        let left = self.rail_width();
        (left > 0.).then(|| Toolbar {
            left,
            width: self.client().right as f32 / self.scale.get() - left,
        })
    }

    pub(crate) fn toolbar_height(&self) -> f32 {
        if self.rail_width() > 0. {
            HEIGHT
        } else {
            chrome::HEIGHT
        }
    }

    pub(crate) fn address_rect(&self) -> (f32, f32, f32, f32) {
        let private = self.current().is_some_and(|t| t.private);
        self.toolbar()
            .map_or_else(|| self.layout().edit(private), |bar| bar.edit(private))
    }

    pub(crate) fn reflow_chrome(&self) {
        self.interface.follow_active.set(true);
        self.update_chrome();
        self.resize();
        self.place_panel();
    }

    pub(crate) fn sync_about(&self) {
        let about = self
            .current()
            .is_some_and(|t| navigation::page_name(&t.url.borrow()) == Some("om"));
        if self.interface.about.replace(about) != about {
            self.resize();
            self.place_panel();
        }
    }

    pub(crate) fn chrome_hit(&self, x: f32, y: f32) -> Action {
        if let Some(side) = self.rail()
            && x < side.width
        {
            return side.hit(x, y, |i| self.tabs.borrow()[i].pinned.get());
        }
        if let Some(action) = self.bar_hit(x, y) {
            return action;
        }
        if self.interface.about.get() && (self.top() - CREDITS..self.top()).contains(&y) {
            let w = self.client().right as f32 / self.scale.get();
            return if x >= w - 256. {
                Action::SlintSite
            } else {
                Action::None
            };
        }
        if let Some(top) = self.toolbar() {
            if y < HEIGHT {
                top.hit(x, y)
            } else {
                Action::None
            }
        } else {
            self.layout().hit(x, y)
        }
    }

    pub(crate) fn scroll_rail(&self, p: POINT, delta: i16) -> bool {
        let Some(side) = self.rail() else {
            return false;
        };
        if !(0..self.px(side.width)).contains(&p.x) || side.capacity >= side.count {
            return false;
        }
        let amount = self.interface.wheel.get() + i32::from(delta);
        self.interface.wheel.set(amount % 120);
        let first = side
            .first
            .saturating_add_signed(-((amount / 120) * 3) as isize)
            .min(side.count.saturating_sub(side.capacity));
        if first != side.first {
            self.interface.follow_active.set(false);
            self.interface.scroll.set(first);
            self.hover.set(Action::None);
            self.redraw();
        }
        true
    }

    fn set_skin(&self, s: &Surface) {
        let settings = self.settings.borrow();
        let c = accent(&settings.accent, i18n::light());
        s.theme(
            i18n::light(),
            Color::from_rgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8),
            settings.translucency,
        );
    }

    // Buttons are positioned by the same geometry that handles capture,
    // keyboard shortcuts, context menus and middle clicks.
    fn tools(&self, s: &Surface, buttons: impl Iterator<Item = Button>) {
        use Action::*;
        let current = self.current();
        let tab = current.as_deref();
        let active = self.hover.get();
        let panel = self.panel.anchor();
        let popup = self.popup.anchor();
        reconcile(
            &s.tools,
            buttons.enumerate().map(|(i, b)| {
                let mut selected = b.action == panel || b.action == popup;
                let mut disabled = false;
                let mut label = SharedString::default();
                let symbol = match b.action {
                    ToggleSidebar => "\u{e700}",
                    AddPrivate => "\u{e72e}",
                    Tabs => "\u{e71c}",
                    History => "\u{e81c}",
                    Bookmarks => "\u{e8a4}",
                    Downloads => "\u{e896}",
                    Page(_) => "\u{e713}",
                    Back => {
                        disabled = !tab.is_some_and(|t| t.back.get());
                        "\u{e72b}"
                    }
                    Forward => {
                        disabled = !tab.is_some_and(|t| t.forward.get());
                        "\u{e72a}"
                    }
                    Reload if tab.is_some_and(|t| t.loading.get()) => "\u{e711}",
                    Reload => "\u{e72c}",
                    Home => "\u{e80f}",
                    Star => {
                        disabled = tab.is_none_or(|t| {
                            t.private || t.own_page() || t.is_source() || *t.url.borrow() == HOME
                        });
                        let saved = tab
                            .is_some_and(|t| self.settings.borrow().is_bookmarked(&t.url.borrow()));
                        if saved {
                            selected = true;
                            "\u{e735}"
                        } else {
                            "\u{e734}"
                        }
                    }
                    SiteIcon if tab.is_some_and(|t| t.private) => "\u{e72e}",
                    SiteIcon if tab.is_some_and(|t| t.url.borrow().starts_with("http://")) => {
                        "\u{e7ba}"
                    }
                    SiteIcon if tab.is_some_and(|t| *t.url.borrow() == HOME) => "\u{e721}",
                    SiteIcon => "\u{e774}",
                    Shield => {
                        let protected = tab.is_some_and(|t| {
                            self.shield(t.private).borrow().protected(&t.url.borrow())
                        });
                        selected |= protected;
                        let count = tab.map_or(0, |t| t.blocked.get());
                        label = if b.width < 50. {
                            SharedString::default()
                        } else if !protected {
                            tr("Av").into()
                        } else if count > 99 {
                            "99+".into()
                        } else {
                            slint::format!("{count}")
                        };
                        "\u{ea18}"
                    }
                    Min => "\u{e921}",
                    Max if unsafe { IsZoomed(self.hwnd) }.as_bool() => "\u{e923}",
                    Max => "\u{e922}",
                    Quit => "\u{e8bb}",
                    _ => "\u{e712}",
                };
                let glyph = s
                    .tools
                    .row_data(i)
                    .map(|t| t.glyph)
                    .filter(|v| v == symbol)
                    .unwrap_or_else(|| symbol.into());
                Tool {
                    left: b.x,
                    top: b.y,
                    span: b.width,
                    glyph,
                    label,
                    selected,
                    disabled,
                    hot: b.action == active && !disabled,
                    danger: b.action == Quit,
                    system: matches!(b.action, Min | Max | Quit),
                }
            }),
        );
    }

    fn paint_rail(&self, s: &Surface, dc: HDC, side: Rail) -> bool {
        self.set_skin(s);
        let frame = &s.frame;
        let hot = self.hover.get();
        frame.set_compact(side.compact());
        frame.set_adding(hot == Action::Add);
        frame.set_moving(self.floating.get().is_some());
        frame.set_incognito(self.current().is_some_and(|t| t.private));
        frame.set_new_tab(tr("Ny flik").into());
        frame.set_tabs_title(tr("Flikar").into());
        frame.set_count(side.count as i32);
        frame.set_offset(side.first as i32);
        frame.set_list_top(side.start);
        frame.set_row_height(side.row_height());
        frame.set_insertion(
            self.drop_mark
                .get()
                .filter(|(_, bar)| !bar)
                .map_or(-1., |(at, _)| at),
        );
        self.interface.scroll.set(side.first);
        self.interface.follow_active.set(false);
        self.tools(s, side.buttons());
        {
            let tabs = self.tabs.borrow();
            reconcile(
                &s.rows,
                (side.first..side.end()).map(|i| {
                    let t = &tabs[i];
                    let closing = hot == Action::CloseTab(i);
                    let text = t.title.borrow();
                    let title = match hot {
                        Action::Detach(index, hint) if i == index => tr(hint).into(),
                        _ => s
                            .rows
                            .row_data(i - side.first)
                            .map(|r| r.title)
                            .filter(|old| old.as_str() == text.as_str())
                            .unwrap_or_else(|| text.as_str().into()),
                    };
                    TabItem {
                        title,
                        incognito: t.private,
                        current: self.active.get() == i,
                        icon: if t.private {
                            Default::default()
                        } else {
                            t.favicon.image()
                        },
                        home: *t.url.borrow() == HOME,
                        pinned: t.pinned.get(),
                        sleeping: t.sleeping.get(),
                        muted: t.muted.get(),
                        audio: t.audio.get(),
                        hot: closing || hot == Action::Tab(i),
                        closing,
                    }
                }),
            );
        }
        let mut r = self.client();
        r.right = self.px(side.width);
        s.paint(dc, r, self.scale.get())
    }

    fn paint_toolbar(
        &self,
        s: &Surface,
        dc: HDC,
        area: RECT,
        field: (f32, f32),
        buttons: impl Iterator<Item = Button>,
    ) -> bool {
        self.set_skin(s);
        let (x, w) = field;
        s.frame.set_address_left(x);
        s.frame.set_address_width(w);
        s.frame
            .set_incognito(self.current().is_some_and(|t| t.private));
        s.frame.set_private_label(tr("Inkognito").into());
        s.frame.set_editing(self.focused());
        self.tools(s, buttons);
        s.paint(dc, area, self.scale.get())
    }

    pub(crate) fn paint_interface(&self, painter: &Painter, dc: HDC) {
        let ui = &self.interface;
        slint::platform::update_timers_and_animations();
        let mut area = self.client();
        let scale = self.scale.get();
        let mut animating = false;
        area.bottom = self.px(self.top() - if ui.about.get() { CREDITS } else { 0. });
        let mut navigation = area;
        navigation.bottom = self.px(self.toolbar_height());
        if let (Some(side), Some(bar)) = (self.rail(), self.toolbar()) {
            if let Some(s) = ui.rail.get() {
                animating |= self.paint_rail(s, dc, side);
            }
            if let Some(s) = ui.toolbar.get() {
                navigation.left = self.px(bar.left);
                animating |= self.paint_toolbar(s, dc, navigation, bar.field(), bar.all());
            }
        } else {
            let layout = self.layout();
            let mut strip = area;
            strip.bottom = self.px(chrome::TAB_ROW_HEIGHT);
            // Avoid cloning page titles or drawing tabs for a toolbar-only update.
            if unsafe { RectVisible(dc, &strip) }.as_bool() {
                let _ = painter.tab_strip(dc, strip, scale, &layout, &self.strip_view(&layout));
            }
            // Slint draws the same navigation controls beneath the native tab
            // strip. The EDIT control and WebView2 stay in their own HWNDs.
            navigation.top = strip.bottom;
            if let Some(s) = ui.toolbar.get() {
                let buttons = layout
                    .controls()
                    .into_iter()
                    .map(|(action, x, radius)| Button {
                        action,
                        x: x - radius,
                        y: 9.,
                        width: 2. * radius,
                    });
                animating |= self.paint_toolbar(s, dc, navigation, layout.field(), buttons);
            }
        }
        area.top = navigation.bottom;
        area.left = navigation.left;
        if self.bar_visible() && unsafe { RectVisible(dc, &area) }.as_bool() {
            let _ = painter.list(dc, area, scale, |p| {
                p.bookmarks_bar(&self.bar.borrow(), self.hover.get(), scale, 0.);
                if let Some((x, true)) = self.drop_mark.get() {
                    p.fill(chrome::rect(x - 1., 3., 2., 27.), 1., chrome::ACCENT);
                }
            });
        }
        if ui.about.get() {
            if ui.credits.get().is_none()
                && let Ok(s) = Surface::new()
            {
                s.frame.set_credits(true);
                s.frame.set_version(env!("CARGO_PKG_VERSION").into());
                let _ = ui.credits.set(s);
            }
            if let Some(s) = ui.credits.get() {
                self.set_skin(s);
                area.left = self.px(self.rail_width());
                area.top = area.bottom;
                area.bottom = self.px(self.top());
                animating |= s.paint(dc, area, scale);
            }
        }
        // One-shot. No animation clock wakes the process while idle.
        if animating {
            unsafe {
                SetTimer(Some(self.hwnd), TIMER, 16, None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_six_digit_colors_enter_the_palette() {
        assert_eq!(parse_accent("#A011ff"), Some(0xa011ff));
        for invalid in ["#fff", " #112233", "#+11223", "red", "#00000000"] {
            assert_eq!(parse_accent(invalid), None);
        }
        assert_eq!(accent("#FFFFFF", true), 0x6e6e6e);
        assert_eq!(accent("#000000", false), 0x989898);
    }
}
