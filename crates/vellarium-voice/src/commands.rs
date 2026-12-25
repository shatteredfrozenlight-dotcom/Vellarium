//! Reading what was said as a mode change or a format command.
//!
//! Plain English, a small fixed vocabulary, no AI: Whisper's text is lower-cased, its
//! punctuation dropped, a few polite openings ("please", "can you", "okay") removed, and then
//! matched against the phrases below. Anything that doesn't match is reported as
//! [`Command::Unknown`] so the app can say it didn't understand, rather than guess.

/// What the microphone is listening for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Speech is typed.
    Dictation,
    /// Speech is read as format commands.
    Commands,
}

/// A mode word, said on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeWord {
    /// "Done": tidy what was dictated, then listen for commands.
    Done,
    /// "Dictate": back to typing.
    Dictate,
    /// "Stop": microphone off.
    Stop,
}

/// What a command applies to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// "that", "it", or nothing said: the text just dictated (or the selection, if there is one).
    That,
    /// "the first line" / "the top line": the first paragraph of the document.
    FirstLine,
    /// "this paragraph" / "this line": the paragraph the cursor is in.
    Paragraph,
    /// "everything" / "all of it" / "the whole document".
    All,
}

/// A format command.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// "title Spring plans" (types it as a Title paragraph) or "make that a title".
    Title {
        text: Option<String>,
        target: Target,
    },
    /// "heading Introduction", "heading two Costs", "make the first line a heading".
    Heading {
        level: u8,
        text: Option<String>,
        target: Target,
    },
    /// "normal text" / "make that normal": back to the Normal style.
    Normal {
        target: Target,
    },
    Font {
        name: String,
        target: Target,
    },
    Size {
        points: f32,
        target: Target,
    },
    Bold {
        target: Target,
    },
    Italic {
        target: Target,
    },
    Underline {
        target: Target,
    },
    Align {
        how: Align,
        target: Target,
    },
    Bullets {
        target: Target,
    },
    Numbering {
        target: Target,
    },
    NewParagraph,
    NewLine,
    Undo,
    Redo,
    /// "delete that" / "scratch that": remove the text just dictated.
    DeleteThat,
    SelectAll,
    Save,
    Unknown(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    Justify,
}

/// Lower-case words with punctuation dropped and polite openings removed.
fn words(said: &str) -> Vec<String> {
    let cleaned: String = said.chars().map(|c| if c.is_alphanumeric() || c == '\'' { c.to_ascii_lowercase() } else { ' ' }).collect();
    let mut w: Vec<String> = cleaned.split_whitespace().map(str::to_string).collect();
    const OPENINGS: &[&[&str]] = &[
        &["okay"],
        &["ok"],
        &["alright"],
        &["all", "right"],
        &["please"],
        &["now"],
        &["can", "you"],
        &["could", "you"],
        &["i", "want", "to"],
        &["i'd", "like", "to"],
        &["let's"],
        &["vellarium"],
    ];
    loop {
        let before = w.len();
        for o in OPENINGS {
            if w.len() > o.len() && w.iter().zip(o.iter()).all(|(a, b)| a == b) {
                w.drain(..o.len());
            }
        }
        if w.last().is_some_and(|x| x == "please") && w.len() > 1 {
            w.pop();
        }
        if w.len() == before {
            return w;
        }
    }
}

/// A mode word said on its own ("done", "I'm done", "dictate", "start dictating", "stop
/// listening"), or `None` for anything else, so "done" inside a sentence is just typed.
pub fn parse_mode_word(said: &str) -> Option<ModeWord> {
    let w = words(said);
    let s = w.join(" ");
    match s.as_str() {
        "done" | "i'm done" | "i am done" | "done dictating" | "finished" | "i'm finished" | "end dictation" | "command mode" | "commands" => {
            Some(ModeWord::Done)
        }
        "dictate" | "dictation" | "start dictating" | "back to dictation" | "back to typing" | "keep typing" | "type" | "resume dictation" => {
            Some(ModeWord::Dictate)
        }
        "stop" | "stop listening" | "stop dictation" | "stop dictating" | "microphone off" | "mic off" | "turn off the microphone" => {
            Some(ModeWord::Stop)
        }
        _ => None,
    }
}

