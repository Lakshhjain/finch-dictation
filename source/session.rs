use super::*;
use std::path::PathBuf;
#[link(name = "kernel32")]
extern "system" {
    fn GetSystemTimes(idle: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
}
fn cpu_times() -> (u64, u64) {
    let (mut idle, mut kernel, mut user) = (0, 0, 0);
    unsafe {
        GetSystemTimes(&mut idle, &mut kernel, &mut user);
    }
    (idle, kernel + user)
}
fn choose(model: Model, start: (u64, u64), end: (u64, u64)) -> Model {
    if model != Model::Auto {
        return model;
    }
    let elapsed = end.1.saturating_sub(start.1);
    let idle = end.0.saturating_sub(start.0);
    if elapsed > 0 && idle * 4 < elapsed {
        Model::Base
    } else {
        Model::Small
    }
}
#[test]
fn load_selection() {
    assert!(choose(Model::Auto, (0, 0), (20, 100)) == Model::Base);
    assert!(choose(Model::Auto, (0, 0), (70, 100)) == Model::Small);
    assert!(choose(Model::Small, (0, 0), (2, 100)) == Model::Small);
}

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

// A single replaceable slot per recording. Slow repaints never build up a
// backlog of provisional text or block the microphone.
#[derive(Default, Clone)]
pub(super) struct Preview(Arc<Mutex<Option<String>>>);
impl Preview {
    pub fn publish(&self, text: &str) {
        let start = text.char_indices().rev().nth(119).map_or(0, |(i, _)| i);
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(text[start..].to_owned());
    }
    pub fn take(&self) -> Option<String> {
        self.0.try_lock().ok()?.take()
    }
}

const RATE: usize = 16000;
const FRAME: usize = RATE / 50;

fn energy(block: &[i16]) -> u32 {
    let sum = block.iter().map(|&v| i64::from(v).pow(2)).sum::<i64>();
    ((sum / block.len().max(1) as i64) as f64).sqrt() as u32
}

// Leave consonants and a short pause on either side of the speech.
pub(super) fn prepare(samples: &[i16]) -> Option<Vec<i16>> {
    let top = samples.chunks(FRAME).map(energy).max()?;
    let floor = (top / 60).max(28);
    let mut voiced = samples
        .chunks(FRAME)
        .enumerate()
        .filter(|(_, f)| energy(f) > floor);
    let first = voiced.next()?.0;
    let last = voiced.last()?.0;
    if last - first < 3 {
        return None;
    }
    let start = first.saturating_sub(9) * FRAME;
    let end = ((last + 12) * FRAME).min(samples.len());
    let mut pcm = samples[start..end].to_vec();
    let gain = (22000.0 / peak(&pcm).max(1) as f32).clamp(1.0, 6.0);
    for sample in &mut pcm {
        *sample = (*sample as f32 * gain) as i16;
    }
    pcm.resize((pcm.len() + RATE / 8).max(RATE * 11 / 10), 0);
    Some(pcm)
}

// Start a decode during a pause. Continuous speech stays together.
fn boundary(pcm: &[i16], fast: bool) -> Option<usize> {
    // In Auto dictation, decode complete phrases during the next breath.
    if fast && pcm.len() >= RATE * 3 {
        let tail = &pcm[pcm.len() - RATE * 3..];
        let loud = tail.chunks(FRAME).map(energy).max().unwrap_or(0);
        let quiet = (loud / 24).clamp(42, 300);
        if loud > quiet * 3
            && tail[tail.len() - FRAME * 12..]
                .chunks(FRAME)
                .all(|b| energy(b) < quiet)
        {
            return Some(pcm.len() - FRAME * 5);
        }
    }
    if pcm.len() < RATE * 4 {
        return None;
    }
    let tail = &pcm[pcm.len() - RATE * 4..];
    let loud = tail.chunks(FRAME).map(energy).max().unwrap_or(0);
    let quiet = (loud / 18).clamp(42, 400);
    if loud > quiet * 3
        && tail[tail.len() - FRAME * 22..]
            .chunks(FRAME)
            .all(|b| energy(b) < quiet)
    {
        return Some(pcm.len() - FRAME * 7);
    }
    if pcm.len() < if fast { RATE * 21 / 4 } else { RATE * 22 } {
        return None;
    }
    let offset = pcm.len() - if fast { RATE } else { RATE * 2 };
    let i = pcm[offset..]
        .chunks(FRAME * 4)
        .enumerate()
        .min_by_key(|(_, b)| energy(b))?
        .0;
    Some((offset + i * FRAME * 4 + FRAME * 2).min(pcm.len()))
}

pub(super) enum Part {
    Warm(usize),
    Audio(Vec<i16>),
    Finish,
}
pub(super) struct Session {
    pub preview: Option<Preview>,
    tx: mpsc::Sender<Part>,
    result: mpsc::Receiver<Reply>,
    cancelled: Arc<AtomicBool>,
    checked: usize,
    warming: usize,
    fast: bool,
    stream: bool,
}
impl Session {
    pub fn start(model: Model, tidy: bool, note: bool, preview: bool) -> Self {
        let fast = model == Model::Auto && !note;
        let stream = model == Model::TinyAsr || (fast && streaming::installed());
        Self::spawn(model, tidy, fast, stream, preview)
    }
    fn spawn(model: Model, tidy: bool, fast: bool, stream: bool, show: bool) -> Self {
        let hybrid = model == Model::Auto;
        let model = if fast { Model::Base } else { model };
        let (tx, rx) = mpsc::channel();
        let (answer, result) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        let preview = show.then(Preview::default);
        let output = preview.clone();
        thread::spawn(move || {
            if stream {
                let reply = streaming::run(rx, &stop, tidy, hybrid, output.as_ref());
                let _ = answer.send(reply);
                return;
            }
            let mut text = None;
            let start = cpu_times();
            let mut active = model;
            let mut warm = None;
            let mut failed = None;
            while let Ok(part) = rx.recv() {
                if stop.load(Ordering::Acquire) {
                    return;
                }
                match part {
                    Part::Warm(ctx) => {
                        active = choose(model, start, cpu_times());
                        drop(warm.take());
                        warm = worker(active, ctx).ok();
                    }
                    Part::Audio(raw) => {
                        let Some(pcm) = prepare(&raw) else { continue };
                        let now = Instant::now();
                        let decoded = recognize(wav(&pcm), tidy, active, warm.take());
                        if model == Model::Auto
                            && now.elapsed().as_secs_f32() > pcm.len() as f32 / RATE as f32
                        {
                            active = Model::Base;
                        }
                        match decoded {
                            Ok(line) => {
                                text = merge(text, Ok(line)).ok();
                                if let (Some(slot), Some(t)) = (&output, &text) {
                                    slot.publish(t);
                                }
                            }
                            Err("No speech heard") => {}
                            Err(e) => {
                                failed = Some(e);
                                break;
                            }
                        }
                    }
                    Part::Finish => break,
                }
            }
            let reply = match failed {
                Some(e) => Err(e),
                None => text.ok_or("No speech heard"),
            };
            let _ = answer.send(reply);
        });
        Self {
            preview,
            tx,
            result,
            cancelled,
            checked: 0,
            warming: 0,
            fast,
            stream,
        }
    }
    pub fn advance(&mut self, mic: &mut Mic) {
        self.feed(&mut mic.pcm)
    }
    fn feed(&mut self, buffer: &mut Vec<i16>) {
        if self.stream {
            if !buffer.is_empty() {
                let _ = self.tx.send(Part::Audio(std::mem::take(buffer)));
            }
            return;
        }
        // Preload the longer context before the short worker runs out of room.
        let ctx = if self.fast && buffer.len() >= RATE * 4 {
            320
        } else {
            SHORT
        };
        if self.warming != ctx && buffer.len() >= RATE / 6 {
            self.warming = ctx;
            let _ = self.tx.send(Part::Warm(ctx));
        }
        if buffer.len() < self.checked + RATE / 8 {
            return;
        }
        self.checked = buffer.len();
        if let Some(at) = boundary(buffer, self.fast) {
            let rest = buffer.split_off(at);
            let chunk = std::mem::replace(buffer, rest);
            let _ = self.tx.send(Part::Audio(chunk));
            self.checked = 0;
            self.warming = 0;
        }
    }
    pub fn finish(self, pcm: Vec<i16>) -> mpsc::Receiver<Reply> {
        let _ = self.tx.send(Part::Audio(pcm));
        let _ = self.tx.send(Part::Finish);
        self.result
    }
    pub fn cancel(self) {
        self.cancelled.store(true, Ordering::Release);
    }

    // Replay through the existing pause-aware decoder only when Auto needs recovery.
    pub(super) fn retry(audio: &[i16], tidy: bool) -> Reply {
        let mut session = Self::spawn(Model::Base, tidy, true, false, false);
        let mut pcm = Vec::new();
        for part in audio.chunks(800) {
            pcm.extend_from_slice(part);
            session.feed(&mut pcm);
        }
        session.finish(pcm).recv().unwrap_or(Err("Engine stopped"))
    }
}

pub(super) fn data_dir() -> std::io::Result<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(std::io::ErrorKind::NotFound)?)
        .join("Finch");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}
