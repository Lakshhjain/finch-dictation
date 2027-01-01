use super::*;

pub const WIDTH: i32 = 376;
pub const HEIGHT: i32 = 158;
const EDGE: i32 = WIDTH - 2;

const BG: u32 = 0x151311;
const HOVER: u32 = 0x2b2925;
const WHITE: u32 = 0xf7f7f5;
const GREEN: u32 = 0xb6f974;
const DIM: u32 = 0xbdb6ad;
const LINE: u32 = 0x423e39;
const CORAL: u32 = 0x938aff;
const LILAC: u32 = 0xffc6be;
const TAB_IDLE: u32 = 0x89847d;

#[link(name = "gdi32")]
extern "system" {
    fn GetTextExtentPoint32W(dc: H, text: *const u16, count: i32, size: *mut i32) -> i32;
    fn CreatePen(style: i32, width: i32, color: u32) -> H;
    fn MoveToEx(dc: H, x: i32, y: i32, previous: H) -> i32;
    fn LineTo(dc: H, x: i32, y: i32) -> i32;
    fn RoundRect(dc: H, l: i32, t: i32, r: i32, b: i32, rx: i32, ry: i32) -> i32;
}

// Window regions keep the area around the controls clickable in the underlying app.
type Shape = (i32, i32, i32, i32, i32);
const TAB: Shape = (363, 8, EDGE, 60, 11);
const MENU: Shape = (102, 3, EDGE, 153, 34);
const LIVE: Shape = (2, 2, EDGE, 76, 36);
const CAPTION: Shape = (2, 2, EDGE, 114, 36);
const NOTICE: Shape = (87, 6, EDGE, 62, 34);