/// The target a command's last words name, and the words before them.
fn split_target(w: &[String]) -> (Target, &[String]) {
    const ENDS: &[(&[&str], Target)] = &[
        (&["the", "first", "line"], Target::FirstLine),
        (&["the", "top", "line"], Target::FirstLine),
        (&["first", "line"], Target::FirstLine),
        (&["the", "first", "paragraph"], Target::FirstLine),
        (&["this", "paragraph"], Target::Paragraph),
        (&["this", "line"], Target::Paragraph),
        (&["the", "paragraph"], Target::Paragraph),
        (&["the", "whole", "document"], Target::All),
        (&["the", "whole", "thing"], Target::All),
        (&["all", "of", "it"], Target::All),
        (&["everything"], Target::All),
        (&["that"], Target::That),
        (&["it"], Target::That),
    ];
    for (end, target) in ENDS {
        if w.len() >= end.len() && w[w.len() - end.len()..].iter().zip(end.iter()).all(|(a, b)| a == b) {
            return (target.clone(), &w[..w.len() - end.len()]);
        }
    }
    (Target::That, w)
}

/// "make X a heading" → (Target of X, "a heading") style phrasing: `make`/`turn`/`set` + target + rest.
fn make_target(w: &[String]) -> Option<(Target, Vec<String>)> {
    let verbs = ["make", "turn", "set", "change", "format"];
    if w.is_empty() || !verbs.contains(&w[0].as_str()) {
        return None;
    }
    let rest = &w[1..];
    const TARGETS: &[(&[&str], Target)] = &[
        (&["the", "first", "line"], Target::FirstLine),
        (&["the", "top", "line"], Target::FirstLine),
        (&["the", "first", "paragraph"], Target::FirstLine),
        (&["this", "paragraph"], Target::Paragraph),
        (&["this", "line"], Target::Paragraph),
        (&["the", "whole", "document"], Target::All),
        (&["everything"], Target::All),
        (&["that"], Target::That),
        (&["it"], Target::That),
        (&["this"], Target::That),
    ];
    for (t, target) in TARGETS {
        if rest.len() >= t.len() && rest.iter().zip(t.iter()).all(|(a, b)| a == b) {
            let mut tail: Vec<String> = rest[t.len()..].to_vec();
            for filler in ["into", "to", "a", "an", "the"] {
                if tail.first().is_some_and(|x| x == filler) {
                    tail.remove(0);
                }
            }
            return Some((target.clone(), tail));
        }
    }
    None
}

