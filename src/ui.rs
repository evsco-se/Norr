//! Everyday browser controls around the page: menus, bookmarks bar, address
//! suggestions, dragging and full screen.
use super::*;
use crate::i18n::tr;
use crate::popup::{BookmarkCommand, Kind, Pick, Row, TabCommand, item, row};
use chrome::{BarKind, BarSlot};
use windows::Win32::{Foundation::POINT, Graphics::Gdi::*};

pub enum Drag {
    Tab(Rc<Tab>),
    Bar(usize),
    Link(String, String),
}

/// Where a link or tab would land.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Tabs(usize),
    /// Insert before this bookmark.
    Bar(usize),
    Folder(usize),
    Address,
}

/// Keep a small margin around the strip so a slightly diagonal reorder
/// doesn't create a window. A bookmark drop always keeps its usual meaning.
fn detach_zone(p: POINT, scale: f32, width: i32, place: Option<Place>) -> bool {
    if matches!(
        place,
        Some(Place::Tabs(_) | Place::Bar(_) | Place::Folder(_))
    ) {
        return false;
    }
    let margin = 16. * scale;
    p.x as f32 <= -margin
        || p.x as f32 >= width as f32 + margin
        || p.y as f32 <= -margin
        || p.y as f32 >= chrome::TAB_ROW_HEIGHT * scale + margin
}

fn single_line(text: &str, max: usize) -> String {
    let clean: String = text
        .chars()
        .filter(|c| !c.is_control())
        .take(max + 1)
        .collect();
    if clean.chars().count() > max {
        clean.chars().take(max - 1).chain(['…']).collect()
    } else {
        clean
    }
}

/// Pinned tabs stay at the start, including when dragged between windows.
pub(super) fn tab_slot(requested: usize, pinned: bool, pins: usize, len: usize) -> usize {
    if pinned {
        requested.min(pins)
    } else {
        requested.clamp(pins, len)
    }
}

impl App {
    // --- Layout ---------------------------------------------------------

    pub(super) fn bar_visible(&self) -> bool {
        self.settings.borrow().bookmark_bar && !self.fullscreen.get()
    }
    /// Height of everything above the page, in 96-dpi units.
    pub(super) fn top(&self) -> f32 {
        if self.fullscreen.get() {
            return 0.;
        }
        self.toolbar_height()
            + if self.bar_visible() {
                chrome::BAR_HEIGHT
            } else {
                0.
            }
            + if self.interface.about.get() {
                interface::CREDITS
            } else {
                0.
            }
    }

    /// Measure the bookmarks bar. Called when bookmarks, icons or width change.
    pub(super) fn layout_bar(&self) {
        let Some(painter) = self.painter.get() else {
            return;
        };
        let mut slots = Vec::new();
        if self.bar_visible() {
            let settings = self.settings.borrow();
            let limit = self.client().right as f32 / self.scale.get() - self.rail_width() - 46.;
            let mut x = 10.;
            // Stop at the first overflow. Only the More menu needs the rest.
            for (n, entry) in settings.bar_entries().enumerate() {
                let (text, icon, kind) = match entry {
                    Ok(i) => {
                        let b = &settings.bookmarks[i];
                        let title = if b.title.is_empty() { &b.url } else { &b.title };
                        (
                            single_line(title, 60),
                            self.icons.bitmap(&b.url, painter),
                            BarKind::Bookmark(i),
                        )
                    }
                    Err(folder) => (
                        single_line(folder, 60),
                        None,
                        BarKind::Folder(folder.to_owned()),
                    ),
                };
                let w = (painter.measure(&text) + 42.).clamp(44., 178.);
                if x + w > limit {
                    let kind = BarKind::More(n);
                    slots.push(BarSlot {
                        x: limit + 6.,
                        w: 32.,
                        kind,
                        text: String::new(),
                        icon: None,
                    });
                    break;
                }
                slots.push(BarSlot {
                    x,
                    w,
                    kind,
                    text,
                    icon,
                });
                x += w + 3.;
            }
            if settings.bookmarks.is_empty() {
                slots.push(BarSlot {
                    x: 16.,
                    w: 640.,
                    kind: BarKind::Hint,
                    text: tr("Dra länkar hit eller tryck på stjärnan för att spara bokmärken.")
                        .into(),
                    icon: None,
                });
            }
        }
        self.bar.replace(slots);
        self.redraw();
    }

    /// Bookmarks or the bar itself changed.
    pub(super) fn bookmarks_changed(&self) {
        self.sync_bookmark_icons();
        self.layout_bar();
    }

    pub(super) fn bar_hit(&self, x: f32, y: f32) -> Option<Action> {
        let x = x - self.rail_width();
        let top = self.toolbar_height();
        if x < 0. || !self.bar_visible() || !(top..top + chrome::BAR_HEIGHT).contains(&y) {
            return None;
        }
        let bar = self.bar.borrow();
        let hit = bar
            .iter()
            .position(|s| s.kind != BarKind::Hint && (s.x..s.x + s.w).contains(&x));
        Some(hit.map_or(Action::None, Action::Bar))
    }

    // --- Address field --------------------------------------------------

    /// Change the text without treating it as typing.
    pub(super) fn set_address(&self, text: &str) {
        self.typing.set(false);
        let _ = unsafe { SetWindowTextW(self.edit, &HSTRING::from(text)) };
        self.typing.set(true);
    }

    pub(super) fn address(&self) -> String {
        let mut buf = vec![0u16; unsafe { GetWindowTextLengthW(self.edit) } as usize + 1];
        let len = unsafe { GetWindowTextW(self.edit, &mut buf) } as usize;
        String::from_utf16_lossy(&buf[..len])
    }

    pub(super) fn typed(&self) {
        if !self.typing.get() || !self.focused() {
            return;
        }
        self.suggest(!matches!(self.last_key.get(), VK_BACK | VK_DELETE));
    }

