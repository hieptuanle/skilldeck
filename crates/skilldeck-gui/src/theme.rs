use gpui::{Hsla, WindowAppearance, rgb};
use skilldeck_core::Tone;

/// Precision Dark & Light palettes aligned with the Google Stitch design spec.
#[derive(Clone, Copy)]
pub struct Palette {
    pub canvas: Hsla,
    pub sidebar: Hsla,
    pub card: Hsla,
    pub surface_hover: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub subtle: Hsla,
    pub accent: Hsla,
    pub accent_solid: Hsla,
    pub accent_text: Hsla,
    pub good: Hsla,
    pub warn: Hsla,
    pub bad: Hsla,
}

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn alpha(color: Hsla, a: f32) -> Hsla {
    Hsla { a, ..color }
}

impl Palette {
    pub fn for_appearance(a: WindowAppearance) -> Palette {
        match a {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Palette::light(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Palette::dark(),
        }
    }

    pub fn dark() -> Palette {
        Palette {
            canvas: c(0x121418),
            sidebar: c(0x171a20),
            card: c(0x1c2028),
            surface_hover: c(0x222730),
            border: c(0x2a303c),
            text: c(0xe6e8ec),
            muted: c(0x8b949e),
            subtle: c(0x636c76),
            accent: c(0x7c8cff),
            accent_solid: c(0x5e6ad2),
            accent_text: c(0xf5f6fa),
            good: c(0x3fb950),
            warn: c(0xd29922),
            bad: c(0xf85149),
        }
    }

    pub fn light() -> Palette {
        Palette {
            canvas: c(0xf5f6f8),
            sidebar: c(0xedeff3),
            card: c(0xffffff),
            surface_hover: c(0xe6e9ef),
            border: c(0xd5d9e2),
            text: c(0x1b1f24),
            muted: c(0x57606a),
            subtle: c(0x8c959f),
            accent: c(0x4f5bd5),
            accent_solid: c(0x4f5bd5),
            accent_text: c(0xffffff),
            good: c(0x1a7f37),
            warn: c(0x9a6700),
            bad: c(0xcf222e),
        }
    }

    pub fn tone(&self, t: Tone) -> Hsla {
        match t {
            Tone::Good => self.good,
            Tone::Busy => self.accent,
            Tone::Warn => self.warn,
            Tone::Bad => self.bad,
            Tone::Muted => self.muted,
        }
    }
}
