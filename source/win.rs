use std::ffi::c_void;
pub type H = isize;
#[repr(C)]
pub struct Class {
    pub style: u32,
    pub callback: unsafe extern "system" fn(H, u32, usize, H) -> H,
    pub extra: i32,
    pub win_extra: i32,
    pub instance: H,
    pub icon: H,
    pub cursor: H,
    pub background: H,
    pub menu: H,
    pub name: *const u16,
}
#[repr(C)]
#[derive(Default, Copy, Clone)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}
#[repr(C)]
#[derive(Default)]
pub struct Focus {
    pub size: u32,
    pub flags: u32,
    pub active: H,
    pub focus: H,
    pub other: [H; 4],
    pub rect: Rect,
}
#[repr(C)]
#[derive(Default)]
pub struct Key {
    pub kind: u32,
    pub pad: u32,
    pub vk: u16,
    pub scan: u16,
    pub flags: u32,
    pub time: u32,
    pub extra: usize,
    pub tail: u64,
}
#[link(name = "user32")]
extern "system" {
    pub fn SetProcessDPIAware() -> i32;
    pub fn RegisterClassW(c: &Class) -> u16;
    fn LoadImageW(instance: H, name: usize, kind: u32, cx: i32, cy: i32, flags: u32) -> H;
    pub fn DrawIconEx(
        dc: H,
        x: i32,
        y: i32,
        icon: H,
        cx: i32,
        cy: i32,
        step: u32,
        brush: H,
        flags: u32,
    ) -> i32;
    pub fn LoadCursorW(h: H, p: usize) -> H;
    pub fn CreateWindowExW(
        ex: u32,
        c: *const u16,
        n: *const u16,
        s: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        p: H,
        m: H,
        i: H,
        d: H,
    ) -> H;
    pub fn SystemParametersInfoW(a: u32, b: u32, r: &mut Rect, d: u32) -> i32;
    pub fn SetWindowRgn(w: H, r: H, b: i32) -> i32;
    pub fn ShowWindow(w: H, c: i32) -> i32;
    pub fn GetMessageW(m: *mut u64, w: H, a: u32, b: u32) -> i32;
    pub fn DispatchMessageW(m: *const u64) -> H;
    pub fn DefWindowProcW(w: H, m: u32, a: usize, b: H) -> H;
    pub fn PostQuitMessage(c: i32);
    pub fn RegisterHotKey(w: H, id: i32, m: u32, k: u32) -> i32;
    pub fn UnregisterHotKey(w: H, id: i32) -> i32;
    pub fn SetTimer(w: H, id: usize, ms: u32, f: H) -> usize;
    pub fn KillTimer(w: H, id: usize) -> i32;
    pub fn InvalidateRect(w: H, r: H, b: i32) -> i32;
    pub fn BeginPaint(w: H, p: *mut u64) -> H;
    pub fn EndPaint(w: H, p: *const u64) -> i32;
    pub fn DrawTextW(dc: H, t: *const u16, n: i32, r: &mut Rect, f: u32) -> i32;
    pub fn FillRect(dc: H, r: &Rect, b: H) -> i32;
    pub fn GetForegroundWindow() -> H;
    pub fn GetGUIThreadInfo(t: u32, f: &mut Focus) -> i32;
    pub fn GetAsyncKeyState(k: i32) -> i16;
    pub fn SendInput(n: u32, k: *const Key, size: i32) -> u32;
    pub fn CreatePopupMenu() -> H;
    pub fn AppendMenuW(m: H, f: u32, id: usize, s: *const u16) -> i32;
    pub fn TrackPopupMenu(m: H, f: u32, x: i32, y: i32, r: i32, w: H, p: H) -> i32;
    pub fn DestroyMenu(m: H) -> i32;
    pub fn GetCursorPos(pt: &mut [i32; 2]) -> i32;
    pub fn OpenClipboard(w: H) -> i32;
    pub fn EmptyClipboard() -> i32;
    pub fn SetClipboardData(f: u32, h: H) -> H;
    pub fn CloseClipboard() -> i32;
    pub fn MessageBoxW(w: H, s: *const u16, t: *const u16, f: u32) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(p: H) -> H;
    pub fn GlobalAlloc(f: u32, n: usize) -> H;
    pub fn GlobalLock(h: H) -> *mut u16;
    pub fn GlobalUnlock(h: H) -> i32;
    pub fn GlobalFree(h: H) -> H;
}
#[link(name = "gdi32")]
extern "system" {
    pub fn CreateRoundRectRgn(a: i32, b: i32, c: i32, d: i32, e: i32, f: i32) -> H;
    pub fn CreateSolidBrush(c: u32) -> H;
    pub fn SelectObject(dc: H, o: H) -> H;
    pub fn DeleteObject(o: H) -> i32;
    pub fn SetTextColor(dc: H, c: u32) -> u32;
    pub fn SetBkMode(dc: H, m: i32) -> i32;
    pub fn CreateFontW(
        h: i32,
        w: i32,
        e: i32,
        o: i32,
        b: i32,
        i: u32,
        u: u32,
        s: u32,
        c: u32,
        p: u32,
        cl: u32,
        q: u32,
        pi: u32,
        n: *const u16,
    ) -> H;
    pub fn CreateCompatibleDC(dc: H) -> H;
    pub fn CreateCompatibleBitmap(dc: H, w: i32, h: i32) -> H;
    pub fn DeleteDC(dc: H) -> i32;
    pub fn BitBlt(d: H, x: i32, y: i32, w: i32, h: i32, s: H, a: i32, b: i32, r: u32) -> i32;
}
#[repr(C)]
pub struct Format(
    pub u16,
    pub u16,
    pub u32,
    pub u32,
    pub u16,
    pub u16,
    pub u16,
);
#[repr(C)]
#[derive(Default)]
pub struct Header {
    pub data: *mut c_void,
    pub len: u32,
    pub used: u32,
    pub user: usize,
    pub flags: u32,
    pub loops: u32,
    pub next: usize,
    pub reserved: usize,
}
#[link(name = "winmm")]
extern "system" {
    pub fn waveInOpen(h: &mut H, id: u32, f: &Format, c: H, i: H, b: u32) -> u32;
    pub fn waveInPrepareHeader(h: H, p: *mut Header, n: u32) -> u32;
    pub fn waveInAddBuffer(h: H, p: *mut Header, n: u32) -> u32;
    pub fn waveInStart(h: H) -> u32;
    pub fn waveInStop(h: H) -> u32;
    pub fn waveInReset(h: H) -> u32;
    pub fn waveInUnprepareHeader(h: H, p: *mut Header, n: u32) -> u32;
    pub fn waveInClose(h: H) -> u32;
}
#[link(name = "user32")]
extern "system" {
    pub fn GetClassNameW(w: H, p: *mut u16, n: i32) -> i32;
    pub fn SendMessageTimeoutW(w: H, m: u32, a: usize, b: H, f: u32, ms: u32, r: &mut usize) -> H;
    pub fn GetClipboardSequenceNumber() -> u32;
    pub fn EnumClipboardFormats(f: u32) -> u32;
    pub fn GetClipboardData(f: u32) -> H;
    pub fn RegisterClipboardFormatW(s: *const u16) -> u32;
}

// Resource 1 is the multi-size icon embedded by build.ps1. Windows owns
// the shared handles. A size of zero selects the system icon dimensions.
pub unsafe fn finch_icon(instance: H, size: i32) -> H {
    const IMAGE_ICON: u32 = 1;
    const LR_DEFAULTSIZE: u32 = 0x40;
    const LR_SHARED: u32 = 0x8000;
    LoadImageW(
        instance,
        1,
        IMAGE_ICON,
        size,
        size,
        LR_DEFAULTSIZE | LR_SHARED,
    )
}
#[link(name = "kernel32")]
extern "system" {
    pub fn GlobalSize(h: H) -> usize;
}
