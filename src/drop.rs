//! Drag links, text and files from other programs, or from a web page, to the
//! address field, the tab strip or the bookmarks bar.
use super::*;
use windows::{
    Win32::{
        Foundation::{HGLOBAL, POINT, POINTL},
        Graphics::Gdi::ScreenToClient,
        System::{
            Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL},
            DataExchange::*,
            Memory::*,
            Ole::*,
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::Shell::{DragQueryFileW, HDROP},
    },
    core::{Ref, Result, implement},
};

const TEXT_LIMIT: usize = 16_384;

#[implement(IDropTarget)]
struct Target {
    owner: Weak<App>,
    ok: Cell<bool>,
}

pub fn register(hwnd: HWND) {
    let Some(owner) = crate::app_for(hwnd) else {
        return;
    };
    let target: IDropTarget = Target {
        owner: Rc::downgrade(&owner),
        ok: Cell::new(false),
    }
    .into();
    // A browser without drag and drop is still a browser.
    let _ = unsafe { RegisterDragDrop(hwnd, &target) };
}
pub fn revoke(hwnd: HWND) {
    let _ = unsafe { RevokeDragDrop(hwnd) };
}

fn format(id: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: id,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

/// Read a zero-terminated UTF-16 string without trusting the sender's size.
fn wide(data: &IDataObject, id: u16) -> Option<String> {
    unsafe {
        let mut medium = data.GetData(&format(id)).ok()?;
        let handle: HGLOBAL = medium.u.hGlobal;
        let mut text = None;
        let ptr = GlobalLock(handle).cast::<u16>();
        if !ptr.is_null() {
            let len = (GlobalSize(handle) / 2).min(TEXT_LIMIT);
            let slice = std::slice::from_raw_parts(ptr, len);
            let end = slice.iter().position(|c| *c == 0).unwrap_or(len);
            text = String::from_utf16(&slice[..end]).ok();
            let _ = GlobalUnlock(handle);
        }
        ReleaseStgMedium(&mut medium);
        text.filter(|t| !t.trim().is_empty())
    }
}

fn files(data: &IDataObject) -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let Ok(mut medium) = data.GetData(&format(CF_HDROP.0)) else {
            return out;
        };
        let drop = HDROP(medium.u.hGlobal.0);
        for i in 0..DragQueryFileW(drop, u32::MAX, None).min(20) {
            let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
            let len = DragQueryFileW(drop, i, Some(&mut name)) as usize;
            out.push(String::from_utf16_lossy(&name[..len]));
        }
        ReleaseStgMedium(&mut medium);
    }
    out
}

/// Internet shortcuts are text files with a URL= line.
fn shortcut_url(path: &str) -> Option<String> {
    if !path.to_ascii_lowercase().ends_with(".url") {
        return None;
    }
    let bytes = std::fs::read(path).ok().filter(|b| b.len() < 65_536)?;
    let text = String::from_utf8_lossy(&bytes);
    let url = text.lines().find_map(|l| l.trim().strip_prefix("URL="))?;
    navigation::web_url(url.trim()).map(String::from)
}

/// What was dropped, as addresses with an optional title.
fn contents(a: &App, data: &IDataObject) -> Vec<(String, String)> {
    let files = files(data);
    if !files.is_empty() {
        return files
            .iter()
            .filter_map(|p| shortcut_url(p).or_else(|| navigation::local_file(p)))
            .map(|url| (url, String::new()))
            .collect();
    }
    let link = unsafe { RegisterClipboardFormatW(w!("UniformResourceLocatorW")) } as u16;
    let mozilla = unsafe { RegisterClipboardFormatW(w!("text/x-moz-url")) } as u16;
    if let Some(text) = wide(data, mozilla) {
        let mut lines = text.lines();
        if let Some(url) = lines.next().and_then(|u| navigation::web_url(u.trim())) {
            return vec![(
                url.into(),
                lines.next().unwrap_or_default().trim().to_owned(),
            )];
        }
    }
    let text = wide(data, link).or_else(|| wide(data, CF_UNICODETEXT.0));
    text.and_then(|t| {
        // Selected paragraphs become one search.
        let line = t.split_whitespace().collect::<Vec<_>>().join(" ");
        let line: String = line.chars().take(2000).collect();
        a.settings.borrow().resolve(&line)
    })
    .map(|url| vec![(url, String::new())])
    .unwrap_or_default()
}

impl Target {
    fn over(&self, pt: &POINTL) -> DROPEFFECT {
        let Some(a) = self.owner.upgrade().filter(|_| self.ok.get()) else {
            return DROPEFFECT_NONE;
        };
        let mut p = POINT { x: pt.x, y: pt.y };
        let _ = unsafe { ScreenToClient(a.hwnd, &mut p) };
        if a.drop_feedback(p) {
            DROPEFFECT_COPY | DROPEFFECT_LINK
        } else {
            DROPEFFECT_NONE
        }
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let ok = data.as_ref().is_some_and(|data| {
            [CF_HDROP.0, CF_UNICODETEXT.0]
                .iter()
                .any(|id| unsafe { data.QueryGetData(&format(*id)) }.is_ok())
        });
        self.ok.set(ok);
        unsafe { *effect &= self.over(pt) };
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        unsafe { *effect &= self.over(pt) };
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        if let Some(a) = self.owner.upgrade() {
            a.drop_clear();
        }
        Ok(())
    }
    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let allowed = self.over(pt);
        unsafe { *effect &= allowed };
        let (Some(a), Some(data)) = (self.owner.upgrade(), data.as_ref()) else {
            return Ok(());
        };
        a.drop_clear();
        if allowed == DROPEFFECT_NONE {
            return Ok(());
        }
        let mut p = POINT { x: pt.x, y: pt.y };
        let _ = unsafe { ScreenToClient(a.hwnd, &mut p) };
        // A data provider can pump messages while supplying the drop.
        let items = contents(&a, data);
        if crate::app_for(a.hwnd).is_some_and(|live| Rc::ptr_eq(&live, &a)) {
            crate::with_app(&a, || a.dropped(p, items));
        }
        Ok(())
    }
}

pub fn copy_text(hwnd: HWND, text: &str) -> bool {
    let data: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return false;
        }
        let mut done = false;
        if EmptyClipboard().is_ok()
            && let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2)
        {
            let ptr = GlobalLock(memory).cast::<u16>();
            if !ptr.is_null() {
                ptr.copy_from_nonoverlapping(data.as_ptr(), data.len());
                let _ = GlobalUnlock(memory);
                // Windows owns the memory after a successful call.
                done = SetClipboardData(
                    CF_UNICODETEXT.0.into(),
                    Some(windows::Win32::Foundation::HANDLE(memory.0)),
                )
                .is_ok();
            }
        }
        let _ = CloseClipboard();
        done
    }
}