    pub(super) fn suggest(&self, complete: bool) {
        let text = self.address();
        let query = text.trim().to_owned();
        if query.is_empty() || !self.settings.borrow().suggestions {
            return self.hide_popup();
        }
        self.refresh_domains();
        let hits = {
            let history = self.history.borrow();
            let domains = self.domains.borrow();
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            let visits = history
                .entries()
                .iter()
                .filter(|e| !domains.matches(&e.url))
                .map(|e| suggest::Visit {
                    url: &e.url,
                    title: &e.title,
                    visited: e.visited,
                    count: e.count,
                });
            suggest::rank(&query, visits, &self.settings.borrow().bookmarks, now)
        };
        let mut typed = query;
        self.completed.take();
        if complete
            && let Some(best) = hits.first()
            && let Some(full) = suggest::complete(&text, best)
        {
            let start = text.encode_utf16().count();
            self.set_address(&full);
            unsafe { SendMessageW(self.edit, EM_SETSEL, Some(WPARAM(start)), Some(LPARAM(-1))) };
            // Enter then opens the known address, with its exact scheme and host.
            if suggest::bare(&best.url).eq_ignore_ascii_case(&full) {
                self.completed
                    .replace(Some((full.clone(), best.url.clone())));
            }
            typed = full;
        }
        let settings = self.settings.borrow();
        let mut rows = Vec::new();
        let known = self.completed.borrow().is_some();
        if !known
            && let Some(url) = settings
                .resolve(&typed)
                .or_else(|| navigation::local_file(&typed))
        {
            let search = url == navigation::search_url(&typed, settings.engine());
            rows.push(if search {
                let detail = tr("Sök med {}").replace("{}", &settings.engine_name());
                row("\u{e721}", single_line(&typed, 200), &detail, Pick::Go(url))
            } else {
                row(
                    "\u{e774}",
                    single_line(&navigation::display(&url), 200),
                    tr("Öppna"),
                    Pick::Go(url),
                )
            });
        }
        for hit in hits {
            let address = suggest::bare(&hit.url);
            if !known && suggest::bare(&typed) == address {
                continue;
            }
            let title = if hit.title.trim().is_empty() {
                address
            } else {
                &hit.title
            };
            let mut line = item(
                if hit.bookmark { "\u{e734}" } else { "\u{e81c}" },
                single_line(title, 120),
                &single_line(address, 60),
                Pick::Go(hit.url.clone()),
            );
            line.icon = self
                .painter
                .get()
                .and_then(|p| self.icons.bitmap(&hit.url, p));
            rows.push(Row::Item(line));
        }
        drop(settings);
        let (x, width, y) = self.toolbar().map_or_else(
            || {
                let (x, width) = self.layout().field();
                (x, width, 88.)
            },
            |bar| {
                (
                    bar.left + bar.field().0,
                    bar.field().1,
                    interface::HEIGHT - 5.,
                )
            },
        );
        self.show_popup(
            Kind::Suggestions,
            Action::Address,
            rows,
            (x, y),
            width.max(320.),
            false,
        );
    }

    // --- Menus ----------------------------------------------------------

    pub(super) fn main_menu(&self) {
        let Some(t) = self.current() else { return };
        let act = |a| Pick::Act(a);
        let web = navigation::web_url(&t.url.borrow()).is_some()
            && *t.url.borrow() != HOME
            && !t.own_page();
        let mut rows = vec![
            row("\u{e710}", tr("Ny flik"), tr("Ctrl+T"), act(Action::Add)),
            row(
                "\u{e78b}",
                tr("Nytt fönster"),
                tr("Ctrl+N"),
                act(Action::NewWindow),
            ),
            row(
                "\u{e72e}",
                tr("Ny inkognitoflik"),
                tr("Ctrl+Skift+N"),
                act(Action::AddPrivate),
            ),
            item(
                "\u{e7a7}",
                tr("Öppna stängd flik"),
                tr("Ctrl+Skift+T"),
                act(Action::Restore),
            )
            .when(!self.closed.borrow().is_empty()),
        ];
        if self.settings.borrow().vertical_tabs {
            rows.insert(
                1,
                row(
                    "\u{e700}",
                    tr("Sidofält"),
                    "Alt+Shift+B",
                    act(Action::ToggleSidebar),
                ),
            );
        }
        if self
            .previous
            .borrow()
            .as_ref()
            .is_some_and(|s| !s.tabs.is_empty())
        {
            rows.push(row(
                "\u{e81c}",
                tr("Återställ förra sessionen"),
                "",
                Pick::RestoreSession,
            ));
        }
        rows.extend([
            Row::Line,
            row(
                "\u{e734}",
                tr("Bokmärken"),
                tr("Ctrl+Skift+O"),
                act(Action::Page("bokmarken")),
            ),
            row(
                "\u{e81c}",
                tr("Historik"),
                tr("Ctrl+H"),
                act(Action::Page("historik")),
            ),
            row(
                "\u{e896}",
                tr("Hämtade filer"),
                tr("Ctrl+J"),
                act(Action::Page("hamtat")),
            ),
            row(
                "\u{e8d7}",
                tr("Lösenord"),
                tr("Ctrl+Skift+P"),
                act(Action::Vault),
            ),
            row(
                "\u{e943}",
                tr("Webbskript"),
                tr("Ctrl+Skift+K"),
                act(Action::Scripts),
            ),
        ]);
        if self.settings.borrow().browser_ai {
            rows.push(row(
                "\u{e8bd}",
                tr("AI-assistent"),
                tr("Ctrl+Skift+A"),
                act(Action::Assistant),
            ));
        }
        rows.extend([
            Row::Line,
            Row::Zoom(t.zoom()),
            Row::Line,
            item(
                "\u{e721}",
                tr("Sök på sidan"),
                tr("Ctrl+F"),
                act(Action::Find),
            )
            .when(web),
            item("\u{e749}", tr("Skriv ut"), tr("Ctrl+P"), act(Action::Print)).when(web),
            item(
                "\u{e8a7}",
                if t.in_pip() {
                    tr("Stäng bild-i-bild")
                } else {
                    tr("Bild-i-bild")
                },
                "Alt+P",
                act(Action::PictureInPicture),
            )
            .when(web),
            row("\u{ec15}", tr("Casta"), "", act(Action::Cast)),
            item(
                "\u{e8a5}",
                tr("Visa sidans källkod"),
                tr("Ctrl+U"),
                act(Action::ViewSource),
            )
            .when(web && !t.is_source()),
            row("\u{ec7a}", tr("Granska"), "F12", act(Action::Inspect)),
            Row::Line,
            row(
                "\u{ea18}",
                tr("Annonsblockering"),
                "",
                act(Action::Page("skydd")),
            ),
            row(
                "\u{e713}",
                tr("Inställningar"),
                tr("Ctrl+,"),
                act(Action::Page("installningar")),
            ),
            row("\u{e946}", tr("Om Norr"), "", act(Action::Page("om"))),
            row("\u{e7e8}", tr("Avsluta Norr"), "Alt+F4", act(Action::Quit)),
        ]);
        let w = self.layout().w;
        let at = if self.rail_width() > 0. {
            (w - 148., interface::HEIGHT - 4.)
        } else {
            (w - 8., 90.)
        };
        self.show_popup(Kind::Menu, Action::Menu, rows, at, 330., true);
    }

