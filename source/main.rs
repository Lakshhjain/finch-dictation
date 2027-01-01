// Keep the test runner attached to PowerShell so the build waits for its exit code.
#![cfg_attr(not(test), windows_subsystem = "windows")]
mod dock;
mod formatting;
mod library;
mod session;
mod streaming;
mod win;
use dock::{paint, HEIGHT, WIDTH};
use session::Session;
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
    levels: [i32; 11],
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
            levels: [0; 11],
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
            self.levels.rotate_left(1);
            self.levels[10] = ((peak(samples) as f32 / 42.0).sqrt() as i32).min(15);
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
    // Keep the intended word when speech recognition repeats a whole segment.
    let trimmed = s.trim();
    let s = if tidy && trimmed.len() > 40 {
        trimmed
            .match_indices(' ')
            .find_map(|(at, _)| {
                let (first, second) = trimmed.split_at(at);
                if !first.ends_with(['.', '?', '!']) {
                    return None;
                }
                // A decoder loop can end mid-sentence at the token limit.
                let mut rest = second.trim();
                let mut copies = 1;
                while rest
                    .get(..first.len())
                    .is_some_and(|v| v.eq_ignore_ascii_case(first))
                {
                    rest = rest[first.len()..].trim_start();
                    copies += 1;
                }
                if (copies >= 2 && rest.is_empty()) || (copies >= 3 && first.starts_with(rest)) {
                    Some(first)
                } else {
                    None
                }
            })
            .unwrap_or(trimmed)
    } else {
        trimmed
    };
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
    Auto,
    TinyAsr,
    Small,
    Base,
    Tiny,
}
type Reply = Result<String, &'static str>;
const SHORT: usize = 256;
struct WarmWorker(std::process::Child, usize);
impl Drop for WarmWorker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
// Match a joined or misspelled full name only when the user supplied a
// unique two-part spelling. Exact aliases are applied first.
fn name_key(s: &str) -> String {
    let mut key = String::new();
    for c in s
        .chars()
        .filter(|ch| ch.is_ascii_alphabetic())
        .map(|ch| ch.to_ascii_lowercase())
    {
        if !matches!(c, 'a' | 'e' | 'i' | 'o' | 'u') && !key.ends_with(c) {
            key.push(c);
        }
    }
    key
}
fn restore_names(text: String, words: &str) -> String {
    let mut known = std::collections::HashMap::new();
    for line in words
        .lines()
        .take_while(|v| v.trim() != "# Corrections only")
        .map(str::trim)
        .take(200)
    {
        let pieces: Vec<_> = line.split_whitespace().collect();
        if pieces.len() != 2
            || !pieces.iter().all(|part| {
                part.len() >= 3
                    && part.starts_with(|c: char| c.is_ascii_uppercase())
                    && part.chars().all(|c| c.is_ascii_alphabetic())
            })
        {
            continue;
        }
        let key = name_key(line);
        if key.len() < 5 {
            continue;
        }
        let entry = known.entry(key).or_insert(Some(line));
        if *entry != Some(line) {
            *entry = None;
        }
    }
    if known.is_empty() {
        return text;
    }
    let mut spans = Vec::new();
    let mut start = None;
    for (i, ch) in text.char_indices().chain([(text.len(), ' ')]) {
        if ch.is_alphanumeric() {
            start.get_or_insert(i);
        } else if let Some(left) = start.take() {
            spans.push((left, i));
        }
    }
    let mut result = String::new();
    let mut from = 0;
    for (index, &(a, b)) in spans.iter().enumerate() {
        if a < from || !text[a..b].starts_with(|c: char| c.is_ascii_uppercase()) {
            continue;
        }
        let pair = spans
            .get(index + 1)
            .filter(|&&(next, _)| text[b..next].trim().is_empty())
            .map(|&(_, end)| end);
        for end in pair.into_iter().chain([b]) {
            let candidate = &text[a..end];
            if !candidate.is_ascii() || candidate.len() < 7 {
                continue;
            }
            if let Some(Some(canonical)) = known.get(&name_key(candidate)) {
                if canonical.len().abs_diff(candidate.len()) > 3
                    || !canonical[..1].eq_ignore_ascii_case(&candidate[..1])
                {
                    continue;
                }
                result.push_str(&text[from..a]);
                result.push_str(canonical);
                from = end;
                break;
            }
        }
    }
    result.push_str(&text[from..]);
    result
}
#[test]
fn full_name_spelling() {
    assert_eq!(
        restore_names("Call Nihakapur, please.".into(), "Neha Kapoor"),
        "Call Neha Kapoor, please."
    );
    assert_eq!(
        restore_names("Call Nihakapur.".into(), "Neha Kapoor\nNiha Kapur"),
        "Call Nihakapur."
    );
    assert_eq!(
        restore_names("Call Nihakapur.".into(), ""),
        "Call Nihakapur."
    );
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
    restore_names(text, rules)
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
fn spellings(words: &str) -> Vec<&str> {
    let mut result = Vec::new();
    for line in words
        .lines()
        .map(str::trim)
        .take_while(|l| *l != "# Corrections only")
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let term = line
            .split_once("=>")
            .map_or(line, |(_, right)| right.trim());
        if !term.is_empty() && term.len() <= 256 && !result.contains(&term) {
            result.push(term);
        }
        if result.len() == 30 {
            break;
        }
    }
    result
}
fn worker(model: Model, ctx: usize) -> Result<WarmWorker, &'static str> {
    let dir = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("engine");
    let model = match model {
        Model::Auto | Model::Small if dir.join("small.bin").is_file() => "small.bin",
        Model::Tiny => "model.bin",
        _ if dir.join("base.bin").is_file() => "base.bin",
        _ => "model.bin",
    };
    let mut command = Command::new(dir.join("whisper-cli.exe"));
    // Provide optional spelling context for names and specialist terms.
    let words = vocabulary();
    let spellings = spellings(&words);
    if !spellings.is_empty() {
        let prompt = spellings.join(", ").chars().take(360).collect::<String>();
        command.arg("--prompt").arg(format!("{prompt}."));
    }
    if model == "base.bin" {
        command.arg("-sns");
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
            "3",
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
    Ok(WarmWorker(child, ctx))
}
fn recognize(bytes: Vec<u8>, tidy: bool, model: Model, warm: Option<WarmWorker>) -> Reply {
    // Whisper uses 50 context positions per second. Leave headroom for the speech boundaries.
    let required = bytes.len().saturating_sub(44).div_ceil(640) + 36;
    let ctx = if required <= SHORT {
        SHORT
    } else if required >= 1440 {
        0
    } else {
        required.next_multiple_of(64)
    };
    let mut process = match warm {
        Some(p) if ctx != 0 && p.1 >= ctx => p,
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
    if text.is_empty()
        || matches!(
            text.to_ascii_lowercase().as_str(),
            "[blank_audio]" | "(silence)" | "[silence]" | "[music]" | "(music)" | "[inaudible]"
        )
    {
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
    #[link(name = "user32")]
    extern "system" {
        fn GetWindowLongW(w: H, index: i32) -> i32;
    }
    let mut buf = [0u16; 64];
    let n = GetClassNameW(h, buf.as_mut_ptr(), 64);
    let class = String::from_utf16_lossy(&buf[..n as usize]).to_ascii_lowercase();
    if !matches!(
        class.as_str(),
        "edit" | "richedit20w" | "richedit50w" | "richeditd2dpt"
    ) {
        return None;
    }
    let style = GetWindowLongW(h, -16);
    // A read-only control can acknowledge EM_REPLACESEL without inserting.
    // A single-line edit may silently drop everything after the first CRLF.
    if style & (0x800 | 0x20) != 0 || (style & 4 == 0 && s.contains(['\r', '\n'])) {
        return Some(false);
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
        // A typed line break can submit a form. Use manual copy if a real
        // multiline paste is unavailable (e.g. a rich clipboard).
        if self.last.contains(['\r', '\n']) {
            return false;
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
    fn save_history(&mut self) {
        if !cfg!(test) && library::record(&self.last).is_err() {
            self.status = "History save failed";
        }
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
            // Save after insertion, once any back-to-back dictations have merged.
            self.save_history();
            self.feedback(w);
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
    session: Option<Session>,
    masked: bool,
    note: bool,
    last_note: Option<std::path::PathBuf>,
    note_key: &'static str,
    hover_row: usize,
    library_key: &'static str,
    drawn: Option<u8>,
    hover_blocked: bool,
    hover_until: Option<Instant>,
    outside_since: Option<Instant>,
    tidy: bool,
    manual: bool,
    show_preview: bool,
    spoken_commands: bool,
    caption: String,
    paused_at: Option<Instant>,
    notice: Option<Instant>,
}
impl App {
    fn elapsed(&self, m: &Mic) -> Duration {
        self.paused_at
            .unwrap_or_else(Instant::now)
            .saturating_duration_since(m.started)
    }
    unsafe fn feedback(&mut self, w: H) {
        let seconds = match self.status {
            "Ready to copy" | "Clipboard busy" | "History save failed" => 5,
            "Note saved" | "Check microphone" | "Mic disconnected" | "Settings error" => 3,
            "Copied" => 1,
            _ => return,
        };
        self.notice = Some(Instant::now() + Duration::from_secs(seconds));
        SetTimer(w, 6, seconds as u32 * 1000, 0);
    }
    unsafe fn dismiss_notice(&mut self, w: H) {
        self.notice = None;
        KillTimer(w, 6);
    }
    unsafe fn copy_last(&mut self, w: H) {
        if !self.last.is_empty() {
            self.status = if copy(w, &self.last) {
                "Copied"
            } else {
                "Clipboard busy"
            };
            self.feedback(w);
        }
    }
    unsafe fn pause_or_resume(&mut self, w: H) {
        if self.held {
            return;
        }
        let Some(m) = &mut self.mic else {
            return;
        };
        if let Some(since) = self.paused_at {
            if waveInStart(m.device) != 0 {
                // Keep everything captured so far even if the device disappeared.
                self.toggle(w);
                return;
            }
            m.started += since.elapsed();
            self.paused_at = None;
            self.status = if self.note { "Voice note" } else { "Listening" };
            SetTimer(w, 1, 40, 0);
        } else {
            if waveInStop(m.device) != 0 || !m.drain(false) {
                self.toggle(w);
                return;
            }
            self.paused_at = Some(Instant::now());
            m.levels.fill(0);
            self.status = "Paused";
            KillTimer(w, 1);
            if let Some(session) = &mut self.session {
                session.advance(m);
            }
        }
    }
    unsafe fn start_hold(&mut self, w: H) {
        if self.mic.is_some() || self.note || self.status == "Discarding" {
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
        self.dismiss_notice(w);
        self.caption.clear();
        self.paused_at = None;
        if let Some(mut mic) = self.mic.take() {
            UnregisterHotKey(w, 2);
            self.held = false;
            mic.drain(true);
            let pcm = std::mem::take(&mut mic.pcm);
            // Begin inference while Windows closes the recording device.
            if let Some(session) = self.session.take() {
                let result = session.finish(pcm);
                self.status = "Transcribing";
                let prior = self.previous.take();
                let (tx, rx) = mpsc::channel();
                self.job = Some(rx);
                thread::spawn(move || {
                    let first = prior.and_then(|p| p.recv().ok()).and_then(Result::ok);
                    let second = result.recv().unwrap_or(Err("Engine stopped"));
                    if tx.send(merge(first, second)).is_ok() {
                        PostMessageW(w, TEXT_READY, 0, 0);
                    }
                });
            }
        } else {
            self.dest = target();
            match Mic::open() {
                Ok(m) => {
                    self.masked = false;
                    self.session = Some(Session::start(
                        self.model,
                        self.tidy,
                        self.note,
                        self.show_preview,
                    ));
                    self.mic = Some(m);
                    self.status = if self.note { "Voice note" } else { "Listening" };
                    SetTimer(w, 1, 40, 0);
                    RegisterHotKey(w, 2, 0x4000, 27);
                }
                Err(_) => {
                    self.note = false;
                    self.status = "Check microphone";
                    self.feedback(w);
                }
            }
        }
        InvalidateRect(w, 0, 0);
    }
    unsafe fn cancel(&mut self, w: H) {
        self.caption.clear();
        self.paused_at = None;
        self.dismiss_notice(w);
        if self.job.is_some() {
            self.status = "Discarding";
            return;
        }
        self.held = false;
        self.note = false;
        if let Some(s) = self.session.take() {
            s.cancel();
        }
        self.mic = None;
        self.job = None;
        self.status = "Cancelled";
        KillTimer(w, 1);
        self.resume_previous(w);
        UnregisterHotKey(w, 2);
        InvalidateRect(w, 0, 0);
    }
    unsafe fn tick(&mut self, w: H) {
        if self.paused_at.is_some() {
            return;
        }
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
            if !self.masked && m.started.elapsed() >= Duration::from_millis(200) {
                self.masked = true;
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
            if !m.drain(false) {
                self.cancel(w);
                self.status = "Mic disconnected";
                self.feedback(w);
            } else if m.started.elapsed() >= Duration::from_secs(if self.note { 900 } else { 90 }) {
                self.toggle(w)
            } else if let Some(session) = &mut self.session {
                session.advance(m);
                if let Some(update) = session.preview.as_ref().and_then(session::Preview::take) {
                    self.caption = update;
                }
            }
        } else if let Some(rx) = &self.job {
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err("Engine stopped"),
            };
            self.job = None;
            KillTimer(w, 1);
            let was_note = std::mem::take(&mut self.note);
            if self.status == "Discarding" {
                self.status = "Cancelled";
                InvalidateRect(w, 0, 0);
                return;
            }
            match result {
                Ok(text) => {
                    self.last = if self.spoken_commands {
                        formatting::spoken(&text)
                    } else {
                        text
                    };
                    if was_note {
                        match session::save_note(&self.last) {
                            Ok(path) => {
                                self.last_note = Some(path);
                                self.status = "Note saved";
                                library::notify();
                            }
                            Err(_) => self.status = "Ready to copy",
                        }
                    } else if self.manual {
                        self.status = "Ready to copy";
                        self.save_history();
                    } else {
                        self.wait = 50;
                        self.finish(w);
                        return;
                    }
                    self.feedback(w);
                }
                Err(e) => self.status = e,
            }
        }
        InvalidateRect(w, 0, 0);
    }
    unsafe fn note_action(&mut self, w: H) {
        if self.job.is_some() || self.wait > 0 || (self.mic.is_some() && !self.note) {
            return;
        }
        self.note = true;
        self.toggle(w);
    }
    fn open_note(&mut self) {
        if let Some(path) = &self.last_note {
            if Command::new("notepad.exe").arg(path).spawn().is_err() {
                self.status = "Open failed";
            }
        }
    }
    fn preferences(&mut self, save: bool) {
        let Ok(dir) = session::data_dir() else { return };
        let path = dir.join("preferences.txt");
        if save {
            let model = match self.model {
                Model::Auto => "auto",
                Model::TinyAsr => "tinyasr",
                Model::Base => "base",
                Model::Tiny => "tiny",
                Model::Small => "small",
            };
            if std::fs::write(
                path,
                format!(
                    "{} {} {} {} {}",
                    model, self.tidy, self.manual, self.show_preview, self.spoken_commands
                ),
            )
            .is_err()
            {
                self.status = "Settings error";
            }
        } else if let Ok(value) = std::fs::read_to_string(path) {
            self.load_preferences(&value);
        }
    }
    fn load_preferences(&mut self, value: &str) {
        let mut items = value.split_whitespace();
        self.model = match items.next() {
            Some("base") => Model::Base,
            Some("tinyasr") => Model::TinyAsr,
            Some("tiny") => Model::Tiny,
            Some("small") => Model::Small,
            _ => Model::Auto,
        };
        self.tidy = items.next() != Some("false");
        self.manual = items.next() == Some("true");
        self.show_preview = items.next() == Some("true");
        self.spoken_commands = items.next() == Some("true");
    }
    unsafe fn menu(&mut self, w: H) {
        if self.wait > 0 {
            return;
        }
        self.dismiss_notice(w);
        let menu = CreatePopupMenu();
        let engines = CreatePopupMenu();
        let transcripts = CreatePopupMenu();
        let add = |menu, id, title: &str, flags| {
            AppendMenuW(menu, flags, id, wide(title).as_ptr());
        };
        let check = |on: bool| if on { 8 } else { 0 };
        let unavailable = self.last.is_empty() as u32;
        for (id, model, label) in [
            (14, Model::Auto, "Auto  ·  TinyASR + Whisper"),
            (18, Model::TinyAsr, "TinyASR  ·  Streaming"),
            (11, Model::Small, "Whisper Small  ·  Accuracy"),
            (8, Model::Base, "Whisper Base  ·  Balanced"),
            (9, Model::Tiny, "Whisper Tiny  ·  Lightweight"),
        ] {
            add(engines, id, label, check(model == self.model));
        }
        add(transcripts, 4, "Show last transcript", unavailable);
        add(transcripts, 5, "Clear in-memory transcript", unavailable);
        add(transcripts, 0, "", 0x800);
        add(
            transcripts,
            15,
            "Open last note",
            self.last_note.is_none() as u32,
        );
        add(transcripts, 12, "Open notes folder", 0);
        add(menu, 0, self.status, 1);
        add(menu, 0, "", 0x800);
        add(
            menu,
            16,
            &format!("Notes and history\t{}", self.library_key),
            0,
        );
        add(menu, 13, &format!("Start voice note\t{}", self.note_key), 0);
        add(menu, 1, "Copy last transcript", unavailable);
        add(menu, transcripts as usize, "Transcripts and files", 0x10);
        add(menu, 0, "", 0x800);
        add(menu, 19, "Live preview on dock", check(self.show_preview));
        add(
            menu,
            20,
            "Spoken punctuation and line breaks",
            check(self.spoken_commands),
        );
        add(menu, 3, "Auto-paste at cursor", check(!self.manual));
        add(menu, 2, "Remove um and uh", check(self.tidy));
        add(
            menu,
            17,
            "Save dictation history",
            check(library::enabled()),
        );
        add(menu, 0, "", 0x800);
        add(menu, engines as usize, "Speech engine", 0x10);
        add(menu, 10, "Names and corrections", 0);
        add(menu, 6, "How to use Finch", 0);
        add(menu, 0, "", 0x800);
        add(menu, 7, "Quit Finch", 0);
        let mut pt = [0; 2];
        GetCursorPos(&mut pt);
        let id = TrackPopupMenu(menu, 0x122, pt[0], pt[1], 0, w, 0);
        DestroyMenu(menu);
        match id {
            1 => self.copy_last(w),
            19 => self.show_preview = !self.show_preview,
            20 => self.spoken_commands = !self.spoken_commands,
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
            16 => library::open(w),
            17 => library::toggle(w),
            15 => self.open_note(),
            12 => {
                if session::notes_dir()
                    .and_then(|dir| Command::new("explorer.exe").arg(dir).spawn())
                    .is_err()
                {
                    self.status = "Open failed";
                }
            }
            13 => self.note_action(w),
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
            14 => self.model = Model::Auto,
            18 => self.model = Model::TinyAsr,
            11 => self.model = Model::Small,
            8 => self.model = Model::Base,
            9 => self.model = Model::Tiny,
            6 => {
                let help = concat!(
                    "Hold left Alt to speak. Release to paste at the cursor. Press Esc to discard. Maximum 90 seconds.\n\n",
                    "Right-click the tab to choose an engine. Auto streams dictation with TinyASR and uses Whisper for backup and voice notes. TinyASR only streams both.\n\n",
                    "Hover over the tab and click the note icon to record up to 15 minutes. Click stop to save a text note locally.\n\n",
                    "Use Pause and Resume during hands-free dictation or a note. Turn on Live preview on dock to see words while speaking. Only finished text is inserted.\n\n",
                    "With spoken punctuation on, say comma, full stop, question mark, exclamation mark, new line or new paragraph.\n\n",
                    "Click Ready to copy if the target changed or auto-paste is off. In Notes and history you can pin entries or edit a copy as a new note."

                );
                MessageBoxW(
                    w,
                    wide(help).as_ptr(),
                    wide("Finch  /  Offline dictation").as_ptr(),
                    0x40000,
                );
            }
            7 => {
                self.cancel(w);
                PostQuitMessage(0);
            }
            _ => {}
        }
        if matches!(id, 2 | 3 | 8 | 9 | 11 | 14 | 18 | 19 | 20) {
            self.preferences(true);
            if self.status == "Settings error" {
                self.feedback(w);
            }
        }
        InvalidateRect(w, 0, 0);
    }
}
fn merge(prior: Option<String>, current: Reply) -> Reply {
    match (prior, current) {
        (Some(a), Ok(b)) => Ok(format!("{a} {b}")),
        (Some(a), Err(_)) => Ok(a),
        (None, r) => r,
    }
}
const ALT_EVENT: u32 = 0x8001;
const TEXT_READY: u32 = 0x8002;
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
#[derive(Default)]
struct CursorPoint {
    x: i32,
    y: i32,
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
    fn WindowFromPoint(pt: CursorPoint) -> H;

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
thread_local! {static STATE:RefCell<App>=RefCell::new(App{tidy:true,status:"Finch",..Default::default()});}
unsafe fn pointer_over(w: H) -> bool {
    let mut pt = [0; 2];
    GetCursorPos(&mut pt) != 0 && WindowFromPoint(CursorPoint { x: pt[0], y: pt[1] }) == w
}
unsafe extern "system" fn proc(w: H, msg: u32, x: usize, y: H) -> H {
    match msg {
        0x84 => return 1,
        0x21 => return 3,
        0x10 => {
            PostQuitMessage(0);
            return 0;
        }
        0x14 => return 1,
        ALT_EVENT | TEXT_READY | 0x200 | 0x113 | 0x312 | 0x201 | 0x205 | 15 => {}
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
                if a.hover_blocked
                    || a.notice.is_some()
                    || a.mic.is_some()
                    || a.job.is_some()
                    || a.wait > 0
                {
                    return 0;
                }
                let row = dock::row((y >> 16) as i16 as i32);
                a.hover_until = Some(Instant::now() + Duration::from_secs(4));
                a.outside_since = None;
                if a.hover && row == a.hover_row {
                    return 0;
                }
                a.hover = true;
                a.hover_row = row;
            }
            0x113 if x == 6 => {
                if !a.notice.is_some_and(|until| Instant::now() >= until) {
                    return 0;
                }
                a.dismiss_notice(w);
            }
            0x113 if x == 5 => {
                if (a.hover || a.hover_blocked) && a.mic.is_none() {
                    let inside = pointer_over(w);
                    if a.check_hover(inside, Instant::now()) {
                        a.layout(w);
                    }
                }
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
            0x113 if x == 2 => a.restore(w),
            0x113 if x == 3 => {
                if a.wait > 0 {
                    a.finish(w)
                }
            }
            TEXT_READY if a.job.is_some() => a.tick(w),
            TEXT_READY => return 0,
            0x113 if x == 1 => a.tick(w),
            0x113 => return 0,
            0x312 if x == 2 => a.cancel(w),
            0x312 if x == 3 => a.note_action(w),
            0x312 if x == 4 => {
                if a.mic.is_none() && a.job.is_none() {
                    library::open(w);
                }
            }
            0x201 if a.notice.is_some() => {
                a.dismiss_notice(w);
                match a.status {
                    "Ready to copy" | "Clipboard busy" | "History save failed" => a.copy_last(w),
                    "Note saved" => a.open_note(),
                    _ => {}
                }
            }
            0x201 if a.mic.is_some() && !a.held && dock::pause_hit(y) => a.pause_or_resume(w),
            0x201 if a.hover => match dock::row((y >> 16) as i16 as i32) {
                1 => a.note_action(w),
                2 => library::open(w),
                _ => a.toggle(w),
            },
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
        // Clear pointer state when dictation starts or ends. Windows can synthesize
        // a mouse move after changing the region even with a stationary pointer.
        if msg != 0x200 && !(msg == 0x113 && x == 2) && a.mic.is_none() {
            a.dismiss_hover(pointer_over(w));
        } else if a.mic.is_some() {
            a.dismiss_hover(false);
        }
        a.layout(w);
        0
    })
}
#[link(name = "user32")]
extern "system" {

    fn FindWindowW(class: *const u16, title: H) -> H;
}
fn main() {
    unsafe {
        let args: Vec<_> = std::env::args_os().collect();
        if args.len() == 2 && args[1] == "--library" {
            library::run();
            return;
        }
        if args.len() == 3 && args[1] == "--test-wav" {
            let mut settings = App::default();
            settings.preferences(false);
            let r = session::test_wav(&args[2], settings.model);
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
            if !probe {
                library::run();
            }
            return;
        }
        let instance = GetModuleHandleW(0);
        let class = Class {
            style: 0,
            callback: proc,
            extra: 0,
            win_extra: 0,
            instance,
            icon: finch_icon(instance, 0),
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
            r.r - WIDTH - 3,
            if probe { -30000 } else { (r.b + r.t) / 2 - 34 },
            WIDTH,
            HEIGHT,
            0,
            0,
            instance,
            0,
        );
        if w == 0 {
            std::process::exit(1)
        }
        STATE.with(|state| state.borrow_mut().layout(w));
        let mut hook = 0;
        if !probe {
            RegisterHotKey(w, 1, 0x4003, 32);
            let library_key = if RegisterHotKey(w, 4, 0x4009, 72) != 0 {
                "Win+Alt+H"
            } else {
                "Click"
            };
            let note_key = if RegisterHotKey(w, 3, 0x4009, 77) != 0 {
                "Win+Alt+M"
            } else if RegisterHotKey(w, 3, 0x4009, 78) != 0 {
                "Win+Alt+N"
            } else {
                "Click"
            };
            STATE.with(|state| {
                let mut a = state.borrow_mut();
                a.note_key = note_key;
                a.library_key = library_key;
                a.preferences(false);
            });
            WINDOW.set(w);
            hook = SetWindowsHookExW(13, alt_hook, instance, 0);
            // The hook handles the normal path. Poll more often only as a fallback.
            SetTimer(w, 5, if hook == 0 { 32 } else { 120 }, 0);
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
        UnregisterHotKey(w, 4);
        UnregisterHotKey(w, 3);
        UnregisterHotKey(w, 1);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_preferences_keep_preview_private() {
        let mut app = App::default();
        app.load_preferences("small false true");
        assert!(!app.spoken_commands);
        assert!(app.manual && !app.tidy && app.model == Model::Small && !app.show_preview);
        app.load_preferences("tinyasr true false true true");
        assert!(app.spoken_commands);
        assert!(app.show_preview && !app.manual && app.tidy && app.model == Model::TinyAsr);
    }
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
        let phrase = "Please update the project today.";
        assert_eq!(clean(&format!("{phrase} {phrase}"), true), phrase);
        assert_eq!(clean("Yes. Yes.", true), "Yes. Yes.");
        assert_eq!(
            clean(&format!("{phrase} {phrase} {phrase} Please up"), true),
            phrase
        );
        let different = format!("{phrase} {phrase} Next week.");
        assert_eq!(clean(&different, true), different);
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
        assert_eq!(native_edit(edit, "first\r\nsecond"), Some(false));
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

#[cfg(test)]
#[test]
fn release_cancel_and_error_collapse_actual_region() {
    #[link(name = "user32")]
    extern "system" {
        fn GetWindowRgn(w: H, r: H) -> i32;
    }
    #[link(name = "gdi32")]
    extern "system" {
        fn GetRgnBox(r: H, rect: &mut Rect) -> i32;
    }
    unsafe {
        let w = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide("Finch UI test").as_ptr(),
            0x80000000,
            0,
            0,
            WIDTH,
            HEIGHT,
            0,
            0,
            GetModuleHandleW(0),
            0,
        );
        assert_ne!(w, 0);
        let width = || {
            let area = CreateRoundRectRgn(0, 0, 1, 1, 1, 1);
            let mut rect = Rect::default();
            GetWindowRgn(w, area);
            GetRgnBox(area, &mut rect);
            DeleteObject(area);
            rect.r - rect.l
        };
        for action in [2, 3] {
            STATE.with(|s| {
                let mut a = s.borrow_mut();
                a.mic = Some(Mic {
                    device: 0,
                    headers: Box::default(),
                    buffers: Box::new([[0; 800]; N]),
                    index: 0,
                    pcm: vec![],
                    levels: [0; 11],
                    started: Instant::now(),
                });
                a.held = true;
                a.hover = true;
                a.layout(w);
            });
            assert!(width() > 200);
            proc(w, ALT_EVENT, action, 0);
            assert!(width() > 0 && width() < 16);
        }
        let (tx, rx) = mpsc::channel();
        STATE.with(|s| s.borrow_mut().job = Some(rx));
        tx.send(Err("Engine failed")).unwrap();
        proc(w, 0x113, 1, 0);
        assert!(width() > 0 && width() < 16);
        STATE.with(|s| assert_eq!(s.borrow().status, "Engine failed"));
    }
}
