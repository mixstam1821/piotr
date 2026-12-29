//! Color themes: one table row each.
use crate::tabs::rgb;
use eframe::egui::{self, Color32};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

pub struct Theme { pub name: &'static str, pub light: bool, accent: u32,
    /// panels, editor, current line, border, text, muted, hover
    ui: [u32; 7],
    /// comment, string, keyword, number, function, type, operator, heading
    code: [u32; 8] }

const DARK: [u32; 8] = [0x5d636f, 0xa1c181, 0xb477cf, 0xbf956a, 0x73ade9, 0x6eb4bf, 0xacb2be, 0xd07277];

pub static THEMES: &[Theme] = &[
    Theme { name: "One Dark", light: false, accent: 0x74ade9, ui: [0x2f343e, 0x282c33, 0x2f343e, 0x464b57, 0xdce0e5, 0x878a98, 0x363c46], code: DARK },
    Theme { name: "Dark", light: false, accent: 0x74ade9, ui: [0x181818, 0x1e1e1e, 0x262626, 0x2e2e2e, 0xd4d4d4, 0x8a8a8a, 0x2c2c2c], code: DARK },
    Theme { name: "Nord", light: false, accent: 0x88c0d0, ui: [0x272c36, 0x2e3440, 0x3b4252, 0x3b4252, 0xd8dee9, 0x8a93a5, 0x3b4252], code: DARK },
    Theme { name: "Midnight", light: false, accent: 0x74ade9, ui: [0x0a0d18, 0x0d111e, 0x181e30, 0x1c2338, 0xc8d3f5, 0x6b7699, 0x1c2338], code: DARK },
    Theme { name: "Monokai", light: false, accent: 0x66d9ef, ui: [0x1e1f1c, 0x272822, 0x33342c, 0x45463d, 0xf8f8f2, 0x9a9a90, 0x3e3d32],
        code: [0x88846f, 0xe6db74, 0xf92672, 0xae81ff, 0xa6e22e, 0x66d9ef, 0xf8f8f2, 0xfd971f] },
    Theme { name: "Light", light: true, accent: 0x3b7fd4, ui: [0xebebec, 0xfafafa, 0xefeff0, 0xc9c9ca, 0x242529, 0x6b6c70, 0xdfdfe0],
        code: [0x9a9ea6, 0x649f57, 0xa449ab, 0xad6e25, 0x5b79e3, 0x3882b7, 0x4d4f52, 0xd36151] },
    Theme { name: "Gruvbox Light", light: true, accent: 0x076678, ui: [0xebdbb2, 0xfbf1c7, 0xf2e5bc, 0xd0bd97, 0x3c3836, 0x7c6f64, 0xdccba3],
        code: [0x928374, 0x79740e, 0x9d0006, 0x8f3f71, 0x076678, 0xb57614, 0x504945, 0xaf3a03] },
    Theme { name: "Solarized Light", light: true, accent: 0x268bd2, ui: [0xeee8d5, 0xfdf6e3, 0xf3ecd8, 0xd3cbb7, 0x586e75, 0x7b8c8e, 0xe0d9c4],
        code: [0x93a1a1, 0x2aa198, 0x859900, 0xd33682, 0x268bd2, 0xb58900, 0x657b83, 0xcb4b16] },
    Theme { name: "Mariana", light: false, accent: 0xfac761, ui: [0x2b323b, 0x303841, 0x3a434d, 0x454e59, 0xd8dee9, 0x8b96a5, 0x424b56],
        code: [0xa6acb9, 0x99c794, 0xc594c5, 0xf9ae58, 0x6699cc, 0x5fb4b4, 0xf97b58, 0xec5f66] },
    Theme { name: "Sixteen", light: false, accent: 0xffcc66, ui: [0x252525, 0x2d2d2d, 0x363636, 0x444444, 0xd3d0c8, 0x8f8d86, 0x3a3a3a],
        code: [0x747369, 0x99cc99, 0xcc99cc, 0xf99157, 0x6699cc, 0x66cccc, 0xd3d0c8, 0xf2777a] },
    Theme { name: "Breakers", light: true, accent: 0x3f9e9e, ui: [0xe9eeef, 0xfbffff, 0xeef3f4, 0xccd3d5, 0x333333, 0x6f7b7e, 0xdde4e6],
        code: [0x999999, 0x5e9d3a, 0xb155b1, 0xd9662e, 0x3f7fb5, 0x2f8a90, 0x4d5659, 0xc94540] },
    Theme { name: "Celeste", light: true, accent: 0x2f6fd0, ui: [0xe6eaf1, 0xf8f9fb, 0xedf0f5, 0xc8ceda, 0x2f3542, 0x6b7385, 0xdbe1ec],
        code: [0x9097a6, 0x3d8b5f, 0x7c4dbd, 0xc2641e, 0x2f6fd0, 0x16808c, 0x4a5160, 0xc23b50] },
    // from the Zed theme files: Zedokai, Catppuccin, Dracula Refined
    Theme { name: "Zedokai", light: false, accent: 0xffd866, ui: [0x333034, 0x2d2a2e, 0x373438, 0x474448, 0xfcfcfa, 0x939293, 0x333034],
        code: [0x727072, 0xffd866, 0xff6188, 0xab9df2, 0xa9dc76, 0x78dce8, 0xff6188, 0xffd866] },
    Theme { name: "Zedokai (Filter Octagon)", light: false, accent: 0xffd76d, ui: [0x2e3040, 0x282a3a, 0x313343, 0x424454, 0xeaf2f1, 0x888d94, 0x2e3040],
        code: [0x696d77, 0xffd76d, 0xff657a, 0xc39ac9, 0xbad761, 0x9cd1bb, 0xff657a, 0xffd76d] },
    Theme { name: "Zedokai (Filter Ristretto)", light: false, accent: 0xf9cc6c, ui: [0x322b2b, 0x2c2525, 0x362f2f, 0x463f3f, 0xfff1f3, 0x948a8b, 0x322b2b],
        code: [0x72696a, 0xf9cc6c, 0xfd6883, 0xa8a9eb, 0xadda78, 0x85dacc, 0xfd6883, 0xf9cc6c] },
    Theme { name: "Zedokai (Filter Spectrum)", light: false, accent: 0xfce566, ui: [0x282828, 0x222222, 0x2c2c2c, 0x3c3c3c, 0xf7f1ff, 0x8b888f, 0x282828],
        code: [0x69676c, 0xfce566, 0xfc618d, 0x948ae3, 0x7bd88f, 0x5ad4e6, 0xfc618d, 0xfce566] },
    Theme { name: "godot_zed", light: false, accent: 0xffed72, ui: [0x252a34, 0x252a34, 0x2f343d, 0x414b50, 0xf2fffc, 0x8b9798, 0x2d373c],
        code: [0x6b7678, 0xfff08f, 0xff6d7e, 0xbaa0f8, 0x6eb9ff, 0x8fffa7, 0xff6d7e, 0xfff29a] },
    Theme { name: "Zedokai Classic", light: false, accent: 0xe6db74, ui: [0x2d2e28, 0x272822, 0x31322c, 0x41423c, 0xfdfff1, 0x919288, 0x2d2e28],
        code: [0x6e7066, 0xe6db74, 0xf92672, 0xae81ff, 0xa6e22e, 0x66d9ef, 0xf92672, 0xe6db74] },
    Theme { name: "Zedokai Darker", light: false, accent: 0xffd866, ui: [0x262427, 0x2d2a2e, 0x373438, 0x19181a, 0xfcfcfa, 0x939293, 0x262427],
        code: [0x727072, 0xffd866, 0xff6188, 0xab9df2, 0xa9dc76, 0x78dce8, 0xff6188, 0xffd866] },
    Theme { name: "Zedokai Darker (Filter Octagon)", light: false, accent: 0xffd76d, ui: [0x232532, 0x282a3a, 0x313343, 0x181a23, 0xeaf2f1, 0x888d94, 0x232532],
        code: [0x696d77, 0xffd76d, 0xff657a, 0xc39ac9, 0xbad761, 0x9cd1bb, 0xff657a, 0xffd76d] },
    Theme { name: "Zedokai Darker (Filter Ristretto)", light: false, accent: 0xf9cc6c, ui: [0x251f1f, 0x2c2525, 0x362f2f, 0x171414, 0xfff1f3, 0x948a8b, 0x251f1f],
        code: [0x72696a, 0xf9cc6c, 0xfd6883, 0xa8a9eb, 0xadda78, 0x85dacc, 0xfd6883, 0xf9cc6c] },
    Theme { name: "Zedokai Darker (Filter Spectrum)", light: false, accent: 0xfce566, ui: [0x1c1c1c, 0x222222, 0x2c2c2c, 0x0f0f0f, 0xf7f1ff, 0x8b888f, 0x1c1c1c],
        code: [0x69676c, 0xfce566, 0xfc618d, 0x948ae3, 0x7bd88f, 0x5ad4e6, 0xfc618d, 0xfce566] },
    Theme { name: "Zedokai Darker (Filter Machine)", light: false, accent: 0xffed72, ui: [0x222a2f, 0x273136, 0x313b3f, 0x171d20, 0xf2fffc, 0x8b9798, 0x222a2f],
        code: [0x6b7678, 0xffed72, 0xff6d7e, 0xbaa0f8, 0xa2e57b, 0x7cd5f1, 0xff6d7e, 0xffed72] },
    Theme { name: "Zedokai Darker Classic", light: false, accent: 0xe6db74, ui: [0x20211c, 0x272822, 0x31322c, 0x131310, 0xfdfff1, 0x919288, 0x20211c],
        code: [0x6e7066, 0xe6db74, 0xf92672, 0xae81ff, 0xa6e22e, 0x66d9ef, 0xf92672, 0xe6db74] },
    Theme { name: "Zedokai Light", light: true, accent: 0xcc7a0a, ui: [0xf2edeb, 0xfaf4f2, 0xf0eae9, 0xd2cdcb, 0x29242a, 0x918c8e, 0xf2edeb],
        code: [0xa59fa0, 0xcc7a0a, 0xe14775, 0x7058be, 0x269d69, 0x1c8ca8, 0xe14775, 0xcc7a0a] },
    Theme { name: "Zedokai Light (Filter Sun)", light: true, accent: 0xb16803, ui: [0xece5df, 0xf8efe7, 0xeee5de, 0xccc5bf, 0x2c232e, 0x92898a, 0xece5df],
        code: [0xa59c9c, 0xb16803, 0xce4770, 0x6851a2, 0x218871, 0x2473b6, 0xce4770, 0xb16803] },
    Theme { name: "Catppuccin Latte", light: true, accent: 0x8839ef, ui: [0xe6e9ef, 0xeff1f5, 0xe7e9ee, 0xccd0da, 0x4c4f69, 0x5c5f77, 0xd0d3dc],
        code: [0x8c8fa1, 0x40a02b, 0x8839ef, 0xfe640b, 0x1e66f5, 0xdf8e1d, 0x04a5e5, 0x4c4f69] },
    Theme { name: "Catppuccin Frappé", light: false, accent: 0xca9ee6, ui: [0x292c3c, 0x303446, 0x383c4f, 0x414559, 0xc6d0f5, 0xb5bfe2, 0x3f4357],
        code: [0x838ba7, 0xa6d189, 0xca9ee6, 0xef9f76, 0x8caaee, 0xe5c890, 0x99d1db, 0xc6d0f5] },
    Theme { name: "Catppuccin Macchiato", light: false, accent: 0xc6a0f6, ui: [0x1e2030, 0x24273a, 0x2c3044, 0x363a4f, 0xcad3f5, 0xb8c0e0, 0x36394c],
        code: [0x8087a2, 0xa6da95, 0xc6a0f6, 0xf5a97f, 0x8aadf4, 0xeed49f, 0x91d7e3, 0xcad3f5] },
    Theme { name: "Catppuccin Mocha", light: false, accent: 0xcba6f7, ui: [0x181825, 0x1e1e2e, 0x272738, 0x313244, 0xcdd6f4, 0xbac2de, 0x313342],
        code: [0x7f849c, 0xa6e3a1, 0xcba6f7, 0xfab387, 0x89b4fa, 0xf9e2af, 0x89dceb, 0xcdd6f4] },
    Theme { name: "Dracula Refined", light: false, accent: 0xc9a8f9, ui: [0x21222c, 0x282a36, 0x44475a, 0x3c324b, 0xf8f8f2, 0xc8c8c2, 0x504364],
        code: [0x6272a4, 0xf1fa8c, 0xff79c6, 0xbd93f9, 0x50fa7b, 0x8be9fd, 0xff79c6, 0xbd93f9] },
];

