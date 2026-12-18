use eframe::CreationContext;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{BOOL, LPARAM, RECT},
    Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO},
    UI::WindowsAndMessaging::{
        SetWindowPos, MONITORINFOF_PRIMARY, SWP_NOACTIVATE, SWP_NOZORDER,
    },
};

pub struct SecondaryInner {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

pub fn secondary_inner() -> Option<SecondaryInner> {
    let work = secondary_work()?;
    let margin = 16;
    // Inner size leaves room for the native frame inside the work area.
    let width = work.right - work.left - 2 * margin - 16;
    let height = work.bottom - work.top - 2 * margin - 40;
    if width < 640 || height < 480 {
        return None;
    }
    Some(SecondaryInner {
        x: work.left + margin,
        y: work.top + margin,
        width,
        height,
    })
}

pub fn place_on_secondary(context: &CreationContext<'_>) {
    let Ok(handle) = context.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(window) = handle.as_raw() else {
        return;
    };
    let Some(place) = secondary_inner() else {
        return;
    };
    let hwnd = window.hwnd.get() as _;
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            place.x,
            place.y,
            place.width,
            place.height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}

fn secondary_work() -> Option<RECT> {
    let mut secondary: Option<RECT> = None;
    // Enumeration is synchronous and the callback only writes to this stack slot.
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(find_secondary),
            (&mut secondary as *mut Option<RECT>) as LPARAM,
        );
    }
    secondary
}

unsafe extern "system" fn find_secondary(
    monitor: HMONITOR,
    _dc: HDC,
    _rect: *mut RECT,
    result: LPARAM,
) -> BOOL {
    let mut info: MONITORINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(monitor, &mut info) != 0 && info.dwFlags & MONITORINFOF_PRIMARY == 0 {
        *(result as *mut Option<RECT>) = Some(info.rcWork);
        return 0;
    }
    1
}
