//! Win32: de få Windows-funktioner, strukturer og konstanter vi bruger.
//!
//! Vi kalder Windows direkte (`extern "system"`) i stedet for at bruge en ekstern crate, så
//! projektet har nul afhængigheder. Navnene følger Windows' egne (f.eks. `CreateWindowExW`),
//! så de er nemme at slå op i Microsofts dokumentation.
//!
//! Alle håndtag (HWND, HDC, HBITMAP, HICON ...) er blot `isize`; 0 betyder "ingen".

#![allow(non_snake_case, dead_code)]

use std::ffi::c_void;

/// Et Windows-håndtag (vindue, tegnekontekst, bitmap, ikon, font ...).
pub type Handle = isize;

/// Vinduesprocedure: Windows kalder den med alle beskeder til vinduet.
pub type WndProc = extern "system" fn(Handle, u32, usize, isize) -> isize;

// ---------------------------------------------------------------- strukturer --
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// En besked fra Windows (tastetryk, "luk vinduet" ...).
#[repr(C)]
pub struct Msg {
    pub hwnd: Handle,
    pub message: u32,
    pub wparam: usize,
    pub lparam: isize,
    pub time: u32,
    pub pt: Point,
    pub l_private: u32,
}

/// Beskriver en vinduesklasse (udseende og opførsel for vores vindue).
#[repr(C)]
pub struct WndClassExW {
    pub cb_size: u32,
    pub style: u32,
    pub lpfn_wnd_proc: Option<WndProc>,
    pub cb_cls_extra: i32,
    pub cb_wnd_extra: i32,
    pub h_instance: Handle,
    pub h_icon: Handle,
    pub h_cursor: Handle,
    pub hbr_background: Handle,
    pub lpsz_menu_name: *const u16,
    pub lpsz_class_name: *const u16,
    pub h_icon_sm: Handle,
}

#[repr(C)]
pub struct BitmapInfoHeader {
    pub size: u32,
    pub width: i32,
    /// Negativ højde = billedet ligger med øverste række først.
    pub height: i32,
    pub planes: u16,
    pub bit_count: u16,
    pub compression: u32,
    pub size_image: u32,
    pub x_pels_per_meter: i32,
    pub y_pels_per_meter: i32,
    pub clr_used: u32,
    pub clr_important: u32,
}

#[repr(C)]
pub struct BitmapInfo {
    pub header: BitmapInfoHeader,
    pub colors: [u32; 1],
}

/// Startindstillinger til GDI+ (bruges kun til at læse logo.png).
#[repr(C)]
pub struct GdiplusStartupInput {
    pub gdiplus_version: u32,
    pub debug_event_callback: *mut c_void,
    pub suppress_background_thread: i32,
    pub suppress_external_codecs: i32,
}

// --------------------------------------------------------------- konstanter --
pub const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
pub const SW_SHOW: i32 = 5;
pub const PM_REMOVE: u32 = 1;
pub const IDC_ARROW: usize = 32512;

pub const WM_DESTROY: u32 = 0x0002;
pub const WM_SIZE: u32 = 0x0005;
pub const WM_PAINT: u32 = 0x000F;
pub const WM_QUIT: u32 = 0x0012;
pub const WM_ERASEBKGND: u32 = 0x0014;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_TIMER: u32 = 0x0113;

pub const VK_RETURN: usize = 0x0D;
pub const VK_ESCAPE: usize = 0x1B;
pub const VK_Q: usize = 0x51;
pub const VK_R: usize = 0x52;
pub const VK_V: usize = 0x56;
pub const VK_E: usize = 0x45;
pub const VK_F: usize = 0x46;
pub const VK_TAB: usize = 0x09;
// taster og museknapper der aflæses direkte (til at gå rundt i verdenen)
pub const VK_W: i32 = 0x57;
pub const VK_A: i32 = 0x41;
pub const VK_S: i32 = 0x53;
pub const VK_D: i32 = 0x44;
pub const VK_SPACE: i32 = 0x20;
pub const VK_SHIFT: i32 = 0x10;
pub const VK_LBUTTON: i32 = 0x01;
pub const VK_RBUTTON: i32 = 0x02;
pub const VK_1: usize = 0x31;
pub const VK_2: usize = 0x32;

/// Vinduesklasse-stil: vinduet beholder sin egen tegnekontekst (kræves af OpenGL).
pub const CS_OWNDC: u32 = 0x0020;

pub const SM_CXSCREEN: i32 = 0;
pub const SM_CYSCREEN: i32 = 1;
pub const SM_CXICON: i32 = 11;
pub const SM_CXSMICON: i32 = 49;

pub const MB_ICONERROR: u32 = 0x10;

pub const SRCCOPY: u32 = 0x00CC_0020;
pub const TRANSPARENT: i32 = 1;
pub const DIB_RGB_COLORS: u32 = 0;
pub const BI_RGB: u32 = 0;
pub const FW_NORMAL: i32 = 400;
pub const DEFAULT_CHARSET: u32 = 1;
pub const ANTIALIASED_QUALITY: u32 = 4;
/// FIXED_PITCH | FF_MODERN: en font med ens bredde på alle tegn.
pub const FIXED_PITCH_MODERN: u32 = 0x31;

// ---------------------------------------------------------------- funktioner --
#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn GetModuleHandleW(module_name: *const u16) -> Handle;
}