static NOW: AtomicUsize = AtomicUsize::new(0);
fn now() -> &'static Theme { &THEMES[NOW.load(Relaxed)] }
pub fn current() -> &'static str { now().name }

pub fn accent() -> Color32 { rgb(now().accent) }
/// Background of selected text or of a search match.
pub fn mark(strength: f32) -> Color32 { crate::tabs::mix(rgb(now().ui[1]), accent(), strength) }
pub fn code(kind: char) -> Option<Color32> { "csknftoh".find(kind).map(|i| rgb(now().code[i])) }

/// Colors of added, changed and removed lines, readable on light and dark.
pub fn git(kind: u8) -> Color32 { rgb(match kind { 1 => 0x4f9a3a, 2 => 0xc99a2e, _ => 0xd0545a }) }

pub fn apply(ctx: &egui::Context, name: &str) {
    NOW.store(THEMES.iter().position(|t| t.name == name).unwrap_or(0), Relaxed);
    let t = now();
    let c = t.ui;
    let mut v = if t.light { egui::Visuals::light() } else { egui::Visuals::dark() };
    v.panel_fill = rgb(c[0]);
    v.window_fill = rgb(c[0]);
    v.extreme_bg_color = rgb(c[1]);
    v.faint_bg_color = rgb(c[2]);
    v.window_stroke = egui::Stroke::new(1.0_f32, rgb(c[3]));
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, rgb(c[3]));
    v.widgets.noninteractive.fg_stroke.color = rgb(c[4]);
    v.widgets.inactive.fg_stroke.color = rgb(c[5]);
    for w in [&mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] { w.fg_stroke.color = rgb(c[4]); }
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.weak_bg_fill = rgb(c[6]);
        w.bg_fill = rgb(c[6]);
        w.rounding = egui::Rounding::same(5.0);
        w.bg_stroke = egui::Stroke::NONE;
        w.expansion = 0.0;
    }
    v.hyperlink_color = accent();
    v.selection.bg_fill = mark(0.32);
    v.selection.stroke.color = rgb(c[4]);
    v.window_rounding = egui::Rounding::same(8.0);
    v.menu_rounding = egui::Rounding::same(8.0);
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(6.0, 3.0);
        s.spacing.button_padding = egui::vec2(8.0, 3.0);
        s.spacing.scroll = egui::style::ScrollStyle::floating();
        for (style, size) in [(egui::TextStyle::Body, 13.5), (egui::TextStyle::Button, 13.5), (egui::TextStyle::Small, 11.0)] {
            s.text_styles.insert(style, egui::FontId::proportional(size));
        }
    });
}
