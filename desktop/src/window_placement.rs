use eframe::CreationContext;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{BOOL, LPARAM, RECT},
    Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO},
    UI::WindowsAndMessaging::{
        GetWindowRect, SetWindowPos, MONITORINFOF_PRIMARY, SWP_NOACTIVATE, SWP_NOZORDER,
    },
};

pub fn place_on_secondary(context: &CreationContext<'_>) {
    let Ok(handle) = context.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(window) = handle.as_raw() else {
        return;
    };
    let hwnd = window.hwnd.get() as _;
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
    let Some(work) = secondary else { return };
    let mut window: RECT = unsafe { std::mem::zeroed() };
    if unsafe { GetWindowRect(hwnd, &mut window) } == 0 {
        return;
    }
    let margin = 16;
    let available_width = work.right - work.left - 2 * margin;
    let available_height = work.bottom - work.top - 2 * margin;
    if available_width <= 0 || available_height <= 0 {
        return;
    }
    // Cap secondary height so Live (alerts + health + cards) fits without scrolling,
    // without filling the whole monitor.
    let width = (window.right - window.left).min(available_width);
    let height = (window.bottom - window.top)
        .min(available_height)
        .min((available_height as f64 * 0.72).round() as i32)
        .max(780.min(available_height));
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            work.left + margin,
            work.top + margin,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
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
