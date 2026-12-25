//! Vellarium's voice typing.
//!
//! Everything runs on this computer: the microphone is read through the desktop's own recorder
//! (`arecord`, `parec` or `pw-record`, whichever is installed), speech is split at the pauses
//! ([`splitter`]), each piece is turned into text by OpenAI's Whisper model running on the CPU
//! (craft-asr, on candle), and in command mode the text is read as an instruction
//! ([`commands`]). Nothing is sent anywhere; the model is a folder of files the installer
//! downloads once and checks against its SHA-256 fingerprints.
//!
//! The flow, as the word processor drives it:
//!
//! 1. Dictation: what you say is typed where the cursor is.
//! 2. "Done": the dictated text is tidied (small grammar and spacing fixes), and the app listens
//!    for commands.
//! 3. Commands: "make that a heading", "title Spring plans", "font Garamond", "size 14", …
//! 4. "Dictate" goes back to step 1; "stop" turns the microphone off.

pub mod commands;
pub mod session;
pub mod splitter;

pub use commands::{parse_command, parse_mode_word, Command, Mode, Target};
pub use session::{model_dir, model_installed, Event, Voice};
pub use splitter::{Splitter, Utterance};
