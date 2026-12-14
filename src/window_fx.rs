//! Native Windows polish for the frameless window: DWM rounded corners + drop shadow,
//! whole-window alpha fades (layered window) and the system "animations" preference.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmExtendFrameIntoClientArea,
    DwmSetWindowAttribute,
};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, LWA_ALPHA, SPI_GETCLIENTAREAANIMATION,
    SetLayeredWindowAttributes, SetWindowLongPtrW, SystemParametersInfoW, WS_EX_LAYERED,
};

/// Opaque window handle that can live inside the app state.
#[derive(Clone, Copy)]
pub struct Hwnd(isize);

impl Hwnd {
    fn raw(self) -> HWND {
        self.0 as HWND
    }
}

pub fn hwnd_of(cc: &eframe::CreationContext<'_>) -> Option<Hwnd> {
    let handle = cc.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win) => Some(Hwnd(win.hwnd.get())),
        _ => None,
    }
}

/// Rounded corners + native soft shadow. Returns `true` when DWM accepted the corner preference
/// (Windows 11+).
pub fn apply_native_frame(hwnd: Hwnd) -> bool {
    // A 1px extended frame is enough for DWM to draw its native soft shadow.
    let margins = MARGINS {
        cxLeftWidth: 1,
        cxRightWidth: 1,
        cyTopHeight: 1,
        cyBottomHeight: 1,
    };
    unsafe {
        DwmExtendFrameIntoClientArea(hwnd.raw(), &margins);
        let pref = DWMWCP_ROUND;
        DwmSetWindowAttribute(
            hwnd.raw(),
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &pref as *const _ as *const core::ffi::c_void,
            std::mem::size_of_val(&pref) as u32,
        ) >= 0
    }
}

/// Sets whole-window opacity (0 = invisible, 255 = opaque), turning on WS_EX_LAYERED if needed.
pub fn set_alpha(hwnd: Hwnd, alpha: u8) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd.raw(), GWL_EXSTYLE);
        if ex & WS_EX_LAYERED as isize == 0 {
            SetWindowLongPtrW(hwnd.raw(), GWL_EXSTYLE, ex | WS_EX_LAYERED as isize);
        }
        SetLayeredWindowAttributes(hwnd.raw(), 0, alpha, LWA_ALPHA);
    }
}

/// Drops WS_EX_LAYERED once a fade is finished so the window renders normally again.
pub fn clear_layered(hwnd: Hwnd) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd.raw(), GWL_EXSTYLE);
        if ex & WS_EX_LAYERED as isize != 0 {
            SetWindowLongPtrW(hwnd.raw(), GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize));
        }
    }
}

/// Respects "Settings → Accessibility → Visual effects → Animation effects".
pub fn system_animations_enabled() -> bool {
    let mut enabled: i32 = 1;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            &mut enabled as *mut i32 as *mut core::ffi::c_void,
            0,
        )
    };
    ok == 0 || enabled != 0
}

/// Rough check that a saved window position still lands on a connected monitor
/// (the title-bar area must intersect the virtual desktop).
pub fn is_on_screen(pos: [f32; 2], size: [f32; 2]) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };
    let (vx, vy, vw, vh) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN) as f32,
            GetSystemMetrics(SM_YVIRTUALSCREEN) as f32,
            GetSystemMetrics(SM_CXVIRTUALSCREEN) as f32,
            GetSystemMetrics(SM_CYVIRTUALSCREEN) as f32,
        )
    };
    if vw <= 0.0 || vh <= 0.0 {
        return false;
    }
    let bar_left = pos[0] + 40.0;
    let bar_right = pos[0] + size[0] - 160.0;
    let bar_top = pos[1];
    bar_right > vx + 40.0
        && bar_left < vx + vw - 40.0
        && bar_top >= vy - 10.0
        && bar_top < vy + vh - 60.0
}