fn number(w: &[String]) -> Option<f32> {
    const UNITS: &[&str] = &[
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: &[&str] = &["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let mut value = 0.0f32;
    let mut seen = false;
    let mut i = 0;
    while i < w.len() {
        let x = w[i].as_str();
        if let Ok(n) = x.parse::<f32>() {
            value += n;
            seen = true;
        } else if let Some(n) = UNITS.iter().position(|u| *u == x) {
            value += n as f32;
            seen = true;
        } else if let Some(n) = TENS.iter().position(|t| !t.is_empty() && *t == x) {
            value += (n * 10) as f32;
            seen = true;
        } else if x == "point" && i + 2 == w.len() && (w[i + 1] == "five" || w[i + 1] == "5") {
            value += 0.5;
            break;
        } else if x == "and" && seen {
            // "ten and a half"
        } else if x == "a" && w.get(i + 1).is_some_and(|h| h == "half") {
            value += 0.5;
            break;
        } else {
            return None;
        }
        i += 1;
    }
    (seen && value > 0.0 && value <= 400.0).then_some(value)
}

fn level_word(x: &str) -> Option<u8> {
    match x {
        "one" | "1" => Some(1),
        "two" | "2" | "to" | "too" => Some(2),
        "three" | "3" => Some(3),
        _ => None,
    }
}

/// Text dictated as part of a command ("title spring plans"), with sentence capitals restored
/// from Whisper's original wording: the original's characters from where the command words end.
fn tail_text(said: &str, skip_words: usize) -> Option<String> {
    let mut seen = 0;
    let mut start = None;
    let mut in_word = false;
    for (i, c) in said.char_indices() {
        let wordy = c.is_alphanumeric() || c == '\'';
        if wordy && !in_word {
            if seen == skip_words {
                start = Some(i);
                break;
            }
            seen += 1;
        }
        in_word = wordy;
    }
    let text = said[start?..].trim().trim_end_matches(['.', '!', '?', ',']).trim();
    let mut chars = text.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().collect::<String>() + chars.as_str())
}

/// Read `said` (Whisper's text, in command mode) as a command.
pub fn parse_command(said: &str) -> Command {
    let w = words(said);
    let raw_words: Vec<String> = said.split(|c: char| !(c.is_alphanumeric() || c == '\'')).filter(|x| !x.is_empty()).map(str::to_lowercase).collect();
    // How many of the original's words the polite opening took, so typed text keeps its case.
    let opening = raw_words.len().saturating_sub(w.len());
    let s = w.join(" ");
    let unknown = || Command::Unknown(said.trim().to_string());
    if w.is_empty() {
        return unknown();
    }

    // Whole phrases first.
    match s.as_str() {
        "new paragraph" | "next paragraph" | "paragraph" | "enter" | "press enter" => return Command::NewParagraph,
        "new line" | "next line" | "line break" => return Command::NewLine,
        "undo" | "undo that" | "undo it" | "go back" => return Command::Undo,
        "redo" | "redo that" => return Command::Redo,
        "delete that" | "scratch that" | "remove that" | "erase that" | "delete it" => return Command::DeleteThat,
        "select all" | "select everything" => return Command::SelectAll,
        "save" | "save it" | "save the document" | "save document" | "save this" => return Command::Save,
        _ => {}
    }

    // "make <target> <style>": a heading, a title, bold, centred, Garamond, 14 point…
    if let Some((target, tail)) = make_target(&w) {
        return style_words(&tail, target).unwrap_or_else(unknown);
    }

    // "<style> <target>": "bold that", "center the first line", "italic".
    let (target, head) = split_target(&w);
    if let Some(c) = simple_style(head, target.clone()) {
        return c;
    }

    // "title <text>", "heading <text>", "heading two <text>", "new heading <text>".
    let mut i = 0;
    for lead in ["add", "new", "insert", "make", "type", "create", "give", "me"] {
        if w.get(i).is_some_and(|x| x == lead) {
            i += 1;
        }
    }
    for filler in ["a", "an", "the"] {
        if w.get(i).is_some_and(|x| x == filler) {
            i += 1;
        }
    }
    match w.get(i).map(String::as_str) {
        Some("title") | Some("headline") => {
            let mut j = i + 1;
            if w.get(j).is_some_and(|x| x == "called" || x == "saying" || x == "that" && w.get(j + 1).is_some_and(|y| y == "says")) {
                j += if w[j] == "that" { 2 } else { 1 };
            }
            return Command::Title { text: tail_text(said, opening + j), target: Target::That };
        }
        Some("heading") | Some("header") | Some("subheading") | Some("subtitle") => {
            let sub = matches!(w[i].as_str(), "subheading" | "subtitle");
            let mut j = i + 1;
            let mut level = if sub { 2 } else { 1 };
            if let Some(l) = w.get(j).and_then(|x| level_word(x)) {
                level = l;
                j += 1;
            } else if w.get(j).is_some_and(|x| x == "level") {
                if let Some(l) = w.get(j + 1).and_then(|x| level_word(x)) {
                    level = l;
                    j += 2;
                }
            }
            if w.get(j).is_some_and(|x| x == "called" || x == "saying") {
                j += 1;
            }
            return Command::Heading { level, text: tail_text(said, opening + j), target: Target::That };
        }
        _ => {}
    }

    // "font Garamond", "change the font to Garamond", "use Garamond".
    if let Some(c) = font_or_size(&w, said, opening) {
        return c;
    }
    unknown()
}

/// The style a few words name, for "make that …" (`tail` is what follows the target).
fn style_words(tail: &[String], target: Target) -> Option<Command> {
    let s = tail.join(" ");
    let heading_level = |rest: &[String]| rest.first().and_then(|x| level_word(x)).unwrap_or(1);
    match tail.first().map(String::as_str) {
        Some("title") | Some("headline") => return Some(Command::Title { text: None, target }),
        Some("heading") | Some("header") => return Some(Command::Heading { level: heading_level(&tail[1..]), text: None, target }),
        Some("subheading") | Some("subtitle") => return Some(Command::Heading { level: 2, text: None, target }),
        _ => {}
    }
    if s == "normal" || s == "normal text" || s == "plain text" || s == "body text" {
        return Some(Command::Normal { target });
    }
    if let Some(c) = simple_style(tail, target.clone()) {
        return Some(c);
    }
    // "make that 14 point", "make it size 14", "make that bigger"? (sizes only by number)
    let nums: Vec<String> = tail.iter().filter(|x| !matches!(x.as_str(), "size" | "point" | "points" | "pt" | "font")).cloned().collect();
    if tail.iter().any(|x| matches!(x.as_str(), "point" | "points" | "pt" | "size")) {
        if let Some(points) = number(&nums) {
            return Some(Command::Size { points, target });
        }
    }
    // "make that Garamond"
    if !tail.is_empty() && !tail.iter().any(|x| number(std::slice::from_ref(x)).is_some()) {
        let name = tail.iter().filter(|x| *x != "font").map(|x| title_case(x)).collect::<Vec<_>>().join(" ");
        if !name.is_empty() {
            return Some(Command::Font { name, target });
        }
    }
    None
}

fn simple_style(w: &[String], target: Target) -> Option<Command> {
    let s = w.join(" ");
    Some(match s.as_str() {
        "bold" | "bolded" | "make bold" | "in bold" => Command::Bold { target },
        "italic" | "italics" | "italicize" | "italicise" | "in italics" => Command::Italic { target },
        "underline" | "underlined" => Command::Underline { target },
        "center" | "centre" | "centered" | "centred" | "align center" | "align centre" | "center align" => {
            Command::Align { how: Align::Center, target }
        }
        "left" | "align left" | "left align" | "left aligned" => Command::Align { how: Align::Left, target },
        "right" | "align right" | "right align" | "right aligned" => Command::Align { how: Align::Right, target },
        "justify" | "justified" | "align justify" => Command::Align { how: Align::Justify, target },
        "bullets" | "bullet points" | "bullet list" | "a bullet list" | "bulleted" | "a bulleted list" | "bullet" => Command::Bullets { target },
        "numbered" | "numbered list" | "a numbered list" | "numbers" | "numbering" => Command::Numbering { target },
        _ => return None,
    })
}

fn font_or_size(w: &[String], said: &str, opening: usize) -> Option<Command> {
    let s = w.join(" ");
    // Sizes: "size 14", "font size 14", "14 point", "change the size to 14".
    for lead in ["font size", "text size", "size", "change the size to", "change the font size to", "set the size to", "set size to"] {
        if let Some(rest) = s.strip_prefix(lead) {
            let rest: Vec<String> = rest.split_whitespace().filter(|x| !matches!(*x, "point" | "points" | "pt" | "to")).map(str::to_string).collect();
            if let Some(points) = number(&rest) {
                return Some(Command::Size { points, target: Target::That });
            }
        }
    }
    if let Some(rest) = s.strip_suffix(" point").or_else(|| s.strip_suffix(" points")) {
        let rest: Vec<String> = rest.split_whitespace().map(str::to_string).collect();
        if let Some(points) = number(&rest) {
            return Some(Command::Size { points, target: Target::That });
        }
    }
    // Fonts: "font Garamond", "change the font to Garamond", "use Garamond font", "use the font Open Sans".
    let leads: &[&[&str]] = &[
        &["change", "the", "font", "to"],
        &["change", "font", "to"],
        &["set", "the", "font", "to"],
        &["switch", "to", "the", "font"],
        &["switch", "the", "font", "to"],
        &["use", "the", "font"],
        &["use", "font"],
        &["font"],
        &["typeface"],
        &["use"],
        &["switch", "to"],
    ];
    for lead in leads {
        if w.len() > lead.len() && w.iter().zip(lead.iter()).all(|(a, b)| a == b) {
            let mut skip = lead.len();
            let mut rest: Vec<String> = w[skip..].to_vec();
            if rest.last().is_some_and(|x| x == "font") {
                rest.pop();
            }
            if rest.first().is_some_and(|x| x == "the") {
                rest.remove(0);
                skip += 1;
            }
            // "use …" and "switch to …" are fonts only when short ("use Garamond").
            let loose = matches!(*lead, ["use"] | ["switch", "to"]);
            if rest.is_empty() || (loose && rest.len() > 3) {
                continue;
            }
            // Keep the original's capitals when the speaker's text had them ("Open Sans").
            let name = tail_text(said, opening + skip)
                .map(|t| t.trim_end_matches(" font").trim_end_matches(" Font").to_string())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| rest.iter().map(|x| title_case(x)).collect::<Vec<_>>().join(" "));
            let name = name.split_whitespace().map(title_case).collect::<Vec<_>>().join(" ");
            return Some(Command::Font { name, target: Target::That });
        }
    }
    None
}

