//! The library runs in a short-lived second instance. Only text files are
//! shared with the dock. No browser, service or resident database.
use super::*;
use dock::{fill, pill};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

const CLASS: &str = "FinchTextLibrary1";
const REFRESH: u32 = 0x8007;
const PAUSED: &str = "history-paused";
fn window() -> H {
    unsafe { FindWindowW(wide(CLASS).as_ptr(), 0) }
}
pub(super) fn notify() {
    let w = window();
    if w != 0 {
        unsafe {
            PostMessageW(w, REFRESH, 0, 0);
        }
    }
}
pub(super) fn enabled() -> bool {
    session::data_dir().is_ok_and(|dir| matches!(dir.join(PAUSED).try_exists(), Ok(false)))
}
fn change_setting() -> io::Result<()> {
    let f = session::data_dir()?.join(PAUSED);
    if f.try_exists()? {
        fs::remove_file(f)
    } else {
        fs::File::create_new(f).map(drop)
    }
}
pub(super) fn toggle(w: H) {
    if change_setting().is_err() {
        error(w, "Could not save the history setting.")
    } else {
        notify()
    }
}
fn store(root: &Path, text: &str) -> io::Result<Option<PathBuf>> {
    if text.trim().is_empty() || root.join(PAUSED).try_exists()? {
        return Ok(None);
    }
    let dir = root.join("History");
    fs::create_dir_all(&dir)?;
    session::save_text(dir, text).map(Some)
}
pub(super) fn record(text: &str) -> io::Result<()> {
    if store(&session::data_dir()?, text)?.is_some() {
        notify()
    }
    Ok(())
}
pub(super) fn open(w: H) {
    if activate() {
        return;
    }
    if std::env::current_exe()
        .and_then(|p| Command::new(p).arg("--library").spawn())
        .is_err()
    {
        error(w, "Could not open the library.")
    }
}
fn activate() -> bool {
    let h = window();
    if h == 0 {
        return false;
    }
    unsafe {
        if IsIconic(h) != 0 {
            ShowWindow(h, 9);
        }
        SetForegroundWindow(h);
        PostMessageW(h, REFRESH, 0, 0);
    }
    true
}
fn error(w: H, s: &str) {
    unsafe {
        MessageBoxW(w, wide(s).as_ptr(), wide("Finch").as_ptr(), 0x10);
    }
}

#[derive(Clone)]
struct Entry {
    path: PathBuf,
    note: bool,
    stamp: String,
    preview: String,
    truncated: bool,
}
fn date(path: &Path) -> String {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    if let Some(raw) = name.strip_prefix("Finch ") {
        if let Some(s) = raw.get(..16) {
            if s.is_ascii()
                && s.bytes().enumerate().all(|(i, b)| match i {
                    4 | 7 | 13 => b == b'-',
                    10 => b == b' ',
                    _ => b.is_ascii_digit(),
                })
            {
                let month = [
                    "", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct",
                    "Nov", "Dec",
                ];
                if let Some(m) = month.get(s[5..7].parse::<usize>().unwrap_or(13)) {
                    return format!(
                        "{} {}, {}   ·   {}:{}",
                        m,
                        &s[8..10],
                        &s[..4],
                        &s[11..13],
                        &s[14..16]
                    );
                }
            }
        }
    }
    name.into_owned()
}
// Keep just a short preview per row. Full text is read on demand.
fn scan(root: &Path) -> io::Result<Vec<Entry>> {
    let mut rows = vec![];
    for (folder, note) in [("Notes", true), ("History", false)] {
        let dir = root.join(folder);
        if !dir.try_exists()? {
            continue;
        }
        for item in fs::read_dir(dir)? {
            let item = item?;
            if !item.file_type()?.is_file() {
                continue;
            }
            let path = item.path();
            if !path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("txt"))
            {
                continue;
            }
            let mut buf = Vec::new();
            let preview = if fs::File::open(&path)
                .and_then(|f| f.take(384).read_to_end(&mut buf))
                .is_ok()
            {
                String::from_utf8_lossy(&buf)
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            } else {
                "Unavailable".into()
            };
            rows.push(Entry {
                stamp: date(&path),
                path,
                note,
                truncated: buf.len() == 384,
                preview,
            });
        }
    }
    rows.sort_unstable_by(|a, b| b.path.file_name().cmp(&a.path.file_name()));
    Ok(rows)
}
fn filtered(rows: &[Entry], tab: usize, q: &str) -> Vec<usize> {
    let term = q.trim().to_lowercase();
    rows.iter()
        .enumerate()
        .filter(|(_, e)| {
            (tab == 0 || tab == 1 + e.note as usize)
                && (term.is_empty()
                    || e.stamp.to_lowercase().contains(&term)
                    || e.preview.to_lowercase().contains(&term)
                    || e.truncated
                        && fs::read_to_string(&e.path)
                            .is_ok_and(|t| t.to_lowercase().contains(&term)))
        })
        .map(|(i, _)| i)
        .collect()
}