pub(super) fn notes_dir() -> std::io::Result<PathBuf> {
    let dir = data_dir()?.join("Notes");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}
#[repr(C)]
#[derive(Default)]
struct LocalTime {
    year: u16,
    month: u16,
    weekday: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    ms: u16,
}
#[link(name = "kernel32")]
extern "system" {
    fn GetLocalTime(t: &mut LocalTime);
}
pub(super) fn save_note(text: &str) -> std::io::Result<PathBuf> {
    save_text(notes_dir()?, text)
}
pub(super) fn save_text(dir: PathBuf, text: &str) -> std::io::Result<PathBuf> {
    let mut t = LocalTime::default();
    unsafe {
        GetLocalTime(&mut t);
    }
    let file = dir.join(format!(
        "Finch {:04}-{:02}-{:02} {:02}-{:02}-{:02}-{:03}.txt",
        t.year, t.month, t.day, t.hour, t.minute, t.second, t.ms
    ));
    let mut handle = std::fs::File::create_new(&file)?;
    handle.write_all(text.as_bytes())?;
    handle.sync_all()?;
    Ok(file)
}

#[test]
fn fast_dictation() {
    let mut samples = vec![900; RATE * 3];
    samples.extend(vec![0; FRAME * 12]);
    assert!(boundary(&samples, true).is_some());
    assert_eq!(boundary(&samples, false), None);
    let continuous = vec![800; RATE * 7];
    assert!(boundary(&continuous, true).is_some());
    assert_eq!(boundary(&continuous, false), None);
    assert!(Session::start(Model::Auto, true, false, false).fast);
    assert!(!Session::start(Model::Auto, true, true, false).fast);
    assert!(!Session::start(Model::Small, true, false, false).fast);
    assert!(!Session::start(Model::Auto, true, true, false).stream);
    assert!(!Session::start(Model::Tiny, true, false, false).stream);
    assert!(Session::start(Model::TinyAsr, true, true, true).stream);
}
#[test]
fn trim_and_split() {
    assert!(prepare(&vec![0; RATE]).is_none());
    let mut samples = vec![0; RATE * 2];
    samples.extend(vec![900; RATE * 3]);
    assert_eq!(boundary(&samples, false), None);
    samples.extend(vec![0; RATE]);
    assert!(boundary(&samples, false).unwrap() > RATE * 5);
    let trimmed = prepare(&samples).unwrap();
    assert!((RATE * 3..RATE * 4).contains(&trimmed.len()));
}