pub(super) fn row(y: i32) -> usize {
    ((y - 6) / 48).clamp(0, 2) as usize
}
pub(super) fn pause_hit(pos: H) -> bool {
    (260..312).contains(&(pos as i16)) && (12..66).contains(&((pos >> 16) as i16))
}
unsafe fn region((l, t, r, b, d): Shape) -> H {
    CreateRoundRectRgn(l, t, r + 1, b + 1, d, d)
}
pub(super) unsafe fn fill(dc: H, x: i32, y: i32, r: i32, b: i32, c: u32) {
    let brush = CreateSolidBrush(c);
    FillRect(dc, &Rect { l: x, t: y, r, b }, brush);
    DeleteObject(brush);
}
pub(super) unsafe fn pill(dc: H, (l, t, r, b, d): Shape, color: u32, border: u32) {
    let brush = CreateSolidBrush(color);
    let pen = CreatePen(0, 1, border);
    let old = SelectObject(dc, brush);
    let old_pen = SelectObject(dc, pen);
    RoundRect(dc, l, t, r, b, d, d);
    SelectObject(dc, old_pen);
    SelectObject(dc, old);
    DeleteObject(pen);
    DeleteObject(brush);
}
unsafe fn line(dc: H, points: &[(i32, i32)], color: u32) {
    let pen = CreatePen(0, 2, color);
    let old = SelectObject(dc, pen);
    MoveToEx(dc, points[0].0, points[0].1, 0);
    for &(x, y) in &points[1..] {
        LineTo(dc, x, y);
    }
    SelectObject(dc, old);
    DeleteObject(pen);
}
unsafe fn label(dc: H, s: &str, x: i32, y: i32, r: i32, sz: i32, bold: i32, c: u32) {
    let font = CreateFontW(
        -sz,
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
    SetTextColor(dc, c);
    SetBkMode(dc, 1);
    DrawTextW(
        dc,
        wide(s).as_ptr(),
        -1,
        &mut Rect {
            l: x,
            t: y,
            r,
            b: y + 25,
        },
        0x8824,
    );
    SelectObject(dc, old);
    DeleteObject(font);
}
// Measure with the selected Windows font so the most recent words always fit.
unsafe fn caption(dc: H, text: &str) {
    let font = CreateFontW(
        -16,
        0,
        0,
        0,
        450,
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
    let fits = |s: &str| {
        let chars = wide(s);
        let mut size = [0; 2];
        GetTextExtentPoint32W(
            dc,
            chars.as_ptr(),
            (chars.len() - 1) as i32,
            size.as_mut_ptr(),
        );
        size[0] <= 330
    };
    let mut text = text;
    let mut clipped = false;
    while !fits(text) && !text.is_empty() {
        text = text
            .split_once(' ')
            .map(|(_, t)| t)
            .unwrap_or_else(|| &text[text.chars().next().unwrap().len_utf8()..]);
        clipped = true;
    }
    SelectObject(dc, old);
    DeleteObject(font);
    if clipped {
        label(dc, "…", 16, 76, 36, 15, 400, DIM);
    }
    label(
        dc,
        text,
        if clipped { 35 } else { 22 },
        76,
        367,
        16,
        450,
        WHITE,
    );
}
impl App {
    pub(super) fn dismiss_hover(&mut self, inside: bool) {
        self.hover = false;
        self.hover_row = 0;
        self.hover_until = None;
        self.outside_since = None;
        self.hover_blocked = inside;
    }
    pub(super) fn check_hover(&mut self, inside: bool, now: Instant) -> bool {
        if !inside {
            self.hover_blocked = false;
        }
        if !self.hover {
            return false;
        }
        // Allow the pointer to cross the small gap between buttons.
        if inside {
            self.outside_since = None;
        } else {
            self.outside_since.get_or_insert(now);
        }
        let left = self
            .outside_since
            .is_some_and(|t| now.duration_since(t) >= Duration::from_millis(180));
        if left || self.hover_until.is_some_and(|until| now >= until) {
            self.dismiss_hover(inside);
            return true;
        }
        false
    }
    fn dock_state(&self) -> u8 {
        if self.mic.is_some() {
            if self.show_preview {
                4
            } else {
                3
            }
        } else if self.job.is_some() || self.wait > 0 {
            0
        } else if self.notice.is_some() {
            2
        } else if self.hover && !self.hover_blocked {
            1
        } else {
            0
        }
    }
    pub(super) unsafe fn layout(&mut self, w: H) {
        let state = self.dock_state();
        if self.drawn != Some(state) {
            let area = region(match state {
                1 => MENU,
                2 => NOTICE,
                3 => LIVE,
                4 => CAPTION,
                _ => TAB,
            });
            if SetWindowRgn(w, area, 1) == 0 {
                DeleteObject(area);
            } else {
                self.drawn = Some(state);
            }
        }
        InvalidateRect(w, 0, 0);
    }
    unsafe fn draw_menu(&self, dc: H) {
        pill(dc, MENU, BG, LINE);
        for (i, (title, key)) in [
            ("Dictate", "Left Alt"),
            ("Voice note", self.note_key),
            ("Library", self.library_key),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 30 + 48 * i as i32;
            let active = i == self.hover_row;
            if active {
                pill(dc, (109, y - 21, 367, y + 21, 22), HOVER, HOVER);
            }
            let tint = if active { GREEN } else { DIM };
            match i {
                0 => {
                    for (n, h) in [3, 7, 10, 5, 3].into_iter().enumerate() {
                        let x = 124 + n as i32 * 4;
                        fill(dc, x, y - h, x + 2, y + h, tint);
                    }
                }
                1 => {
                    pill(
                        dc,
                        (124, y - 9, 141, y + 10, 4),
                        if active { HOVER } else { BG },
                        tint,
                    );
                    for j in [-4, 0, 4] {
                        fill(
                            dc,
                            128,
                            y + j,
                            if j == 4 { 133 } else { 137 },
                            y + j + 1,
                            tint,
                        );
                    }
                }
                _ => {
                    for x in [125, 130, 135] {
                        fill(dc, x, y - 8, x + 2, y + 8, tint);
                    }
                    line(dc, &[(139, y - 7), (143, y + 8)], tint);
                }
            }
            label(dc, title, 155, y - 13, 261, 16, 600, WHITE);
            let start = if i == 0 { 286 } else { 265 };
            pill(dc, (start, y - 13, 355, y + 13, 12), BG, LINE);
            label(dc, key, start + 10, y - 13, 354, 13, 500, tint);
        }
    }
    unsafe fn draw_live(&self, dc: H, m: &Mic) {
        let paused = self.paused_at.is_some();
        let tint = if paused {
            DIM
        } else if self.note {
            LILAC
        } else {
            GREEN
        };
        pill(dc, if self.show_preview { CAPTION } else { LIVE }, BG, LINE);
        for (i, size) in m.levels.iter().enumerate() {
            let x = 22 + i as i32 * 5;
            let h = *size + 1;
            fill(dc, x, 39 - h, x + 3, 39 + h, tint);
        }
        let seconds = self.elapsed(m).as_secs();
        let limit: u64 = if self.note { 900 } else { 90 };
        label(dc, self.status, 92, 11, 192, 16, 650, tint);
        label(
            dc,
            &format!("{:02}:{:02}", seconds / 60, seconds % 60),
            195,
            11,
            255,
            15,
            600,
            if limit.saturating_sub(seconds) <= 10 {
                CORAL
            } else {
                WHITE
            },
        );
        let hint = if self.held {
            "Release Alt to finish"
        } else if paused {
            "Resume or finish"
        } else {
            "Esc to discard"
        };
        label(dc, hint, 92, 35, 259, 14, 400, DIM);
        if !self.held {
            pill(dc, (264, 18, 306, 60, 42), HOVER, LINE);
            if paused {
                for n in 0..11 {
                    let h = 7 - n * 6 / 10;
                    fill(dc, 281 + n, 39 - h, 282 + n, 39 + h, GREEN);
                }
            } else {
                for x in [280, 287] {
                    fill(dc, x, 32, x + 3, 46, WHITE);
                }
            }
        }
        pill(dc, (315, 18, 357, 60, 42), 0x262137, 0x41325a);
        pill(dc, (329, 32, 343, 46, 5), CORAL, CORAL);
        if self.show_preview {
            fill(dc, 22, 68, 355, 69, LINE);
            if paused {
                label(dc, "Microphone paused", 22, 76, 354, 15, 400, DIM);
            } else if self.caption.is_empty() {
                label(dc, "Waiting for speech…", 22, 76, 354, 15, 400, DIM);
            } else {
                caption(dc, &self.caption);
            }
        }
    }
    unsafe fn draw(&self, dc: H) {
        fill(dc, 0, 0, WIDTH, HEIGHT, BG);
        match self.dock_state() {
            0 => {
                let busy = self.job.is_some() || self.wait > 0;
                let mark = if busy {
                    GREEN
                } else {
                    match self.status {
                        "Finch" | "Cancelled" | "" => TAB_IDLE,
                        "Sent to app" | "Note saved" | "Copied" => GREEN,
                        _ => CORAL,
                    }
                };
                pill(dc, TAB, BG, if busy { GREEN } else { 0x706b66 });
                fill(
                    dc,
                    367,
                    if busy { 17 } else { 25 },
                    370,
                    if busy { 51 } else { 43 },
                    mark,
                );
            }
            1 => self.draw_menu(dc),
            2 => {
                pill(dc, NOTICE, BG, LINE);
                let action = match self.status {
                    "Ready to copy" | "Clipboard busy" | "History save failed" => "Copy text",
                    "Note saved" => "Open",
                    _ => "",
                };
                let ok = matches!(self.status, "Note saved" | "Copied");
                pill(
                    dc,
                    (105, 30, 113, 38, 8),
                    if ok { GREEN } else { CORAL },
                    BG,
                );
                label(
                    dc,
                    self.status,
                    123,
                    21,
                    if action.is_empty() { 361 } else { 271 },
                    15,
                    600,
                    WHITE,
                );
                if !action.is_empty() {
                    pill(dc, (276, 18, 361, 50, 20), HOVER, LINE);
                    label(
                        dc,
                        action,
                        if action == "Open" { 300 } else { 287 },
                        21,
                        359,
                        14,
                        600,
                        GREEN,
                    );
                }
            }
            _ => {
                if let Some(m) = &self.mic {
                    self.draw_live(dc, m);
                }
            }
        }
    }
}
pub(super) unsafe fn paint(w: H, a: &App) {
    let mut ps = [0u64; 16];
    let screen = BeginPaint(w, ps.as_mut_ptr());
    let dc = CreateCompatibleDC(screen);
    let bitmap = CreateCompatibleBitmap(screen, WIDTH, HEIGHT);
    let old = SelectObject(dc, bitmap);
    a.draw(dc);
    BitBlt(screen, 0, 0, WIDTH, HEIGHT, dc, 0, 0, 0xcc0020);
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    EndPaint(w, ps.as_ptr());
}

#[test]
fn click_targets_and_pause_clock() {
    assert_eq!([30, 78, 126].map(row), [0, 1, 2]);
    assert!(pause_hit((39 << 16) | 285));
    assert!(!pause_hit((39 << 16) | 336));
    assert!(!pause_hit((88 << 16) | 285));
    let now = Instant::now();
    let mut app = App {
        show_preview: true,
        paused_at: Some(now - Duration::from_secs(70)),
        mic: Some(Mic {
            device: 0,
            headers: Box::default(),
            buffers: Box::new([[0; 800]; N]),
            index: 0,
            pcm: vec![],
            levels: [0; 11],
            started: now - Duration::from_secs(75),
        }),
        ..Default::default()
    };
    assert_eq!(app.dock_state(), 4);
    assert_eq!(
        app.elapsed(app.mic.as_ref().unwrap()),
        Duration::from_secs(5)
    );
    app.show_preview = false;
    assert_eq!(app.dock_state(), 3);
    app.mic = None;
    app.notice = Some(now);
    assert_eq!(app.dock_state(), 2);
}
#[test]
fn hover_timeout_and_reentry() {
    let now = Instant::now();
    let mut a = App {
        hover: true,
        hover_until: Some(now + Duration::from_secs(2)),
        ..Default::default()
    };
    assert!(!a.check_hover(false, now));
    assert!(!a.check_hover(true, now + Duration::from_millis(100)));
    assert!(!a.check_hover(false, now + Duration::from_millis(150)));
    assert!(a.check_hover(false, now + Duration::from_millis(350)));
    assert_eq!(a.dock_state(), 0);
    a.hover = true;
    a.hover_until = Some(now);
    assert!(a.check_hover(true, now));
    assert!(a.hover_blocked);
    a.check_hover(false, now);
    assert!(!a.hover_blocked);
}
#[test]
fn idle_during_and_after_processing() {
    let (tx, rx) = mpsc::channel();
    let mut a = App {
        job: Some(rx),
        hover: true,
        ..Default::default()
    };
    assert_eq!(a.dock_state(), 0);
    drop(tx);
    a.job = None;
    a.dismiss_hover(true);
    for status in [
        "Sent to app",
        "Cancelled",
        "Engine failed",
        "Check microphone",
        "No speech heard",
        "Note saved",
    ] {
        a.status = status;
        assert_eq!(a.dock_state(), 0);
    }
}
