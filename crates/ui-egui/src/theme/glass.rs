//! Scriptorium's glass themes: dark grey or black with one coloured glow each.
//!
//! Each preset is a real theme of the framework's design system (a `craft-design-theme` file built
//! here and given to the interface root as its library theme), so the ribbon, title bar, panes and
//! dialogs all take it. The glass look comes from two parts:
//!
//! * the chrome surfaces (window background, title bar, ribbon, status bar, document surround)
//!   are see-through by [`GlassSettings::opacity`];
//! * [`paint_backdrop`] paints a dark base with two soft glows on the window's background layer at
//!   the start of every frame, before any surface, so the chrome frosts over it.
//!
//! Panes, menus, popups, dropdowns and dialogs stay opaque, and text colours are solid, so reading never depends on
//! what is behind. `text_keeps_aa_contrast_in_the_worst_case` checks every preset at the most
//! see-through and brightest settings.

use std::sync::{Arc, Mutex, PoisonError};

use craft::theme::{Rgba, ThemeDef};
use serde::{Deserialize, Serialize};

/// The built-in glass themes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemePreset {
    #[default]
    GraphiteEmber,
    ObsidianAurora,
    OnyxGold,
    CarbonMagenta,
    SlateIce,
    AshPlum,
    CharcoalMint,
    PureGraphite,
}

/// A preset's colours.
#[derive(Clone, Copy)]
struct Palette {
    /// The darkest base, under everything.
    canvas: Rgba,
    /// The chrome's tint.
    tint: Rgba,
    accent: Rgba,
    on_accent: Rgba,
    glow_a: Rgba,
    glow_b: Rgba,
    text: Rgba,
}

const fn hex(v: u32) -> Rgba {
    Rgba::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

impl ThemePreset {
    /// In picker order.
    pub const ALL: [ThemePreset; 8] = [
        ThemePreset::GraphiteEmber,
        ThemePreset::ObsidianAurora,
        ThemePreset::OnyxGold,
        ThemePreset::CarbonMagenta,
        ThemePreset::SlateIce,
        ThemePreset::AshPlum,
        ThemePreset::CharcoalMint,
        ThemePreset::PureGraphite,
    ];

    /// The id saved in `ui.json` and used by the Options row.
    pub fn code(self) -> &'static str {
        match self {
            ThemePreset::GraphiteEmber => "graphite-ember",
            ThemePreset::ObsidianAurora => "obsidian-aurora",
            ThemePreset::OnyxGold => "onyx-gold",
            ThemePreset::CarbonMagenta => "carbon-magenta",
            ThemePreset::SlateIce => "slate-ice",
            ThemePreset::AshPlum => "ash-plum",
            ThemePreset::CharcoalMint => "charcoal-mint",
            ThemePreset::PureGraphite => "pure-graphite",
        }
    }

    pub fn from_code(code: &str) -> Option<ThemePreset> {
        Self::ALL.into_iter().find(|p| p.code() == code)
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemePreset::GraphiteEmber => "Graphite · Ember",
            ThemePreset::ObsidianAurora => "Obsidian · Aurora",
            ThemePreset::OnyxGold => "Onyx · Gold",
            ThemePreset::CarbonMagenta => "Carbon · Magenta",
            ThemePreset::SlateIce => "Slate · Ice",
            ThemePreset::AshPlum => "Ash · Plum",
            ThemePreset::CharcoalMint => "Charcoal · Mint",
            ThemePreset::PureGraphite => "Pure Graphite",
        }
    }

    /// The preset's own accent (the Options swatch).
    pub fn accent(self) -> Rgba {
        self.palette().accent
    }

    fn palette(self) -> Palette {
        let p = |canvas, tint, accent, on_accent, glow_a, glow_b, text| Palette {
            canvas: hex(canvas),
            tint: hex(tint),
            accent: hex(accent),
            on_accent: hex(on_accent),
            glow_a: hex(glow_a),
            glow_b: hex(glow_b),
            text: hex(text),
        };
        match self {
            ThemePreset::GraphiteEmber => p(0x0C0D10, 0x15161B, 0xFF8A5C, 0x1A0D06, 0xFF7A45, 0x7A3BFF, 0xF1ECE6),
            ThemePreset::ObsidianAurora => p(0x000000, 0x0C1012, 0x43E0A0, 0x021810, 0x19D08A, 0x1F8FFF, 0xE9F3EE),
            ThemePreset::OnyxGold => p(0x0A0908, 0x161310, 0xE8BF5E, 0x1C1403, 0xE8B949, 0xA8641F, 0xF2ECE0),
            ThemePreset::CarbonMagenta => p(0x0A080C, 0x15121A, 0xFF6CB0, 0x1E0714, 0xFF4D9D, 0x8A3BFF, 0xF3EAF0),
            ThemePreset::SlateIce => p(0x0D1016, 0x141922, 0x73D6FF, 0x05121A, 0x5FD4FF, 0x3B6FFF, 0xE9EEF5),
            ThemePreset::AshPlum => p(0x0E0D11, 0x17151D, 0xC08CFF, 0x150A22, 0xB06CFF, 0x5A4BFF, 0xEFEAF5),
            ThemePreset::CharcoalMint => p(0x0B0F0E, 0x111614, 0x5EF0C6, 0x042018, 0x36E6B4, 0x2AA0FF, 0xE8F2EE),
            ThemePreset::PureGraphite => p(0x0F0F10, 0x191A1D, 0xD6DAE0, 0x15161A, 0x9AA0AA, 0x5B6168, 0xEEF0F3),
        }
    }
}

