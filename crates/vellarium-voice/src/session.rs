//! A dictation session: the recorder process, the splitter and the Whisper worker.
//!
//! Two threads: one reads the recorder's raw audio and cuts it at the pauses, the other loads
//! the model once and turns each utterance into text. The app polls [`Voice::poll`] once a
//! frame. Dropping the [`Voice`] stops the recorder, so the microphone is only open while
//! dictation is on.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::splitter::{Splitter, Utterance, RATE};

/// The model Vellarium uses: Whisper base, multilingual, from craft-asr's pinned catalogue.
pub const MODEL_ID: &str = "whisper-base";

/// The model's files as the installer downloads them, one per line: name, size, SHA-256, URL.
/// A test checks this against craft-asr's catalogue, so the two can't drift apart.
pub const MODEL_FILES: &str = include_str!("../whisper-base.txt");

/// What the app hears from a session.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The model is loaded and the microphone is open.
    Ready,
    /// The microphone's loudness, 0.0..=1.0, and whether speech is being collected.
    Level { level: f32, speaking: bool },
    /// An utterance turned into text.
    Heard(String),
    /// Something went wrong; the session has ended.
    Error(String),
}

/// Where the model's folder is: `$XDG_DATA_HOME/vellarium/models/whisper-base`
/// (`~/.local/share/…`). `VELLARIUM_MODELS` names another models folder.
pub fn model_dir() -> Option<PathBuf> {
    let base = std::env::var_os("VELLARIUM_MODELS").map(PathBuf::from).or_else(|| {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .map(|d| d.join("vellarium/models"))
    })?;
    Some(base.join(MODEL_ID))
}

/// Whether the model's files are all there with the right sizes (the fingerprints are checked
/// when a session starts).
pub fn model_installed(dir: &Path) -> bool {
    model_files().all(|(name, size, _)| std::fs::metadata(dir.join(name)).is_ok_and(|m| m.is_file() && m.len() == size))
}

fn model_files() -> impl Iterator<Item = (&'static str, u64, &'static str)> {
    MODEL_FILES.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).filter_map(|l| {
        let mut f = l.split_whitespace();
        Some((f.next()?, f.next()?.parse().ok()?, f.next()?))
    })
}

/// Recorders tried in turn: raw 16-bit little-endian, 16 kHz, mono, on standard output.
const RECORDERS: &[&[&str]] = &[
    &["arecord", "-q", "-t", "raw", "-f", "S16_LE", "-r", "16000", "-c", "1"],
    &["parec", "--raw", "--format=s16le", "--rate=16000", "--channels=1"],
    &["pw-record", "--rate", "16000", "--channels", "1", "--format", "s16", "-"],
];

fn spawn_recorder() -> Result<Child, String> {
    let mut last = String::new();
    for argv in RECORDERS {
        match Command::new(argv[0]).args(&argv[1..]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
            Ok(child) => return Ok(child),
            Err(e) => last = format!("{}: {e}", argv[0]),
        }
    }
    Err(format!("No microphone recorder found (install alsa-utils or pulseaudio-utils). {last}"))
}

/// A running dictation session.
pub struct Voice {
    events: Receiver<Event>,
    stop: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

impl Voice {
    /// Load the model in `dir` and open the microphone. `language` is a Whisper language tag
    /// ("en"); the model works out the language itself when it is empty.
    pub fn start(dir: &Path, language: &str) -> Result<Voice, String> {
        if !model_installed(dir) {
            return Err("The speech model isn't installed. Run Vellarium's installer again and say yes to voice typing.".into());
        }
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let child = Arc::new(Mutex::new(None::<Child>));
        spawn_worker(dir.to_path_buf(), language.trim().to_string(), tx, Arc::clone(&stop), Arc::clone(&child));
        Ok(Voice { events: rx, stop, child })
    }

    /// The events since the last call.
    pub fn poll(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }

