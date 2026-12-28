//! Menus and address suggestions. One small native window, drawn like the
//! toolbar: it opens at once and needs no extra web process.
use super::*;
use crate::i18n::tr;
use windows::{
    Win32::{
        Foundation::{COLORREF, LRESULT, POINT},
        Graphics::{Direct2D::ID2D1Bitmap, Dwm::*, Gdi::*},
        System::LibraryLoader::GetModuleHandleW,
    },
    core::PCWSTR,
};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Closed,
    Menu,
    Suggestions,
}

#[derive(Clone)]
pub enum Pick {
    Act(Action),
    Open(String, TabFocus),
    /// Fill the address bar on hover and go there on Enter or click.
    Go(String),
    Tab(TabCommand, Weak<Tab>),
    Bookmark(BookmarkCommand, String),
    RestoreSession,
    Copy(String),
    Folder(String),
    None,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TabCommand {
    Reload,
    Duplicate,
    Detach,
    Pin,
    Mute,
    Close,
    CloseOthers,
    CloseRight,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BookmarkCommand {
    Edit,
    Delete,
    OpenFolder,
}

#[derive(Clone)]
pub struct Item {
    pub glyph: &'static str,
    pub icon: Option<ID2D1Bitmap>,
    pub text: String,
    pub detail: String,
    pub pick: Pick,
    pub enabled: bool,
}
#[derive(Clone)]
pub enum Row {
    Line,
    Zoom(i32),
    Item(Item),
}

pub fn item(glyph: &'static str, text: impl Into<String>, detail: &str, pick: Pick) -> Item {
    Item {
        glyph,
        icon: None,
        text: text.into(),
        detail: detail.to_owned(),
        pick,
        enabled: true,
    }
}
pub fn row(glyph: &'static str, text: impl Into<String>, detail: &str, pick: Pick) -> Row {
    Row::Item(item(glyph, text, detail, pick))
}
impl Item {
    pub fn when(mut self, enabled: bool) -> Row {
        self.enabled = enabled;
        Row::Item(self)
    }
}

const PAD: f32 = 6.;
const ZOOM: [(f32, Action, &str); 3] = [
    (118., Action::ZoomOut, "\u{e738}"),
    (72., Action::ZoomReset, ""),
    (26., Action::ZoomIn, "\u{e710}"),
];

impl Row {
    fn height(&self) -> f32 {
        match self {
            Row::Line => 9.,
            Row::Zoom(_) => 36.,
            Row::Item(_) => 32.,
        }
    }
}

#[derive(Default)]
pub struct Popup {
    hwnd: Cell<HWND>,
    kind: Cell<Kind>,
    rows: RefCell<Vec<Row>>,
    hover: Cell<Option<usize>>,
    zoom: Cell<Option<usize>>,
    scroll: Cell<f32>,
    size: Cell<(f32, f32)>,
    anchor: Cell<Action>,
    /// A press outside closed the menu. Don't open it again on release.
    pub closed_by: Cell<Action>,
}

impl Popup {
    pub fn kind(&self) -> Kind {
        self.kind.get()
    }
    pub fn anchor(&self) -> Action {
        if self.kind.get() == Kind::Menu {
            self.anchor.get()
        } else {
            Action::None
        }
    }
    fn content(&self) -> f32 {
        self.rows.borrow().iter().map(Row::height).sum::<f32>() + 2. * PAD
    }
    fn at(&self, y: f32) -> Option<usize> {
        let mut top = PAD - self.scroll.get();
        self.rows.borrow().iter().position(|row| {
            let inside = y >= top && y < top + row.height();
            top += row.height();
            inside
        })
    }
    fn usable(&self, i: usize) -> bool {
        match self.rows.borrow().get(i) {
            Some(Row::Item(item)) => item.enabled && !matches!(item.pick, Pick::None),
            Some(Row::Zoom(_)) => true,
            _ => false,
        }
    }
}

impl App {
    /// x is the left edge, or the right edge when `right` is set, in 96-dpi
    /// units of the main window.
    pub(super) fn show_popup(
        &self,
        kind: Kind,
        anchor: Action,
        rows: Vec<Row>,
        at: (f32, f32),
        w: f32,
        right: bool,
    ) {
        let p = &self.popup;
        if rows.is_empty() {
            return self.hide_popup();
        }
        // Let long translated commands and shortcuts fit side by side.
        // Never use arbitrary page, bookmark or folder names to size menus.
        let w = if kind == Kind::Menu
            && let Some(painter) = self.painter.get()
        {
            rows.iter().fold(w, |width, row| {
                let Row::Item(item) = row else { return width };
                if matches!(item.pick, Pick::Go(_) | Pick::Folder(_) | Pick::Open(_, _)) {
                    return width;
                }
                let detail = if item.detail.is_empty() {
                    0.
                } else {
                    painter.measure(&item.detail) + 10.
                };
                width.max(
                    (painter.measure(&item.text) + detail + 66.)
                        .ceil()
                        .min(520.),
                )
            })
        } else {
            w
        };
        let reuse = p.kind.get() == kind && !p.hwnd.get().is_invalid();
        if !reuse {
            self.hide_popup();
        }
        if kind == Kind::Menu {
            if !self.panel.docked() {
                self.hide_panel();
            }
            // Keys go to the window while a menu is open, not to the page.
            let _ = unsafe { SetFocus(Some(self.hwnd)) };
        }
        p.rows.replace(rows);
        p.hover.set(None);
        p.zoom.set(None);
        p.scroll.set(0.);
        let content = p.content();
        let mut origin = POINT {
            x: self.px(if right { at.0 - w } else { at.0 }),
            y: self.px(at.1),
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        unsafe {
            let _ = ClientToScreen(self.hwnd, &mut origin);
            let _ = GetMonitorInfoW(
                MonitorFromPoint(origin, MONITOR_DEFAULTTONEAREST),
                &mut info,
            );
        }
        let work = info.rcWork;
        let width = self.px(w).min((work.right - work.left).max(1));
        let height = self
            .px(content)
            .min((work.bottom - origin.y - 8).max(self.px(120.)));
        origin.x = origin.x.min(work.right - width).max(work.left);
        origin.y = origin.y.min(work.bottom - height).max(work.top);
        p.size.set((
            width as f32 / self.scale.get(),
            height as f32 / self.scale.get(),
        ));
        unsafe {
            if !reuse {
                let instance = GetModuleHandleW(None).ok().map(|m| m.into());
                let class = w!("NorrPopup");
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(popup_proc),
                    hInstance: instance.unwrap_or_default(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: class,
                    ..Default::default()
                });
                let Ok(hwnd) = CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    class,
                    PCWSTR::null(),
                    WS_POPUP,
                    origin.x,
                    origin.y,
                    width,
                    height,
                    Some(self.hwnd),
                    None,
                    instance,
                    None,
                ) else {
                    return;
                };
                // Rounded corners and a shadow on Windows 11.
                let round = DWMWCP_ROUND;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    (&raw const round).cast(),
                    size_of_val(&round) as u32,
                );
                let border = COLORREF(0x005a4844);
                let _ =
                    DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&raw const border).cast(), 4);
                p.hwnd.set(hwnd);
            }
            p.kind.set(kind);
            p.anchor.set(anchor);
            let _ = SetWindowPos(
                p.hwnd.get(),
                Some(HWND_TOP),
                origin.x,
                origin.y,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = InvalidateRect(Some(p.hwnd.get()), None, false);
        }
        if !reuse {
            self.redraw();
        }
    }

    pub(super) fn hide_popup(&self) {
        let p = &self.popup;
        if p.kind.replace(Kind::Closed) == Kind::Closed {
            return;
        }
        let hwnd = p.hwnd.take();
        p.rows.borrow_mut().clear();
        if !hwnd.is_invalid() {
            let _ = unsafe { DestroyWindow(hwnd) };
        }
        self.redraw();
    }

    fn popup_redraw(&self) {
        let _ = unsafe { InvalidateRect(Some(self.popup.hwnd.get()), None, false) };
    }

    fn popup_hover(&self, index: Option<usize>, zoom: Option<usize>) {
        let p = &self.popup;
        let changed = p.hover.replace(index) != index;
        if p.zoom.replace(zoom) != zoom || changed {
            self.popup_redraw();
        }
    }

    /// Move the selection and keep it in view.
    fn popup_step(&self, forward: bool) {
        let p = &self.popup;
        let n = p.rows.borrow().len();
        if n == 0 {
            return;
        }
        let mut i = p.hover.get().unwrap_or(if forward { n - 1 } else { 0 });
        for _ in 0..n {
            i = if forward {
                (i + 1) % n
            } else {
                (i + n - 1) % n
            };
            if p.usable(i) {
                break;
            }
        }
        let zoom = matches!(p.rows.borrow().get(i), Some(Row::Zoom(_))).then_some(2);
        let top: f32 = p.rows.borrow()[..i].iter().map(Row::height).sum::<f32>() + PAD;
        let height = p.rows.borrow()[i].height();
        let view = p.size.get().1;
        p.scroll.set(
            p.scroll
                .get()
                .clamp((top + height + PAD - view).max(0.), (top - PAD).max(0.)),
        );
        self.popup_hover(Some(i), zoom);
        if p.kind.get() == Kind::Suggestions {
            let text = match p.rows.borrow().get(i) {
                Some(Row::Item(Item {
                    pick: Pick::Go(url),
                    ..
                })) => Some(navigation::display(url)),
                _ => None,
            };
            if let Some(text) = text {
                self.set_address(&text);
                let end = text.encode_utf16().count();
                unsafe {
                    SendMessageW(
                        self.edit,
                        EM_SETSEL,
                        Some(WPARAM(end)),
                        Some(LPARAM(end as isize)),
                    )
                };
            }
        }
    }

    /// Returns false for keys that the caller should handle as usual.
    pub(super) fn popup_key(&self, key: VIRTUAL_KEY) -> bool {
        let p = &self.popup;
        let menu = match p.kind.get() {
            Kind::Closed => return false,
            kind => kind == Kind::Menu,
        };
        match key {
            VK_DOWN => self.popup_step(true),
            VK_UP => self.popup_step(false),
            VK_TAB if menu => self.popup_step(!down(VK_SHIFT)),
            VK_LEFT | VK_RIGHT if menu && p.zoom.get().is_some() => {
                let z = p.zoom.get().unwrap_or(1);
                let next = if key == VK_LEFT {
                    z.saturating_sub(1)
                } else {
                    (z + 1).min(2)
                };
                self.popup_hover(p.hover.get(), Some(next));
            }
            VK_RETURN | VK_SPACE if menu || (key == VK_RETURN && p.hover.get().is_some()) => {
                self.popup_pick(p.hover.get(), TabFocus::Foreground);
            }
            VK_ESCAPE => {
                self.hide_popup();
                if menu && let Some(t) = self.current() {
                    t.focus();
                } else {
                    self.sync(true);
                    self.focus_address();
                }
            }
            _ if menu => {
                // Jump to the next row with this first letter.
                let letter = char::from_u32(u32::from(key.0)).map(|c| c.to_lowercase().to_string());
                let rows = p.rows.borrow();
                let from = p.hover.get().map_or(0, |i| i + 1);
                let found = (0..rows.len()).map(|i| (from + i) % rows.len()).find(|i| {
                    matches!((&rows[*i], &letter), (Row::Item(item), Some(l)) if item.enabled && item.text.to_lowercase().starts_with(l.as_str()))
                });
                drop(rows);
                if found.is_some() {
                    self.popup_hover(found, None);
                }
            }
            _ => return false,
        }
        true
    }

    fn popup_pick(&self, index: Option<usize>, focus: TabFocus) {
        let p = &self.popup;
        let Some(i) = index.filter(|i| p.usable(*i)) else {
            return;
        };
        let pick = match p.rows.borrow().get(i) {
            Some(Row::Item(item)) => item.pick.clone(),
            Some(Row::Zoom(_)) => {
                let Some(z) = p.zoom.get() else { return };
                Pick::Act(ZOOM[z].1)
            }
            _ => return,
        };
        if let Pick::Act(action @ (Action::ZoomIn | Action::ZoomOut | Action::ZoomReset)) = pick {
            self.act(action);
            if let (Some(Row::Zoom(value)), Some(t)) =
                (p.rows.borrow_mut().get_mut(i), self.current())
            {
                *value = t.zoom();
            }
            self.popup_redraw();
            return;
        }
        let anchor = self.popup.anchor.get();
        self.hide_popup();
        self.picked(pick, focus, anchor);
    }

    fn popup_point(&self, l: LPARAM) -> (f32, f32) {
        let s = self.scale.get();
        (l.0 as i16 as f32 / s, (l.0 >> 16) as i16 as f32 / s)
    }

    fn popup_target(&self, l: LPARAM) -> (Option<usize>, Option<usize>) {
        let p = &self.popup;
        let (x, y) = self.popup_point(l);
        let index = p.at(y).filter(|i| p.usable(*i));
        let zoom = index
            .filter(|i| matches!(p.rows.borrow().get(*i), Some(Row::Zoom(_))))
            .and_then(|_| {
                let w = p.size.get().0;
                ZOOM.iter().position(|(right, a, _)| {
                    let half = if *a == Action::ZoomReset { 26. } else { 17. };
                    (x - (w - right)).abs() < half
                })
            });
        (index, zoom)
    }

    fn popup_paint(&self, hwnd: HWND) {
        let p = &self.popup;
        let mut ps = PAINTSTRUCT::default();
        let mut area = RECT::default();
        unsafe {
            let hdc = BeginPaint(hwnd, &mut ps);
            let _ = GetClientRect(hwnd, &mut area);
            let scale = self.scale.get();
            let (w, height) = p.size.get();
            let Some(painter) = self.painter.get() else {
                let _ = EndPaint(hwnd, &ps);
                return;
            };
            let _ = painter.list(hdc, area, scale, |d| {
                let mut top = PAD - p.scroll.get();
                for (i, row) in p.rows.borrow().iter().enumerate() {
                    if top >= height {
                        break;
                    }
                    let y = top + row.height() / 2.;
                    top += row.height();
                    if top <= 0. {
                        continue;
                    }
                    let hover = p.hover.get() == Some(i);
                    match row {
                        Row::Line => d.fill(chrome::rect(12., y - 0.5, w - 24., 1.), 0., 0x3b3d4c),
                        Row::Zoom(value) => {
                            d.glyph("\u{e71e}", 24., y, chrome::MUTED, false);
                            d.label(
                                tr("Zoom"),
                                chrome::rect(44., y - 15., 120., 30.),
                                chrome::TEXT,
                            );
                            for (z, (right, action, glyph)) in ZOOM.iter().enumerate() {
                                let x = w - right;
                                let half = if *action == Action::ZoomReset {
                                    26.
                                } else {
                                    15.
                                };
                                if hover && p.zoom.get() == Some(z) {
                                    d.fill(
                                        chrome::rect(x - half, y - 14., 2. * half, 28.),
                                        7.,
                                        chrome::HOVER,
                                    );
                                }
                                if glyph.is_empty() {
                                    let b = chrome::rect(x - half, y - 14., 2. * half, 28.);
                                    d.small_label(&format!("{value} %"), b, chrome::TEXT);
                                } else {
                                    d.glyph(glyph, x, y, chrome::TEXT, true);
                                }
                            }
                        }
                        Row::Item(item) => {
                            if hover {
                                d.fill(chrome::rect(5., y - 15., w - 10., 30.), 7., chrome::HOVER);
                            }
                            let ink = if item.enabled {
                                chrome::TEXT
                            } else {
                                chrome::FAINT
                            };
                            if let Some(icon) = &item.icon {
                                d.image(icon, 24., y, scale, 1.);
                            } else {
                                let c = if !item.enabled {
                                    chrome::FAINT
                                } else if hover {
                                    chrome::ACCENT
                                } else {
                                    chrome::MUTED
                                };
                                d.glyph(item.glyph, 24., y, c, false);
                            }
                            let detail = if item.detail.is_empty() {
                                0.
                            } else {
                                (d.measure(&item.detail) + 4.).min(w * 0.42)
                            };
                            d.label(
                                &item.text,
                                chrome::rect(44., y - 15., w - 62. - detail, 30.),
                                ink,
                            );
                            if detail > 0. {
                                let b = chrome::rect(w - 14. - detail, y - 15., detail, 30.);
                                d.label(
                                    &item.detail,
                                    b,
                                    if item.enabled {
                                        chrome::MUTED
                                    } else {
                                        chrome::FAINT
                                    },
                                );
                            }
                        }
                    }
                }
            });
            let _ = EndPaint(hwnd, &ps);
        }
    }
}

