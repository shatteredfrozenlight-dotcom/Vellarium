//! The vault screen, as in Vellarium's word processor (same vault, same passphrase). It covers the
//! whole window in three cases:
//!
//! * **Create**: the first run, before there is a vault. The passphrase is asked twice.
//! * **Unlock**: every start, and after File › Lock Vellarium or the idle auto-lock. Nothing of the
//!   app runs or shows until the vault opens; files named at start wait here and open after.
//! * **Change**: File › Passphrase. The current passphrase is checked against the vault file, then
//!   the new one is asked twice. Cancel (or Escape) goes back to the workbook.
//!
//! Passphrases live in zeroizing strings and are wiped as soon as they have been used.

use gridcraft_engine::vault;
use zeroize::Zeroizing;

/// The ember accent of Vellarium's default glass theme.
const ACCENT: egui::Color32 = egui::Color32::from_rgb(0xFF, 0x8C, 0x5A);

/// The screen's backdrop: near-black with a faint ember glow, painted under everything.
fn paint_backdrop(ctx: &egui::Context) {
    let painter = ctx.layer_painter(egui::LayerId::background());
    let rect = ctx.content_rect();
    painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(12, 12, 15));
    let glow = rect.left_top() + egui::vec2(rect.width() * 0.2, rect.height() * 0.15);
    for i in (1..=24).rev() {
        let r = rect.width().max(rect.height()) * 0.03 * i as f32;
        painter.circle_filled(glow, r, egui::Color32::from_rgba_unmultiplied(0xFF, 0x7A, 0x40, 3));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Create,
    Unlock,
    Change,
}

/// The screen's state, and the files waiting for the vault.
pub struct Gate {
    pub mode: Mode,
    current: Zeroizing<String>,
    pass: Zeroizing<String>,
    confirm: Zeroizing<String>,
    error: Option<String>,
    focused: bool,
    /// Change mode: the passphrase was changed (`true`) or the change cancelled (`false`).
    pub finished: Option<bool>,
    /// Files to open once unlocked (named on the command line).
    pub files: Vec<String>,
    /// Already unlocked by the program that started this one: the screen passes straight through.
    open_now: bool,
}

fn empty() -> Zeroizing<String> {
    Zeroizing::new(String::new())
}

impl Gate {
    fn with(mode: Mode) -> Self {
        Gate {
            mode,
            current: empty(),
            pass: empty(),
            confirm: empty(),
            error: None,
            focused: false,
            finished: None,
            files: Vec::new(),
            open_now: false,
        }
    }

    /// At start: creates the vault on the first run, else unlocks it; `files` open after.
    pub fn at_start(files: Vec<String>) -> Self {
        let mut gate = Self::with(if vault::exists() { Mode::Unlock } else { Mode::Create });
        gate.files = files;
        gate
    }

    /// Started by the other Vellarium program, which handed over the key: nothing to ask.
    pub fn handed(files: Vec<String>) -> Self {
        let mut gate = Self::at_start(files);
        gate.mode = Mode::Unlock;
        gate.open_now = true;
        gate
    }

    /// After Lock Vellarium or the idle lock: the key is already wiped.
    pub fn locked() -> Self {
        Self::with(Mode::Unlock)
    }

    /// File › Passphrase.
    pub fn change() -> Self {
        Self::with(Mode::Change)
    }

