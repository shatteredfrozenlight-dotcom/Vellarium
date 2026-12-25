//! Vellarium's voice typing in the word processor (Home › Voice › Dictate).
//!
//! The flow: dictate (what you say is typed at the cursor), say "done" (what you dictated is
//! tidied: the grammar and spacing fixes the checker is sure of, `review.tidy`), then speak format
//! commands ("make that a heading", "title Spring plans", "font Garamond", "size 14"); "dictate"
//! goes back to typing and "stop" turns the microphone off. Speech recognition, splitting and
//! command words are `vellarium-voice`; this module turns what it hears into the same engine
//! commands the ribbon runs, so everything stays undoable.

use egui::{Align2, RichText, Vec2};
use serde_json::{Value, json};
use vellarium_voice::commands::{Align, Command, Mode, ModeWord, Target};
use vellarium_voice::{Event, Voice};
use wordcraft_doc::{Pos, StoryRef};

use crate::WordApp;

/// The window's voice state.
#[derive(Default)]
pub struct VoiceUi {
    voice: Option<Voice>,
    mode: Option<Mode>,
    ready: bool,
    level: f32,
    speaking: bool,
    /// The line under the mode: what's happening, or what went wrong.
    note: String,
    /// The last thing heard, as typed or as a command.
    heard: String,
    /// Where this stretch of dictation started, for "done".
    started_at: Option<Pos>,
    /// The text most recently typed by voice, for "that".
    last: Option<(Pos, Pos)>,
}

impl VoiceUi {
    /// Whether the microphone is on.
    pub fn active(&self) -> bool {
        self.voice.is_some()
    }
}

/// Dictate: turn voice typing on, or off when it is on.
pub(crate) fn toggle(app: &mut WordApp) -> Value {
    if app.voice.voice.is_some() {
        stop(app, tl!("Voice typing is off.").to_string());
        return json!({"listening": false});
    }
    let Some(dir) = vellarium_voice::model_dir() else {
        app.status(tl!("There is no home folder for the speech model."));
        return json!({"listening": false});
    };
    match Voice::start(&dir, "en") {
        Ok(voice) => {
            let at = app.session.sel.focus.clone();
            app.voice = VoiceUi {
                voice: Some(voice),
                mode: Some(Mode::Dictation),
                note: tl!("Loading the speech model…").to_string(),
                started_at: Some(at),
                ..VoiceUi::default()
            };
            crate::announce::say(app, tl!("Voice typing is starting.").to_string());
            json!({"listening": true})
        }
        Err(e) => {
            app.status_long(e.clone());
            crate::announce::say(app, e.clone());
            json!({"listening": false, "error": e})
        }
    }
}

fn stop(app: &mut WordApp, why: String) {
    if let Some(v) = app.voice.voice.take() {
        v.stop();
    }
    app.voice = VoiceUi::default();
    app.status(why.clone());
    crate::announce::say(app, why);
}

/// Once a frame: take in what the microphone session heard.
pub(crate) fn tick(app: &mut WordApp, ctx: &egui::Context) {
    let Some(voice) = app.voice.voice.as_ref() else { return };
    let events = voice.poll();
    for event in events {
        match event {
            Event::Ready => {
                app.voice.ready = true;
                app.voice.note = listening_note(app.voice.mode);
                let note = app.voice.note.clone();
                crate::announce::say(app, note);
            }
            Event::Level { level, speaking } => {
                app.voice.level = level;
                app.voice.speaking = speaking;
            }
            Event::Heard(text) => heard(app, &text),
            Event::Error(e) => {
                stop(app, e);
                return;
            }
        }
        if app.voice.voice.is_none() {
            return;
        }
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(100));
}

fn listening_note(mode: Option<Mode>) -> String {
    match mode {
        Some(Mode::Commands) => tl!("Listening for commands. Say \u{201c}dictate\u{201d} to type again.").to_string(),
        _ => tl!("Listening. Say \u{201c}done\u{201d} when you've finished.").to_string(),
    }
}

fn heard(app: &mut WordApp, text: &str) {
    app.voice.heard = text.to_string();
    if let Some(word) = vellarium_voice::commands::parse_mode_word(text) {
        match word {
            ModeWord::Stop => stop(app, tl!("Voice typing is off.").to_string()),
            ModeWord::Dictate => {
                app.voice.mode = Some(Mode::Dictation);
                app.voice.started_at = Some(app.session.sel.focus.clone());
                app.voice.note = listening_note(app.voice.mode);
                let note = app.voice.note.clone();
                crate::announce::say(app, note);
            }
            ModeWord::Done => done(app),
        }
        return;
    }
    match app.voice.mode {
        Some(Mode::Commands) => command(app, text),
        _ => dictate(app, text),
    }
}