unsafe extern "system" fn popup_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(a) = unsafe { GetWindow(hwnd, GW_OWNER) }
        .ok()
        .and_then(crate::app_for)
        .filter(|a| a.popup.hwnd.get() == hwnd)
    else {
        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    };
    crate::with_app(&a, || popup_message(&a, hwnd, msg, wp, lp))
}

fn popup_message(a: &App, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => a.popup_paint(hwnd),
        WM_MOUSEMOVE => {
            let (index, zoom) = a.popup_target(lp);
            a.popup_hover(index, zoom);
        }
        WM_MOUSEWHEEL => {
            let p = &a.popup;
            let delta = (wp.0 >> 16) as u16 as i16 as f32 / 120. * 64.;
            let max = (p.content() - p.size.get().1).max(0.);
            p.scroll.set((p.scroll.get() - delta).clamp(0., max));
            a.popup_redraw();
        }
        WM_LBUTTONUP | WM_MBUTTONUP => {
            let (index, zoom) = a.popup_target(lp);
            a.popup_hover(index, zoom);
            let focus = if msg == WM_MBUTTONUP {
                TabFocus::Background
            } else {
                TabFocus::Foreground
            };
            a.popup_pick(index, focus);
        }
        WM_RBUTTONUP => {
            let (index, _) = a.popup_target(lp);
            let url = index.and_then(|i| match a.popup.rows.borrow().get(i) {
                Some(Row::Item(Item {
                    pick: Pick::Open(url, _),
                    ..
                })) => Some(url.clone()),
                _ => None,
            });
            if let Some(url) = url
                && matches!(a.popup.anchor.get(), Action::Bar(_))
            {
                a.hide_popup();
                a.bookmark_menu(&url);
            }
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}
