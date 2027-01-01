//! One English TinyASR session per recording. Only final words reach the paste path.
use super::*;
use session::{Part, Preview};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tinyasr::{Event, Models, Options};

const ASR: &str = "en-ru-uk.tzf";
const VAD: &str = "silero_vad.onnx";
const IDLE: Duration = Duration::from_secs(60);
// Explicit user spellings get a stronger bias than generic document context.
const SPELLING_SCORE: f32 = 1.8;
static CACHE: Mutex<Option<(Arc<Models>, Instant)>> = Mutex::new(None);

fn engine() -> std::path::PathBuf {
    let exe = std::env::current_exe().unwrap();
    // build.ps1 keeps the test runner one directory below the installation.
    if cfg!(test) && exe.parent().is_some_and(|p| p.ends_with("build")) {
        return exe.with_file_name("../engine");
    }
    exe.with_file_name("engine")
}

pub fn installed() -> bool {
    let dir = engine();
    dir.join(ASR).is_file() && dir.join(VAD).is_file()
}

// Load on the recording thread. Share weights across rapid consecutive holds,
// then release the idle model and its pool. Never cache audio or session state.
fn models() -> Result<Arc<Models>, &'static str> {
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((m, last)) = &mut *cache {
        *last = Instant::now();
        return Ok(m.clone());
    }
    let dir = engine();
    let mut m =
        Models::load_file(dir.join(ASR), dir.join(VAD)).map_err(|_| "Check TinyASR files")?;
    m.set_threads(thread::available_parallelism().map_or(2, |n| n.get().min(3)));
    let m = Arc::new(m);
    *cache = Some((m.clone(), Instant::now()));
    thread::spawn(|| {
        let mut delay = IDLE;
        loop {
            thread::sleep(delay);
            let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
            let Some((_, last)) = &*cache else { break };
            delay = IDLE.saturating_sub(last.elapsed());
            if delay.is_zero() {
                *cache = None;
                break;
            }
        }
    });
    Ok(m)
}

fn append(text: &mut String, words: impl IntoIterator<Item = tinyasr::Word>) {
    for word in words {
        if !word.join && !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
}

fn collect(text: &mut String, events: Vec<Event>, preview: Option<&Preview>) {
    for event in events {
        let words = match event {
            Event::Partial { open, tail } => {
                if let Some(slot) = preview {
                    // Only the dock sees tentative words. The next partial
                    // replaces them even if the engine retracts everything.
                    let at = text.char_indices().rev().nth(119).map_or(0, |(i, _)| i);
                    let mut draft = text[at..].to_owned();
                    append(&mut draft, open.into_iter().chain(tail));
                    slot.publish(&draft);
                }
                continue;
            }
            Event::Commit(words) => words,
            Event::Replace(words) => {
                text.clear();
                words
            }
            _ => continue,
        };
        append(text, words);
        if let Some(slot) = preview {
            slot.publish(text);
        }
    }
}

pub fn run(
    rx: mpsc::Receiver<Part>,
    stop: &AtomicBool,
    tidy: bool,
    hybrid: bool,
    preview: Option<&Preview>,
) -> Reply {
    let rules = vocabulary();
    let loaded = models();
    let mut decoder = loaded.as_ref().ok().and_then(|m| {
        tinyasr::Session::new(
            m,
            "en",
            Options {
                low_cpu: true,
                ..Default::default()
            },
        )
        .ok()
    });
    if let Some(s) = &mut decoder {
        s.set_context_phrases(&spellings(&rules), SPELLING_SCORE);
    } else if !hybrid {
        return Err("Check TinyASR files");
    }
    let mut text = String::new();
    let mut backup = Vec::new();
    let mut samples = Vec::new();
    loop {
        let part = rx.recv().map_err(|_| "Cancelled")?;
        if stop.load(Ordering::Acquire) {
            return Err("Cancelled");
        }
        match part {
            Part::Audio(pcm) => {
                if hybrid {
                    backup.extend_from_slice(&pcm);
                }
                if let Some(s) = &mut decoder {
                    samples.clear();
                    samples.extend(pcm.iter().map(|&x| x as f32 / 32768.0));
                    collect(&mut text, s.push(&samples), preview);
                }
            }
            Part::Finish => break,
            Part::Warm(_) => {}
        }
    }
    if let Some(s) = &mut decoder {
        collect(&mut text, s.finish(), None);
    }
    if hybrid && text.trim().is_empty() && session::prepare(&backup).is_some() {
        return Session::retry(&backup, tidy);
    }
    let text = clean(&text, tidy);
    if text.is_empty() {
        Err("No speech heard")
    } else {
        Ok(correct(text, &rules))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streaming_silence_and_cancellation() {
        if !installed() {
            return;
        }
        for model in [Model::TinyAsr, Model::Auto] {
            let mut recording = Session::start(model, true, false, false);
            assert!(recording.preview.is_none());
            let mut mic = Mic {
                device: 0,
                headers: Box::default(),
                buffers: Box::new([[0; 800]; N]),
                index: 0,
                pcm: vec![0; 16000],
                levels: [0; 11],
                started: Instant::now(),
            };
            recording.advance(&mut mic);
            assert!(mic.pcm.is_empty());
            let result = recording.finish(vec![0; 77]);
            assert_eq!(
                result.recv_timeout(Duration::from_secs(10)).unwrap(),
                Err("No speech heard")
            );
        }
        let (tx, rx) = mpsc::channel();
        tx.send(Part::Finish).unwrap();
        assert_eq!(
            run(rx, &AtomicBool::new(true), true, true, None),
            Err("Cancelled")
        );
    }
    fn word(s: &str, join: bool) -> tinyasr::Word {
        tinyasr::Word {
            text: s.into(),
            start: 0.,
            end: 0.,
            join,
        }
    }
    #[test]
    fn previews_replace_instead_of_accumulating() {
        let slot = Preview::default();
        let mut text = String::from("Hello");
        let partial = |s| Event::Partial {
            open: vec![word("from", false)],
            tail: vec![word(s, false), word("!", true)],
        };
        collect(
            &mut text,
            vec![partial("French"), partial("Finch")],
            Some(&slot),
        );
        assert_eq!(slot.take().as_deref(), Some("Hello from Finch!"));
        assert_eq!(slot.take(), None);
        assert_eq!(text, "Hello");
        collect(
            &mut text,
            vec![Event::Replace(vec![word("Final.", false)])],
            Some(&slot),
        );
        assert_eq!(text, "Final.");
        assert_eq!(slot.take().as_deref(), Some("Final."));
        slot.publish(&"🪶".repeat(500));
        assert_eq!(slot.take().unwrap(), "🪶".repeat(120));
    }
    #[test]
    fn commits_only_and_vocabulary() {
        let mut t = String::new();
        collect(
            &mut t,
            vec![
                Event::Partial {
                    open: vec![],
                    tail: vec![word("wrong", false)],
                },
                Event::Commit(vec![word("Hello", false)]),
            ],
            None,
        );
        collect(
            &mut t,
            vec![Event::Commit(vec![word("there", false), word("!", true)])],
            None,
        );
        assert_eq!(t, "Hello there!");
        collect(
            &mut t,
            vec![Event::Replace(vec![word("Updated", false)])],
            None,
        );
        assert_eq!(t, "Updated");
        assert_eq!(
            spellings("# ignore\nFinch\nfin sh => Finch\n# Corrections only\na => b"),
            vec!["Finch"]
        );
    }
}