    pub(super) fn tab_menu(&self, index: usize, x: f32) {
        let tabs = self.tab_list();
        let Some(t) = tabs.get(index) else { return };
        let pick = |c| Pick::Tab(c, Rc::downgrade(t));
        let rows = vec![
            row(
                "\u{e710}",
                tr("Ny flik"),
                tr("Ctrl+T"),
                Pick::Act(Action::Add),
            ),
            Row::Line,
            row("\u{e72c}", tr("Läs in igen"), "", pick(TabCommand::Reload)),
            row("\u{e8c8}", tr("Duplicera"), "", pick(TabCommand::Duplicate)),
            item(
                "\u{e8a7}",
                tr("Flytta flik till eget fönster"),
                "",
                pick(TabCommand::Detach),
            )
            .when(tabs.len() > 1),
            row(
                if t.pinned.get() {
                    "\u{e77a}"
                } else {
                    "\u{e718}"
                },
                if t.pinned.get() {
                    tr("Lossa fliken")
                } else {
                    tr("Fäst fliken")
                },
                "",
                pick(TabCommand::Pin),
            ),
            row(
                if t.muted.get() {
                    "\u{e767}"
                } else {
                    "\u{e74f}"
                },
                if t.muted.get() {
                    tr("Sätt på ljudet")
                } else {
                    tr("Stäng av ljudet")
                },
                "",
                pick(TabCommand::Mute),
            ),
            Row::Line,
            row(
                "\u{e711}",
                tr("Stäng"),
                tr("Ctrl+W"),
                pick(TabCommand::Close),
            ),
            item(
                "\u{e711}",
                tr("Stäng andra flikar"),
                "",
                pick(TabCommand::CloseOthers),
            )
            .when(tabs.iter().any(|o| !o.pinned.get() && !Rc::ptr_eq(o, t))),
            item(
                "\u{e711}",
                tr("Stäng flikar till höger"),
                "",
                pick(TabCommand::CloseRight),
            )
            .when(tabs[index + 1..].iter().any(|o| !o.pinned.get())),
            item(
                "\u{e7a7}",
                tr("Öppna stängd flik"),
                tr("Ctrl+Skift+T"),
                Pick::Act(Action::Restore),
            )
            .when(!self.closed.borrow().is_empty()),
        ];
        let at = self
            .rail()
            .map_or((x, 44.), |side| (x, side.row_y(index) + 20.));
        self.show_popup(Kind::Menu, Action::Tab(index), rows, at, 300., false);
    }

    fn bookmark_rows(&self, indexes: impl Iterator<Item = usize>) -> Vec<Row> {
        let settings = self.settings.borrow();
        indexes
            .filter_map(|i| settings.bookmarks.get(i))
            .take(200)
            .map(|b| {
                let title = if b.title.is_empty() { &b.url } else { &b.title };
                let pick = Pick::Open(b.url.clone(), TabFocus::Foreground);
                let mut line = item("\u{e774}", single_line(title, 90), "", pick);
                line.icon = self
                    .painter
                    .get()
                    .and_then(|p| self.icons.bitmap(&b.url, p));
                Row::Item(line)
            })
            .collect()
    }

    fn in_folder(&self, folder: &str) -> Vec<usize> {
        let settings = self.settings.borrow();
        let all = settings.bookmarks.iter().enumerate();
        all.filter(|(_, b)| b.folder == folder)
            .map(|(i, _)| i)
            .collect()
    }

    pub(super) fn bar_click(&self, slot: usize, focus: TabFocus) {
        let Some(BarSlot { x, kind, .. }) = self.bar.borrow().get(slot).cloned() else {
            return;
        };
        let x = x + self.rail_width();
        let at = (x, self.toolbar_height() + chrome::BAR_HEIGHT - 2.);
        match kind {
            BarKind::Bookmark(i) => {
                let url = self
                    .settings
                    .borrow()
                    .bookmarks
                    .get(i)
                    .map(|b| b.url.clone());
                if let Some(url) = url {
                    self.go(url, focus);
                }
            }
            BarKind::Folder(name) => {
                let urls = self.in_folder(&name);
                if focus == TabFocus::Background {
                    return self.picked(
                        Pick::Bookmark(BookmarkCommand::OpenFolder, name),
                        focus,
                        Action::None,
                    );
                }
                let rows = self.bookmark_rows(urls.into_iter());
                self.show_popup(Kind::Menu, Action::Bar(slot), rows, at, 300., false);
            }
            BarKind::More(from) => {
                let rows = self
                    .settings
                    .borrow()
                    .bar_entries()
                    .skip(from)
                    .flat_map(|e| match e {
                        Ok(i) => self.bookmark_rows(std::iter::once(i)),
                        Err(name) => vec![row(
                            "\u{e8b7}",
                            single_line(name, 90),
                            "",
                            Pick::Folder(name.to_owned()),
                        )],
                    })
                    .collect();
                self.show_popup(
                    Kind::Menu,
                    Action::Bar(slot),
                    rows,
                    (x + 32., at.1),
                    300.,
                    true,
                );
            }
            BarKind::Hint => {}
        }
    }

