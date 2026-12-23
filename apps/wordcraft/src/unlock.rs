//! The unlock screen: the first thing Vellum shows. Nothing opens until the vault does: files
//! named on the command line or handed over by the desktop wait here and open once it is unlocked.
//! On the first run it creates the vault instead, asking for the passphrase twice.
//!
//! The passphrase lives in zeroizing strings and is wiped as soon as it has been used.

use wordcraft_engine::vault;
use wordcraft_ui_egui::theme::glass::{self, GlassSettings};
use zeroize::Zeroizing;

/// The screen's state, and the files waiting for the vault.
pub struct Gate {
    pass: Zeroizing<String>,
    confirm: Zeroizing<String>,
    error: Option<String>,
    /// First run: no vault yet.
    creating: bool,
    focused: bool,
    /// Files to open once unlocked (`text_args`' two lists).
    pub files: Vec<String>,
    pub other_files: Vec<std::path::PathBuf>,
}

impl Gate {
    pub fn new(files: Vec<String>, other_files: Vec<std::path::PathBuf>) -> Self {
        Gate {
            pass: Zeroizing::new(String::new()),
            confirm: Zeroizing::new(String::new()),
            error: None,
            creating: !vault::exists(),
            focused: false,
            files,
            other_files,
        }
    }

    fn submit(&mut self) {
        let result = if self.creating {
            if *self.pass != *self.confirm { Err("The two passphrases don't match.".to_string()) } else { vault::create(&self.pass) }
        } else {
            vault::unlock(&self.pass)
        };
        // Wiped whether or not it worked: a retry is typed again.
        self.pass = Zeroizing::new(String::new());
        self.confirm = Zeroizing::new(String::new());
        self.error = result.err();
        self.focused = false;
    }

    /// Draws the screen over the whole window. Returns `true` once the vault is open.
    pub fn show(&mut self, ui: &mut egui::Ui, settings: &GlassSettings) -> bool {
        let ctx = ui.ctx().clone();
        glass::paint_backdrop(&ctx, settings);
        let [r, g, b, _] = settings.accent().0;
        let accent = egui::Color32::from_rgb(r, g, b);
        let text = egui::Color32::from_rgb(0xEE, 0xEC, 0xEA);
        let muted = egui::Color32::from_rgb(0xB4, 0xB0, 0xAD);
        let mut go = false;
        egui::Area::new(egui::Id::unique("vellum-unlock")).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(&ctx, |ui| {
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
                        ui.label(egui::RichText::new("Vellum").size(38.0).strong().color(accent));
                        ui.add_space(4.0);
                        let line = if self.creating {
                            "Create the passphrase that seals your documents."
                        } else {
                            "Your documents are sealed. Enter your passphrase."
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
                    let first = field(ui, &mut self.pass, "Passphrase");
                    if !self.focused {
                        first.request_focus();
                        self.focused = true;
                    }
                    let mut enter = first.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if self.creating {
                        ui.add_space(8.0);
                        let second = field(ui, &mut self.confirm, "Type it again");
                        enter |= second.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "At least {} characters. There is no reset: if you forget it, your documents can't be opened by anyone, including you.",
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
                    let label = if self.creating { "Create vault" } else { "Unlock" };
                    let button = egui::Button::new(egui::RichText::new(label).size(15.0).strong().color(egui::Color32::from_rgb(0x14, 0x12, 0x10)))
                        .fill(accent)
                        .corner_radius(10.0);
                    // Sized, so the label sits in the middle of the full-width button.
                    if ui.add_sized([ui.available_width(), 42.0], button).clicked() || enter {
                        go = true;
                    }
                    ui.add_space(12.0);
                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new("Offline · Argon2id · XChaCha20-Poly1305").size(11.5).color(muted));
                    });
                });
        });
        if go {
            self.submit();
        }
        vault::is_unlocked()
    }
}