fn title_case(x: &str) -> String {
    let mut c = x.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_words_only_count_on_their_own() {
        assert_eq!(parse_mode_word("Done."), Some(ModeWord::Done));
        assert_eq!(parse_mode_word("Okay, I'm done."), Some(ModeWord::Done));
        assert_eq!(parse_mode_word("Dictate."), Some(ModeWord::Dictate));
        assert_eq!(parse_mode_word("Stop listening."), Some(ModeWord::Stop));
        assert_eq!(parse_mode_word("The work is done."), None, "inside a sentence it is just typed");
    }

    #[test]
    fn titles_and_headings_keep_the_spoken_words() {
        assert_eq!(parse_command("Title, spring plans."), Command::Title { text: Some("Spring plans".into()), target: Target::That });
        assert_eq!(parse_command("Give me a headline called Big News"), Command::Title { text: Some("Big News".into()), target: Target::That });
        assert_eq!(parse_command("Heading two, the costs."), Command::Heading { level: 2, text: Some("The costs".into()), target: Target::That });
        assert_eq!(
            parse_command("New heading Introduction."),
            Command::Heading { level: 1, text: Some("Introduction".into()), target: Target::That }
        );
        assert_eq!(parse_command("Make the first line a heading."), Command::Heading { level: 1, text: None, target: Target::FirstLine });
        assert_eq!(parse_command("Make that a title."), Command::Title { text: None, target: Target::That });
    }

    #[test]
    fn formatting_and_fonts() {
        assert_eq!(parse_command("Bold that."), Command::Bold { target: Target::That });
        assert_eq!(parse_command("Please make it italic."), Command::Italic { target: Target::That });
        assert_eq!(parse_command("Center the first line."), Command::Align { how: Align::Center, target: Target::FirstLine });
        assert_eq!(parse_command("Font Garamond."), Command::Font { name: "Garamond".into(), target: Target::That });
        assert_eq!(parse_command("Change the font to open sans."), Command::Font { name: "Open Sans".into(), target: Target::That });
        assert_eq!(parse_command("Size fourteen."), Command::Size { points: 14.0, target: Target::That });
        assert_eq!(parse_command("Make that 12 point."), Command::Size { points: 12.0, target: Target::That });
        assert_eq!(parse_command("Font size ten and a half"), Command::Size { points: 10.5, target: Target::That });
        assert_eq!(parse_command("Make this paragraph a bullet list."), Command::Bullets { target: Target::Paragraph });
    }

    #[test]
    fn editing_words_and_the_rest() {
        assert_eq!(parse_command("New paragraph."), Command::NewParagraph);
        assert_eq!(parse_command("Undo that."), Command::Undo);
        assert_eq!(parse_command("Scratch that."), Command::DeleteThat);
        assert_eq!(parse_command("Save the document."), Command::Save);
        assert!(matches!(parse_command("What's the weather like?"), Command::Unknown(_)), "anything else is not guessed at");
    }
}