/// Type what was said at the cursor, with the space a new sentence needs before it.
fn dictate(app: &mut WordApp, text: &str) {
    let at = app.session.sel.ordered().0;
    let before = app.session.doc.para_at(&at).and_then(|p| p.text.get(..at.off)).and_then(|t| t.chars().next_back());
    let spaced = match before {
        Some(c) if !c.is_whitespace() && !"([{\u{201c}\"'".contains(c) => format!(" {text}"),
        _ => text.to_string(),
    };
    if let Err(e) = app.run("text.insert", json!({"text": spaced})) {
        app.voice.note = e;
        return;
    }
    let end = app.session.sel.focus.clone();
    let start = Pos { off: at.off + (spaced.len() - text.len()), ..at };
    app.voice.last = Some((start, end));
}

/// "Done": tidy what was dictated since dictation started, then listen for commands.
fn done(app: &mut WordApp) {
    let end = app.session.sel.focus.clone();
    let mut note = String::new();
    if let Some(start) = app.voice.started_at.take()
        && start != end
        && start.story == end.story
        && select(app, &start, &end)
    {
        match app.run("review.tidy", json!({})) {
            Ok(out) => {
                let fixed = out["fixed"].as_u64().unwrap_or(0);
                let check = out["toCheck"].as_u64().unwrap_or(0);
                note = match (fixed, check) {
                    (0, 0) => tl!("Checked: no changes needed.").to_string(),
                    (f, 0) => format!("{} {f}.", tl!("Small fixes made:")),
                    (0, c) => format!("{} {c}.", tl!("Underlined words to check:")),
                    (f, c) => format!("{} {f}. {} {c}.", tl!("Small fixes made:"), tl!("Underlined words to check:")),
                };
                if let Some(focus) = out.get("focus").and_then(wordcraft_engine::cmd::parse_pos) {
                    let _ = app.run("select.range", json!({"anchor": pos(&focus), "focus": pos(&focus)}));
                }
            }
            Err(e) => note = e,
        }
    }
    app.voice.mode = Some(Mode::Commands);
    let listen = listening_note(app.voice.mode);
    app.voice.note = if note.is_empty() { listen } else { format!("{note} {listen}") };
    let say = app.voice.note.clone();
    crate::announce::say(app, say);
}

fn pos(p: &Pos) -> Value {
    wordcraft_engine::cmd::pos_json(p)
}

fn select(app: &mut WordApp, a: &Pos, b: &Pos) -> bool {
    app.run("select.range", json!({"anchor": pos(a), "focus": pos(b)})).is_ok()
}

/// Select what a command names. "That" is the selection if there is one, else the text just
/// dictated, else the paragraph the cursor is in.
fn select_target(app: &mut WordApp, target: &Target) -> bool {
    match target {
        Target::That => {
            if !app.session.sel.is_collapsed() {
                return true;
            }
            if let Some((a, b)) = app.voice.last.clone() {
                return select(app, &a, &b);
            }
            app.run("select.paragraph", json!({})).is_ok()
        }
        Target::Paragraph => app.run("select.paragraph", json!({})).is_ok(),
        Target::All => app.run("select.all", json!({})).is_ok(),
        Target::FirstLine => {
            let first = app.session.doc.para_paths(StoryRef::Body).into_iter().next();
            let Some(path) = first else { return false };
            let len = app.session.doc.para(StoryRef::Body, &path).map(|p| p.text.len()).unwrap_or(0);
            let a = Pos { story: StoryRef::Body, path: path.clone(), off: 0 };
            let b = Pos { story: StoryRef::Body, path, off: len };
            select(app, &a, &b)
        }
    }
}

/// Run a command on its target, then leave the cursor at the target's end for more dictation.
fn on_target(app: &mut WordApp, target: &Target, id: &str, params: Value) -> Result<(), String> {
    if !select_target(app, target) {
        return Err(tl!("There's nothing there to change.").to_string());
    }
    app.run(id, params)?;
    let end = app.session.sel.ordered().1;
    let _ = select(app, &end, &end);
    Ok(())
}

