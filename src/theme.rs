//! Accent colours + light/dark palette. Pushes plain colours into the Slint `Theme` global.
use crate::{gfx, MainWindow, Theme};
use slint::{Color, ComponentHandle};

struct Accent {
    hero: [u32; 3], // gradient for the hero card / brand tile
    mid: u32,       // buttons, toggles, check marks
    deep: u32,      // text on white, light-mode nav
    light: u32,     // accent text in dark mode
}

// Keep the order in sync with `Theme.swatches` in ui/app.slint.
const ACCENTS: [Accent; 6] = [
    Accent { hero: [0x6AA8FF, 0x3F78F0, 0x2B4FCF], mid: 0x4F8CFF, deep: 0x2B4FCF, light: 0xA8C8FF }, // blue (default)
    Accent { hero: [0xA58BFF, 0x7B5CF0, 0x5A3CC8], mid: 0x8B6CF5, deep: 0x5A3CC8, light: 0xC9BAFF }, // violet
    Accent { hero: [0xF48C70, 0xD8573F, 0xB33A30], mid: 0xF0724F, deep: 0xB33A30, light: 0xFFB4A0 }, // coral
    Accent { hero: [0x4FD1A5, 0x25A27E, 0x17775D], mid: 0x2FBF93, deep: 0x17775D, light: 0x9CEBD0 }, // emerald
    Accent { hero: [0xFF8FB1, 0xE5557F, 0xB93860], mid: 0xEA5F8B, deep: 0xB93860, light: 0xFFB8CF }, // rose
    Accent { hero: [0xFFB454, 0xF08A24, 0xC2620F], mid: 0xF29B2E, deep: 0xC2620F, light: 0xFFD08A }, // amber
];

fn rgb(c: u32) -> Color {
    Color::from_rgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}
fn argb(a: u8, c: u32) -> Color {
    Color::from_argb_u8(a, (c >> 16) as u8, (c >> 8) as u8, c as u8)
}

pub fn apply(ui: &MainWindow, dark: bool, accent: usize) {
    let a = &ACCENTS[accent % ACCENTS.len()];
    let t = ui.global::<Theme>();

    t.set_dark(dark);
    t.set_hero_1(rgb(a.hero[0]));
    t.set_hero_2(rgb(a.hero[1]));
    t.set_hero_3(rgb(a.hero[2]));
    t.set_accent(rgb(a.mid));
    t.set_accent_deep(rgb(a.deep));

    if dark {
        t.set_accent_text(rgb(a.light));
        t.set_text(rgb(0xFFFFFF));
        t.set_muted(argb(0xB3, 0xFFFFFF));
        t.set_faint(argb(0x80, 0xFFFFFF));
        t.set_glass(argb(0x1F, 0xFFFFFF));
        t.set_glass_border(argb(0x3A, 0xFFFFFF));
        t.set_glass_hi(argb(0x22, 0xFFFFFF));
        t.set_pill_bg(argb(0x22, 0xFFFFFF));
        t.set_pill_border(argb(0x40, 0xFFFFFF));
        t.set_nav_bg(rgb(0xFFFFFF));
        t.set_nav_fg(rgb(0x1B2438));
        t.set_btn_dark(rgb(0x0F1524));
        t.set_spark(rgb(0xFFFFFF));
        t.set_veil(argb(0x26, 0x000000));
    } else {
        t.set_accent_text(rgb(a.deep));
        t.set_text(rgb(0x14203A));
        t.set_muted(argb(0xB8, 0x14203A));
        t.set_faint(argb(0x84, 0x14203A));
        t.set_glass(argb(0xA6, 0xFFFFFF));
        t.set_glass_border(argb(0xD9, 0xFFFFFF));
        t.set_glass_hi(argb(0x80, 0xFFFFFF));
        t.set_pill_bg(argb(0x99, 0xFFFFFF));
        t.set_pill_border(argb(0xE0, 0xFFFFFF));
        t.set_nav_bg(rgb(a.deep));
        t.set_nav_fg(rgb(0xFFFFFF));
        t.set_btn_dark(rgb(0x16213A));
        t.set_spark(rgb(a.deep));
        t.set_veil(argb(0x10, 0xFFFFFF));
    }
    t.set_bg_image(gfx::background(a.mid, dark));
    ui.set_accent_index(accent as i32);
}

/// Mid accent colour (0xRRGGBB) for the given accent index.
pub fn accent_mid(accent: usize) -> u32 {
    ACCENTS[accent % ACCENTS.len()].mid
}