    pub(super) fn bar_menu(&self, slot: Option<usize>, x: f32) {
        let kind = slot.and_then(|i| self.bar.borrow().get(i).map(|s| s.kind.clone()));
        match kind {
            Some(BarKind::Bookmark(i)) => {
                let url = self
                    .settings
                    .borrow()
                    .bookmarks
                    .get(i)
                    .map(|b| b.url.clone());
                if let Some(url) = url {
                    self.bookmark_menu(&url);
                }
            }
            Some(BarKind::Folder(name)) => {
                let rows = vec![
                    row(
                        "\u{e8a7}",
                        tr("Öppna alla i nya flikar"),
                        "",
                        Pick::Bookmark(BookmarkCommand::OpenFolder, name),
                    ),
                    row(
                        "\u{e734}",
                        tr("Hantera bokmärken"),
                        "",
                        Pick::Act(Action::Page("bokmarken")),
                    ),
                ];
                self.show_popup(
                    Kind::Menu,
                    Action::None,
                    rows,
                    (x, self.top() - 2.),
                    290.,
                    false,
                );
            }
            _ => {
                let rows = vec![
                    row(
                        "\u{e734}",
                        tr("Hantera bokmärken"),
                        tr("Ctrl+Skift+O"),
                        Pick::Act(Action::Page("bokmarken")),
                    ),
                    row(
                        "\u{ed1a}",
                        tr("Dölj bokmärkesfältet"),
                        tr("Ctrl+Skift+B"),
                        Pick::Act(Action::ToggleBar),
                    ),
                ];
                self.show_popup(
                    Kind::Menu,
                    Action::None,
                    rows,
                    (x, self.top() - 2.),
                    310.,
                    false,
                );
            }
        }
    }