#[link(name = "user32")]
unsafe extern "system" {
    pub fn RegisterClassExW(class: *const WndClassExW) -> u16;
    pub fn CreateWindowExW(
        ex_style: u32,
        class_name: *const u16,
        window_name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        param: *mut c_void,
    ) -> Handle;
    pub fn ShowWindow(hwnd: Handle, cmd: i32) -> i32;
    pub fn DestroyWindow(hwnd: Handle) -> i32;
    pub fn PeekMessageW(msg: *mut Msg, hwnd: Handle, min: u32, max: u32, remove: u32) -> i32;
    /// Venter på næste besked. Returnerer 0, når programmet skal afsluttes (WM_QUIT).
    pub fn GetMessageW(msg: *mut Msg, hwnd: Handle, min: u32, max: u32) -> i32;
    /// Beder Windows sende `WM_TIMER` til vinduet hver `ms` millisekund. Timeren kører også,
    /// mens brugeren trækker i vinduet (derfor kan animationen blive ved under resize).
    pub fn SetTimer(hwnd: Handle, id: usize, ms: u32, callback: usize) -> usize;
    pub fn KillTimer(hwnd: Handle, id: usize) -> i32;
    pub fn TranslateMessage(msg: *const Msg) -> i32;
    pub fn DispatchMessageW(msg: *const Msg) -> isize;
    pub fn DefWindowProcW(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize;
    pub fn PostQuitMessage(exit_code: i32);
    pub fn LoadCursorW(instance: Handle, name: usize) -> Handle;
    pub fn GetClientRect(hwnd: Handle, rect: *mut Rect) -> i32;
    pub fn AdjustWindowRect(rect: *mut Rect, style: u32, menu: i32) -> i32;
    pub fn ValidateRect(hwnd: Handle, rect: *const Rect) -> i32;
    pub fn GetDC(hwnd: Handle) -> Handle;
    pub fn ReleaseDC(hwnd: Handle, dc: Handle) -> i32;
    pub fn SetWindowTextW(hwnd: Handle, text: *const u16) -> i32;
    /// Er tasten (eller museknappen) nede lige nu? Øverste bit i svaret er sat, hvis den er.
    pub fn GetAsyncKeyState(vk: i32) -> i16;
    pub fn GetCursorPos(point: *mut Point) -> i32;
    pub fn SetCursorPos(x: i32, y: i32) -> i32;
    /// Viser eller skjuler musemarkøren (tæller op og ned).
    pub fn ShowCursor(show: i32) -> i32;
    pub fn GetForegroundWindow() -> Handle;
    pub fn ClientToScreen(hwnd: Handle, point: *mut Point) -> i32;
    /// Gør at musen bliver ved med at sende beskeder til vinduet under et træk, også uden for det.
    pub fn SetCapture(hwnd: Handle) -> Handle;
    pub fn ReleaseCapture() -> i32;
    pub fn GetSystemMetrics(index: i32) -> i32;
    pub fn DestroyIcon(icon: Handle) -> i32;
    pub fn SetProcessDPIAware() -> i32;
    pub fn MessageBoxW(hwnd: Handle, text: *const u16, caption: *const u16, flags: u32) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    pub fn CreateCompatibleDC(dc: Handle) -> Handle;
    pub fn DeleteDC(dc: Handle) -> i32;
    pub fn CreateDIBSection(
        dc: Handle,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: Handle,
        offset: u32,
    ) -> Handle;
    pub fn SelectObject(dc: Handle, object: Handle) -> Handle;
    pub fn DeleteObject(object: Handle) -> i32;
    pub fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike_out: u32,
        char_set: u32,
        out_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch_and_family: u32,
        face_name: *const u16,
    ) -> Handle;
    pub fn SetBkMode(dc: Handle, mode: i32) -> i32;
    pub fn SetTextColor(dc: Handle, color: u32) -> u32;
    pub fn TextOutW(dc: Handle, x: i32, y: i32, text: *const u16, len: i32) -> i32;
    pub fn BitBlt(dst: Handle, x: i32, y: i32, w: i32, h: i32, src: Handle, sx: i32, sy: i32, rop: u32) -> i32;
    pub fn GdiFlush() -> i32;
}

#[link(name = "winmm")]
unsafe extern "system" {
    /// Gør `sleep` præcis (ellers kan den springe 15 ms ad gangen).
    pub fn timeBeginPeriod(ms: u32) -> u32;
    pub fn timeEndPeriod(ms: u32) -> u32;
}

// GDI+ (til at læse PNG-filen) og en hjælper der laver en hukommelses-strøm af bytes.
#[link(name = "gdiplus")]
unsafe extern "system" {
    pub fn GdiplusStartup(token: *mut usize, input: *const GdiplusStartupInput, output: *mut c_void) -> i32;
    pub fn GdiplusShutdown(token: usize);
    pub fn GdipCreateBitmapFromStream(stream: *mut c_void, bitmap: *mut *mut c_void) -> i32;
    pub fn GdipGetImageThumbnail(
        image: *mut c_void,
        width: u32,
        height: u32,
        thumbnail: *mut *mut c_void,
        callback: *mut c_void,
        callback_data: *mut c_void,
    ) -> i32;
    pub fn GdipCreateHICONFromBitmap(bitmap: *mut c_void, icon: *mut Handle) -> i32;
    pub fn GdipDisposeImage(image: *mut c_void) -> i32;
}

#[link(name = "shlwapi")]
unsafe extern "system" {
    pub fn SHCreateMemStream(init: *const u8, len: u32) -> *mut c_void;
}

// ------------------------------------------------------------------ hjælpere --
/// Gør en tekst til UTF-16 med nul i enden, som Windows forventer.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
