use super::*;

pub const WIDTH: i32 = 300;
pub const HEIGHT: i32 = 116;
const BUTTON: i32 = 256;
const EDGE: i32 = 298;

const BG: u32 = 0x171515;
const HOVER: u32 = 0x333030;
const WHITE: u32 = 0xfafafa;
const GREEN: u32 = 0xb6f974;

#[link(name = "gdi32")]
extern "system" {
    fn CombineRgn(out: H, a: H, b: H, op: i32) -> i32;
    fn CreatePen(style: i32, width: i32, color: u32) -> H;
    fn MoveToEx(dc: H, x: i32, y: i32, previous: H) -> i32;
    fn LineTo(dc: H, x: i32, y: i32) -> i32;
    fn RoundRect(dc: H, l: i32, t: i32, r: i32, b: i32, rx: i32, ry: i32) -> i32;
}

// Window regions keep the area around the controls clickable in the underlying app.
type Shape = (i32, i32, i32, i32, i32);
const TAB: Shape = (287, 8, EDGE, 60, 11);
const MIC: Shape = (BUTTON, 2, EDGE, 66, 42);
const NOTE: Shape = (BUTTON, 71, EDGE, 113, 42);
const LIVE: Shape = (34, 2, EDGE, 66, 42);
const TALK_TIP: Shape = (80, 12, 246, 56, 44);
const NOTE_TIP: Shape = (5, 71, 246, 113, 42);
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
impl App {
    pub(super) fn dismiss_hover(&mut self, inside: bool) {
        self.hover = false;
        self.over_note = false;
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
            3
        } else if self.job.is_some() || self.wait > 0 || self.hover_blocked || !self.hover {
            0
        } else if self.over_note {
            2
        } else {
            1
        }
    }
    pub(super) unsafe fn layout(&mut self, w: H) {
        let state = self.dock_state();
        if self.drawn != Some(state) {
            let area = region(match state {
                0 => TAB,
                3 => LIVE,
                _ => MIC,
            });
            if state == 1 || state == 2 {
                for shape in [NOTE, if state == 2 { NOTE_TIP } else { TALK_TIP }] {
                    let part = region(shape);
                    CombineRgn(area, area, part, 2);
                    DeleteObject(part);
                }
            }
            if SetWindowRgn(w, area, 1) == 0 {
                DeleteObject(area);
            } else {
                self.drawn = Some(state);
            }
        }
        InvalidateRect(w, 0, 0);
    }
    pub(super) fn note_hit(&self, y: i32) -> bool {
        self.hover && self.dock_state() != 3 && y >= 68
    }
    unsafe fn draw(&self, dc: H) {
        fill(dc, 0, 0, WIDTH, HEIGHT, BG);
        let outline = 0x494744;
        match self.dock_state() {
            0 => pill(
                dc,
                TAB,
                0x100f0f,
                if self.job.is_some() || self.wait > 0 {
                    GREEN
                } else {
                    0x777572
                },
            ),
            1 | 2 => {
                pill(dc, MIC, if self.over_note { BG } else { HOVER }, outline);
                pill(dc, NOTE, if self.over_note { HOVER } else { BG }, outline);
                pill(dc, (273, 22, 282, 36, 9), WHITE, WHITE);
                line(
                    dc,
                    &[
                        (269, 32),
                        (269, 36),
                        (272, 39),
                        (277, 40),
                        (282, 39),
                        (285, 36),
                        (285, 32),
                    ],
                    WHITE,
                );
                line(dc, &[(277, 40), (277, 46)], WHITE);
                line(dc, &[(273, 46), (282, 46)], WHITE);
                pill(dc, (269, 83, 286, 102, 5), BG, GREEN);
                for y in [88, 92, 96] {
                    fill(dc, 273, y, if y == 96 { 278 } else { 282 }, y + 1, GREEN);
                }
                if self.over_note {
                    pill(dc, NOTE_TIP, BG, outline);
                    label(dc, "Start voice note", 21, 79, 145, 16, 500, WHITE);
                    label(dc, self.note_key, 148, 79, 240, 15, 650, GREEN);
                } else {
                    pill(dc, TALK_TIP, BG, outline);
                    label(dc, "Dictate", 99, 21, 166, 17, 500, WHITE);
                    label(dc, "Left Alt", 170, 21, 237, 16, 650, GREEN);
                }
            }
            _ => {
                pill(dc, LIVE, BG, outline);
                let Some(m) = &self.mic else { return };
                for i in 0..5 {
                    let n = (self.ticks / 3 + i * 2).rem_euclid(10);
                    let size = 3 + m.level * (5 + n) / 10;
                    let x = 51 + i * 6;
                    fill(dc, x, 34 - size, x + 3, 34 + size, 0x918aff);
                }
                let secs = m.started.elapsed().as_secs();
                let hint = format!(
                    "{:02}:{:02}   {}",
                    secs / 60,
                    secs % 60,
                    if self.held {
                        "Release Alt"
                    } else {
                        "Click to stop"
                    }
                );
                label(dc, self.status, 92, 8, 265, 17, 650, WHITE);
                label(dc, &hint, 92, 32, 264, 14, 400, 0xc4bdb9);
                pill(dc, (269, 26, 285, 42, 5), 0x918aff, 0x918aff);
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