    pub(super) fn bookmark_menu(&self, url: &str) {
        let mut p = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
            let _ = ScreenToClient(self.hwnd, &mut p);
        }
        let s = self.scale.get();
        let rows = vec![
            row(
                "\u{e8a7}",
                tr("Öppna i ny flik"),
                "",
                Pick::Open(url.to_owned(), TabFocus::Background),
            ),
            row(
                "\u{e8c8}",
                tr("Kopiera adressen"),
                "",
                Pick::Copy(url.to_owned()),
            ),
            Row::Line,
            row(
                "\u{e70f}",
                tr("Redigera"),
                "",
                Pick::Bookmark(BookmarkCommand::Edit, url.to_owned()),
            ),
            row(
                "\u{e74d}",
                tr("Ta bort"),
                "",
                Pick::Bookmark(BookmarkCommand::Delete, url.to_owned()),
            ),
        ];
        self.show_popup(
            Kind::Menu,
            Action::None,
            rows,
            (p.x as f32 / s, p.y as f32 / s),
            260.,
            false,
        );
    }

    fn site_menu(&self) {
        let Some(t) = self.current() else { return };
        let url = t.url.borrow().clone();
        if url == HOME || t.own_page() {
            return self.focus_address();
        }
        let info = if url.starts_with("https://") {
            ("\u{e72e}", tr("Krypterad anslutning (HTTPS)"))
        } else if url.starts_with("http://") {
            (
                "\u{e7ba}",
                tr("Okrypterad anslutning. Skriv inga lösenord här."),
            )
        } else {
            ("\u{e8a5}", tr("Lokal fil eller källkod"))
        };
        let rows = vec![
            row(info.0, info.1, "", Pick::None),
            Row::Line,
            row(
                "\u{e8c8}",
                tr("Kopiera adressen"),
                "",
                Pick::Copy(url.clone()),
            ),
            row(
                "\u{ea18}",
                tr("Annonsblockering här"),
                tr("Ctrl+Skift+S"),
                Pick::Act(Action::Shield),
            ),
            row(
                "\u{e713}",
                tr("Behörigheter för webbplatser"),
                "",
                Pick::Open(
                    navigation::page_url("installningar#behorigheter"),
                    TabFocus::Foreground,
                ),
            ),
        ];
        let at = self.toolbar().map_or((152., 90.), |b| {
            (b.left + b.field().0, interface::HEIGHT - 4.)
        });
        self.show_popup(Kind::Menu, Action::SiteIcon, rows, at, 370., false);
    }

    /// Open in the current tab, or in a new one when focus is Background.
    pub(super) fn go(&self, url: String, focus: TabFocus) {
        if focus == TabFocus::Background {
            self.open_tab(url, focus);
        } else {
            self.navigate(url);
        }
    }

    pub(super) fn picked(&self, pick: Pick, focus: TabFocus, anchor: Action) {
        match pick {
            Pick::Act(action) => {
                self.act(action);
                if matches!(
                    action,
                    Action::Inspect
                        | Action::Scripts
                        | Action::Cast
                        | Action::Vault
                        | Action::Shield
                ) {}
            }
            Pick::Open(url, wanted) => {
                let focus = if wanted == TabFocus::Background {
                    wanted
                } else {
                    focus
                };
                self.go(url, focus);
            }
            Pick::Go(url) => {
                if down(VK_MENU) || focus == TabFocus::Background {
                    self.open_tab(url, focus);
                } else {
                    self.navigate(url);
                }
            }
            Pick::Copy(text) => {
                if !drop::copy_text(self.hwnd, &text) {
                    self.post(Command::Notice("Det gick inte att kopiera adressen."));
                }
            }
            Pick::Folder(name) => {
                let rows = self.bookmark_rows(self.in_folder(&name).into_iter());
                let x = self.layout().w - 8.;
                self.show_popup(Kind::Menu, anchor, rows, (x, self.top() - 2.), 300., true);
            }
            Pick::Bookmark(command, target) => self.bookmark_command(command, target),
            Pick::Tab(command, tab) => {
                if let Some(tab) = tab.upgrade() {
                    self.tab_command(command, &tab);
                }
            }
            Pick::RestoreSession => {
                if let Some(session) = self.previous.take() {
                    self.restore_tabs(session);
                }
            }
            Pick::None => {}
        }
    }

    fn bookmark_command(&self, command: BookmarkCommand, target: String) {
        match command {
            BookmarkCommand::Edit => {
                let index = self
                    .settings
                    .borrow()
                    .bookmarks
                    .iter()
                    .position(|b| b.url == target);
                if let Some(index) = index {
                    self.open(navigation::page_url(&format!("bokmarken#redigera-{index}")));
                }
            }
            BookmarkCommand::Delete => {
                self.edit_settings(|s| s.bookmarks.retain(|b| b.url != target));
                self.bookmarks_changed();
            }
            BookmarkCommand::OpenFolder => {
                let urls: Vec<_> = {
                    let indexes = self.in_folder(&target);
                    let settings = self.settings.borrow();
                    indexes
                        .iter()
                        .rev()
                        .take(30)
                        .filter_map(|i| settings.bookmarks.get(*i))
                        .map(|b| b.url.clone())
                        .collect()
                };
                for url in urls {
                    self.open_tab(url, TabFocus::Background);
                }
            }
        }
    }

    fn tab_command(&self, command: TabCommand, tab: &Rc<Tab>) {
        let index = |t: &Rc<Tab>| self.tabs.borrow().iter().position(|o| Rc::ptr_eq(o, t));
        let Some(i) = index(tab) else { return };
        match command {
            TabCommand::Reload if tab.lazy.get() => tab.awaken(),
            TabCommand::Reload => tab.action(Action::Refresh),
            TabCommand::Duplicate => {
                let url = tab.url.borrow().clone();
                self.open_mode(url, TabFocus::Foreground, tab.private);
            }
            TabCommand::Detach => {
                let multiple = self.tabs.borrow().len() > 1;
                if multiple {
                    // Offset the new window slightly from the original one.
                    self.detach_at(
                        tab,
                        POINT {
                            x: self.px(160.),
                            y: self.px(64.),
                        },
                    );
                }
                return;
            }
            TabCommand::Mute => tab.mute(!tab.muted.get()),
            TabCommand::Pin => {
                let current = self.current();
                tab.pinned.set(!tab.pinned.get());
                {
                    let mut tabs = self.tabs.borrow_mut();
                    let t = tabs.remove(i);
                    let pins = tabs.iter().filter(|t| t.pinned.get()).count();
                    tabs.insert(pins, t);
                }
                self.keep_active(current);
            }
            TabCommand::Close => self.close_tab(i),
            TabCommand::CloseOthers | TabCommand::CloseRight => {
                if command == TabCommand::CloseOthers {
                    self.select(i);
                }
                let victims: Vec<_> = self
                    .tab_list()
                    .into_iter()
                    .enumerate()
                    .filter(|(n, t)| {
                        !t.pinned.get()
                            && !Rc::ptr_eq(t, tab)
                            && (command == TabCommand::CloseOthers || *n > i)
                    })
                    .map(|(_, t)| t)
                    .collect();
                for t in victims.iter().rev() {
                    if let Some(n) = index(t) {
                        self.close_tab(n);
                    }
                }
            }
        }
        self.redraw();
    }

    fn keep_active(&self, current: Option<Rc<Tab>>) {
        if let Some(current) = current {
            let index = self
                .tabs
                .borrow()
                .iter()
                .position(|t| Rc::ptr_eq(t, &current));
            if let Some(index) = index {
                self.active.set(index);
                self.interface.follow_active.set(true);
            }
        }
        self.redraw();
    }

    pub(super) fn act_site(&self) {
        self.site_menu();
    }

    // --- Dragging -------------------------------------------------------

    fn place(&self, p: POINT) -> Option<Place> {
        let s = self.scale.get();
        let (x, y) = (p.x as f32 / s, p.y as f32 / s);
        if self.fullscreen.get() || y < 0. || x < 0. || x > self.layout().w {
            return None;
        }
        if let Some(side) = self.rail() {
            if x < side.width {
                return side.slot(x, y).map(Place::Tabs);
            }
        } else if y < chrome::TAB_ROW_HEIGHT {
            return self.layout().drop_slot(x).map(Place::Tabs);
        }
        if y < self.toolbar_height() {
            return Some(Place::Address);
        }
        let x = x - self.rail_width();
        if !self.bar_visible() || y >= self.toolbar_height() + chrome::BAR_HEIGHT {
            return None;
        }
        let bar = self.bar.borrow();
        let end = self.settings.borrow().bookmarks.len();
        for (i, slot) in bar.iter().enumerate() {
            match &slot.kind {
                BarKind::Folder(_) if (slot.x..slot.x + slot.w).contains(&x) => {
                    return Some(Place::Folder(i));
                }
                BarKind::Bookmark(n) if x < slot.x + slot.w / 2. => return Some(Place::Bar(*n)),
                _ => {}
            }
        }
        Some(Place::Bar(end))
    }

    fn mark(&self, place: Option<Place>, detach: Option<(usize, &'static str)>) {
        let mark = place.and_then(|place| match place {
            Place::Tabs(slot) => Some((
                self.rail()
                    .map_or_else(|| self.layout().slot_x(slot), |r| r.row_y(slot)),
                false,
            )),
            Place::Bar(n) => {
                let bar = self.bar.borrow();
                let slot = bar.iter().find(|s| s.kind == BarKind::Bookmark(n));
                let end = bar
                    .iter()
                    .rev()
                    .find(|s| !matches!(s.kind, BarKind::More(_) | BarKind::Hint));
                Some((
                    slot.map(|s| s.x - 1.)
                        .or(end.map(|s| s.x + s.w + 1.))
                        .unwrap_or(12.),
                    true,
                ))
            }
            Place::Folder(_) | Place::Address => None,
        });
        let hover = match place {
            Some(Place::Folder(i)) => Action::Bar(i),
            _ => detach.map_or(Action::None, |(index, hint)| Action::Detach(index, hint)),
        };
        let changed = self.hover.replace(hover) != hover;
        if self.drop_mark.replace(mark) != mark || changed {
            self.redraw();
        }
    }

    pub(super) fn drop_feedback(&self, p: POINT) -> bool {
        let place = self.place(p);
        self.mark(place, None);
        place.is_some()
    }
    pub(super) fn drop_clear(&self) {
        self.hover.set(Action::None);
        self.drop_mark.set(None);
        self.redraw();
    }

    pub(super) fn dropped(&self, p: POINT, items: Vec<(String, String)>) {
        let Some(place) = self.place(p) else { return };
        for (n, (url, title)) in items.into_iter().enumerate() {
            match place {
                Place::Address if n == 0 => self.navigate(url),
                Place::Address | Place::Tabs(_) => {
                    self.open_tab(url.clone(), TabFocus::Foreground);
                    if let (Place::Tabs(slot), Some(t)) = (place, self.current())
                        && *t.url.borrow() == url
                    {
                        self.move_tab(&t, slot + n);
                    }
                }
                Place::Bar(_) | Place::Folder(_) => self.save_dropped(place, &url, &title),
            }
        }
    }

    fn save_dropped(&self, place: Place, url: &str, title: &str) {
        let folder = match place {
            Place::Folder(i) => match self.bar.borrow().get(i).map(|s| s.kind.clone()) {
                Some(BarKind::Folder(name)) => name,
                _ => String::new(),
            },
            _ => String::new(),
        };
        let title = if title.is_empty() {
            navigation::host(url).unwrap_or_else(|| url.to_owned())
        } else {
            title.to_owned()
        };
        self.edit_settings(|s| {
            let known = navigation::web_url(url)
                .and_then(|u| s.bookmarks.iter().position(|b| b.url == u.as_str()));
            let item = match known {
                Some(i) => s.bookmarks[i].clone(),
                None => match s.set_bookmark(None, url, &title, "") {
                    Ok(()) => match s.bookmarks.last() {
                        Some(b) => b.clone(),
                        None => return,
                    },
                    Err(_) => return,
                },
            };
            let from = known.unwrap_or(s.bookmarks.len() - 1);
            s.bookmarks.remove(from);
            let mut to = if let Place::Bar(to) = place {
                to
            } else {
                s.bookmarks.len()
            };
            if known.is_some() && from < to {
                to -= 1;
            }
            let to = to.min(s.bookmarks.len());
            s.bookmarks
                .insert(to, navigation::Bookmark { folder, ..item });
        });
        self.bookmarks_changed();
    }

    pub(super) fn move_tab(&self, tab: &Rc<Tab>, slot: usize) {
        let current = self.current();
        {
            let mut tabs = self.tabs.borrow_mut();
            let Some(from) = tabs.iter().position(|t| Rc::ptr_eq(t, tab)) else {
                return;
            };
            let t = tabs.remove(from);
            let pins = tabs.iter().filter(|t| t.pinned.get()).count();
            let to = if slot > from { slot - 1 } else { slot };
            let to = tab_slot(to, t.pinned.get(), pins, tabs.len());
            tabs.insert(to, t);
        }
        self.keep_active(current);
    }

    fn should_detach(&self, p: POINT, place: Option<Place>) -> bool {
        if let Some(side) = self.rail() {
            return !matches!(
                place,
                Some(Place::Tabs(_) | Place::Bar(_) | Place::Folder(_))
            ) && (p.x < -self.px(16.)
                || p.x > self.px(side.width + 16.)
                || p.y < -self.px(16.)
                || p.y > self.client().bottom + self.px(16.));
        }
        !self.fullscreen.get() && detach_zone(p, self.scale.get(), self.client().right, place)
    }

    fn detach_at(&self, tab: &Rc<Tab>, mut p: POINT) {
        // Use the signed message coordinates, even on monitors to our left.
        if unsafe { ClientToScreen(self.hwnd, &mut p) }.as_bool() {
            self.detach_tab(tab, p);
        }
    }

    // Mouse capture stays with the source. Resolve the visible window again
    // on release: it may have moved or been closed since the last mouse move.
    fn dock_target(&self, mut p: POINT, pinned: bool) -> Option<(Rc<App>, usize)> {
        if self.fullscreen.get() || self.closing.get() {
            return None;
        }
        let dest = unsafe {
            let root = GetAncestor(WindowFromPoint(p), GA_ROOT);
            let excluded = self.held_frame().map_or(self.hwnd, |a| a.hwnd);
            if root == excluded || root.is_invalid() {
                return None;
            }
            let dest = app_for(root)?;
            if !Rc::ptr_eq(&self.shared, &dest.shared)
                || dest.closing.get()
                || dest.minimized.get()
                || dest.fullscreen.get()
                || !IsWindowVisible(root).as_bool()
                || !IsWindowEnabled(root).as_bool()
                || !ScreenToClient(root, &mut p).as_bool()
            {
                return None;
            }
            dest
        };
        let layout = dest.layout();
        let scale = dest.scale.get();
        let (x, y) = (p.x as f32 / scale, p.y as f32 / scale);
        if let Some(side) = dest.rail() {
            let requested = side.slot(x, y)?;
            let slot = tab_slot(requested, pinned, dest.pins(), side.count);
            return Some((dest, slot));
        }
        // Keep the tabs menu and the three system buttons out of the drop zone.
        if !(0. ..chrome::TAB_ROW_HEIGHT).contains(&y) {
            return None;
        }
        let slot = tab_slot(
            layout.drop_slot(x)?,
            pinned,
            dest.pins(),
            dest.tabs.borrow().len(),
        );
        Some((dest, slot))
    }

    fn highlight_dock(&self, target: Option<&(Rc<App>, usize)>) {
        let next = target.map(|(window, _)| window.hwnd);
        if let Some(previous) = self.drop_window.replace(next)
            && Some(previous) != next
            && let Some(old) = app_for(previous)
        {
            old.drop_clear();
        }
        if let Some((dest, slot)) = target {
            dest.mark(Some(Place::Tabs(*slot)), None);
        }
    }

    fn screen_point(&self, mut p: POINT) -> Option<POINT> {
        unsafe { ClientToScreen(self.hwnd, &mut p) }
            .as_bool()
            .then_some(p)
    }

    fn drag_feedback(&self, p: POINT, tab: &Rc<Tab>, place: Option<Place>) -> bool {
        if self.lifting.get() {
            return true;
        }
        let Some(screen) = self.screen_point(p) else {
            return false;
        };
        let first = self.held_frame().is_none();
        let initial = if first {
            self.dock_target(screen, tab.pinned.get())
        } else {
            None
        };
        if first && initial.is_none() {
            if !self.should_detach(p, place) {
                self.highlight_dock(None);
                return false;
            }
            self.drop_clear();
            self.begin_flight(tab, screen);
            if self.drag.borrow().is_none() {
                return true;
            }
        }
        let target = if let Some(frame) = self.held_frame() {
            // Use screen coordinates acquired before moving the window.
            // Move first so the previous frame position cannot hide our target.
            let was_docked = frame.motion.dock.get();
            self.track_flight(screen, first, was_docked);
            let dest = self.dock_target(screen, tab.pinned.get());
            if was_docked != dest.is_some() {
                self.track_flight(screen, false, dest.is_some());
            }
            dest
        } else {
            // Moving straight from one visible strip to another, or
            // dragging a lazy restored tab with no live WebView yet.
            let index = self.tabs.borrow().iter().position(|t| Rc::ptr_eq(t, tab));
            let hint = if initial.is_some() {
                "Infoga flik"
            } else {
                "Eget fönster"
            };
            self.mark(None, index.map(|i| (i, hint)));
            initial
        };
        self.highlight_dock(target.as_ref());
        let cursor = if target.is_some() {
            IDC_HAND
        } else {
            IDC_SIZEALL
        };
        unsafe { SetCursor(LoadCursorW(None, cursor).ok()) };
        true
    }

    pub(super) fn clear_tab_drag(&self) {
        self.highlight_dock(None);
    }

    /// The button is down and the mouse has moved. Returns true while dragging.
    pub(super) fn drag_move(&self, p: POINT) -> bool {
        if self.drag.borrow().is_none() {
            let Some((WM_LBUTTONUP, action)) = self.pressed.get() else {
                return false;
            };
            let start = self.press_at.get();
            let limit = self.px(6.);
            if (p.x - start.x).abs() < limit && (p.y - start.y).abs() < limit {
                return false;
            }
            let drag = match action {
                Action::Tab(i) => self.tabs.borrow().get(i).cloned().map(Drag::Tab),
                Action::Bar(i) => matches!(
                    self.bar.borrow().get(i).map(|s| &s.kind),
                    Some(BarKind::Bookmark(_))
                )
                .then_some(Drag::Bar(i)),
                Action::SiteIcon => self
                    .current()
                    .filter(|t| {
                        navigation::web_url(&t.url.borrow()).is_some()
                            && *t.url.borrow() != HOME
                            && !t.own_page()
                    })
                    .filter(|t| !t.private)
                    .map(|t| Drag::Link(t.url.borrow().clone(), t.title.borrow().clone())),
                _ => None,
            };
            if drag.is_none() {
                return false;
            }
            self.hide_popup();
            self.drag.replace(drag);
        }
        let place = self.place(p);
        let tab = match &*self.drag.borrow() {
            Some(Drag::Tab(t)) => Some(t.clone()),
            _ => None,
        };
        if let Some(tab) = tab
            && self.drag_feedback(p, &tab, place)
        {
            return true;
        }
        let target = place.filter(|place| !matches!(place, Place::Address));
        self.mark(target, None);
        let cursor = if target.is_some() { IDC_HAND } else { IDC_NO };
        unsafe { SetCursor(LoadCursorW(None, cursor).ok()) };
        true
    }

    /// Returns true if this release ended a drag instead of being a click.
    pub(super) fn drag_end(&self, p: Option<POINT>) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        self.clear_tab_drag();
        self.drop_clear();
        unsafe { SetCursor(LoadCursorW(None, IDC_ARROW).ok()) };
        if let Drag::Tab(t) = &drag {
            let at = p.and_then(|client| self.screen_point(client));
            if let Some(frame) = self.held_frame() {
                let bookmark = frame.hwnd != self.hwnd
                    && matches!(
                        p.and_then(|client| self.place(client)),
                        Some(Place::Bar(_) | Place::Folder(_))
                    );
                if let Some(point) = at {
                    self.track_flight(point, false, frame.motion.dock.get());
                }
                let target = at.and_then(|point| self.dock_target(point, t.pinned.get()));
                if bookmark && target.is_none() {
                    self.finish_flight(t, None, None);
                } else {
                    self.finish_flight(t, at, target);
                    return true;
                }
            } else if let Some((dest, slot)) =
                at.and_then(|point| self.dock_target(point, t.pinned.get()))
            {
                self.dock_tab(t, &dest, slot);
                return true;
            }
        }
        let Some(p) = p else { return true };
        let place = self.place(p);
        if let Drag::Tab(t) = &drag
            && self.should_detach(p, place)
        {
            self.detach_at(t, p);
            return true;
        }
        let Some(place) = place else { return true };
        match (drag, place) {
            (Drag::Tab(t), Place::Tabs(slot)) => self.move_tab(&t, slot),
            (Drag::Tab(t), Place::Bar(_) | Place::Folder(_)) => {
                let (url, title) = (t.url.borrow().clone(), t.title.borrow().clone());
                if !t.private && url != HOME && !t.own_page() && !t.is_source() {
                    self.save_dropped(place, &url, &title);
                }
            }
            (Drag::Link(url, title), Place::Bar(_) | Place::Folder(_)) => {
                self.save_dropped(place, &url, &title)
            }
            (Drag::Link(url, _), Place::Tabs(_)) => self.open_tab(url, TabFocus::Background),
            (Drag::Bar(i), _) => {
                let index = match self.bar.borrow().get(i).map(|s| s.kind.clone()) {
                    Some(BarKind::Bookmark(n)) => n,
                    _ => return true,
                };
                let item = self.settings.borrow().bookmarks.get(index).cloned();
                if let Some(b) = item {
                    match place {
                        Place::Tabs(_) => self.open_tab(b.url, TabFocus::Background),
                        Place::Bar(_) | Place::Folder(_) => {
                            self.save_dropped(place, &b.url, &b.title)
                        }
                        Place::Address => {}
                    }
                }
            }
            _ => {}
        }
        true
    }

    // --- Window ---------------------------------------------------------

    pub(super) fn set_fullscreen(&self, on: bool) {
        if self.fullscreen.replace(on) == on {
            return;
        }
        self.hide_popup();
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd, GWL_STYLE);
            let frame = (WS_CAPTION | WS_THICKFRAME).0 as isize;
            let _ = ShowWindow(self.edit, if on { SW_HIDE } else { SW_SHOW });
            if on {
                let mut place = WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                let _ = GetWindowPlacement(self.hwnd, &mut place);
                self.windowed.set(Some(place));
                SetWindowLongPtrW(self.hwnd, GWL_STYLE, style & !frame);
                let mut info = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                let _ = GetMonitorInfoW(
                    MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST),
                    &mut info,
                );
                let r = info.rcMonitor;
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOP),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_FRAMECHANGED | SWP_NOOWNERZORDER,
                );
            } else {
                SetWindowLongPtrW(self.hwnd, GWL_STYLE, style | frame);
                if let Some(place) = self.windowed.take() {
                    let _ = SetWindowPlacement(self.hwnd, &place);
                }
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER,
                );
            }
        }
        self.layout_bar();
        self.resize();
        let _ = unsafe { InvalidateRect(Some(self.hwnd), None, false) };
    }

    /// Remember size and position for the next start.
    pub(super) fn remember_window(&self) {
        let mut place = self.windowed.get().unwrap_or(WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        });
        unsafe {
            if self.windowed.get().is_none() && GetWindowPlacement(self.hwnd, &mut place).is_err() {
                return;
            }
        }
        let r = place.rcNormalPosition;
        let maximized = place.showCmd == SW_SHOWMAXIMIZED.0 as u32
            || place.flags.contains(WPF_RESTORETOMAXIMIZED)
                && place.showCmd == SW_SHOWMINIMIZED.0 as u32;
        let window = Some([
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            maximized.into(),
        ]);
        if self.settings.borrow().window != window {
            self.edit_settings(|s| s.window = window);
        }
    }
}