/// Least and most chrome opacity, in percent.
pub const OPACITY: std::ops::RangeInclusive<u8> = 30..=95;
/// Glow strength, in percent.
pub const GLOW: std::ops::RangeInclusive<u8> = 0..=100;
/// The most a glow's centre may take of its colour, over the base, at full strength.
const GLOW_MAX: f32 = 0.6;
/// The contrast the brightest point of a glow keeps with the muted text, with nothing over it
/// (WCAG AA is 4.5:1; a little more for rounding in the painted discs).
const GLOW_TEXT_CONTRAST: f64 = 4.6;

/// File › Options › General › Theme: the preset, how see-through the chrome is, how strong the
/// glow is, and an accent of the person's own. Saved in `ui.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GlassSettings {
    pub preset: ThemePreset,
    /// Chrome opacity in percent ([`OPACITY`]); lower shows more of the glow.
    pub opacity: u8,
    /// Glow strength in percent ([`GLOW`]); 0 is a flat matte background.
    pub glow: u8,
    /// `#rrggbb` in place of the preset's accent; `None` keeps the preset's.
    pub accent: Option<String>,
}

impl Default for GlassSettings {
    fn default() -> Self {
        GlassSettings { preset: ThemePreset::default(), opacity: 55, glow: 70, accent: None }
    }
}

impl GlassSettings {
    fn opacity_f(&self) -> f32 {
        f32::from(self.opacity.clamp(*OPACITY.start(), *OPACITY.end())) / 100.0
    }

    fn glow_f(&self) -> f32 {
        f32::from(self.glow.min(*GLOW.end())) / 100.0
    }

    /// The accent in use: the person's own when it is a valid opaque colour, else the preset's.
    pub fn accent(&self) -> Rgba {
        self.accent.as_deref().and_then(Rgba::from_hex).map(|c| c.with_alpha(255)).unwrap_or_else(|| self.preset.accent())
    }
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let [ar, ag, ab, _] = a.0;
    let [br, bg, bb, _] = b.0;
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round().clamp(0.0, 255.0) as u8;
    Rgba::rgb(m(ar, br), m(ag, bg), m(ab, bb))
}

const WHITE: Rgba = Rgba::rgb(255, 255, 255);
const BLACK: Rgba = Rgba::rgb(0, 0, 0);

fn lighten(c: Rgba, by: f32) -> Rgba {
    mix(c, WHITE, by)
}

