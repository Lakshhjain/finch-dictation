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
    pin: PathBuf,
    pinned: bool,
    note: bool,
    stamp: String,
    preview: String,
    truncated: bool,
}
impl Entry {
    fn toggle_pin(&mut self) -> io::Result<()> {
        if self.pinned {
            fs::remove_file(&self.pin)?;
        } else {
            fs::create_dir_all(self.pin.parent().unwrap())?;
            fs::File::create_new(&self.pin)?;
        }
        self.pinned = !self.pinned;
        Ok(())
    }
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
            let pin = root
                .join("Pins")
                .join(folder)
                .join(item.file_name())
                .with_extension("pin");
            rows.push(Entry {
                pinned: pin.is_file(),
                pin,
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
    let query = q.to_lowercase();
    let terms: Vec<_> = query.split_whitespace().collect();
    rows.iter()
        .enumerate()
        .filter(|(_, e)| {
            if !(tab == 0 || tab == 1 + e.note as usize || (tab == 3 && e.pinned)) {
                return false;
            }
            if terms.is_empty() {
                return true;
            }
            let stamp = e.stamp.to_lowercase();
            let matches = |s: &str| {
                terms
                    .iter()
                    .all(|&term| stamp.contains(term) || s.contains(term))
            };
            matches(&e.preview.to_lowercase())
                || (e.truncated
                    && fs::read_to_string(&e.path).is_ok_and(|t| matches(&t.to_lowercase())))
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
    fn IsWindowEnabled(w: H) -> i32;
    fn IsWindowVisible(w: H) -> i32;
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
const BG: u32 = 0x100f0e;
const PANEL: u32 = 0x1b1917;
const FIELD: u32 = 0x272522;
const LINE: u32 = 0x373430;
const WHITE: u32 = 0xF4F6F5;
const DIM: u32 = 0xBDB4A9;
const MINT: u32 = 0xB6F974;
const LILAC: u32 = 0xFFD0BC;
const SELECT: u32 = 0x252f1c;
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
const PINNED: usize = 11;
const PIN: usize = 12;
const EDIT: usize = 13;
const NEW: usize = 14;
const TABS: [usize; 4] = [ALL, DICT, NOTES, PINNED];
const ORDER: [usize; 14] = [
    SEARCH, ALL, DICT, NOTES, PINNED, LIST, PIN, BODY, EDIT, COPY, DELETE, NEW, TOGGLE, RELOAD,
];
const LABELS: [&str; 15] = [
    "",
    "Search notes and dictations",
    "Saved entries",
    "Transcript",
    "All",
    "Dictations",
    "Notes",
    "Copy text",
    "Delete",
    "Save history",
    "Refresh",
    "Pinned",
    "Pin",
    "Edit copy",
    "+  New note",
];
#[derive(PartialEq, Default)]
enum Mode {
    #[default]
    Read,
    New,
    EditCopy,
}
#[derive(Default)]
struct Library {
    w: H,
    logo: H,
    controls: [H; LABELS.len()],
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
    mode: Mode,
    readable: bool,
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
fn windows_text(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\n', "\r\n")
}
unsafe fn read_control(h: H) -> Option<String> {
    let n = SendMessageW(h, 14, 0, 0);
    if !(0..=16_000_000).contains(&n) {
        return None;
    }
    let mut buf = vec![0; n as usize + 1];
    let got = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
    if got as H != n {
        return None;
    }
    String::from_utf16(&buf[..got as usize]).ok()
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
        for id in ORDER {
            let (class, style) = match id {
                SEARCH => ("EDIT", 0x80),
                LIST => ("LISTBOX", 0x0020_2111), // vertical scroll, no-data, fixed owner draw
                BODY => ("EDIT", 0x0020_0944),    // multiline, read-only until editing a copy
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
        SendMessageW(self.controls[BODY], 0xc5, 16_000_000, 0);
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
        let unit = (split - 35) / 12;
        place(ALL, 20, 131, unit * 2, 34);
        place(DICT, 25 + unit * 2, 131, unit * 4, 34);
        place(NOTES, 30 + unit * 6, 131, unit * 3, 34);
        place(PINNED, 35 + unit * 9, 131, split - 35 - unit * 9, 34);
        place(LIST, 16, 180, split - 16, height - 235);
        place(BODY, split + 48, 182, right - split - 72, height - 310);
        place(COPY, right - 134, height - 104, 110, 39);
        place(EDIT, right - 248, height - 104, 104, 39);
        place(DELETE, split + 44, height - 104, 88, 39);
        place(PIN, right - 116, 96, 92, 34);
        place(NEW, right - 127, 18, 127, 38);
        place(TOGGLE, right - 300, 18, 163, 38);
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
        if self.mode != Mode::Read {
            return;
        }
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
        for id in TABS {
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
        self.readable = valid;
        set(body, &windows_text(&self.text));
        for id in [BODY, COPY, DELETE, EDIT, PIN] {
            ShowWindow(
                self.controls[id],
                if self.selected.is_some() { 5 } else { 0 },
            );
        }
        self.scrollbar();
        repaint(body);
        for id in [COPY, DELETE, PIN, EDIT] {
            EnableWindow(self.controls[id], valid as i32);
            repaint(self.controls[id]);
        }
        set(
            self.controls[PIN],
            if self.selected().is_some_and(|e| e.pinned) {
                "Unpin"
            } else {
                "Pin"
            },
        );
        repaint(self.w);
    }
}
impl Library {
    unsafe fn start_draft(&mut self, mode: Mode) {
        if self.mode != Mode::Read || (mode == Mode::EditCopy && !self.readable) {
            return;
        }
        KillTimer(self.w, 1);
        KillTimer(self.w, 2);
        self.copied = false;
        let body = self.controls[BODY];
        if SendMessageW(body, 0xcf, 0, 0) == 0 {
            error(self.w, "Unable to open the note editor.");
            return;
        }
        self.mode = mode;
        if self.mode == Mode::New {
            set(body, "");
        }
        for id in [SEARCH, ALL, DICT, NOTES, PINNED, LIST, NEW, RELOAD] {
            EnableWindow(self.controls[id], 0);
        }
        for id in [PIN, DELETE] {
            ShowWindow(self.controls[id], 0);
        }
        for (id, label) in [(COPY, "Save note"), (EDIT, "Cancel")] {
            set(self.controls[id], label);
            EnableWindow(self.controls[id], 1);
            ShowWindow(self.controls[id], 5);
        }
        ShowWindow(body, 5);
        self.layout();
        SetFocus(body);
        SendMessageW(body, 0xb1, usize::MAX, -1);
        SendMessageW(body, 0xb7, 0, 0);
    }
    unsafe fn confirm_discard(&self) -> bool {
        if self.mode == Mode::Read {
            return true;
        }
        let original = if self.mode == Mode::EditCopy {
            windows_text(&self.text)
        } else {
            String::new()
        };
        read_control(self.controls[BODY]).as_ref() == Some(&original)
            || MessageBoxW(
                self.w,
                wide("Discard your unsaved changes?").as_ptr(),
                wide("Discard draft").as_ptr(),
                0x134,
            ) == 6
    }
    unsafe fn end_draft(&mut self, save: bool) {
        let mut select_path = self.selected().map(|e| e.path.clone());
        if save {
            let Some(draft) = read_control(self.controls[BODY]) else {
                error(
                    self.w,
                    "Could not read the full draft. Your edits are still here.",
                );
                return;
            };
            if draft.trim().is_empty() {
                error(self.w, "Write something before saving the note.");
                SetFocus(self.controls[BODY]);
                return;
            }
            let Ok(saved) = session::save_note(&draft) else {
                error(
                    self.w,
                    "Could not save this note. Your draft is still open.",
                );
                return;
            };
            self.tab = 2;
            self.query.clear();
            set(self.controls[SEARCH], "");
            select_path = Some(saved);
        } else if !self.confirm_discard() {
            return;
        }
        self.mode = Mode::Read;
        SendMessageW(self.controls[BODY], 0xcf, 1, 0);
        for id in [SEARCH, ALL, DICT, NOTES, PINNED, LIST, NEW, RELOAD] {
            EnableWindow(self.controls[id], 1);
        }
        for id in [COPY, EDIT] {
            set(self.controls[id], LABELS[id]);
        }
        let result = session::data_dir().and_then(|dir| scan(&dir));
        self.failure = result.is_err();
        self.rows = result.unwrap_or_default();
        self.saving = enabled();
        self.filter(select_path);
        self.layout();
        SetFocus(self.controls[LIST]);
    }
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
        fill(dc, p(142), p(25), p(143), p(46), LINE);
        text("Library", 158, 36, 255, 2, DIM);
        fill(dc, 0, p(67), area.r, p(67) + 1, LINE);
        card(20, 78, s, 121, FIELD, LINE);
        pill(dc, (p(34), p(92), p(46), p(104), p(12)), FIELD, DIM);
        for n in 0..5 {
            fill(dc, p(44 + n), p(102 + n), p(46 + n), p(104 + n), DIM);
        }
        text("Search", 55, 99, 109, 0, DIM);
        text("Ctrl + F", s - 62, 99, s - 4, 4, DIM);
        let draft = self.mode != Mode::Read;
        card(
            s + 20,
            78,
            w - 24,
            h - 46,
            PANEL,
            if draft { 0x61744c } else { LINE },
        );
        if draft || self.selected().is_some() {
            let (title, subtitle, tint) = if draft {
                if self.mode == Mode::New {
                    ("New note", "Ctrl + S to save on this PC".to_owned(), LILAC)
                } else {
                    (
                        "Edit a copy",
                        "Saves a new note. The original stays unchanged.".to_owned(),
                        LILAC,
                    )
                }
            } else {
                let e = self.selected().unwrap();
                let count = self.text.split_whitespace().count();
                (
                    if e.note { "Note" } else { "Dictation" },
                    format!(
                        "{}   ·   {} word{}",
                        e.stamp,
                        count,
                        if count == 1 { "" } else { "s" }
                    ),
                    if e.note { LILAC } else { MINT },
                )
            };
            text(title, s + 46, 113, w - 148, 3, tint);
            text(&subtitle, s + 47, 146, w - 40, 0, DIM);
            for y in [166, h - 122] {
                fill(dc, p(s + 45), p(y), p(w - 47), p(y) + 1, LINE)
            }
        } else {
            let (title, hint) = if self.failure {
                ("Library unavailable", "Check the local folder and refresh.")
            } else if !self.query.is_empty() {
                ("No matches", "Try another word or clear the search.")
            } else if self.tab == 3 {
                (
                    "Nothing pinned yet",
                    "Open an entry and choose Pin or press Ctrl + P.",
                )
            } else if self.tab == 2 {
                (
                    "No notes yet",
                    "Record a voice note or press Ctrl + N to write one.",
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
        let help = if draft {
            "Ctrl + S   Save note      Esc   Cancel"
        } else if self.selected.is_some() {
            "Ctrl + P   Pin      Ctrl + E   Edit copy"
        } else {
            "Ctrl + N   New note"
        };
        text(help, s + 28, h - 28, w - 124, 0, DIM);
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
                if e.note { "Note" } else { "Dictation" },
                16,
                y + 24,
                102,
                4,
                if e.note { LILAC } else { MINT },
                false,
            );
            self.label(
                dc,
                &e.stamp,
                102,
                y + 24,
                end - if e.pinned { 24 } else { 0 },
                0,
                DIM,
                false,
            );
            if e.pinned {
                self.label(dc, "★", end - 21, y + 24, end, 1, MINT, true);
            }
            self.label(dc, &e.preview, 16, y + 52, end, 1, WHITE, false);
            return;
        }
        if !(ALL..=NEW).contains(&id) {
            return;
        }
        let active = id == TABS[self.tab];
        let pinned = self.selected().is_some_and(|e| e.pinned);
        let (mut bg, fg) = match id {
            COPY | NEW => (MINT, BG),
            PIN if pinned => (SELECT, MINT),
            PIN => (FIELD, WHITE),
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
            if matches!(id, COPY | DELETE | PIN | EDIT) {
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
            COPY if self.mode != Mode::Read => "Save note",
            EDIT if self.mode != Mode::Read => "Cancel",
            PIN if pinned => "★  Unpin",
            PIN => "☆  Pin",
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
            if a.state & 4 != 0 {
                if bg == MINT {
                    0x675f4c
                } else {
                    0x79746d
                }
            } else {
                fg
            },
            true,
        );
    }
    unsafe fn command(&mut self, id: usize, event: usize) {
        if self.mode != Mode::Read {
            match (id, event) {
                (COPY, 0) => self.end_draft(true),
                (EDIT, 0) => self.end_draft(false),
                (BODY, 0x300) => self.scrollbar(),
                (TOGGLE, 0) => {
                    toggle(self.w);
                    self.saving = enabled();
                    repaint(self.controls[TOGGLE]);
                }
                _ => {}
            }
            return;
        }
        match id {
            NEW if event == 0 => self.start_draft(Mode::New),
            EDIT if event == 0 => self.start_draft(Mode::EditCopy),
            PIN if event == 0 && self.readable => {
                if let Some(i) = self.selected {
                    if self.rows[i].toggle_pin().is_err() {
                        error(self.w, "Could not change this pin. Refresh and try again.");
                    } else {
                        self.filter(Some(self.rows[i].path.clone()));
                    }
                }
            }
            SEARCH if event == 0x300 => {
                SetTimer(self.w, 1, 180, 0);
            }
            LIST if event == 1 => {
                self.select(SendMessageW(self.controls[LIST], 0x188, 0, 0) as usize)
            }
            ALL..=NOTES | PINNED if event == 0 => {
                self.tab = TABS.iter().position(|&x| x == id).unwrap();
                self.filter(None);
            }
            COPY if event == 0 && self.readable => {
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
            DELETE if event == 0 && self.readable => {
                if let Some(entry) = self.selected().cloned() {
                    let prompt = if entry.note {
                        "Permanently delete this note and its original text file?"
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
                        } else if entry.pinned {
                            let _ = fs::remove_file(entry.pin);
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
        if self.mode != Mode::Read {
            return;
        }
        let mut buf = [0u16; 241];
        let n = GetWindowTextW(self.controls[SEARCH], buf.as_mut_ptr(), 241);
        self.query = String::from_utf16_lossy(&buf[..n as usize]);
        self.filter(None);
    }
}
unsafe extern "system" fn library_proc(w: H, msg: u32, a: usize, b: H) -> H {
    if msg == 0x10 && !UI.with(|cell| cell.try_borrow().is_ok_and(|ui| ui.confirm_discard())) {
        return 0;
    }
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
            let drafting = UI.with(|u| u.borrow().mode != Mode::Read);
            let shortcut = match msg[2] {
                27 if drafting => Some(EDIT),
                83 if ctrl && drafting => Some(COPY),
                78 if ctrl && !drafting => Some(NEW),
                69 if ctrl && !drafting => Some(EDIT),
                80 if ctrl && !drafting => Some(PIN),
                13 if focus == controls[LIST] => Some(COPY),
                67 if ctrl && focus == controls[LIST] => Some(COPY),
                _ => None,
            };
            if let Some(id) = shortcut {
                if IsWindowEnabled(controls[id]) != 0 && IsWindowVisible(controls[id]) != 0 {
                    SendMessageW(controls[id], 0xf5, 0, 0);
                }
                continue;
            }
            match msg[2] {
                27 => {
                    if focus == controls[SEARCH] && SendMessageW(focus, 14, 0, 0) > 0 {
                        set(focus, "");
                    } else {
                        break;
                    }
                    continue;
                }
                9 => {
                    let order = ORDER;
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
                        if IsWindowVisible(controls[id]) == 0 || IsWindowEnabled(controls[id]) == 0
                        {
                            continue;
                        }
                        SetFocus(controls[id]);
                        break;
                    }
                    continue;
                }
                70 if ctrl && !drafting => {
                    SetFocus(controls[SEARCH]);
                    SendMessageW(controls[SEARCH], 0xb1, 0, -1);
                    continue;
                }
                65 if ctrl && (focus == controls[BODY] || focus == controls[SEARCH]) => {
                    SendMessageW(focus, 0xb1, 0, -1);
                    continue;
                }
                13 if focus == controls[SEARCH] => {
                    KillTimer(w, 1);
                    UI.with(|u| u.borrow_mut().search());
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
        let mut rows = scan(&dir)?;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].path, new);
        assert_eq!(rows[1].stamp, "Nov 14, 2020   ·   16:55");
        assert!(rows[1].preview.len() <= 384);
        assert_eq!(filtered(&rows, 2, "CAFÉ final"), vec![1]);
        assert_eq!(filtered(&rows, 1, "message"), vec![0]);
        assert!(filtered(&rows, 2, "message").is_empty());
        assert_eq!(filtered(&rows, 0, "").len(), 2);
        assert_eq!(filtered(&rows, 0, "paragraph NOV café"), vec![1]);
        assert!(filtered(&rows, 0, "new paragraph").is_empty());
        assert!(filtered(&rows, 3, "").is_empty());
        let before = fs::read(&old)?;
        rows[1].toggle_pin()?;
        assert_eq!(filtered(&scan(&dir)?, 3, "cafÉ"), vec![1]);
        assert_eq!(fs::metadata(&rows[1].pin)?.len(), 0);
        rows[1].toggle_pin()?;
        assert_eq!(fs::read(&old)?, before);
        assert!(filtered(&scan(&dir)?, 3, "").is_empty());
        fs::remove_dir(dir.join("Pins/Notes"))?;
        fs::remove_dir(dir.join("Pins"))?;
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
