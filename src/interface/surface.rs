//! Adapt Slint's incremental software renderer to the existing Win32 paint
//! messages. There is no second event loop or WebView-sized backing store.
use super::{Frame, TabItem, Tokens, Tool};
use slint::{
    Color, ComponentHandle, Model, PhysicalSize, PlatformError, VecModel,
    platform::{self, Platform, WindowAdapter, WindowEvent, software_renderer::*},
};
use std::{cell::RefCell, rc::Rc};
use windows::Win32::Graphics::Gdi::*;

struct Host;
thread_local! {
    static CREATED: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
    static HOST: Result<(), platform::SetPlatformError> = platform::set_platform(Box::new(Host));
}
impl Platform for Host {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let adapter = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        CREATED.set(Some(adapter.clone()));
        Ok(adapter)
    }
}

/// Native top-down 32-bit DIB. Render into it directly, avoiding a conversion
/// buffer and a pass over every pixel when one tab changes.
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Bgrx(u8, u8, u8, u8);
impl TargetPixel for Bgrx {
    fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self(b, g, r, 0)
    }
    fn blend(&mut self, p: PremultipliedRgbaColor) {
        let alpha = u16::from(255 - p.alpha);
        let over = |old: u8, new: u8| (u16::from(old) * alpha / 255) as u8 + new;
        self.0 = over(self.0, p.blue);
        self.1 = over(self.1, p.green);
        self.2 = over(self.2, p.red);
    }
}

pub(super) struct Surface {
    pub frame: Frame,
    pub tools: Rc<VecModel<Tool>>,
    pub rows: Rc<VecModel<TabItem>>,
    adapter: Rc<MinimalSoftwareWindow>,
    pixels: RefCell<Vec<Bgrx>>,
}

impl Surface {
    pub fn new() -> Result<Self, PlatformError> {
        if HOST.with(Result::is_err) {
            return Err(PlatformError::Unsupported);
        }
        let frame = Frame::new()?;
        // Creating a component may defer its adapter until the first window access.
        frame.show()?;
        let adapter = CREATED.take().ok_or(PlatformError::NoPlatform)?;
        let tools = Rc::new(VecModel::default());
        let rows = Rc::new(VecModel::default());
        frame.set_tools(tools.clone().into());
        frame.set_rows(rows.clone().into());
        frame
            .global::<Tokens>()
            .set_motion(crate::motion::animate());
        Ok(Self {
            frame,
            tools,
            rows,
            adapter,
            pixels: RefCell::default(),
        })
    }

    pub fn theme(&self, light: bool, accent: Color, glass: bool) {
        let theme = self.frame.global::<Tokens>();
        theme.set_light(light);
        theme.set_accent(accent);
        theme.set_glass(glass);
        self.frame.set_daylight(light);
    }

    pub fn paint(&self, dc: HDC, area: windows::Win32::Foundation::RECT, scale: f32) -> bool {
        let (w, h) = (area.right - area.left, area.bottom - area.top);
        if w <= 0 || h <= 0 {
            return false;
        }
        let size = PhysicalSize::new(w as u32, h as u32);
        let mut pixels = self.pixels.borrow_mut();
        let resized = self.adapter.scale_factor() != scale
            || self.adapter.size() != size
            || pixels.len() != w as usize * h as usize;
        if resized {
            self.adapter
                .dispatch_event(WindowEvent::ScaleFactorChanged {
                    scale_factor: scale,
                });
            self.adapter.set_size(size);
            pixels.resize(w as usize * h as usize, Bgrx::default());
            if pixels.capacity() > pixels.len() * 3 {
                pixels.shrink_to_fit();
            }
            self.adapter.request_redraw();
        }
        self.adapter.draw_if_needed(|renderer| {
            if resized {
                // A different stride invalidates even the unchanged rows.
                renderer.set_repaint_buffer_type(RepaintBufferType::NewBuffer);
                renderer.set_repaint_buffer_type(RepaintBufferType::ReusedBuffer);
            }
            renderer.render(&mut pixels, w as usize);
        });
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: pixels contains exactly w*h packed BGRX values. GDI only
        // reads them during this call and clips the copy to the update region.
        unsafe {
            SetDIBitsToDevice(
                dc,
                area.left,
                area.top,
                size.width,
                size.height,
                0,
                0,
                0,
                size.height,
                pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
            );
        }
        self.adapter.has_active_animations()
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        let _ = self.frame.hide();
    }
}

/// Keep row identities stable so that hover transitions don't rebuild the list.
pub(super) fn reconcile<T: Clone + PartialEq + 'static>(
    model: &VecModel<T>,
    items: impl Iterator<Item = T>,
) {
    let mut len = 0;
    for (i, item) in items.enumerate() {
        if let Some(old) = model.row_data(i) {
            if old != item {
                model.set_row_data(i, item);
            }
        } else {
            model.push(item);
        }
        len += 1;
    }
    while model.row_count() > len {
        model.remove(model.row_count() - 1);
    }
}