fn alpha(c: Rgba, a: f32) -> Rgba {
    c.with_alpha((a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Text that reads on dark chrome: the accent's own colour, unless it is too dark (a person's own
/// accent may be), then lightened.
fn accent_text(accent: Rgba) -> Rgba {
    lighten(accent, 0.18)
}

/// What a solid text colour on the accent should be: the darker of the preset's own and black for
/// a light accent, white for a dark one.
fn on_accent(settings: &GlassSettings, accent: Rgba) -> Rgba {
    if settings.accent.is_none() {
        return settings.preset.palette().on_accent;
    }
    if craft::theme::relative_luminance(accent) > 0.18 { mix(BLACK, accent, 0.1) } else { WHITE }
}

/// The muted (secondary) text colour of a palette.
fn muted(p: &Palette) -> Rgba {
    mix(p.text, p.canvas, 0.20)
}

/// How much of `glow` a glow's centre may take over the base so that the muted text, and so all
/// text, still reads on it with nothing in between: the window background is clear, so the title
/// bar's text stands right on the glow. Each surface over it is darker still.
fn glow_cap(p: &Palette, glow: Rgba) -> f32 {
    let text = muted(p);
    let (mut lo, mut hi) = (0.0_f32, GLOW_MAX);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if craft::theme::contrast_ratio(text, mix(p.canvas, glow, mid)) >= GLOW_TEXT_CONTRAST {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// The surfaces the glass look makes see-through, with each one's share of the chrome opacity.
fn surfaces(s: &GlassSettings) -> Vec<(&'static str, Rgba)> {
    let p = s.preset.palette();
    let a = s.opacity_f();
    vec![
        // Under every other surface, and the backdrop is already this colour: clear, so the
        // layers don't stack and dim the glow twice.
        ("surface.background", alpha(p.canvas, 0.0)),
        ("surface.chrome", alpha(mix(p.tint, BLACK, 0.06), a)),
        // Around the page: the most see-through, so the glow shows beside the document.
        ("surface.canvas", alpha(p.canvas, a * 0.5)),
    ]
}

/// The theme file for `s`, in the design system's format.
fn theme_json(s: &GlassSettings) -> String {
    let p = s.preset.palette();
    let accent = s.accent();
    let text = p.text;
    // The file format requires opaque surfaces; [`theme_def`] makes them see-through afterwards.
    let mut dark: Vec<(&str, Rgba)> = surfaces(s).into_iter().map(|(k, c)| (k, c.with_alpha(255))).collect();
    dark.extend([
        // Menus, popups, dialogs and fields stay opaque: what is behind never shows through text.
        // Popups and dropdowns draw on the panel surface: solid, or the rows behind show through.
        ("surface.panel", lighten(p.tint, 0.03)),
        ("surface.raised", lighten(p.tint, 0.07)),
        ("surface.sunken", mix(p.tint, BLACK, 0.12)),
        ("surface.control", lighten(p.tint, 0.06)),
        ("text.normal", text),
        ("text.muted", muted(&p)),
        ("text.faint", mix(text, p.canvas, 0.32)),
        ("text.on_accent", on_accent(s, accent)),
        ("accent.solid", accent),
        ("accent.text", accent_text(accent)),
        ("accent.soft", alpha(accent, 0.18)),
        ("accent.border", alpha(accent, 0.47)),
        ("line.focus", accent),
        ("line.border", alpha(lighten(p.tint, 0.16), 0.85)),
        ("line.divider", alpha(lighten(p.tint, 0.10), 0.85)),
        ("state.hover", alpha(WHITE, 0.08)),
        ("state.pressed", alpha(WHITE, 0.13)),
        ("state.selected", alpha(accent, 0.24)),
        ("state.selected_hover", alpha(accent, 0.30)),
    ]);
    let pins = dark.iter().map(|(k, c)| format!("    \"{k}\": \"{}\"", c.to_hex())).collect::<Vec<_>>().join(",\n");
    format!(
        r##"{{
  "schema": "craft-design-theme",
  "schema_version": 1,
  "id": "scriptorium.glass",
  "name": "Scriptorium Glass",
  "version": 1,
  "variants": "dark",
  "contrast_intent": "standard",
  "seeds": {{
    "accent": "{accent}",
    "neutral": "{neutral}",
    "status": {{"bad": "#ff6259", "good": "#3fd6b8", "info": "#4b8bf5", "warn": "#ffc14d"}}
  }},
  "shape": null,
  "dark": {{
{pins}
  }}
}}"##,
        accent = accent.to_hex(),
        neutral = lighten(p.tint, 0.08).to_hex(),
    )
}

/// The theme for `s`, built once per change (the interface asks every frame).
pub fn theme_def(s: &GlassSettings) -> Option<Arc<ThemeDef>> {
    static CACHE: Mutex<Option<(GlassSettings, Option<Arc<ThemeDef>>)>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((key, def)) = cache.as_ref()
        && key == s
    {
        return def.clone();
    }
    let def = match craft::theme::format::parse(theme_json(s).as_bytes()) {
        Ok(file) => {
            let mut theme = file.theme;
            // The glass: the format's opacity rule is for theme files shared between apps, where a
            // see-through surface would show whatever an app happens to draw behind it. Here
            // [`paint_backdrop`] always draws behind them, and no text colour is see-through.
            for (key, color) in surfaces(s) {
                if let Some(token) = craft::theme::ColorToken::from_path(key) {
                    theme.pins.dark.colors.insert(token, color);
                }
            }
            Some(Arc::new(theme))
        }
        Err(e) => {
            // Never expected: the tests parse every preset. The suite's default theme shows instead.
            log::error!("glass theme didn't parse: {e:?}");
            None
        }
    };
    *cache = Some((s.clone(), def.clone()));
    def
}

fn color32(c: Rgba, a: f32) -> egui::Color32 {
    let [r, g, b, _] = c.0;
    egui::Color32::from_rgba_unmultiplied(r, g, b, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Rings and spokes of a glow's mesh: enough that the gradient shows no steps.
const GLOW_RINGS: usize = 32;
const GLOW_SPOKES: usize = 96;

/// One glow: a radial gradient from `peak` of `color` at the centre to nothing at `radius`, with a
/// soft (smoothstep) falloff. A mesh with a colour per vertex, so the GPU blends between rings
/// and no ring edge shows.
fn glow_mesh(center: egui::Pos2, radius: f32, color: Rgba, peak: f32) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    let strength = |t: f32| {
        let u = 1.0 - t.clamp(0.0, 1.0);
        peak * u * u * (3.0 - 2.0 * u)
    };
    mesh.colored_vertex(center, color32(color, strength(0.0)));
    for ring in 1..=GLOW_RINGS {
        let t = ring as f32 / GLOW_RINGS as f32;
        let fill = color32(color, strength(t));
        for spoke in 0..GLOW_SPOKES {
            let angle = std::f32::consts::TAU * spoke as f32 / GLOW_SPOKES as f32;
            mesh.colored_vertex(center + radius * t * egui::vec2(angle.cos(), angle.sin()), fill);
        }
    }
    let at = |ring: usize, spoke: usize| (1 + (ring - 1) * GLOW_SPOKES + spoke % GLOW_SPOKES) as u32;
    for spoke in 0..GLOW_SPOKES {
        mesh.add_triangle(0, at(1, spoke), at(1, spoke + 1));
    }
    for ring in 1..GLOW_RINGS {
        for spoke in 0..GLOW_SPOKES {
            let (a, b, c, d) = (at(ring, spoke), at(ring, spoke + 1), at(ring + 1, spoke), at(ring + 1, spoke + 1));
            mesh.add_triangle(a, b, c);
            mesh.add_triangle(b, d, c);
        }
    }
    mesh
}

/// The dark base and the two glows, on the window's background layer. Call at the start of every
/// frame, before anything is drawn, so every see-through surface lies over it.
pub fn paint_backdrop(ctx: &egui::Context, s: &GlassSettings) {
    let rect = ctx.viewport_rect();
    let painter = ctx.layer_painter(egui::LayerId::background());
    let p = s.preset.palette();
    painter.rect_filled(rect, 0.0, color32(p.canvas, 1.0));
    let glow = s.glow_f();
    if glow <= 0.001 {
        return;
    }
    let short = rect.width().min(rect.height());
    let glows = [
        (rect.left_top() + egui::vec2(rect.width() * 0.18, rect.height() * 0.12), short * 0.95, p.glow_a),
        (rect.right_bottom() - egui::vec2(rect.width() * 0.15, rect.height() * 0.10), short * 0.85, p.glow_b),
    ];
    for (center, radius, color) in glows {
        painter.add(egui::Shape::mesh(glow_mesh(center, radius, color, glow_cap(&p, color) * glow)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft::theme::contrast_ratio;

    fn over(top: Rgba, under: Rgba) -> Rgba {
        mix(under, top.with_alpha(255), f32::from(top.a()) / 255.0)
    }

    #[test]
    fn every_preset_parses_and_resolves_dark() {
        for preset in ThemePreset::ALL {
            for opacity in [*OPACITY.start(), *OPACITY.end()] {
                let s = GlassSettings { preset, opacity, glow: 100, accent: None };
                let def = theme_def(&s).unwrap_or_else(|| panic!("{preset:?} parses"));
                assert_eq!(def.id.as_str(), "scriptorium.glass");
            }
        }
        // A person's own accent, light and dark.
        for accent in ["#ffffff", "#102030", "#ff00aa"] {
            let s = GlassSettings { accent: Some(accent.into()), ..GlassSettings::default() };
            assert!(theme_def(&s).is_some(), "{accent}");
        }
    }

    #[test]
    fn a_bad_accent_falls_back_to_the_presets() {
        let s = GlassSettings { accent: Some("not a colour".into()), ..GlassSettings::default() };
        assert_eq!(s.accent(), ThemePreset::default().accent());
    }

    /// Text on every see-through surface keeps WCAG AA (4.5:1) with the chrome at its most
    /// see-through and the glow at full strength, measured at a glow's brightest point.
    #[test]
    fn text_keeps_aa_contrast_in_the_worst_case() {
        for preset in ThemePreset::ALL {
            let s = GlassSettings { preset, opacity: *OPACITY.start(), glow: 100, accent: None };
            let p = preset.palette();
            let muted = muted(&p);
            for glow in [p.glow_a, p.glow_b] {
                let lit = mix(p.canvas, glow, glow_cap(&p, glow));
                assert!(glow_cap(&p, glow) > 0.3, "{preset:?}: the glow is too faint to see");
                for (name, surface) in surfaces(&s) {
                    let behind = over(surface, lit);
                    for (role, text) in [("normal", p.text), ("muted", muted)] {
                        let ratio = contrast_ratio(text, behind);
                        assert!(ratio >= 4.5, "{preset:?} {role} text on {name}: {ratio:.2}:1");
                    }
                }
            }
        }
    }
}
