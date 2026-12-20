#![windows_subsystem = "windows"]
mod win;
use std::{
    cell::RefCell,
    io::Write,
    mem::size_of,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use win::*;

const N: usize = 12;
const SIZE: u32 = size_of::<Header>() as u32;
struct Mic {
    device: H,
    headers: Box<[Header; N]>,
    buffers: Box<[[i16; 800]; N]>,
    index: usize,
    pcm: Vec<i16>,
    level: i32,
    started: Instant,
}
impl Mic {
    unsafe fn open() -> Result<Self, ()> {
        let mut mic = Self {
            device: 0,
            headers: Box::default(),
            buffers: Box::new([[0; 800]; N]),
            index: 0,
            pcm: vec![],
            level: 0,
            started: Instant::now(),
        };
        if waveInOpen(
            &mut mic.device,
            u32::MAX,
            &Format(1, 1, 16000, 32000, 2, 16, 0),
            0,
            0,
            0,
        ) != 0
        {
            return Err(());
        }
        for i in 0..N {
            let h = &mut mic.headers[i];
            h.data = mic.buffers[i].as_mut_ptr().cast();
            h.len = 1600;
            if waveInPrepareHeader(mic.device, h, SIZE) != 0
                || waveInAddBuffer(mic.device, h, SIZE) != 0
            {
                return Err(());
            }
        }
        if waveInStart(mic.device) != 0 {
            return Err(());
        }
        Ok(mic)
    }
    unsafe fn drain(&mut self, stop: bool) -> bool {
        if stop {
            waveInReset(self.device);
        }
        for _ in 0..N {
            let p = self.headers.as_mut_ptr().add(self.index);
            if std::ptr::addr_of!((*p).flags).read_volatile() & 1 == 0 {
                break;
            }
            let samples = &self.buffers[self.index][..((*p).used as usize / 2).min(800)];
            self.level = (peak(samples) / 600).min(12);
            self.pcm.extend_from_slice(samples);
            self.index = (self.index + 1) % N;
            if !stop && waveInAddBuffer(self.device, p, SIZE) != 0 {
                return false;
            }
        }
        true
    }
}
impl Drop for Mic {
    fn drop(&mut self) {
        unsafe {
            if self.device != 0 {
                waveInReset(self.device);
                for h in self.headers.iter_mut() {
                    waveInUnprepareHeader(self.device, h, SIZE);
                }
                waveInClose(self.device);
            }
        }
    }
}
fn peak(s: &[i16]) -> i32 {
    s.iter().map(|&v| (v as i32).abs()).max().unwrap_or(0)
}
fn wav(s: &[i16]) -> Vec<u8> {
    let len = (s.len() * 2) as u32;
    let mut v = b"RIFF".to_vec();
    v.extend((len + 36).to_le_bytes());
    v.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data");
    v.extend(len.to_le_bytes());
    v.extend(s.iter().flat_map(|x| x.to_le_bytes()));
    v
}
fn clean(s: &str, tidy: bool) -> String {
    let mut text = s
        .split_whitespace()
        .filter(|word| {
            !tidy
                || !matches!(
                    word.trim_matches(|c: char| c.is_ascii_punctuation())
                        .to_ascii_lowercase()
                        .as_str(),
                    "um" | "uh" | "umm" | "uhh"
                )
        })
        .collect::<Vec<_>>()
        .join(" ");
    if tidy {
        if let Some(c) = text.get_mut(..1) {
            c.make_ascii_uppercase()
        }
    }
    text
}
type Reply = Result<String, &'static str>;
fn recognize(bytes: Vec<u8>, tidy: bool) -> Reply {
    let dir = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("engine");
    // For short recordings reserve about two extra seconds of audio context.
    let ctx = match bytes.len() {
        0..=256100 => "512",
        256101..=576100 => "1024",
        _ => "0",
    };
    let mut child = Command::new(dir.join("whisper-cli.exe"))
        .current_dir(dir)
        .args([
            "-m",
            "model.bin",
            "-ac",
            ctx,
            "-nt",
            "-np",
            "-t",
            "4",
            "-bs",
            "1",
            "-bo",
            "1",
            "-of",
            "stdout",
            "-f",
            "-",
        ])
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Engine missing")?;
    let written = child.stdin.take().unwrap().write_all(&bytes);
    let result = child.wait_with_output().map_err(|_| "Engine failed")?;
    if written.is_err() || !result.status.success() {
        return Err("Engine failed");
    }
    let text = clean(&String::from_utf8_lossy(&result.stdout), tidy);
    if text.is_empty() || text == "[BLANK_AUDIO]" || text == "(silence)" {
        Err("No speech heard")
    } else {
        Ok(text)
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn target() -> (H, H) {
    let mut info = Focus {
        size: size_of::<Focus>() as u32,
        ..Default::default()
    };
    GetGUIThreadInfo(0, &mut info);
    (GetForegroundWindow(), info.focus)
}
unsafe fn modifiers() -> bool {
    [16, 17, 18, 91, 92]
        .iter()
        .any(|&k| GetAsyncKeyState(k) < 0)
}
unsafe fn native_edit(h: H, s: &str) -> Option<bool> {
    let mut buf = [0u16; 64];
    let n = GetClassNameW(h, buf.as_mut_ptr(), 64);
    let class = String::from_utf16_lossy(&buf[..n as usize]).to_ascii_lowercase();
    if !matches!(
        class.as_str(),
        "edit" | "richedit20w" | "richedit50w" | "richeditd2dpt"
    ) {
        return None;
    }
    let mut result = 0;
    // EM_REPLACESEL inserts at the caret and keeps the edit undoable.
    Some(SendMessageTimeoutW(h, 0xc2, 1, wide(s).as_ptr() as H, 2, 500, &mut result) != 0)
}
unsafe fn send(keys: &[Key]) -> bool {
    SendInput(keys.len() as u32, keys.as_ptr(), size_of::<Key>() as i32) == keys.len() as u32
}
unsafe fn allocate(data: &[u16]) -> H {
    let mem = GlobalAlloc(2, data.len() * 2);
    if mem == 0 {
        return 0;
    }
    let p = GlobalLock(mem);
    if p.is_null() {
        GlobalFree(mem);
        return 0;
    }
    p.copy_from_nonoverlapping(data.as_ptr(), data.len());
    GlobalUnlock(mem);
    mem
}
unsafe fn put(s: &str, temporary: bool) -> bool {
    let mem = allocate(&wide(s));
    if mem == 0 {
        return false;
    }
    if EmptyClipboard() == 0 {
        GlobalFree(mem);
        return false;
    }
    if temporary {
        let f =
            RegisterClipboardFormatW(wide("ExcludeClipboardContentFromMonitorProcessing").as_ptr());
        let marker = allocate(&[1, 0]);
        if marker != 0 && (f == 0 || SetClipboardData(f, marker) == 0) {
            GlobalFree(marker);
        }
    }
    if SetClipboardData(13, mem) == 0 {
        GlobalFree(mem);
        return false;
    }
    true
}
unsafe fn copy(w: H, s: &str) -> bool {
    if OpenClipboard(w) == 0 {
        return false;
    }
    let ok = put(s, false);
    CloseClipboard();
    ok
}
// Only replace clipboard data we can restore without losing rich formats.
unsafe fn snapshot() -> Option<String> {
    let mut fmt = EnumClipboardFormats(0);
    if fmt == 0 {
        return Some(String::new());
    }
    while fmt != 0 {
        if !matches!(fmt, 1 | 7 | 13 | 16) {
            return None;
        }
        fmt = EnumClipboardFormats(fmt);
    }
    let h = GetClipboardData(13);
    if h == 0 {
        return None;
    }
    let len = GlobalSize(h) / 2;
    if len > 2_000_000 {
        return None;
    }
    let p = GlobalLock(h);
    if p.is_null() {
        return None;
    }
    let data = std::slice::from_raw_parts(p, len);
    let s = data
        .iter()
        .position(|&v| v == 0)
        .and_then(|i| String::from_utf16(&data[..i]).ok());
    GlobalUnlock(h);
    s
}
struct Restore {
    seq: u32,
    prior: String,
    deadline: Instant,
}
impl App {
    unsafe fn restore(&mut self, w: H) {
        if let Some(saved) = &self.saved {
            if OpenClipboard(w) == 0 {
                if Instant::now() < saved.deadline {
                    return;
                }
            } else {
                if saved.seq == GetClipboardSequenceNumber() {
                    if saved.prior.is_empty() {
                        EmptyClipboard();
                    } else {
                        put(&saved.prior, false);
                    }
                }
                CloseClipboard();
            }
        }
        self.saved = None;
        KillTimer(w, 2);
    }
    unsafe fn deliver(&mut self, w: H) -> bool {
        let dest = self.dest;
        if dest.0 == 0 || dest.1 == 0 || dest != target() || modifiers() {
            return false;
        }
        if let Some(ok) = native_edit(dest.1, &self.last) {
            return ok;
        }
        if self.saved.is_none() && OpenClipboard(w) != 0 {
            let prior = snapshot();
            let changed = prior.is_some() && put(&self.last, true);
            let seq = GetClipboardSequenceNumber();
            CloseClipboard();
            if changed {
                self.saved = Some(Restore {
                    seq,
                    prior: prior.unwrap(),
                    deadline: Instant::now() + Duration::from_secs(3),
                });
                SetTimer(w, 2, 750, 0);
                if target() != dest || modifiers() || GetClipboardSequenceNumber() != seq {
                    return false;
                }
                let keys = [(17, 0), (86, 0), (86, 2), (17, 2)].map(|(vk, flags)| Key {
                    kind: 1,
                    vk,
                    flags,
                    ..Default::default()
                });
                return send(&keys);
            }
        }
        let keys: Vec<_> = self
            .last
            .encode_utf16()
            .flat_map(|scan| {
                [4, 6].map(|flags| Key {
                    kind: 1,
                    scan,
                    flags,
                    ..Default::default()
                })
            })
            .collect();
        target() == dest && !modifiers() && send(&keys)
    }
    unsafe fn finish(&mut self, w: H) {
        if self.dest == target() && modifiers() && self.wait > 1 {
            self.wait -= 1;
            self.status = "Release keys";
            SetTimer(w, 3, 40, 0);
        } else {
            KillTimer(w, 3);
            self.wait = 0;
            self.status = if self.deliver(w) {
                "Sent to app"
            } else {
                "Ready to copy"
            };
        }
        InvalidateRect(w, 0, 0);
    }
}
#[derive(Default)]
struct App {
    saved: Option<Restore>,
    wait: u32,
    mic: Option<Mic>,
    job: Option<mpsc::Receiver<Reply>>,
    dest: (H, H),
    last: String,
    status: &'static str,
    hot: bool,
    tidy: bool,
    manual: bool,
    ticks: i32,
}
impl App {
    unsafe fn toggle(&mut self, w: H) {
        if self.wait > 0 {
            return;
        }
        if self.job.is_some() {
            return;
        }
        if let Some(mut mic) = self.mic.take() {
            UnregisterHotKey(w, 2);
            mic.drain(true);
            if mic.pcm.len() < 4800 || peak(&mic.pcm) < 100 {
                self.status = "No speech heard";
                KillTimer(w, 1);
            } else {
                let (tx, rx) = mpsc::channel();
                self.job = Some(rx);
                self.status = "Transcribing";
                let tidy = self.tidy;
                let samples = std::mem::take(&mut mic.pcm);
                drop(mic);
                thread::spawn(move || {
                    let _ = tx.send(recognize(wav(&samples), tidy));
                });
            }
        } else {
            self.dest = target();
            match Mic::open() {
                Ok(m) => {
                    self.mic = Some(m);
                    self.status = "Listening";
                    SetTimer(w, 1, 40, 0);
                    RegisterHotKey(w, 2, 0x4000, 27);
                }
                Err(_) => self.status = "Check microphone",
            }
        }
        InvalidateRect(w, 0, 0);
    }
    unsafe fn cancel(&mut self, w: H) {
        if self.job.is_some() {
            self.status = "Discarding";
            return;
        }
        self.mic = None;
        self.job = None;
        self.status = "Cancelled";
        KillTimer(w, 1);
        UnregisterHotKey(w, 2);
        InvalidateRect(w, 0, 0);
    }
    unsafe fn tick(&mut self, w: H) {
        self.ticks = self.ticks.wrapping_add(1);
        if let Some(m) = &mut self.mic {
            if !m.drain(false) {
                self.cancel(w);
                self.status = "Mic disconnected"
            } else if m.started.elapsed() >= Duration::from_secs(90) {
                self.toggle(w)
            }
        } else if let Some(rx) = &self.job {
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => {
                    InvalidateRect(w, 0, 0);
                    return;
                }
                Err(_) => Err("Engine stopped"),
            };
            self.job = None;
            KillTimer(w, 1);
            if self.status == "Discarding" {
                self.status = "Cancelled";
                InvalidateRect(w, 0, 0);
                return;
            }
            match result {
                Ok(text) => {
                    self.last = text;
                    if self.manual {
                        self.status = "Ready to copy";
                    } else {
                        self.wait = 50;
                        self.finish(w);
                    }
                }
                Err(e) => self.status = e,
            }
        }
        InvalidateRect(w, 0, 0);
    }
    unsafe fn menu(&mut self, w: H) {
        if self.wait > 0 {
            return;
        }
        let menu = CreatePopupMenu();
        for (id, label, flag) in [
            (
                1,
                "Copy last transcript",
                if self.last.is_empty() { 1 } else { 0 },
            ),
            (2, "Remove um and uh", 8 * self.tidy as u32),
            (3, "Auto-paste at cursor", 8 * (!self.manual) as u32),
            (4, "Show last transcript", self.last.is_empty() as u32),
            (5, "Clear last transcript", 0),
            (6, "How to use Finch", 0),
            (7, "Quit Finch", 0),
        ] {
            AppendMenuW(menu, flag, id, wide(label).as_ptr());
        }
        let mut pt = [0; 2];
        GetCursorPos(&mut pt);
        let id = TrackPopupMenu(menu, 0x122, pt[0], pt[1], 0, w, 0);
        DestroyMenu(menu);
        match id {
            1 => {
                self.status = if copy(w, &self.last) {
                    "Copied"
                } else {
                    "Clipboard busy"
                }
            }
            2 => self.tidy = !self.tidy,
            3 => self.manual = !self.manual,
            4 => {
                MessageBoxW(
                    w,
                    wide(&self.last).as_ptr(),
                    wide("Finch  /  Last transcript").as_ptr(),
                    0x40000,
                );
            }
            5 => {
                self.last.clear();
                self.status = "Finch";
            }
            6 => {
                MessageBoxW(w,wide("Focus a text field. Press Ctrl + Alt + Space or click the waveform to start and stop. Speak in English. Maximum 90 seconds.\n\nClick × while recording to discard. Drag the middle of the bar to move it. Click ••• for options.\n\nTurning off auto-paste keeps the result here for manual copying. Only the latest successful transcript stays in memory.").as_ptr(),wide("Finch  /  Offline dictation").as_ptr(),0x40000);
            }
            7 => {
                self.cancel(w);
                PostQuitMessage(0);
            }
            _ => {}
        }
        InvalidateRect(w, 0, 0);
    }
}
const W: i32 = 318;
const HEIGHT: i32 = 60;
const MINT: u32 = 0xb6f974;
unsafe fn block(dc: H, x: i32, y: i32, width: i32, height: i32, color: u32) {
    let brush = CreateSolidBrush(color);
    FillRect(
        dc,
        &Rect {
            l: x,
            t: y,
            r: x + width,
            b: y + height,
        },
        brush,
    );
    DeleteObject(brush);
}
unsafe fn label(dc: H, s: &str, y: i32, size: i32, bold: i32, color: u32) {
    let font = CreateFontW(
        -size,
        0,
        0,
        0,
        bold,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        wide("Segoe UI").as_ptr(),
    );
    let old = SelectObject(dc, font);
    SetTextColor(dc, color);
    SetBkMode(dc, 1);
    DrawTextW(
        dc,
        wide(s).as_ptr(),
        -1,
        &mut Rect {
            l: 64,
            t: y,
            r: 269,
            b: y + 25,
        },
        0x820,
    );
    SelectObject(dc, old);
    DeleteObject(font);
}
unsafe fn paint(w: H, a: &App) {
    let mut ps = [0u64; 16];
    let screen = BeginPaint(w, ps.as_mut_ptr());
    let dc = CreateCompatibleDC(screen);
    let bitmap = CreateCompatibleBitmap(screen, W, HEIGHT);
    let old = SelectObject(dc, bitmap);
    block(dc, 0, 0, W, HEIGHT, 0x251e1b);
    let busy = a.job.is_some();
    let active = a.mic.is_some();
    let accent = if active { 0x8880ff } else { MINT };
    for (i, base) in [4, 9, 14, 7, 11, 5].into_iter().enumerate() {
        let height = if let Some(m) = &a.mic {
            3 + (m.level * (base + ((a.ticks / 3 + i as i32) % 5)) / 14).min(16)
        } else if busy {
            4 + (a.ticks / 2 + i as i32 * 2) % 11
        } else {
            base
        };
        block(dc, 17 + i as i32 * 6, 30 - height, 3, 2 * height, accent);
    }
    label(dc, a.status, 6, 18, 650, 0xfaf8f6);
    let hint = if let Some(m) = &a.mic {
        let t = m.started.elapsed().as_secs();
        format!("{:02}:{:02}   /   Tap wave to stop", t / 60, t % 60)
    } else if busy {
        "Offline  •  English".into()
    } else if a.status == "Ready to copy" {
        "Open ••• to view or copy".into()
    } else if a.hot {
        "Ctrl + Alt + Space".into()
    } else {
        "Click wave  •  Shortcut busy".into()
    };
    label(dc, &hint, 31, 14, 400, 0xbab1a9);
    block(dc, 268, 15, 1, 30, 0x463d37);
    if active || busy {
        for i in -5..=5 {
            for sign in [-1, 1] {
                block(dc, 292 + i, 29 + i * sign, 2, 2, 0xeeeeee);
            }
        }
    } else {
        for x in [284, 291, 298] {
            block(dc, x, 28, 4, 4, 0xe2dcd8);
        }
    }
    BitBlt(screen, 0, 0, W, HEIGHT, dc, 0, 0, 0xcc0020);
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    EndPaint(w, ps.as_ptr());
}

thread_local! {static STATE:RefCell<App>=RefCell::new(App{tidy:true,status:"Finch",..Default::default()});}
unsafe extern "system" fn proc(w: H, msg: u32, x: usize, y: H) -> H {
    match msg {
        0x84 => {
            let mut r = Rect::default();
            GetWindowRect(w, &mut r);
            let px = y as i16 as i32 - r.l;
            return if (58..268).contains(&px) { 2 } else { 1 };
        }
        0x21 => return 3,
        0x10 => {
            PostQuitMessage(0);
            return 0;
        }
        0x14 => return 1,
        0x113 | 0x312 | 0x201 | 0x205 | 15 => {}
        _ => return DefWindowProcW(w, msg, x, y),
    }
    STATE.with(|state| {
        let Ok(mut a) = state.try_borrow_mut() else {
            return DefWindowProcW(w, msg, x, y);
        };
        match msg {
            15 => paint(w, &a),
            0x113 if x == 2 => a.restore(w),
            0x113 if x == 3 => {
                if a.wait > 0 {
                    a.finish(w)
                }
            }
            0x113 => a.tick(w),
            0x312 if x == 2 => a.cancel(w),
            0x201 if y as i16 > 267 => {
                if a.mic.is_some() || a.job.is_some() {
                    a.cancel(w)
                } else {
                    a.menu(w)
                }
            }
            0x205 => {
                if a.mic.is_none() && a.job.is_none() {
                    a.menu(w)
                }
            }
            _ => a.toggle(w),
        }
        0
    })
}
#[link(name = "user32")]
extern "system" {
    fn GetWindowRect(w: H, r: &mut Rect) -> i32;
    fn FindWindowW(class: *const u16, title: H) -> H;
}
fn main() {
    unsafe {
        let args: Vec<_> = std::env::args_os().collect();
        if args.len() == 3 && args[1] == "--test-wav" {
            let r = recognize(std::fs::read(&args[2]).unwrap(), true);
            std::fs::write(
                std::path::Path::new(&args[2]).with_extension("finch.txt"),
                r.unwrap_or_else(|e| e.to_string()),
            )
            .unwrap();
            return;
        }
        let probe = args.len() == 2 && args[1] == "--measure";
        SetProcessDPIAware();
        let name = wide(if probe {
            "FinchMeasure"
        } else {
            "FinchOfflineDictation1"
        });
        if FindWindowW(name.as_ptr(), 0) != 0 {
            return;
        }
        let instance = GetModuleHandleW(0);
        let class = Class {
            style: 0,
            callback: proc,
            extra: 0,
            win_extra: 0,
            instance,
            icon: 0,
            cursor: LoadCursorW(0, 32512),
            background: 0,
            menu: 0,
            name: name.as_ptr(),
        };
        RegisterClassW(&class);
        let mut r = Rect::default();
        SystemParametersInfoW(48, 0, &mut r, 0);
        let w = CreateWindowExW(
            0x08000088,
            name.as_ptr(),
            wide("Finch").as_ptr(),
            0x80000000,
            (r.r + r.l - W) / 2,
            if probe { -30000 } else { r.b - HEIGHT - 26 },
            W,
            HEIGHT,
            0,
            0,
            instance,
            0,
        );
        if w == 0 {
            std::process::exit(1)
        }
        SetWindowRgn(w, CreateRoundRectRgn(0, 0, W + 1, HEIGHT + 1, 42, 42), 1);
        if !probe {
            STATE.with(|s| s.borrow_mut().hot = RegisterHotKey(w, 1, 0x4003, 32) != 0);
        }
        ShowWindow(w, 4);
        if probe {
            ShowWindow(w, 4);
            thread::spawn(|| {
                thread::sleep(Duration::from_secs(5));
                std::process::exit(0)
            });
        }
        let mut msg = [0u64; 8];
        while GetMessageW(msg.as_mut_ptr(), 0, 0, 0) > 0 {
            DispatchMessageW(msg.as_ptr());
        }
        STATE.with(|s| {
            s.borrow_mut().restore(w);
            s.borrow_mut().cancel(w)
        });
        UnregisterHotKey(w, 1);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn audio() {
        let b = wav(&[1, -1]);
        assert_eq!(b.len(), 48);
        assert_eq!(&b[40..], &[4, 0, 0, 0, 1, 0, 255, 255]);
        assert_eq!(peak(&[-32768]), 32768)
    }
    #[test]
    fn tidy() {
        assert_eq!(clean(" um, hello  uh there.", true), "Hello there.");
        assert_eq!(clean("um, hello", false), "um, hello");
    }
    #[test]
    fn layout() {
        assert_eq!(size_of::<Key>(), 40);
        assert_eq!(size_of::<Header>(), 48);
        assert_eq!(size_of::<Focus>(), 72);
    }
}

#[cfg(test)]
#[test]
fn insertion_and_selection() {
    unsafe {
        let edit = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            wide("ab").as_ptr(),
            0x80000000,
            0,
            0,
            240,
            30,
            0,
            0,
            GetModuleHandleW(0),
            0,
        );
        assert_ne!(edit, 0);
        let mut result = 0;
        let mut buf = [0u16; 64];
        for (end, s, expected) in [(1, "hello", "ahellob"), (6, "café", "acaféb")] {
            assert_ne!(
                SendMessageTimeoutW(edit, 0xb1, 1, end, 2, 500, &mut result),
                0
            );
            assert_eq!(native_edit(edit, s), Some(true));
            assert_ne!(
                SendMessageTimeoutW(edit, 13, 64, buf.as_mut_ptr() as H, 2, 500, &mut result),
                0
            );
            assert_eq!(String::from_utf16_lossy(&buf[..result]), expected);
        }
    }
}
