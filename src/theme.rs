//! Meridian design tokens, bundled fonts and small colour helpers.

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, TextStyle};
use std::sync::Arc;

// Radius tokens. The panel uses r-lg (12), controls r-md (8), tags r-sm (4).
pub const R_SM: f32 = 4.0;

// Type scale, in pixels.
pub const F_SYMBOL: f32 = 11.0;
pub const F_PRICE: f32 = 12.0;
pub const F_SMALL: f32 = 9.0;
pub const R_MD: f32 = 8.0;
pub const R_LG: f32 = 12.0;

// Duration tokens, in seconds.
pub const DUR_2: f64 = 0.180;
pub const DUR_3: f64 = 0.300;

pub const FONT_TEXT: &str = "inter";
pub const FONT_TEXT_SEMIBOLD: &str = "inter-semibold";
pub const FONT_MONO: &str = "jbmono";
pub const FONT_MONO_MEDIUM: &str = "jbmono-medium";

const INTER_REGULAR: &[u8] = include_bytes!("../assets/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/Inter-SemiBold.ttf");
const MONO_REGULAR: &[u8] = include_bytes!("../assets/JetBrainsMono-Regular.ttf");
const MONO_MEDIUM: &[u8] = include_bytes!("../assets/JetBrainsMono-Medium.ttf");

/// A resolved Meridian palette. Dark is the default; light is the same roles.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub bg: Color32,
    pub surface: Color32,
    pub surface_2: Color32,
    pub surface_3: Color32,
    pub line: Color32,
    pub line_strong: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub success: Color32,
    pub danger: Color32,
    pub warning: Color32,
}

const fn c(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

macro_rules! palette {
    ($bg:expr, $surf:expr, $surf2:expr, $surf3:expr, $line:expr, $line2:expr,
     $text:expr, $muted:expr, $faint:expr, $success:expr, $danger:expr, $warning:expr) => {
        Palette {
            bg: $bg,
            surface: $surf,
            surface_2: $surf2,
            surface_3: $surf3,
            line: $line,
            line_strong: $line2,
            text: $text,
            muted: $muted,
            faint: $faint,
            success: $success,
            danger: $danger,
            warning: $warning,
        }
    };
}

impl Palette {
    pub const fn dark() -> Self {
        palette!(
            c(0x12, 0x16, 0x1C),
            c(0x1A, 0x20, 0x29),
            c(0x1F, 0x26, 0x30),
            c(0x24, 0x2C, 0x36),
            c(0x2A, 0x32, 0x3D),
            c(0x2A, 0x32, 0x3D),
            c(0xE6, 0xEB, 0xF2),
            c(0x8B, 0x97, 0xA6),
            c(0x6B, 0x76, 0x84),
            c(0x2E, 0xCC, 0x71),
            c(0xFF, 0x5B, 0x6E),
            c(0xC9, 0x8A, 0x1B)
        )
    }

    pub const fn light() -> Self {
        palette!(
            c(0xFA, 0xFA, 0xFA),
            c(0xFF, 0xFF, 0xFF),
            c(0xF4, 0xF4, 0xF5),
            c(0xEE, 0xEE, 0xF0),
            c(0xE4, 0xE4, 0xE7),
            c(0xCF, 0xCF, 0xD4),
            c(0x1C, 0x1C, 0x1E),
            c(0x6B, 0x6B, 0x73),
            c(0x94, 0x94, 0x9C),
            c(0x1E, 0x9E, 0x6A),
            c(0xD6, 0x45, 0x45),
            c(0xC9, 0x8A, 0x1B)
        )
    }

    pub fn of(theme: crate::config::Theme) -> Self {
        match theme {
            crate::config::Theme::Dark => Self::dark(),
            crate::config::Theme::Light => Self::light(),
        }
    }

    /// Multiply every colour's alpha, for the panel's fade-in.
    pub fn faded(self, alpha: f32) -> Self {
        let a = alpha.clamp(0.0, 1.0);
        let f = |c: Color32| c.gamma_multiply(a);
        Self {
            bg: f(self.bg),
            surface: f(self.surface),
            surface_2: f(self.surface_2),
            surface_3: f(self.surface_3),
            line: f(self.line),
            line_strong: f(self.line_strong),
            text: f(self.text),
            muted: f(self.muted),
            faint: f(self.faint),
            success: f(self.success),
            danger: f(self.danger),
            warning: f(self.warning),
        }
    }
}

// Type scale used by the bar and the panel.
pub fn f_symbol() -> FontId {
    FontId::new(12.0, FontFamily::Name(FONT_TEXT_SEMIBOLD.into()))
}
pub fn f_text(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FONT_TEXT.into()))
}
pub fn f_text_semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FONT_TEXT_SEMIBOLD.into()))
}
pub fn f_price() -> FontId {
    FontId::new(12.5, FontFamily::Name(FONT_MONO_MEDIUM.into()))
}
pub fn f_change() -> FontId {
    FontId::new(11.5, FontFamily::Name(FONT_MONO.into()))
}
pub fn f_after() -> FontId {
    FontId::new(10.5, FontFamily::Name(FONT_MONO.into()))
}
pub fn f_clock() -> FontId {
    FontId::new(12.0, FontFamily::Name(FONT_MONO.into()))
}
pub fn f_label() -> FontId {
    FontId::new(11.0, FontFamily::Name(FONT_MONO_MEDIUM.into()))
}
pub fn f_mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FONT_MONO.into()))
}

