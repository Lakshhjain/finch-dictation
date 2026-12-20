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
#[derive(Default, Clone, Copy, PartialEq)]
enum Model {
    #[default]
    Small,
    Base,
    Tiny,
}
type Reply = Result<String, &'static str>;
const SHORT: usize = 320;
struct WarmWorker(std::process::Child);
impl Drop for WarmWorker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn correct(mut text: String, rules: &str) -> String {
    for line in rules.lines().map(str::trim).filter(|l| !l.starts_with('#')) {
        let (before, after) = line.split_once("=>").unwrap_or((line, line));
        if let Some(whole) = before.strip_prefix('=') {
            let spoken = text.trim_end_matches(['.', ',', '!', '?']);
            if spoken.eq_ignore_ascii_case(whole.trim()) && !after.trim().is_empty() {
                text = format!("{}{}", after.trim(), &text[spoken.len()..]);
            }
            continue;
        }
        let (before, after) = (before.trim(), after.trim());
        if before.is_empty() || after.is_empty() || after.len() > 256 || text.len() > 16000 {
            continue;
        }
        let mut result = String::new();
        let mut start = 0;
        for (offset, _) in text.char_indices() {
            if offset < start || text[..offset].ends_with(char::is_alphanumeric) {
                continue;
            }
            let end = offset + before.len();
            if text
                .get(offset..end)
                .is_some_and(|word| word.eq_ignore_ascii_case(before))
                && !text[end..].starts_with(char::is_alphanumeric)
            {
                result.push_str(&text[start..offset]);
                result.push_str(after);
                start = end;
            }
        }
        result.push_str(&text[start..]);
        if result.len() <= 16000 {
            text = result;
        }
    }
    text
}
#[test]
fn vocabulary_rules() {
    assert_eq!(
        correct(
            "Full request. A cat, cats, café.".into(),
            "full request => pull request\ncat => dog\n# café => x"
        ),
        "pull request. A dog, cats, café."
    );
}
fn vocabulary() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::read_to_string(p.with_file_name("vocabulary.txt")).ok())
        .unwrap_or_default()
}
fn worker(model: Model, ctx: usize) -> Result<WarmWorker, &'static str> {
    let dir = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("engine");
    let model = match model {
        Model::Small if dir.join("small.bin").is_file() => "small.bin",
        Model::Tiny => "model.bin",
        _ if dir.join("base.bin").is_file() => "base.bin",
        _ => "model.bin",
    };
    let mut command = Command::new(dir.join("whisper-cli.exe"));
    // Provide optional spelling context for names and specialist terms.
    let words = vocabulary();
    if !words.is_empty() {
        let mut spellings = Vec::new();
        for line in words
            .lines()
            .take_while(|l| l.trim() != "# Corrections only")
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
        {
            let spelling = line
                .split_once("=>")
                .map_or(line, |(_, right)| right.trim());
            if !spelling.is_empty() && !spellings.contains(&spelling) {
                spellings.push(spelling);
            }
            if spellings.len() == 30 {
                break;
            }
        }
        if !spellings.is_empty() {
            let prompt = spellings.join(", ").chars().take(360).collect::<String>();
            command.arg("--prompt").arg(format!("{prompt}."));
        }
    }
    let child = command
        .current_dir(dir)
        .args([
            "-m",
            model,
            "-ac",
            &ctx.to_string(),
            "-nf",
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
    Ok(WarmWorker(child))
}
fn recognize(bytes: Vec<u8>, tidy: bool, model: Model, warm: Option<WarmWorker>) -> Reply {
    // Whisper uses 50 context positions per second. Reserve a second for boundaries.
    let required = bytes.len().div_ceil(640) + 50;
    let ctx = if required <= SHORT {
        SHORT
    } else if required >= 1440 {
        0
    } else {
        required.next_multiple_of(64)
    };
    let mut process = match warm {
        Some(p) if ctx == SHORT => p,
        old => {
            drop(old);
            worker(model, ctx)?
        }
    };
    let child = &mut process.0;
    let written = child.stdin.take().unwrap().write_all(&bytes);
    let mut output = Vec::new();
    std::io::Read::read_to_end(&mut child.stdout.take().unwrap(), &mut output)
        .map_err(|_| "Engine failed")?;
    if !child.wait().map_err(|_| "Engine failed")?.success() || written.is_err() {
        return Err("Engine failed");
    }
    let text = clean(&String::from_utf8_lossy(&output), tidy);
    if text.is_empty() || text == "[BLANK_AUDIO]" || text == "(silence)" {
        Err("No speech heard")
    } else {
        Ok(correct(text, &vocabulary()))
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
    held: bool,
    held_since: Option<Instant>,
    previous: Option<mpsc::Receiver<Reply>>,
    model: Model,
    hover: bool,
    warm: Option<WarmWorker>,
    warming: bool,
    show_status: bool,
    tidy: bool,
    manual: bool,
    ticks: i32,
}
impl App {
    unsafe fn start_hold(&mut self, w: H) {
        if self.mic.is_some() || self.status == "Discarding" {
            return;
        }
        // A second phrase can start before the previous transcript arrives.
        // Combine only dictations bound to the same field.
        if self.job.is_some() || self.wait > 0 {
            if self.dest != target() {
                return;
            }
            if self.wait > 0 {
                KillTimer(w, 3);
                self.wait = 0;
                let (tx, rx) = mpsc::channel();
                let _ = tx.send(Ok(self.last.clone()));
                self.previous = Some(rx);
            } else {
                self.previous = self.job.take();
            }
        }
        self.toggle(w);
        self.held = self.mic.is_some();
        self.held_since = self.held.then(Instant::now);
        if !self.held {
            self.resume_previous(w);
        }
    }
    unsafe fn resume_previous(&mut self, w: H) {
        if let Some(rx) = self.previous.take() {
            self.job = Some(rx);
            self.status = "Transcribing";
            SetTimer(w, 1, 40, 0);
        }
    }
    unsafe fn toggle(&mut self, w: H) {
        if self.wait > 0 {
            return;
        }
        if self.job.is_some() {
            return;
        }
        if let Some(mut mic) = self.mic.take() {
            UnregisterHotKey(w, 2);
            self.held = false;
            let warm = self.warm.take();
            let model = self.model;
            mic.drain(true);
            if mic.pcm.len() < 4800 || peak(&mic.pcm) < 100 {
                self.status = "No speech heard";
                KillTimer(w, 1);
                self.resume_previous(w);
            } else {
                let (tx, rx) = mpsc::channel();
                self.job = Some(rx);
                self.status = "Transcribing";
                let tidy = self.tidy;
                let mut samples = std::mem::take(&mut mic.pcm);
                // Boost quiet microphones without clipping. Pad short words for Whisper.
                let gain = (19000 / peak(&samples).max(1)).clamp(1, 6);
                if gain > 1 {
                    for sample in &mut samples {
                        *sample *= gain as i16;
                    }
                }
                samples.resize((samples.len() + 3200).max(17600), 0);
                drop(mic);
                let previous = self.previous.take();
                thread::spawn(move || {
                    let prior = previous.and_then(|rx| rx.recv().ok()).and_then(Result::ok);
                    let current = recognize(wav(&samples), tidy, model, warm);
                    let _ = tx.send(merge(prior, current));
                });
            }
        } else {
            self.dest = target();
            match Mic::open() {
                Ok(m) => {
                    self.warming = false;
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
        self.held = false;
        self.warm = None;
        self.mic = None;
        self.job = None;
        self.status = "Cancelled";
        KillTimer(w, 1);
        self.resume_previous(w);
        UnregisterHotKey(w, 2);
        InvalidateRect(w, 0, 0);
    }
    unsafe fn tick(&mut self, w: H) {
        self.ticks = self.ticks.wrapping_add(1);
        if let Some(m) = &mut self.mic {
            if self.held
                && self
                    .held_since
                    .is_some_and(|start| start.elapsed() >= Duration::from_millis(80))
                && GetAsyncKeyState(0xa4) >= 0
            {
                self.toggle(w);
                return;
            }
            if !self.warming && m.started.elapsed() >= Duration::from_millis(250) {
                self.warming = true;
                if self.previous.is_none() {
                    self.warm = worker(self.model, SHORT).ok();
                }
                // Mark this as a used modifier so Windows does not activate the menu on release.
                if self.held && GetAsyncKeyState(0xa4) < 0 {
                    send(&[0, 2].map(|flags| Key {
                        kind: 1,
                        vk: 0xe8,
                        flags,
                        ..Default::default()
                    }));
                }
            }
            if self.warm.is_some() && m.started.elapsed() > Duration::from_millis(5200) {
                self.warm = None;
            }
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
            (
                11,
                "Small English · accuracy",
                8 * (self.model == Model::Small) as u32,
            ),
            (
                8,
                "Base English · balanced",
                8 * (self.model == Model::Base) as u32,
            ),
            (
                9,
                "Tiny English · speed",
                8 * (self.model == Model::Tiny) as u32,
            ),
            (10, "Edit vocabulary", 0),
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
            10 => {
                let path = std::env::current_exe()
                    .unwrap()
                    .with_file_name("vocabulary.txt");
                if !path.exists() {
                    let _ = std::fs::write(
                        &path,
                        "# Add names or terms, one per line. Save before speaking.\r\n# For recurring errors, add a line like this without the #.\r\n# full request => pull request\r\n",
                    );
                }
                if Command::new("notepad.exe").arg(path).spawn().is_err() {
                    self.status = "Open failed";
                }
            }
            11 => self.model = Model::Small,
            8 => self.model = Model::Base,
            9 => self.model = Model::Tiny,
            6 => {
                MessageBoxW(w,wide("Hold left Alt to speak. Release it to paste at the cursor. Press Esc to discard. Maximum 90 seconds.\n\nYou can also click the microphone or use Ctrl + Alt + Space to toggle recording. Right-click for settings.\n\nTurning off auto-paste keeps the result here for manual copying. Only the latest successful transcript stays in memory.").as_ptr(),wide("Finch  /  Offline dictation").as_ptr(),0x40000);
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
const SLIM: i32 = 11;
const HEIGHT: i32 = 64;
fn merge(prior: Option<String>, current: Reply) -> Reply {
    match (prior, current) {
        (Some(a), Ok(b)) => Ok(format!("{a} {b}")),
        (Some(a), Err(_)) => Ok(a),
        (None, r) => r,
    }
}
const ALT_EVENT: u32 = 0x8001;
use std::cell::Cell;
thread_local! {
 static WINDOW:Cell<H>=const{Cell::new(0)};
 static ALT:Cell<Hold>=const{Cell::new(Hold::Idle)};
}
#[derive(Clone, Copy, PartialEq)]
enum Hold {
    Idle,
    Speaking,
    Chord,
}
impl Hold {
    fn transition(self, key: u32, down: bool, modified: bool) -> (Hold, usize) {
        match (self, key, down) {
            (Hold::Idle, 0xa4, true) if !modified => (Hold::Speaking, 1),
            (Hold::Idle, 0xa4, true) => (Hold::Chord, 0),
            (Hold::Speaking, 0xa4, false) => (Hold::Idle, 2),
            (_, 0xa4, false) => (Hold::Idle, 0),
            (_, 0xa4, true) => (self, 0),
            (Hold::Speaking, _, true) => (Hold::Chord, 3),
            _ => (self, 0),
        }
    }
}
#[repr(C)]
struct Track {
    size: u32,
    flags: u32,
    w: H,
    time: u32,
}
#[link(name = "user32")]
extern "system" {
    fn SetWindowsHookExW(
        id: i32,
        f: unsafe extern "system" fn(i32, usize, H) -> H,
        module: H,
        thread: u32,
    ) -> H;
    fn CallNextHookEx(h: H, c: i32, m: usize, p: H) -> H;
    fn UnhookWindowsHookEx(h: H) -> i32;
    fn PostMessageW(w: H, m: u32, a: usize, b: H) -> i32;
    fn TrackMouseEvent(t: &mut Track) -> i32;
    fn SetWindowPos(w: H, after: H, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
}
unsafe extern "system" fn alt_hook(code: i32, msg: usize, data: H) -> H {
    if code == 0 {
        let event = data as *const u32;
        if *event.add(2) & 16 == 0 {
            let key = *event;
            let modified = key == 0xa4
                && [16, 17, 91, 92, 165]
                    .iter()
                    .any(|&k| GetAsyncKeyState(k) < 0);
            let (next, action) = ALT
                .get()
                .transition(key, matches!(msg, 0x100 | 0x104), modified);
            ALT.set(next);
            if action != 0 {
                PostMessageW(WINDOW.get(), ALT_EVENT, action, 0);
            }
        }
    }
    CallNextHookEx(0, code, msg, data)
}
impl App {
    fn width(&self) -> i32 {
        if self.mic.is_some() || self.job.is_some() || self.show_status {
            208
        } else if self.hover {
            42
        } else {
            SLIM
        }
    }
    unsafe fn layout(&self, w: H) {
        let width = self.width();
        let mut rect = Rect::default();
        GetWindowRect(w, &mut rect);
        if width != rect.r - rect.l {
            SetWindowPos(w, 0, 0, 0, width, HEIGHT, 0x16);
            let radius = width.min(38);
            SetWindowRgn(
                w,
                CreateRoundRectRgn(0, 0, width + 1, HEIGHT + 1, radius, radius),
                1,
            );
        }
        InvalidateRect(w, 0, 0);
    }
}
#[test]
fn left_alt_hold() {
    let (pressed, start) = Hold::Idle.transition(164, true, false);
    assert_eq!(start, 1);
    assert_eq!(pressed.transition(164, true, false).1, 0);
    assert_eq!(pressed.transition(164, false, false).1, 2);
    let (chord, cancel) = pressed.transition(9, true, false);
    assert_eq!(cancel, 3);
    assert_eq!(chord.transition(164, false, false).1, 0);
    assert_eq!(Hold::Idle.transition(164, true, true).1, 0);
    assert_eq!(Hold::Idle.transition(165, true, false).1, 0);
}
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
            l: 53,
            t: y,
            r: 201,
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
    let width = a.width();
    let bitmap = CreateCompatibleBitmap(screen, width, HEIGHT);
    let old = SelectObject(dc, bitmap);
    let dark = 0x201c1b;
    let mint = 0xb6f974;
    block(dc, 0, 0, width, HEIGHT, dark);
    if width == SLIM {
        block(dc, 4, 20, 3, 24, 0xada59f);
    } else if width == 42 {
        // Rounded capsule and microphone cradle
        for (y, x, len) in [
            (19, 19, 5),
            (20, 18, 7),
            (21, 17, 9),
            (32, 18, 7),
            (33, 19, 5),
        ] {
            block(dc, x, y, len, 1, mint);
        }
        block(dc, 17, 22, 9, 10, mint);
        for x in [12, 29] {
            block(dc, x, 27, 2, 8, 0xfafafa);
        }
        for x in [14, 27] {
            block(dc, x, 34, 2, 3, 0xfafafa);
        }
        block(dc, 16, 37, 11, 2, 0xfafafa);
        block(dc, 20, 39, 3, 5, 0xfafafa);
        block(dc, 17, 43, 9, 2, 0xfafafa);
    } else {
        let busy = a.job.is_some();
        for i in 0..5 {
            let n = (a.ticks / 3 + i * 2).rem_euclid(10);
            let v = if let Some(m) = &a.mic {
                3 + m.level * (5 + n) / 10
            } else if busy {
                4 + n
            } else {
                [4, 9, 13, 8, 5][i as usize]
            };
            block(
                dc,
                14 + i * 6,
                32 - v,
                3,
                2 * v,
                if a.mic.is_some() { 0x918aff } else { mint },
            );
        }
        label(dc, a.status, 8, 16, 650, 0xfafafa);
        let hint = if let Some(m) = &a.mic {
            let t = m.started.elapsed().as_secs();
            format!(
                "{:02}:{:02}   {}",
                t / 60,
                t % 60,
                if a.held {
                    "Release Alt"
                } else {
                    "Click to stop"
                }
            )
        } else if busy {
            "Local · English".into()
        } else if a.status == "Ready to copy" {
            "Right-click to copy".into()
        } else {
            "Hold left Alt".into()
        };
        label(dc, &hint, 33, 14, 400, 0xbab1a9);
    }
    BitBlt(screen, 0, 0, width, HEIGHT, dc, 0, 0, 0xcc0020);
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    EndPaint(w, ps.as_ptr());
}

thread_local! {static STATE:RefCell<App>=RefCell::new(App{tidy:true,status:"Finch",..Default::default()});}
unsafe extern "system" fn proc(w: H, msg: u32, x: usize, y: H) -> H {
    match msg {
        0x84 => return 1,
        0x21 => return 3,
        0x10 => {
            PostQuitMessage(0);
            return 0;
        }
        0x14 => return 1,
        ALT_EVENT | 0x200 | 0x2a3 | 0x113 | 0x312 | 0x201 | 0x205 | 15 => {}
        _ => return DefWindowProcW(w, msg, x, y),
    }
    STATE.with(|state| {
        let Ok(mut a) = state.try_borrow_mut() else {
            return DefWindowProcW(w, msg, x, y);
        };
        match msg {
            15 => {
                paint(w, &a);
                return 0;
            }
            ALT_EVENT => match x {
                1 => a.start_hold(w),
                2 if a.held => a.toggle(w),
                3 if a.held => a.cancel(w),
                _ => return 0,
            },
            0x200 => {
                if !a.hover {
                    a.hover = true;
                    let mut track = Track {
                        size: size_of::<Track>() as u32,
                        flags: 2,
                        w,
                        time: 0,
                    };
                    TrackMouseEvent(&mut track);
                } else {
                    return 0;
                }
            }
            0x2a3 => a.hover = false,
            0x113 if x == 5 => {
                // Reconcile missed keyboard events, including a hook removed by Windows.
                let down = GetAsyncKeyState(0xa4) < 0;
                let old = ALT.get();
                if down && old == Hold::Idle {
                    let chord =
                        (8..=254).any(|k| !matches!(k, 18 | 164 | 232) && GetAsyncKeyState(k) < 0);
                    ALT.set(if chord { Hold::Chord } else { Hold::Speaking });
                    if !chord {
                        a.start_hold(w);
                    } else {
                        return 0;
                    }
                } else if !down && old != Hold::Idle {
                    if a.held_since
                        .is_some_and(|t| t.elapsed() < Duration::from_millis(80))
                    {
                        return 0;
                    }
                    ALT.set(Hold::Idle);
                    if a.held {
                        a.toggle(w);
                    } else {
                        return 0;
                    }
                } else if down
                    && a.held
                    && old == Hold::Speaking
                    && [9, 17, 27, 32, 91, 92, 115]
                        .iter()
                        .any(|&key| GetAsyncKeyState(key) < 0)
                {
                    ALT.set(Hold::Chord);
                    a.cancel(w);
                } else {
                    return 0;
                }
            }
            0x113 if x == 4 => {
                KillTimer(w, 4);
                a.show_status = false;
            }
            0x113 if x == 2 => a.restore(w),
            0x113 if x == 3 => {
                if a.wait > 0 {
                    a.finish(w)
                }
            }
            0x113 => a.tick(w),
            0x312 if x == 2 => a.cancel(w),
            0x205 => {
                if a.mic.is_some() || a.job.is_some() {
                    a.cancel(w)
                } else {
                    a.menu(w)
                }
            }
            0x201 if a.job.is_some() => a.cancel(w),
            _ => a.toggle(w),
        }
        if !matches!(msg, 0x200 | 0x2a3) && !(msg == 0x113 && (x == 2 || x == 4)) {
            a.show_status = a.mic.is_none() && a.job.is_none() && a.status != "Finch";
            if a.show_status {
                SetTimer(w, 4, 1900, 0);
            }
        }
        a.layout(w);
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
            let r = recognize(std::fs::read(&args[2]).unwrap(), true, Model::Small, None);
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
            r.l + 7,
            if probe {
                -30000
            } else {
                (r.b + r.t - HEIGHT) / 2
            },
            SLIM,
            HEIGHT,
            0,
            0,
            instance,
            0,
        );
        if w == 0 {
            std::process::exit(1)
        }
        SetWindowRgn(
            w,
            CreateRoundRectRgn(0, 0, SLIM + 1, HEIGHT + 1, SLIM, SLIM),
            1,
        );
        let mut hook = 0;
        if !probe {
            RegisterHotKey(w, 1, 0x4003, 32);
            WINDOW.set(w);
            hook = SetWindowsHookExW(13, alt_hook, instance, 0);
            SetTimer(w, 5, 32, 0);
        }
        if !probe {
            STATE.with(|state| {
                let mut a = state.borrow_mut();
                a.show_status = true;
                a.layout(w);
                SetTimer(w, 4, 2600, 0);
            });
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
        if hook != 0 {
            UnhookWindowsHookEx(hook);
        }
        UnregisterHotKey(w, 1);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn back_to_back_and_names() {
        assert_eq!(
            merge(Some("First.".into()), Ok("Second.".into())).unwrap(),
            "First. Second."
        );
        assert_eq!(
            correct("ann, a lax rule and Annette.".into(), "Ann"),
            "Ann, a lax rule and Annette."
        );
    }
    #[test]
    fn isolated_alias() {
        let rules = "=Anne => Ann";
        assert_eq!(correct("Anne.".into(), rules), "Ann.");
        assert_eq!(correct("Anne rules.".into(), rules), "Anne rules.");
    }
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