#[link(name = "user32")]
extern "system" {
    fn GetClientRect(w: H, r: &mut Rect) -> i32;
    fn SetWindowTextW(w: H, s: *const u16) -> i32;
    fn GetWindowTextW(w: H, s: *mut u16, n: i32) -> i32;
    fn IsIconic(w: H) -> i32;
    fn SetForegroundWindow(w: H) -> i32;
    fn MoveWindow(w: H, x: i32, y: i32, b: i32, h: i32, redraw: i32) -> i32;
    fn SetFocus(w: H) -> H;
    fn GetFocus() -> H;
    fn ShowScrollBar(w: H, bar: i32, show: i32) -> i32;
    fn EnableWindow(w: H, on: i32) -> i32;
    fn SendMessageW(w: H, m: u32, a: usize, b: H) -> H;
    fn TranslateMessage(msg: *const u64) -> i32;
    fn GetDpiForWindow(w: H) -> u32;
    fn GetKeyState(k: i32) -> i16;
}
#[link(name = "gdi32")]
extern "system" {
    fn SetBkColor(dc: H, c: u32) -> u32;
}
// Use dark title bars when Windows supports them.
unsafe fn dark_title(w: H) {
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryExW(path: *const u16, file: H, flags: u32) -> H;
        fn GetProcAddress(module: H, name: *const u8) -> H;
        fn FreeLibrary(module: H) -> i32;
    }
    let m = LoadLibraryExW(wide("dwmapi.dll").as_ptr(), 0, 0x800);
    if m != 0 {
        let ptr = GetProcAddress(m, b"DwmSetWindowAttribute\0".as_ptr());
        if ptr != 0 {
            let apply: unsafe extern "system" fn(H, u32, *const i32, u32) -> i32 =
                std::mem::transmute(ptr);
            apply(w, 20, &1, 4);
        }
        FreeLibrary(m);
    }
}
#[repr(C)]
struct Draw {
    kind: u32,
    id: u32,
    index: u32,
    action: u32,
    state: u32,
    hwnd: H,
    dc: H,
    r: Rect,
    data: usize,
}
const BG: u32 = 0x191714;
const PANEL: u32 = 0x25211E;
const FIELD: u32 = 0x302C28;
const LINE: u32 = 0x3E3833;
const WHITE: u32 = 0xF4F6F5;
const DIM: u32 = 0xBDB4A9;
const MINT: u32 = 0xB6F974;
const LILAC: u32 = 0xFFD0BC;
const SELECT: u32 = 0x393931;
const SEARCH: usize = 1;
const LIST: usize = 2;
const BODY: usize = 3;
const ALL: usize = 4;
const DICT: usize = 5;
const NOTES: usize = 6;
const COPY: usize = 7;
const DELETE: usize = 8;
const TOGGLE: usize = 9;
const RELOAD: usize = 10;
const LABELS: [&str; 11] = [
    "",
    "Search notes and dictations",
    "Saved entries",
    "Transcript",
    "All",
    "Dictations",
    "Voice notes",
    "Copy text",
    "Delete",
    "Save history",
    "Refresh",
];
#[derive(Default)]
struct Library {
    w: H,
    logo: H,
    controls: [H; 11],
    fonts: [H; 5],
    brushes: [H; 3],
    dpi: i32,
    rows: Vec<Entry>,
    shown: Vec<usize>,
    tab: usize,
    selected: Option<usize>,
    text: String,
    query: String,
    saving: bool,
    copied: bool,
    failure: bool,
}
thread_local! {static UI:RefCell<Library>=RefCell::new(Library::default());}
fn area(w: H) -> Rect {
    let mut r = Rect::default();
    unsafe {
        GetClientRect(w, &mut r);
    }
    r
}
fn set(h: H, t: &str) {
    unsafe {
        SetWindowTextW(h, wide(t).as_ptr());
    }
}
fn repaint(h: H) {
    if h != 0 {
        unsafe {
            InvalidateRect(h, 0, 0);
        }
    }
}
impl Library {
    fn px(&self, u: i32) -> i32 {
        (u * self.dpi + 48) / 96
    }
    fn dims(&self) -> (i32, i32, i32) {
        let a = area(self.w);
        let width = a.r * 96 / self.dpi;
        (
            width,
            a.b * 96 / self.dpi,
            (width * 40 / 100).clamp(330, 490),
        )
    }
    fn selected(&self) -> Option<&Entry> {
        self.selected.and_then(|i| self.rows.get(i))
    }
    unsafe fn init(&mut self, w: H) {
        self.w = w;
        let mut screen = Rect::default();
        SystemParametersInfoW(48, 0, &mut screen, 0);
        self.dpi = (GetDpiForWindow(w) as i32).clamp(96, 192).min(
            ((screen.r - screen.l) * 96 / 840)
                .min((screen.b - screen.t) * 96 / 580)
                .max(96),
        );
        self.logo = finch_icon(GetModuleHandleW(0), self.px(36));
        for (i, (size, weight)) in [(14, 400), (15, 600), (17, 400), (24, 650), (13, 600)]
            .into_iter()
            .enumerate()
        {
            self.fonts[i] = CreateFontW(
                -self.px(size),
                0,
                0,
                0,
                weight,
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
        }
        self.brushes = [
            CreateSolidBrush(FIELD),
            CreateSolidBrush(PANEL),
            CreateSolidBrush(BG),
        ];
        for id in [
            SEARCH, ALL, DICT, NOTES, LIST, BODY, COPY, DELETE, TOGGLE, RELOAD,
        ] {
            let (class, style) = match id {
                SEARCH => ("EDIT", 0x80),
                LIST => ("LISTBOX", 0x0020_2111), // vertical scroll, no-data, fixed owner draw
                BODY => ("EDIT", 0x0020_0844),    // read-only multiline
                _ => ("BUTTON", 11),
            };
            let h = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(if id <= BODY { "" } else { LABELS[id] }).as_ptr(),
                0x50010000 | style,
                0,
                0,
                1,
                1,
                w,
                id as H,
                GetModuleHandleW(0),
                0,
            );
            self.controls[id] = h;
            SendMessageW(
                h,
                0x30,
                self.fonts[if id == BODY { 2 } else { 0 }] as usize,
                0,
            );
        }
        SendMessageW(self.controls[SEARCH], 0xc5, 240, 0);
        SendMessageW(self.controls[LIST], 0x1a0, 0, self.px(82) as H);
        self.saving = enabled();
        self.layout();
        self.reload(false);
    }
    unsafe fn layout(&self) {
        let (width, height, split) = self.dims();
        let right = width - 24;
        let place = |id: usize, x, y, w: i32, h: i32| {
            MoveWindow(
                self.controls[id],
                self.px(x),
                self.px(y),
                self.px(w.max(1)),
                self.px(h.max(1)),
                1,
            );
        };
        place(SEARCH, 113, 88, split - 186, 24);
        place(ALL, 20, 131, 60, 34);
        place(DICT, 86, 131, 105, 34);
        place(NOTES, 197, 131, 115, 34);
        place(LIST, 16, 180, split - 16, height - 235);
        place(BODY, split + 48, 182, right - split - 72, height - 310);
        place(COPY, right - 134, height - 104, 110, 39);
        place(DELETE, split + 44, height - 104, 88, 39);
        place(TOGGLE, right - 173, 18, 173, 37);
        place(RELOAD, right - 92, height - 44, 92, 32);
        self.scrollbar();
        for &control in &self.controls[1..] {
            repaint(control);
        }
        repaint(self.w);
    }
    unsafe fn scrollbar(&self) {
        let body = self.controls[BODY];
        let lines = SendMessageW(body, 0xba, 0, 0) as i32;
        ShowScrollBar(body, 1, (lines * self.px(24) > area(body).b) as i32);
    }
    unsafe fn reload(&mut self, keep: bool) {
        let old = if keep {
            self.selected().map(|e| e.path.clone())
        } else {
            None
        };
        self.saving = enabled();
        let result = session::data_dir().and_then(|d| scan(&d));
        self.failure = result.is_err();
        self.rows = result.unwrap_or_default();
        self.filter(old);
        repaint(self.controls[TOGGLE]);
    }
    unsafe fn filter(&mut self, old: Option<PathBuf>) {
        self.shown = filtered(&self.rows, self.tab, &self.query);
        let list = self.controls[LIST];
        let pos = old
            .and_then(|path| self.shown.iter().position(|&i| self.rows[i].path == path))
            .unwrap_or(0);
        SendMessageW(list, 0x184, 0, 0);
        SendMessageW(list, 0x1a7, self.shown.len(), 0);
        if !self.shown.is_empty() {
            SendMessageW(list, 0x186, pos, 0);
            SendMessageW(list, 0x197, pos.saturating_sub(2), 0);
        }
        self.select(pos);
        repaint(list);
        for id in ALL..=NOTES {
            repaint(self.controls[id])
        }
    }
    unsafe fn select(&mut self, pos: usize) {
        self.selected = self.shown.get(pos).copied();
        self.copied = false;
        let body = self.controls[BODY];
        let data = self.selected().map(|e| fs::read_to_string(&e.path));
        let valid = matches!(data, Some(Ok(_)));
        self.text = data
            .transpose()
            .unwrap_or_else(|_| Some("Unable to read this entry. Try Refresh.".into()))
            .unwrap_or_default();
        set(body, &self.text.replace("\r\n", "\n").replace('\n', "\r\n"));
        for id in [BODY, COPY, DELETE] {
            ShowWindow(
                self.controls[id],
                if self.selected.is_some() { 5 } else { 0 },
            );
        }
        self.scrollbar();
        repaint(body);
        EnableWindow(self.controls[COPY], valid as i32);
        EnableWindow(self.controls[DELETE], valid as i32);
        repaint(self.controls[COPY]);
        repaint(self.w);
    }
}
impl Library {
    unsafe fn label(
        &self,
        dc: H,
        s: &str,
        x: i32,
        y: i32,
        r: i32,
        font: usize,
        color: u32,
        center: bool,
    ) {
        let old = SelectObject(dc, self.fonts[font]);
        SetBkMode(dc, 1);
        SetTextColor(dc, color);
        let mut rect = Rect {
            l: self.px(x),
            t: self.px(y - 17),
            r: self.px(r),
            b: self.px(y + 17),
        };
        DrawTextW(dc, wide(s).as_ptr(), -1, &mut rect, 0x8824 | center as u32);
        SelectObject(dc, old);
    }
    unsafe fn paint(&self) {
        let mut ps = [0u64; 16];
        let dc = BeginPaint(self.w, ps.as_mut_ptr());
        let (w, h, s) = self.dims();
        let p = |v| self.px(v);
        let card = |x, y, r, b, c, border| pill(dc, (p(x), p(y), p(r), p(b), p(15)), c, border);
        let text = |v: &str, x, y, r, f, c| self.label(dc, v, x, y, r, f, c, false);
        let area = area(self.w);
        fill(dc, 0, 0, area.r, area.b, BG);
        DrawIconEx(dc, p(20), p(17), self.logo, p(36), p(36), 0, 0, 3);
        text("Finch", 66, 34, 138, 3, WHITE);
        text("Library", 145, 36, 255, 2, DIM);
        card(20, 78, s, 121, FIELD, LINE);
        pill(dc, (p(34), p(92), p(46), p(104), p(12)), FIELD, DIM);
        for n in 0..5 {
            fill(dc, p(44 + n), p(102 + n), p(46 + n), p(104 + n), DIM);
        }
        text("Search", 55, 99, 109, 0, DIM);
        text("Ctrl + F", s - 62, 99, s - 4, 4, DIM);
        card(s + 20, 78, w - 24, h - 46, PANEL, LINE);
        if let Some(e) = self.selected() {
            let tint = if e.note { LILAC } else { MINT };
            text(
                if e.note { "Voice note" } else { "Dictation" },
                s + 46,
                113,
                w - 42,
                3,
                tint,
            );
            let count = self.text.split_whitespace().count();
            text(
                &format!(
                    "{}   ·   {} word{}",
                    e.stamp,
                    count,
                    if count == 1 { "" } else { "s" }
                ),
                s + 47,
                146,
                w - 40,
                0,
                DIM,
            );
            for y in [166, h - 122] {
                fill(dc, p(s + 45), p(y), p(w - 47), p(y) + 1, LINE)
            }
        } else {
            let (title, hint) = if self.failure {
                ("Library unavailable", "Check the local folder and refresh.")
            } else if !self.query.is_empty() {
                ("No matches", "Try another word or clear the search.")
            } else if self.tab == 2 {
                (
                    "No voice notes yet",
                    "Choose Start voice note from the dock.",
                )
            } else if !self.saving {
                ("History paused", "Turn on history to save dictations.")
            } else {
                ("Ready when you are", "Hold left Alt and speak to start.")
            };
            self.label(dc, title, s + 26, h / 2 - 8, w - 30, 3, WHITE, true);
            self.label(dc, hint, s + 26, h / 2 + 30, w - 30, 0, DIM, true);
        }
        text(
            &format!(
                "{} {}   ·   Stored on this PC",
                self.shown.len(),
                if self.shown.len() == 1 {
                    "entry"
                } else {
                    "entries"
                }
            ),
            24,
            h - 28,
            w - 140,
            0,
            DIM,
        );
        EndPaint(self.w, ps.as_ptr());
    }
    unsafe fn draw(&self, a: &Draw) {
        let dc = a.dc;
        let r = a.r;
        let id = a.id as usize;
        if id == LIST {
            let active = a.state & 1 != 0;
            fill(dc, r.l, r.t, r.r, r.b, BG);
            let Some(&idx) = self.shown.get(a.index as usize) else {
                return;
            };
            let e = &self.rows[idx];
            let y = r.t * 96 / self.dpi;
            let end = r.r * 96 / self.dpi - 14;
            if active {
                pill(
                    dc,
                    (r.l + self.px(2), r.t + 2, r.r - 2, r.b - 2, self.px(15)),
                    SELECT,
                    if a.state & 16 != 0 { MINT } else { LINE },
                );
            } else {
                fill(dc, self.px(16), r.b - 1, r.r - self.px(16), r.b, LINE);
            }
            self.label(
                dc,
                if e.note { "Voice note" } else { "Dictation" },
                16,
                y + 24,
                102,
                4,
                if e.note { LILAC } else { MINT },
                false,
            );
            self.label(dc, &e.stamp, 107, y + 24, end, 0, DIM, false);
            self.label(dc, &e.preview, 16, y + 52, end, 1, WHITE, false);
            return;
        }
        if !(ALL..=RELOAD).contains(&id) {
            return;
        }
        let active = id == self.tab + ALL;
        let (mut bg, fg) = match id {
            COPY => (MINT, BG),
            DELETE => (FIELD, 0xACA6FF),
            TOGGLE if self.saving => (SELECT, MINT),
            TOGGLE => (FIELD, DIM),
            RELOAD => (BG, DIM),
            _ if active => (MINT, BG),
            _ => (FIELD, WHITE),
        };
        if a.state & 1 != 0 {
            bg = if bg == MINT { LILAC } else { LINE };
        }
        fill(
            dc,
            0,
            0,
            r.r,
            r.b,
            if matches!(id, COPY | DELETE) {
                PANEL
            } else {
                BG
            },
        );
        pill(
            dc,
            (1, 1, r.r - 1, r.b - 1, self.px(16)),
            bg,
            if a.state & 16 != 0 { WHITE } else { bg },
        );
        let title = match id {
            COPY if self.copied => "Copied",
            TOGGLE if self.saving => "●   History on",
            TOGGLE => "○   History paused",
            _ => LABELS[id],
        };
        self.label(
            dc,
            title,
            1,
            r.b * 48 / self.dpi,
            r.r * 96 / self.dpi - 1,
            1,
            fg,
            true,
        );
    }
    unsafe fn command(&mut self, id: usize, event: usize) {
        match id {
            SEARCH if event == 0x300 => {
                SetTimer(self.w, 1, 180, 0);
            }
            LIST if event == 1 => {
                self.select(SendMessageW(self.controls[LIST], 0x188, 0, 0) as usize)
            }
            ALL..=NOTES if event == 0 => {
                self.tab = id - ALL;
                self.filter(None);
            }
            COPY if event == 0 => {
                if copy(self.w, &self.text) {
                    self.copied = true;
                    repaint(self.controls[COPY]);
                    SetTimer(self.w, 2, 1500, 0);
                } else {
                    error(self.w, "The clipboard is busy. Try again.")
                }
            }
            TOGGLE if event == 0 => {
                toggle(self.w);
            }
            DELETE if event == 0 => {
                if let Some(entry) = self.selected().cloned() {
                    let prompt = if entry.note {
                        "Permanently delete this voice note and its original text file?"
                    } else {
                        "Permanently delete this dictation from history?"
                    };
                    if MessageBoxW(
                        self.w,
                        wide(prompt).as_ptr(),
                        wide("Delete entry").as_ptr(),
                        0x134,
                    ) == 6
                    {
                        if !fs::read_to_string(&entry.path).is_ok_and(|text| text == self.text) {
                            error(
                                self.w,
                                "The file changed. Refresh and check it before deleting.",
                            )
                        } else if fs::remove_file(entry.path).is_err() {
                            error(self.w, "Could not delete this file.")
                        }
                        self.reload(false);
                    }
                }
            }
            RELOAD if event == 0 => self.reload(true),
            _ => {}
        }
    }
    unsafe fn search(&mut self) {
        let mut buf = [0u16; 241];
        let n = GetWindowTextW(self.controls[SEARCH], buf.as_mut_ptr(), 241);
        self.query = String::from_utf16_lossy(&buf[..n as usize]);
        self.filter(None);
    }
}
unsafe extern "system" fn library_proc(w: H, msg: u32, a: usize, b: H) -> H {
    if msg == 0x201 {
        UI.with(|cell| {
            if let Ok(ui) = cell.try_borrow() {
                let x = b as i16 as i32;
                let y = (b >> 16) as i16 as i32;
                if ui.w != 0
                    && x >= ui.px(20)
                    && x < ui.px(ui.dims().2)
                    && y >= ui.px(78)
                    && y <= ui.px(121)
                {
                    SetFocus(ui.controls[SEARCH]);
                }
            }
        });
    }
    if msg == 2 {
        PostQuitMessage(0);
        return 0;
    }
    if msg == 0x14 {
        return 1;
    }
    if msg == 0x24 {
        let p = b as *mut i32;
        let scale = UI
            .with(|cell| cell.try_borrow().ok().map(|u| u.dpi).unwrap_or(0))
            .max(96);
        *p.add(6) = 810 * scale / 96;
        *p.add(7) = 535 * scale / 96;
        return 0;
    }
    if msg == 0x2c && a == LIST {
        *((b as *mut u32).add(4)) = 82;
        return 1;
    }
    if matches!(msg, 15 | 0x2b | 0x133 | 0x134 | 0x138) {
        return UI.with(|cell| {
            let Ok(ui) = cell.try_borrow() else {
                return DefWindowProcW(w, msg, a, b);
            };
            if ui.w == 0 {
                return DefWindowProcW(w, msg, a, b);
            }
            match msg {
                15 => {
                    ui.paint();
                    0
                }
                0x2b => {
                    ui.draw(&*(b as *const Draw));
                    1
                }
                _ => {
                    let i = if b == ui.controls[SEARCH] {
                        0
                    } else if b == ui.controls[BODY] {
                        1
                    } else {
                        2
                    };
                    SetTextColor(a as H, WHITE);
                    SetBkColor(a as H, [FIELD, PANEL, BG][i]);
                    ui.brushes[i]
                }
            }
        });
    }
    if matches!(msg, 5 | 0x111 | 0x113 | REFRESH) {
        return UI.with(|cell| {
            let Ok(mut ui) = cell.try_borrow_mut() else {
                return 0;
            };
            if ui.w == 0 {
                return 0;
            }
            match msg {
                5 if a != 1 => ui.layout(),
                0x111 => ui.command(a & 65535, a >> 16),
                0x113 => {
                    KillTimer(w, a);
                    if a == 1 {
                        ui.search();
                    } else {
                        ui.copied = false;
                        repaint(ui.controls[COPY]);
                    }
                }
                REFRESH => {
                    let keep = ui.selected != ui.shown.first().copied();
                    ui.reload(keep);
                }
                _ => {}
            }
            0
        });
    }
    DefWindowProcW(w, msg, a, b)
}
unsafe fn create() -> H {
    let name = wide(CLASS);
    let instance = GetModuleHandleW(0);
    RegisterClassW(&Class {
        style: 3,
        callback: library_proc,
        extra: 0,
        win_extra: 0,
        instance,
        icon: finch_icon(instance, 0),
        cursor: LoadCursorW(0, 32512),
        background: 0,
        menu: 0,
        name: name.as_ptr(),
    });
    let mut r = Rect::default();
    SystemParametersInfoW(48, 0, &mut r, 0);
    let w = CreateWindowExW(
        0,
        name.as_ptr(),
        wide("Finch  ·  Notes and history").as_ptr(),
        0x02cf0000,
        0,
        0,
        870,
        610,
        0,
        0,
        instance,
        0,
    );
    if w == 0 {
        return 0;
    }
    dark_title(w);
    UI.with(|cell| {
        let mut u = cell.borrow_mut();
        u.init(w);
        let width = u.px(970).min(r.r - r.l - 12);
        let height = u.px(676).min(r.b - r.t - 12);
        MoveWindow(
            w,
            (r.r + r.l - width) / 2,
            (r.b + r.t - height) / 2,
            width,
            height,
            0,
        );
        u.layout();
    });
    w
}
pub(super) unsafe fn run() {
    SetProcessDPIAware();
    if activate() {
        return;
    }
    let w = create();
    if w == 0 {
        error(0, "Unable to open the Finch library.");
        return;
    }
    ShowWindow(w, 5);
    SetForegroundWindow(w);
    let controls = UI.with(|u| u.borrow().controls);
    SetFocus(controls[LIST]);
    let mut msg = [0u64; 8];
    while GetMessageW(msg.as_mut_ptr(), 0, 0, 0) > 0 {
        if msg[1] as u32 == 0x100 {
            let ctrl = GetKeyState(17) < 0;
            let focus = GetFocus();
            match msg[2] {
                27 => {
                    if focus == controls[SEARCH] && UI.with(|u| !u.borrow().query.is_empty()) {
                        set(focus, "");
                    } else {
                        break;
                    }
                    continue;
                }
                9 => {
                    let order = [
                        SEARCH, ALL, DICT, NOTES, LIST, BODY, COPY, DELETE, TOGGLE, RELOAD,
                    ];
                    let pos = order
                        .iter()
                        .position(|&id| controls[id] == focus)
                        .unwrap_or(0);
                    let step = if GetKeyState(16) < 0 {
                        order.len() - 1
                    } else {
                        1
                    };
                    for n in 1..=order.len() {
                        let id = order[(pos + n * step) % order.len()];
                        if (BODY == id || id == COPY || id == DELETE)
                            && UI.with(|u| u.borrow().selected.is_none())
                        {
                            continue;
                        }
                        SetFocus(controls[id]);
                        break;
                    }
                    continue;
                }
                70 if ctrl => {
                    SetFocus(controls[SEARCH]);
                    SendMessageW(controls[SEARCH], 0xb1, 0, -1);
                    continue;
                }
                65 if ctrl && (focus == controls[BODY] || focus == controls[SEARCH]) => {
                    SendMessageW(focus, 0xb1, 0, -1);
                    continue;
                }
                13 if focus == controls[SEARCH] => {
                    SetFocus(controls[LIST]);
                    continue;
                }
                13 if focus != controls[LIST] && focus != controls[BODY] => {
                    SendMessageW(focus, 0xf5, 0, 0);
                    continue;
                }
                116 => {
                    PostMessageW(w, REFRESH, 0, 0);
                    continue;
                }
                _ => {}
            }
        }
        TranslateMessage(msg.as_ptr());
        DispatchMessageW(msg.as_ptr());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_history_and_legacy_notes() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "finch-library-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir)?;
        let notes = dir.join("Notes");
        fs::create_dir(&notes)?;
        let old = notes.join("Finch 2020-11-14 16-55-01-021.txt");
        fs::write(
            &old,
            format!("{} café FINAL paragraph", "word ".repeat(150)),
        )?;
        assert!(store(&dir, "  ")?.is_none());
        let new = store(&dir, "A new message")?.unwrap();
        let rows = scan(&dir)?;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].path, new);
        assert_eq!(rows[1].stamp, "Nov 14, 2020   ·   16:55");
        assert!(rows[1].preview.len() <= 384);
        assert_eq!(filtered(&rows, 2, "CAFÉ final"), vec![1]);
        assert_eq!(filtered(&rows, 1, "message"), vec![0]);
        assert!(filtered(&rows, 2, "message").is_empty());
        assert_eq!(filtered(&rows, 0, "").len(), 2);
        fs::write(dir.join(PAUSED), "")?;
        assert!(store(&dir, "Private")?.is_none());
        assert_eq!(scan(&dir)?.len(), 2);
        fs::remove_file(&new)?;
        assert_eq!(scan(&dir)?.len(), 1);
        fs::remove_file(old)?;
        fs::remove_file(dir.join(PAUSED))?;
        fs::remove_dir(notes)?;
        fs::remove_dir(dir.join("History"))?;
        fs::remove_dir(dir)
    }
}