/// Register the bundled Inter and JetBrains Mono faces.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts
        .font_data
        .insert(FONT_TEXT.into(), Arc::new(FontData::from_static(INTER_REGULAR)));
    fonts.font_data.insert(
        FONT_TEXT_SEMIBOLD.into(),
        Arc::new(FontData::from_static(INTER_SEMIBOLD)),
    );
    fonts
        .font_data
        .insert(FONT_MONO.into(), Arc::new(FontData::from_static(MONO_REGULAR)));
    fonts
        .font_data
        .insert(FONT_MONO_MEDIUM.into(), Arc::new(FontData::from_static(MONO_MEDIUM)));

    // Inter first, the egui default faces stay as fallback for odd glyphs.
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    proportional.insert(0, FONT_TEXT.into());
    let monospace = fonts.families.entry(FontFamily::Monospace).or_default();
    monospace.insert(0, FONT_MONO.into());

    fonts.families.insert(
        FontFamily::Name(FONT_TEXT.into()),
        vec![FONT_TEXT.into(), FONT_MONO.into()],
    );
    fonts.families.insert(
        FontFamily::Name(FONT_TEXT_SEMIBOLD.into()),
        vec![FONT_TEXT_SEMIBOLD.into(), FONT_TEXT.into()],
    );
    fonts.families.insert(
        FontFamily::Name(FONT_MONO.into()),
        vec![FONT_MONO.into(), FONT_MONO_MEDIUM.into()],
    );
    fonts.families.insert(
        FontFamily::Name(FONT_MONO_MEDIUM.into()),
        vec![FONT_MONO_MEDIUM.into(), FONT_MONO.into()],
    );
    ctx.set_fonts(fonts);
}

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.all_styles_mut(|style| {
        style.text_styles.insert(TextStyle::Body, f_text(13.0));
        style.text_styles.insert(TextStyle::Small, f_text(11.5));
        style.text_styles.insert(TextStyle::Button, f_text(13.0));
        style.text_styles.insert(TextStyle::Heading, f_text(15.0));
        style.text_styles.insert(TextStyle::Monospace, f_mono(12.0));
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.visuals.override_text_color = None;
    });
}

/// Meridian's default easing: cubic-bezier(.16, 1, .3, 1).
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    // Solve x(u) = t for u, then read y(u). Control points are fixed.
    const P1X: f32 = 0.16;
    const P1Y: f32 = 1.0;
    const P2X: f32 = 0.3;
    const P2Y: f32 = 1.0;
    let mut lo = 0.0;
    let mut hi = 1.0;
    let mut u = t;
    for _ in 0..12 {
        let x = 3.0 * (1.0 - u) * (1.0 - u) * u * P1X + 3.0 * (1.0 - u) * u * u * P2X + u * u * u;
        if x < t {
            lo = u;
        } else {
            hi = u;
        }
        u = (lo + hi) * 0.5;
    }
    let y = 3.0 * (1.0 - u) * (1.0 - u) * u * P1Y + 3.0 * (1.0 - u) * u * u * P2Y + u * u * u;
    y.clamp(0.0, 1.0)
}

/// Linear blend between two colours, used by the price pulse.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}
