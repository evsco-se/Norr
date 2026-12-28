//! Hit testing and Slint use the same positions, in logical 96-dpi units.
use crate::chrome::Action;

pub(crate) const HEIGHT: f32 = 56.;
pub(crate) const CREDITS: f32 = 108.;
const ROW: f32 = 40.;
const GUTTER: f32 = 10.;

#[derive(Clone, Copy)]
pub(crate) struct Button {
    pub action: Action,
    pub x: f32,
    pub y: f32,
    pub width: f32,
}

impl Button {
    fn new(action: Action, x: f32, y: f32, width: f32) -> Self {
        Self {
            action,
            x,
            y,
            width,
        }
    }
    fn contains(self, x: f32, y: f32) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + 34.).contains(&y)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Rail {
    pub width: f32,
    pub height: f32,
    pub start: f32,
    pub first: usize,
    pub count: usize,
    pub capacity: usize,
}

impl Rail {
    pub fn new(
        expanded: bool,
        height: f32,
        count: usize,
        first: usize,
        focus: Option<usize>,
    ) -> Self {
        let start = if expanded { 138. } else { 144. };
        let capacity = (((height - start - 65.) / ROW).floor() as usize).max(1);
        let mut first = first.min(count.saturating_sub(capacity));
        if let Some(i) = focus {
            first = first
                .min(i)
                .max((i + 1).saturating_sub(capacity))
                .min(count.saturating_sub(capacity));
        }
        Self {
            width: if expanded { 232. } else { 56. },
            height,
            start,
            first,
            count,
            capacity,
        }
    }
    pub fn compact(self) -> bool {
        self.width < 100.
    }
    pub fn end(self) -> usize {
        self.count.min(self.first + self.capacity)
    }
    pub fn row_height(self) -> f32 {
        ROW
    }
    pub fn row_y(self, index: usize) -> f32 {
        self.start + index.saturating_sub(self.first).min(self.capacity) as f32 * ROW
    }
    pub fn slot(self, x: f32, y: f32) -> Option<usize> {
        if !(0. ..self.width).contains(&x) || !(self.start - 12. ..self.height - 56.).contains(&y) {
            return None;
        }
        Some((self.first + ((y - self.start) / ROW).round() as usize).min(self.end()))
    }
    pub fn buttons(self) -> impl Iterator<Item = Button> {
        use Action::*;
        let compact = self.compact();
        let right = self.width - 46.;
        let top = self.height - 46.;
        let mut buttons = [
            Button::new(ToggleSidebar, right, 11., 36.),
            Button::new(Tabs, right, self.start - 36., 36.),
            Button::new(Page("installningar"), right, top, 36.),
            Button::new(AddPrivate, right, 60., 36.),
            Button::new(Bookmarks, 12., top, 36.),
            Button::new(History, 70., top, 36.),
            Button::new(Downloads, 128., top, 36.),
        ];
        if compact {
            buttons[1].y = 102.;
        }
        buttons.into_iter().take(if compact { 3 } else { 7 })
    }
    pub fn hit(self, x: f32, y: f32, pinned: impl FnOnce(usize) -> bool) -> Action {
        if let Some(b) = self.buttons().find(|b| b.contains(x, y)) {
            return b.action;
        }
        if y < HEIGHT {
            return Action::Caption;
        }
        let add_end = self.width - GUTTER - if self.compact() { 0. } else { 42. };
        if (59. ..95.).contains(&y) && (GUTTER..add_end).contains(&x) {
            return Action::Add;
        }
        if y >= self.start && (GUTTER..self.width - GUTTER).contains(&x) {
            let i = self.first + ((y - self.start) / ROW) as usize;
            if i < self.end() {
                if !self.compact() && x >= self.width - 40. && !pinned(i) {
                    return Action::CloseTab(i);
                }
                return Action::Tab(i);
            }
        }
        Action::None
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Toolbar {
    pub left: f32,
    pub width: f32,
}
impl Toolbar {
    pub fn field(self) -> (f32, f32) {
        if self.width < 550. {
            (79., (self.width - 79. - 188.).max(95.))
        } else {
            (151., self.width - 151. - 256.)
        }
    }
    pub fn edit(self, private: bool) -> (f32, f32, f32, f32) {
        let (x, w) = self.field();
        let badge = if private && w > 245. { 90. } else { 0. };
        (self.left + x + 36., 18., (w - 74. - badge).max(20.), 21.)
    }
    pub fn all(self) -> impl Iterator<Item = Button> {
        use Action::*;
        let w = self.width;
        let (x, field) = self.field();
        let slim = w < 550.;
        let control = if slim { 34. } else { 46. };
        let menu = if slim { w - 143. } else { w - 187. };
        [
            Button::new(Back, 7., 11., 34.),
            Button::new(Forward, 42., 11., 34.),
            Button::new(Reload, if slim { 42. } else { 77. }, 11., 34.),
            Button::new(Home, 112., 11., 34.),
            Button::new(SiteIcon, x + 1., 11., 33.),
            Button::new(Star, x + field - 35., 11., 34.),
            Button::new(Shield, x + field + 7., 11., if slim { 34. } else { 57. }),
            Button::new(Menu, menu, 11., 35.),
            Button::new(Min, w - 3. * control, 11., control),
            Button::new(Max, w - 2. * control, 11., control),
            Button::new(Quit, w - control, 11., control),
        ]
        .into_iter()
        .filter(move |b| !slim || !matches!(b.action, Forward | Home))
    }
    pub fn hit(self, x: f32, y: f32) -> Action {
        let x = x - self.left;
        if let Some(b) = self.all().find(|b| b.contains(x, y)) {
            return b.action;
        }
        let (left, w) = self.field();
        if (left..left + w).contains(&x) && (10. ..46.).contains(&y) {
            Action::Address
        } else {
            Action::Caption
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_rail_follows_selection_without_eager_rows() {
        let r = Rail::new(true, 440., 300, 0, Some(299));
        assert_eq!(r.end(), 300);
        assert!(r.first > 290);
        let y = r.row_y(299) + 18.;
        assert_eq!(r.hit(24., y, |_| false), Action::Tab(299));
        assert_eq!(r.hit(206., y, |_| false), Action::CloseTab(299));
        assert_eq!(r.hit(206., y, |_| true), Action::Tab(299));
        assert_eq!(r.slot(24., y + 5.), Some(300));
    }
    #[test]
    fn native_edit_stays_between_tools_at_minimum_width() {
        for (width, left) in [(620., 56.), (620., 232.), (860., 232.), (1920., 232.)] {
            let t = Toolbar {
                left,
                width: width - left,
            };
            let (x, y, w, _) = t.edit(true);
            assert!(w > 40.);
            for point in [x, x + w] {
                assert_eq!(t.hit(point, y), Action::Address);
            }
            for b in t.all() {
                assert_eq!(t.hit(left + b.x + b.width / 2., 28.), b.action);
            }
        }
    }
}