// Run the same PCM preparation and chunking as a live recording.
pub fn test_wav(path: &std::ffi::OsStr, model: Model) -> Reply {
    let data = std::fs::read(path).map_err(|_| "Unable to open WAV")?;
    if data.get(..4) != Some(b"RIFF") || data.get(8..12) != Some(b"WAVE") {
        return Err("Invalid WAV");
    }
    let mut offset = 12;
    let mut valid = false;
    while offset + 8 <= data.len() {
        let len = u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap()) as usize;
        let bytes = data
            .get(offset + 8..offset + 8 + len)
            .ok_or("Invalid WAV")?;
        match &data[offset..offset + 4] {
            b"fmt " => {
                valid = bytes.len() >= 16
                    && bytes[..8] == [1, 0, 1, 0, 128, 62, 0, 0]
                    && bytes[14..16] == [16, 0]
            }
            b"data" if valid => {
                let mut session = Session::start(model, true, false, false);
                let mut pcm = vec![];
                for part in bytes.chunks(1600) {
                    pcm.extend(
                        part.chunks_exact(2)
                            .map(|b| i16::from_le_bytes([b[0], b[1]])),
                    );
                    session.feed(&mut pcm);
                }
                return session.finish(pcm).recv().unwrap_or(Err("Engine failed"));
            }
            _ => {}
        }
        offset += 8 + len + len % 2;
    }
    Err("Expected 16kHz mono PCM")
}