/// A paragraph of `style` holding `text`, on a line of its own, then a Normal paragraph to go on in.
fn styled_line(app: &mut WordApp, style: &str, text: &str) -> Result<(), String> {
    let at = app.session.sel.ordered().0;
    let para_empty = app.session.doc.para_at(&at).is_none_or(|p| p.text.trim().is_empty());
    if !para_empty {
        let _ = app.run("caret.end", json!({}));
        app.run("text.newParagraph", json!({}))?;
    }
    app.run("para.style", json!({"style": style}))?;
    let start = app.session.sel.focus.clone();
    app.run("text.insert", json!({"text": text}))?;
    let end = app.session.sel.focus.clone();
    app.run("text.newParagraph", json!({}))?;
    app.run("para.style", json!({"style": "Normal"}))?;
    app.voice.last = Some((start, end));
    Ok(())
}

fn command(app: &mut WordApp, said: &str) {
    let cmd = vellarium_voice::parse_command(said);
    let heading = |level: u8| format!("Heading {level}");
    let result: Result<String, String> = match &cmd {
        Command::Title { text: Some(t), .. } => styled_line(app, "Title", t).map(|()| tl!("Title added.").to_string()),
        Command::Title { text: None, target } => {
            on_target(app, target, "para.style", json!({"style": "Title"})).map(|()| tl!("Made it a title.").to_string())
        }
        Command::Heading { level, text: Some(t), .. } => styled_line(app, &heading(*level), t).map(|()| tl!("Heading added.").to_string()),
        Command::Heading { level, text: None, target } => {
            on_target(app, target, "para.style", json!({"style": heading(*level)})).map(|()| tl!("Made it a heading.").to_string())
        }
        Command::Normal { target } => {
            on_target(app, target, "para.style", json!({"style": "Normal"})).map(|()| tl!("Back to normal text.").to_string())
        }
        Command::Font { name, target } => on_target(app, target, "format.font", json!({"name": name})).map(|()| format!("{} {name}.", tl!("Font:"))),
        Command::Size { points, target } => {
            on_target(app, target, "format.size", json!({"size": points})).map(|()| format!("{} {points}.", tl!("Size:")))
        }
        Command::Bold { target } => on_target(app, target, "format.bold", json!({})).map(|()| tl!("Bold.").to_string()),
        Command::Italic { target } => on_target(app, target, "format.italic", json!({})).map(|()| tl!("Italic.").to_string()),
        Command::Underline { target } => on_target(app, target, "format.underline", json!({})).map(|()| tl!("Underlined.").to_string()),
        Command::Align { how, target } => {
            let id = match how {
                Align::Left => "para.alignLeft",
                Align::Center => "para.alignCenter",
                Align::Right => "para.alignRight",
                Align::Justify => "para.justify",
            };
            on_target(app, target, id, json!({})).map(|()| tl!("Aligned.").to_string())
        }
        Command::Bullets { target } => on_target(app, target, "para.bullets", json!({})).map(|()| tl!("Bullets.").to_string()),
        Command::Numbering { target } => on_target(app, target, "para.numbering", json!({})).map(|()| tl!("Numbered.").to_string()),
        Command::NewParagraph => app.run("text.newParagraph", json!({})).map(|_| tl!("New paragraph.").to_string()),
        Command::NewLine => app.run("text.lineBreak", json!({})).map(|_| tl!("New line.").to_string()),
        Command::Undo => app.run("edit.undo", json!({})).map(|_| tl!("Undone.").to_string()),
        Command::Redo => app.run("edit.redo", json!({})).map(|_| tl!("Redone.").to_string()),
        Command::DeleteThat => match app.voice.last.take() {
            Some((a, b)) if select(app, &a, &b) => app.run("text.delete", json!({})).map(|_| tl!("Deleted.").to_string()),
            _ => Err(tl!("There's nothing just dictated to delete.").to_string()),
        },
        Command::SelectAll => app.run("select.all", json!({})).map(|_| tl!("Everything is selected.").to_string()),
        Command::Save => app.run("file.save", json!({})).map(|_| tl!("Saved.").to_string()),
        Command::Unknown(s) => Err(format!(
            "{} \u{201c}{s}\u{201d}. {}",
            tl!("That isn't a command I know:"),
            tl!("Try \u{201c}make that a heading\u{201d}, or say \u{201c}dictate\u{201d} to type.")
        )),
    };
    let note = result.unwrap_or_else(|e| e);
    app.voice.note = note.clone();
    crate::announce::say(app, note);
}