    /// Close the microphone; the last words still being spoken are turned into text first.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(mut c) = self.child.lock().unwrap_or_else(PoisonError::into_inner).take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The worker: load the model, then open the microphone (nothing is recorded while nothing could
/// be understood), then turn each utterance the reader cuts into text.
fn spawn_worker(dir: PathBuf, language: String, tx: Sender<Event>, stop: Arc<AtomicBool>, child: Arc<Mutex<Option<Child>>>) {
    std::thread::spawn(move || {
        let (utx, urx) = channel::<Utterance>();
        let mut engine = match load_engine(&dir) {
            Ok(e) => e,
            Err(e) => {
                let _ = tx.send(Event::Error(e));
                return;
            }
        };
        if stop.load(Ordering::Relaxed) {
            return;
        }
        match spawn_recorder() {
            Ok(mut c) => {
                let out = c.stdout.take();
                if stop.load(Ordering::Relaxed) {
                    // Stopped while the model loaded: close it again at once.
                    let _ = c.kill();
                    let _ = c.wait();
                    return;
                }
                *child.lock().unwrap_or_else(PoisonError::into_inner) = Some(c);
                if let Some(out) = out {
                    spawn_reader(out, utx, tx.clone(), Arc::clone(&stop));
                }
                let _ = tx.send(Event::Ready);
            }
            Err(e) => {
                let _ = tx.send(Event::Error(e));
                return;
            }
        }
        let lang = (!language.is_empty()).then_some(language.as_str());
        for u in urx {
            match transcribe(&mut engine, &u.samples, lang) {
                Ok(text) => {
                    if let Some(text) = clean(&text) {
                        let _ = tx.send(Event::Heard(text));
                    }
                }
                Err(e) => {
                    let _ = tx.send(Event::Error(e));
                    return;
                }
            }
        }
    });
}

fn spawn_reader(mut out: std::process::ChildStdout, utx: Sender<Utterance>, tx: Sender<Event>, stop: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let mut splitter = Splitter::new();
        let mut carry = None;
        let mut buf = vec![0u8; RATE / 10 * 2];
        let mut last_level = Instant::now();
        let mut got_audio = false;
        loop {
            let n = match out.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            got_audio = true;
            for u in splitter.push_pcm16(&buf[..n], &mut carry) {
                if utx.send(u).is_err() {
                    return;
                }
            }
            if last_level.elapsed() >= Duration::from_millis(80) {
                last_level = Instant::now();
                let _ = tx.send(Event::Level { level: splitter.level(), speaking: splitter.in_speech() });
            }
        }
        if let Some(u) = splitter.finish() {
            let _ = utx.send(u);
        }
        if !stop.load(Ordering::Relaxed) {
            let why = if got_audio { "The microphone stopped." } else { "Couldn't open the microphone. Check that one is plugged in and not muted." };
            let _ = tx.send(Event::Error(why.into()));
        }
    });
}

/// Whisper's common inventions on near-silence and its sound labels, which aren't dictation.
fn clean(text: &str) -> Option<String> {
    let t = text.trim();
    let bare = t.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    let label = (t.starts_with('[') && t.ends_with(']')) || (t.starts_with('(') && t.ends_with(')')) || (t.starts_with('*') && t.ends_with('*'));
    const INVENTED: &[&str] = &["thanks for watching", "thank you for watching", "subtitles by the amara org community", "you", "bye"];
    if t.is_empty() || bare.is_empty() || label || INVENTED.contains(&bare.as_str()) {
        return None;
    }
    Some(t.to_string())
}

#[cfg(feature = "whisper")]
type Engine = craft_asr::WhisperEngine;
#[cfg(not(feature = "whisper"))]
type Engine = ();

#[cfg(feature = "whisper")]
fn load_engine(dir: &Path) -> Result<Engine, String> {
    // The fingerprints, once per session: a damaged or swapped model file is refused.
    let info = craft_asr::transcribe::models::find(MODEL_ID).ok_or("unknown model")?;
    let parent = dir.parent().ok_or("no models folder")?;
    if !craft_asr::transcribe::models::installed(parent, info) {
        return Err("The speech model's files don't match their fingerprints. Run the installer again to download them.".into());
    }
    craft_asr::WhisperEngine::load(dir).map_err(|e| format!("Couldn't load the speech model: {e}"))
}

#[cfg(not(feature = "whisper"))]
fn load_engine(_dir: &Path) -> Result<Engine, String> {
    Err("This build of Vellarium has no speech recognition.".into())
}

#[cfg(feature = "whisper")]
fn transcribe(engine: &mut Engine, samples: &[f32], language: Option<&str>) -> Result<String, String> {
    engine.transcribe(samples, language).map_err(|e| format!("Speech recognition failed: {e}"))
}

#[cfg(not(feature = "whisper"))]
fn transcribe(_engine: &mut Engine, _samples: &[f32], _language: Option<&str>) -> Result<String, String> {
    Err("This build of Vellarium has no speech recognition.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_labels_and_silence_inventions_are_not_typed() {
        assert_eq!(clean(" [BLANK_AUDIO] "), None);
        assert_eq!(clean("(wind blowing)"), None);
        assert_eq!(clean("Thanks for watching!"), None);
        assert_eq!(clean(" The plan is ready. ").as_deref(), Some("The plan is ready."));
    }

    #[cfg(feature = "whisper")]
    #[test]
    fn the_installer_list_matches_the_pinned_model() {
        let info = craft_asr::transcribe::models::find(MODEL_ID).unwrap();
        let listed: Vec<_> = model_files().collect();
        assert_eq!(listed.len(), info.files.len());
        for f in info.files {
            assert!(listed.iter().any(|(n, s, h)| *n == f.name && *s == f.size && *h == f.sha256), "{} differs", f.name);
            assert!(MODEL_FILES.contains(f.url), "{} has its pinned URL", f.name);
        }
    }
}