    fn submit(&mut self) {
        let result = match self.mode {
            Mode::Create if *self.pass != *self.confirm => Err("The two passphrases don't match.".to_string()),
            Mode::Create => vault::create(&self.pass),
            Mode::Unlock => vault::unlock(&self.pass),
            Mode::Change if *self.pass != *self.confirm => Err("The two new passphrases don't match.".to_string()),
            Mode::Change => vault::change_passphrase(&self.current, &self.pass),
        };
        // Wiped whether or not it worked: a retry is typed again.
        self.current = empty();
        self.pass = empty();
        self.confirm = empty();
        self.focused = false;
        match result {
            Ok(()) => {
                self.error = None;
                if self.mode == Mode::Change {
                    self.finished = Some(true);
                }
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Shown when the window is closed while locked with unsaved work.
    pub fn say(&mut self, message: &str) {
        self.error = Some(message.to_string());
    }

    /// Whether the screen is done: the vault is open (Create, Unlock) or the change is over.
    pub fn done(&self) -> bool {
        match self.mode {
            Mode::Change => self.finished.is_some(),
            _ => vault::is_unlocked(),
        }
    }

    /// Draws the screen over the whole window. Returns [`Gate::done`].
    pub fn show(&mut self, ui: &mut egui::Ui) -> bool {
        if self.open_now && vault::is_unlocked() {
            return true;
        }
        let ctx = ui.ctx().clone();
        paint_backdrop(&ctx);
        let accent = ACCENT;
        let text = egui::Color32::from_rgb(0xEE, 0xEC, 0xEA);
        let muted = egui::Color32::from_rgb(0xB4, 0xB0, 0xAD);
        let mut go = false;
        let mut cancel = self.mode == Mode::Change && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::Area::new(egui::Id::unique("vellarium-sheets-unlock")).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(&ctx, |ui| {
            egui::Frame::new()
                .fill(egui::Color32::from_rgba_unmultiplied(18, 19, 24, 232))
                .stroke(egui::Stroke::new(1.0, egui::Color32::from_white_alpha(28)))
                .corner_radius(16.0)
                .inner_margin(egui::Margin::same(32))
                .show(ui, |ui| {
                    ui.set_width(360.0);
                    let v = ui.visuals_mut();
                    v.extreme_bg_color = egui::Color32::from_rgb(12, 13, 16);
                    v.override_text_color = Some(text);
                    v.selection.bg_fill = accent.gamma_multiply(0.45);
                    v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, egui::Color32::from_white_alpha(40));
                    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, egui::Color32::from_white_alpha(70));
                    v.widgets.active.bg_stroke = egui::Stroke::new(1.0, accent);
                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new("Vellarium Sheets").size(34.0).strong().color(accent));
                        ui.add_space(4.0);
                        let line = match self.mode {
                            Mode::Create => "Create the passphrase that seals your workbooks and documents.",
                            Mode::Unlock => "Your files are sealed. Enter your passphrase.",
                            Mode::Change => "Change your passphrase. Your files stay as they are.",
                        };
                        ui.label(egui::RichText::new(line).size(14.0).color(muted));
                    });
                    ui.add_space(18.0);
                    let field = |ui: &mut egui::Ui, value: &mut String, hint: &str| {
                        ui.add(
                            egui::TextEdit::singleline(value)
                                .password(true)
                                .hint_text(hint)
                                .desired_width(f32::INFINITY)
                                .margin(egui::Margin::symmetric(10, 9))
                                .font(egui::FontId::proportional(15.0)),
                        )
                    };
                    let mut enter = false;
                    let mut first = None;
                    if self.mode == Mode::Change {
                        let r = field(ui, &mut self.current, "Current passphrase");
                        enter |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        first = Some(r);
                        ui.add_space(8.0);
                    }
                    let hint = if self.mode == Mode::Change { "New passphrase" } else { "Passphrase" };
                    let r = field(ui, &mut self.pass, hint);
                    enter |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let first = first.unwrap_or(r);
                    if !self.focused {
                        first.request_focus();
                        self.focused = true;
                    }
                    if self.mode != Mode::Unlock {
                        ui.add_space(8.0);
                        let r = field(ui, &mut self.confirm, "Type it again");
                        enter |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "At least {} characters. There is no reset: if you forget it, your files can't be opened by anyone, including you.",
                                vault::MIN_PASSPHRASE_CHARS
                            ))
                            .size(12.5)
                            .color(muted),
                        );
                    }
                    if let Some(e) = &self.error {
                        ui.add_space(8.0);
                        ui.label(egui::RichText::new(e).size(13.0).color(egui::Color32::from_rgb(0xFF, 0x8A, 0x80)));
                    }
                    ui.add_space(16.0);
                    let label = match self.mode {
                        Mode::Create => "Create vault",
                        Mode::Unlock => "Unlock",
                        Mode::Change => "Change passphrase",
                    };
                    let button = egui::Button::new(egui::RichText::new(label).size(15.0).strong().color(egui::Color32::from_rgb(0x14, 0x12, 0x10)))
                        .fill(accent)
                        .corner_radius(10.0);
                    // Sized, so the label sits in the middle of the full-width button.
                    if ui.add_sized([ui.available_width(), 42.0], button).clicked() || enter {
                        go = true;
                    }
                    if self.mode == Mode::Change {
                        ui.add_space(8.0);
                        let back = egui::Button::new(egui::RichText::new("Cancel").size(14.0).color(text))
                            .fill(egui::Color32::from_white_alpha(10))
                            .corner_radius(10.0);
                        if ui.add_sized([ui.available_width(), 36.0], back).clicked() {
                            cancel = true;
                        }
                    }
                    ui.add_space(12.0);
                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new("Offline · Argon2id · XChaCha20-Poly1305").size(11.5).color(muted));
                    });
                });
        });
        if cancel {
            self.current = empty();
            self.pass = empty();
            self.confirm = empty();
            self.finished = Some(false);
        } else if go {
            // A passphrase check takes about a second (Argon2id, on purpose).
            self.submit();
        }
        self.done()
    }
}