#[test]
fn docking_keeps_pinned_partition() {
    for pins in 0..=7 {
        for slot in 0..=10 {
            assert_eq!(tab_slot(slot, true, pins, 7), slot.min(pins));
            assert_eq!(tab_slot(slot, false, pins, 7), slot.clamp(pins, 7));
        }
    }
}

#[test]
fn long_titles_are_shortened_without_control_characters() {
    assert_eq!(single_line("a\nb", 10), "ab");
    assert_eq!(single_line("åäöåäö", 4), "åäö…");
    assert_eq!(single_line("åäöå", 4), "åäöå");
}

#[test]
fn tab_detach_respects_strip_margin_and_dpi() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let side = (16. * scale) as i32;
        let bottom = ((chrome::TAB_ROW_HEIGHT + 16.) * scale).ceil() as i32;
        let outside = |x, y| detach_zone(POINT { x, y }, scale, 1200, None);
        assert!(!outside(-side + 1, 21));
        assert!(outside(-side, 21));
        assert!(!outside(1200 + side - 1, 21));
        assert!(outside(1200 + side, 21));
        assert!(!outside(100, -side + 1));
        assert!(outside(100, -side));
        assert!(!outside(100, bottom - 1));
        assert!(outside(100, bottom));
        assert!(outside(100, 450));
    }
}

#[test]
fn tab_detach_preserves_bookmark_and_reorder_targets() {
    let p = POINT { x: 85, y: 110 };
    assert!(!detach_zone(p, 1., 1200, Some(Place::Bar(3))));
    assert!(!detach_zone(p, 1., 1200, Some(Place::Folder(0))));
    assert!(!detach_zone(
        POINT { x: 100, y: 22 },
        1.,
        1200,
        Some(Place::Tabs(1))
    ));
    assert!(detach_zone(p, 1., 1200, None));
    assert!(detach_zone(
        POINT { x: 100, y: 70 },
        1.,
        1200,
        Some(Place::Address)
    ));
}