/// The voice bar along the bottom of the page while the microphone is on.
pub(crate) fn show(app: &mut WordApp, ctx: &egui::Context) {
    if app.voice.voice.is_none() {
        return;
    }
    let mut stop_now = false;
    let mut to_mode = None;
    egui::Area::new(egui::Id::unique("vellarium-voice-bar"))
        .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -44.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(560.0);
                ui.horizontal(|ui| {
                    // The level: a dot that grows with the voice (and the mode in words beside it,
                    // so colour is never the only sign).
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
                    let accent = ui.visuals().selection.bg_fill;
                    let r = 4.0 + 5.0 * app.voice.level.clamp(0.0, 1.0);
                    let fill = if app.voice.ready { accent } else { ui.visuals().weak_text_color() };
                    ui.painter().circle_filled(rect.center(), r, fill);
                    if app.voice.speaking {
                        ui.painter().circle_stroke(rect.center(), 8.5, egui::Stroke::new(1.0, accent));
                    }
                    let mode = match app.voice.mode {
                        Some(Mode::Commands) => tl!("Commands"),
                        _ => tl!("Dictating"),
                    };
                    ui.label(RichText::new(mode).strong());
                    ui.add_space(6.0);
                    let other = match app.voice.mode {
                        Some(Mode::Commands) => (tl!("Dictate"), Mode::Dictation),
                        _ => (tl!("Done"), Mode::Commands),
                    };
                    if ui.button(other.0).clicked() {
                        to_mode = Some(other.1);
                    }
                    if ui.button(tl!("Stop")).clicked() {
                        stop_now = true;
                    }
                });
                ui.label(RichText::new(&app.voice.note).small());
                if !app.voice.heard.is_empty() {
                    ui.label(RichText::new(format!("\u{201c}{}\u{201d}", app.voice.heard)).small().color(ui.visuals().weak_text_color()));
                }
            });
        });
    if stop_now {
        stop(app, tl!("Voice typing is off.").to_string());
    } else if let Some(mode) = to_mode {
        match mode {
            Mode::Commands => done(app),
            Mode::Dictation => heard(app, "dictate"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wordcraft_engine::Session;

    /// A window with voice typing switched on, minus the microphone: what it hears is fed in.
    fn app() -> WordApp {
        let mut app = WordApp::new(Session::new(wordcraft_doc::Document::new()), Default::default());
        app.voice.mode = Some(Mode::Dictation);
        app.voice.started_at = Some(app.session.sel.focus.clone());
        app
    }

    fn paras(app: &WordApp) -> Vec<(String, Option<String>)> {
        app.session
            .doc
            .para_paths(StoryRef::Body)
            .iter()
            .filter_map(|p| app.session.doc.para(StoryRef::Body, p))
            .map(|p| (p.text.clone(), p.props.style.clone()))
            .collect()
    }

    #[test]
    fn dictation_types_then_done_tidies_then_commands_format() {
        let mut app = app();
        heard(&mut app, "We went to to the shop.");
        heard(&mut app, "It was  closed.");
        assert_eq!(paras(&app)[0].0, "We went to to the shop. It was  closed.", "dictation is typed, a space between sentences");

        heard(&mut app, "Done.");
        assert_eq!(app.voice.mode, Some(Mode::Commands));
        assert_eq!(paras(&app)[0].0, "We went to the shop. It was closed.", "done tidies what was dictated");

        heard(&mut app, "Title, spring plans.");
        let p = paras(&app);
        assert!(p.iter().any(|(t, s)| t == "Spring plans" && s.as_deref() == Some("Title")), "a title line: {p:?}");

        heard(&mut app, "Make the first line a heading.");
        let first = paras(&app)[0].1.clone().unwrap_or_default();
        assert!(first.to_lowercase().contains("heading"), "the first line is a heading: {first}");

        heard(&mut app, "Dictate.");
        assert_eq!(app.voice.mode, Some(Mode::Dictation));
        heard(&mut app, "More words.");
        assert!(paras(&app).iter().any(|(t, _)| t.contains("More words.")), "back to typing");
    }

    #[test]
    fn what_isnt_a_command_is_said_back_not_typed() {
        let mut app = app();
        app.voice.mode = Some(Mode::Commands);
        heard(&mut app, "What's the weather like?");
        assert!(paras(&app).iter().all(|(t, _)| t.is_empty()), "nothing typed");
        assert!(app.voice.note.contains("weather"), "the note says what wasn't understood");
    }
}
